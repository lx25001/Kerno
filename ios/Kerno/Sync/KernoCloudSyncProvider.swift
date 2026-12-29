import CryptoKit
import Foundation

struct SyncDeviceInfo: Identifiable, Decodable {
    let device_id: String
    let device_name: String
    let revoked: Bool
    let registered_at_ms: UInt64
    let last_seen_ms: UInt64

    var id: String { device_id }
}

enum KernoSyncClientError: LocalizedError {
    case invalidURL
    case unauthorized
    case deviceRevoked
    case conflict(remoteRev: String)
    case httpError(Int)
    case integrityMismatch

    var errorDescription: String? {
        switch self {
        case .invalidURL: return "无效的同步服务器地址"
        case .unauthorized: return "同步令牌无效 (401)"
        case .deviceRevoked: return "当前设备已被撤销同步权限或触发重放保护 (403)"
        case .conflict: return "远端版本存在同步冲突 (409)"
        case .httpError(let code): return "同步服务器返回错误 (HTTP \(code))"
        case .integrityMismatch: return "远端文件 SHA-256 校验失败"
        }
    }
}

private struct ServerChangeFeed: Decodable {
    let cursor: UInt64
    let changes: [ServerChangeItem]
}

private struct ServerChangeItem: Decodable {
    let seq: UInt64
    let rel_path: String
    let rev: String
    let sha256: String
    let deleted: Bool
}

private struct ServerDownloadResp: Decodable {
    let rel_path: String
    let rev: String
    let sha256: String
    let content_base64: String
    let deleted: Bool
}

private struct ServerUploadResp: Decodable {
    let seq: UInt64
    let rev: String
    let sha256: String
}

private struct ServerChunkInitResp: Decodable {
    let upload_id: String
    let received_chunks: [Int]
}

private struct ServerDeviceListResp: Decodable {
    let devices: [SyncDeviceInfo]
}

private struct ServerConflictResp: Decodable {
    let remote_rev: String
}

/// Real HTTP/JSON SyncProvider speaking Kerno Sync Protocol v1 (`/api/v1/sync/*`)
/// with anti-replay headers, resumable chunked uploads (> 256 KiB), and device management.
struct KernoCloudSyncProvider: SyncProvider {
    let providerID = "kerno-sync-v1"
    let displayName = "Kerno Sync"

    private static let chunkUploadThreshold = 256 * 1024 // 256 KiB

    let baseURL: String
    let token: String
    let deviceID: String
    let deviceName: String

    private func makeRequest(path: String, method: String = "GET", body: Data? = nil) throws -> URLRequest {
        let trimmed = baseURL
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard let url = URL(string: "\(trimmed)\(path)") else {
            throw KernoSyncClientError.invalidURL
        }
        var req = URLRequest(url: url, timeoutInterval: 25)
        req.httpMethod = method
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        req.setValue(deviceID, forHTTPHeaderField: "X-Kerno-Device-Id")
        req.setValue(String(Int64(Date().timeIntervalSince1970 * 1000)), forHTTPHeaderField: "X-Kerno-Timestamp")
        req.setValue(SyncCrypto.generateNonceHex(), forHTTPHeaderField: "X-Kerno-Nonce")
        if let body {
            req.httpBody = body
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        return req
    }

    func registerDevice() async {
        let payload: [String: Any] = [
            "device_id": deviceID,
            "device_name": deviceName,
        ]
        guard let body = try? JSONSerialization.data(withJSONObject: payload),
              let req = try? makeRequest(path: "/api/v1/devices/register", method: "POST", body: body) else {
            return
        }
        _ = try? await URLSession.shared.data(for: req)
    }

    func listDevices() async throws -> [SyncDeviceInfo] {
        let req = try makeRequest(path: "/api/v1/devices")
        let (data, resp) = try await URLSession.shared.data(for: req)
        try validateHTTP(resp, data: data)
        return try JSONDecoder().decode(ServerDeviceListResp.self, from: data).devices
    }

    func revokeDevice(targetDeviceID: String) async throws {
        let body = try JSONSerialization.data(withJSONObject: ["device_id": targetDeviceID])
        let req = try makeRequest(path: "/api/v1/devices/revoke", method: "POST", body: body)
        let (data, resp) = try await URLSession.shared.data(for: req)
        try validateHTTP(resp, data: data)
    }

    func accountState() async -> SyncAccountState {
        guard !baseURL.isEmpty, !token.isEmpty else { return .disconnected }
        guard let req = try? makeRequest(path: "/api/v1/health") else { return .offline }
        do {
            let (_, resp) = try await URLSession.shared.data(for: req)
            if let http = resp as? HTTPURLResponse, http.statusCode == 200 {
                return .ready(providerName: displayName, accountLabel: baseURL)
            }
            return .offline
        } catch {
            return .offline
        }
    }

    func fetchRemoteChanges(cursor: String?) async throws -> RemoteChangeBatch {
        await registerDevice()
        let since = cursor ?? "0"
        let req = try makeRequest(path: "/api/v1/sync/changes?since=\(since)")
        let (data, resp) = try await URLSession.shared.data(for: req)
        try validateHTTP(resp, data: data)
        let decoded = try JSONDecoder().decode(ServerChangeFeed.self, from: data)
        let mapped = decoded.changes.map {
            RemoteChange(relativePath: $0.rel_path, remoteRev: $0.rev, deleted: $0.deleted)
        }
        return RemoteChangeBatch(nextCursor: String(decoded.cursor), changes: mapped)
    }

    func downloadBlob(relativePath: String, rev: String) async throws -> Data {
        let encoded = relativePath.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? relativePath
        let req = try makeRequest(path: "/api/v1/sync/files?path=\(encoded)")
        let (data, resp) = try await URLSession.shared.data(for: req)
        try validateHTTP(resp, data: data)
        let decoded = try JSONDecoder().decode(ServerDownloadResp.self, from: data)
        guard !decoded.deleted, let raw = Data(base64Encoded: decoded.content_base64) else {
            return Data()
        }
        let actual = sha256Hex(raw)
        if actual != decoded.sha256 {
            throw KernoSyncClientError.integrityMismatch
        }
        return raw
    }

    func uploadBlob(relativePath: String, data: Data, expectedBaseRev: String?) async throws -> String {
        let sha = sha256Hex(data)
        if data.count <= Self.chunkUploadThreshold {
            var payload: [String: Any] = [
                "rel_path": relativePath,
                "content_base64": data.base64EncodedString(),
                "sha256": sha,
                "device_id": deviceID,
            ]
            if let expectedBaseRev {
                payload["expected_rev"] = expectedBaseRev
            }
            let body = try JSONSerialization.data(withJSONObject: payload)
            let req = try makeRequest(path: "/api/v1/sync/files", method: "PUT", body: body)
            let (respData, resp) = try await URLSession.shared.data(for: req)
            try validateHTTP(resp, data: respData)
            let done = try JSONDecoder().decode(ServerUploadResp.self, from: respData)
            return done.rev
        }

        // Resumable chunked upload for payloads > 256 KiB
        let chunkSize = Self.chunkUploadThreshold
        let totalChunks = (data.count + chunkSize - 1) / chunkSize
        var initPayload: [String: Any] = [
            "rel_path": relativePath,
            "total_chunks": totalChunks,
            "expected_sha256": sha,
            "device_id": deviceID,
        ]
        if let expectedBaseRev {
            initPayload["expected_rev"] = expectedBaseRev
        }
        let initBody = try JSONSerialization.data(withJSONObject: initPayload)
        let initReq = try makeRequest(path: "/api/v1/sync/uploads/init", method: "POST", body: initBody)
        let (initData, initResp) = try await URLSession.shared.data(for: initReq)
        try validateHTTP(initResp, data: initData)
        let initDecoded = try JSONDecoder().decode(ServerChunkInitResp.self, from: initData)
        let receivedSet = Set(initDecoded.received_chunks)

        for idx in 0..<totalChunks {
            if receivedSet.contains(idx) { continue }
            let start = idx * chunkSize
            let end = min(start + chunkSize, data.count)
            let chunk = data.subdata(in: start..<end)
            let partPayload: [String: Any] = [
                "upload_id": initDecoded.upload_id,
                "index": idx,
                "chunk_base64": chunk.base64EncodedString(),
                "chunk_sha256": sha256Hex(chunk),
                "device_id": deviceID,
            ]
            let partBody = try JSONSerialization.data(withJSONObject: partPayload)
            let partReq = try makeRequest(path: "/api/v1/sync/uploads/chunk", method: "PUT", body: partBody)
            let (partRespData, partResp) = try await URLSession.shared.data(for: partReq)
            try validateHTTP(partResp, data: partRespData)
        }

        let commitBody = try JSONSerialization.data(withJSONObject: [
            "upload_id": initDecoded.upload_id,
            "device_id": deviceID,
        ])
        let commitReq = try makeRequest(path: "/api/v1/sync/uploads/commit", method: "POST", body: commitBody)
        let (commitData, commitResp) = try await URLSession.shared.data(for: commitReq)
        try validateHTTP(commitResp, data: commitData)
        let done = try JSONDecoder().decode(ServerUploadResp.self, from: commitData)
        return done.rev
    }

    func deleteRemote(relativePath: String, expectedBaseRev: String?) async throws {
        var payload: [String: Any] = [
            "rel_path": relativePath,
            "device_id": deviceID,
        ]
        if let expectedBaseRev {
            payload["expected_rev"] = expectedBaseRev
        }
        let body = try JSONSerialization.data(withJSONObject: payload)
        let req = try makeRequest(path: "/api/v1/sync/files", method: "DELETE", body: body)
        let (respData, resp) = try await URLSession.shared.data(for: req)
        try validateHTTP(resp, data: respData)
    }

    private func sha256Hex(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    private func validateHTTP(_ resp: URLResponse, data: Data) throws {
        guard let http = resp as? HTTPURLResponse else {
            throw KernoSyncClientError.httpError(0)
        }
        switch http.statusCode {
        case 200..<300: return
        case 401: throw KernoSyncClientError.unauthorized
        case 403: throw KernoSyncClientError.deviceRevoked
        case 409:
            let conflict = try? JSONDecoder().decode(ServerConflictResp.self, from: data)
            throw KernoSyncClientError.conflict(remoteRev: conflict?.remote_rev ?? "")
        default:
            throw KernoSyncClientError.httpError(http.statusCode)
        }
    }
}
