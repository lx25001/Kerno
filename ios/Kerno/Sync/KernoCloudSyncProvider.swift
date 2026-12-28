import CryptoKit
import Foundation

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
        case .deviceRevoked: return "当前设备已被撤销同步权限 (403)"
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

private struct ServerConflictResp: Decodable {
    let remote_rev: String
}

/// Real HTTP/JSON SyncProvider speaking Kerno Sync Protocol v1 (`/api/v1/sync/*`).
struct KernoCloudSyncProvider: SyncProvider {
    let providerID = "kerno-sync-v1"
    let displayName = "Kerno Sync"

    let baseURL: String
    let token: String
    let deviceID: String
    let deviceName: String

    private func makeRequest(path: String, method: String = "GET", body: Data? = nil) throws -> URLRequest {
        let trimmed = baseURL.trimmingCharacters(in: .whitespacesAndNewlines).trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard let url = URL(string: "\(trimmed)\(path)") else {
            throw KernoSyncClientError.invalidURL
        }
        var req = URLRequest(url: url, timeoutInterval: 20)
        req.httpMethod = method
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        req.setValue(deviceID, forHTTPHeaderField: "X-Kerno-Device-Id")
        if let body {
            req.httpBody = body
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        return req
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
        let actual = SHA256.hash(data: raw).map { String(format: "%02x", $0) }.joined()
        if actual != decoded.sha256 {
            throw KernoSyncClientError.integrityMismatch
        }
        return raw
    }

    func uploadBlob(relativePath: String, data: Data, expectedBaseRev: String?) async throws -> String {
        let sha = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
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
