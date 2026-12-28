import CryptoKit
import Foundation
import UIKit

/// Local-first sync coordinator supporting both LocalOnly and Kerno Sync Server v1.
@MainActor
final class SyncEngine: ObservableObject {
    @Published private(set) var status: SyncStatus = .localOnly
    @Published private(set) var accountState: SyncAccountState = .disconnected
    @Published private(set) var pendingOpsCount: Int = 0
    @Published private(set) var lastSyncDate: Date?
    @Published private(set) var lastError: String?
    @Published private(set) var syncEnabled: Bool = false
    @Published private(set) var serverURL: String = "http://127.0.0.1:8787"
    @Published private(set) var hasStoredToken: Bool = false

    private var provider: any SyncProvider
    private var outbox: [SyncOutboxOp] = []
    private var syncedRevs: [String: String] = [:]
    private var cursor: String?
    private let outboxURL: URL
    private let stateURL: URL
    private let deviceID: String

    init(provider: any SyncProvider = LocalOnlySyncProvider()) {
        self.provider = provider
        let defaults = UserDefaults.standard
        if let savedDev = defaults.string(forKey: "kerno.sync.deviceID") {
            self.deviceID = savedDev
        } else {
            let created = "kerno-ios-\(Int(Date().timeIntervalSince1970))"
            defaults.set(created, forKey: "kerno.sync.deviceID")
            self.deviceID = created
        }

        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let dir = appSupport.appendingPathComponent("kerno", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        self.outboxURL = dir.appendingPathComponent("sync_outbox.json")
        self.stateURL = dir.appendingPathComponent("sync_revs.json")

        loadOutbox()
        loadSyncState()
        restoreSavedProvider()
    }

    var providerDisplayName: String {
        provider.displayName
    }

    var recentOutboxOps: [SyncOutboxOp] {
        Array(outbox.suffix(20).reversed())
    }

    func configureCloudSync(enabled: Bool, url: String, newToken: String?) {
        let cleanURL = url.trimmingCharacters(in: .whitespacesAndNewlines).trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        UserDefaults.standard.set(enabled, forKey: "kerno.sync.enabled")
        UserDefaults.standard.set(cleanURL, forKey: "kerno.sync.serverURL")
        if let t = newToken?.trimmingCharacters(in: .whitespacesAndNewlines), !t.isEmpty {
            _ = KeychainStore.saveToken(t)
        }
        restoreSavedProvider()
        Task { await refreshAccountState() }
    }

    private func restoreSavedProvider() {
        let enabled = UserDefaults.standard.bool(forKey: "kerno.sync.enabled")
        let savedURL = UserDefaults.standard.string(forKey: "kerno.sync.serverURL") ?? "http://127.0.0.1:8787"
        let token = KeychainStore.loadToken()
        self.syncEnabled = enabled
        self.serverURL = savedURL
        self.hasStoredToken = token != nil

        if enabled, let token, !savedURL.isEmpty {
            self.provider = KernoCloudSyncProvider(
                baseURL: savedURL,
                token: token,
                deviceID: deviceID,
                deviceName: UIDevice.current.name
            )
        } else {
            self.provider = LocalOnlySyncProvider()
        }
    }

    func refreshAccountState() async {
        let state = await provider.accountState()
        self.accountState = state
        switch state {
        case .disconnected:
            self.status = .localOnly
        case .ready:
            self.status = outbox.isEmpty ? .synced : .pendingPush
        case .authExpired, .offline:
            self.status = .offline
        }
    }

    func recordLocalChange(kind: SyncOpKind, relativePath: String, content: String? = nil) {
        let hash = content.map { Self.sha256Hex($0) }
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)

        if kind == .upsertFile {
            outbox.removeAll { $0.kind == .upsertFile && $0.relativePath == relativePath }
        }
        outbox.append(
            SyncOutboxOp(
                id: UUID(),
                kind: kind,
                relativePath: relativePath,
                contentSHA256: hash,
                createdAtMs: nowMs,
                retryCount: 0
            )
        )
        pendingOpsCount = outbox.count
        persistOutbox()

        if case .ready = accountState {
            status = .pendingPush
        }
    }

    func clearOutbox() {
        outbox.removeAll()
        pendingOpsCount = 0
        persistOutbox()
    }

    /// Executes full bi-directional sync (pull remote changes + drain local outbox + preserve conflicts).
    func syncNow(workspace: WorkspaceStore? = nil) async {
        await refreshAccountState()
        guard case .ready = accountState else {
            lastError = syncEnabled ? "无法连接 Kerno Sync 服务器" : "当前处于仅本地模式"
            return
        }
        status = .syncing
        lastError = nil

        do {
            // 1. Pull remote incremental changes
            let batch = try await provider.fetchRemoteChanges(cursor: cursor)
            if let ws = workspace {
                for change in batch.changes {
                    let localDoc = ws.documents.first { $0.relativePath == change.relativePath }
                    if change.deleted {
                        if let localDoc {
                            let hasPendingEdit = outbox.contains { $0.relativePath == change.relativePath }
                            if !hasPendingEdit {
                                ws.deleteDocument(localDoc)
                            }
                        }
                        syncedRevs.removeValue(forKey: change.relativePath)
                        continue
                    }

                    if syncedRevs[change.relativePath] == change.remoteRev {
                        continue
                    }

                    let blob = try await provider.downloadBlob(relativePath: change.relativePath, rev: change.remoteRev)
                    guard let remoteText = String(data: blob, encoding: .utf8) else { continue }

                    if let localDoc {
                        let hasLocalDirty = outbox.contains { $0.relativePath == change.relativePath }
                        if hasLocalDirty && localDoc.content != remoteText {
                            // Never overwrite dirty local note; save conflict copy
                            ws.saveConflictCopy(for: localDoc, remoteContent: remoteText)
                            status = .conflict
                        } else if localDoc.content != remoteText {
                            ws.updateContent(for: localDoc.id, newContent: remoteText)
                            outbox.removeAll { $0.relativePath == change.relativePath }
                            syncedRevs[change.relativePath] = change.remoteRev
                        }
                    } else {
                        let folder = (change.relativePath as NSString).deletingLastPathComponent
                        let name = (change.relativePath as NSString).lastPathComponent
                        let created = ws.createDocument(named: name, inFolder: folder == "." ? "" : folder)
                        ws.updateContent(for: created.id, newContent: remoteText)
                        outbox.removeAll { $0.relativePath == change.relativePath }
                        syncedRevs[change.relativePath] = change.remoteRev
                    }
                }
            }
            if let nextCursor = batch.nextCursor {
                cursor = nextCursor
            }

            // 2. Push pending local outbox operations
            var remaining: [SyncOutboxOp] = []
            for op in outbox {
                do {
                    switch op.kind {
                    case .upsertFile, .renameFile:
                        if let ws = workspace,
                           let doc = ws.documents.first(where: { $0.relativePath == op.relativePath }) {
                            let newRev = try await provider.uploadBlob(
                                relativePath: op.relativePath,
                                data: Data(doc.content.utf8),
                                expectedBaseRev: syncedRevs[op.relativePath]
                            )
                            syncedRevs[op.relativePath] = newRev
                        }
                    case .deleteFile:
                        try await provider.deleteRemote(
                            relativePath: op.relativePath,
                            expectedBaseRev: syncedRevs[op.relativePath]
                        )
                        syncedRevs.removeValue(forKey: op.relativePath)
                    case .upsertAsset:
                        break
                    }
                } catch KernoSyncClientError.conflict {
                    if let ws = workspace,
                       let doc = ws.documents.first(where: { $0.relativePath == op.relativePath }),
                       let blob = try? await provider.downloadBlob(relativePath: op.relativePath, rev: ""),
                       let remoteText = String(data: blob, encoding: .utf8) {
                        ws.saveConflictCopy(for: doc, remoteContent: remoteText)
                    }
                    status = .conflict
                } catch {
                    var retryOp = op
                    retryOp.retryCount += 1
                    remaining.append(retryOp)
                }
            }

            outbox = remaining
            pendingOpsCount = outbox.count
            persistOutbox()
            persistSyncState()
            lastSyncDate = Date()
            if status != .conflict {
                status = outbox.isEmpty ? .synced : .pendingPush
            }
        } catch {
            lastError = error.localizedDescription
            status = .offline
        }
    }

    private func loadOutbox() {
        guard let data = try? Data(contentsOf: outboxURL),
              let decoded = try? JSONDecoder().decode([SyncOutboxOp].self, from: data) else {
            return
        }
        self.outbox = decoded
        self.pendingOpsCount = decoded.count
    }

    private func persistOutbox() {
        guard let data = try? JSONEncoder().encode(outbox) else { return }
        try? data.write(to: outboxURL, options: [.atomic])
    }

    private struct PersistedSyncState: Codable {
        let cursor: String?
        let revs: [String: String]
    }

    private func loadSyncState() {
        guard let data = try? Data(contentsOf: stateURL),
              let decoded = try? JSONDecoder().decode(PersistedSyncState.self, from: data) else {
            return
        }
        self.cursor = decoded.cursor
        self.syncedRevs = decoded.revs
    }

    private func persistSyncState() {
        let payload = PersistedSyncState(cursor: cursor, revs: syncedRevs)
        guard let data = try? JSONEncoder().encode(payload) else { return }
        try? data.write(to: stateURL, options: [.atomic])
    }

    nonisolated static func sha256Hex(_ text: String) -> String {
        let digest = SHA256.hash(data: Data(text.utf8))
        return digest.map { String(format: "%02x", $0) }.joined()
    }
}
