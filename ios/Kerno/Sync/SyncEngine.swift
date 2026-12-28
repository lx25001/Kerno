import CryptoKit
import Foundation

/// Pre-wired local-first sync coordinator.
/// Persists a sidecar outbox outside the user's Markdown folder so local files stay 100% pure.
@MainActor
final class SyncEngine: ObservableObject {
    @Published private(set) var status: SyncStatus = .localOnly
    @Published private(set) var accountState: SyncAccountState = .disconnected
    @Published private(set) var pendingOpsCount: Int = 0
    @Published private(set) var lastSyncDate: Date?
    @Published private(set) var lastError: String?

    private var provider: any SyncProvider
    private var outbox: [SyncOutboxOp] = []
    private let outboxURL: URL

    init(provider: any SyncProvider = LocalOnlySyncProvider()) {
        self.provider = provider
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let dir = appSupport.appendingPathComponent("kerno", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        self.outboxURL = dir.appendingPathComponent("sync_outbox.json")
        loadOutbox()
    }

    var providerDisplayName: String {
        provider.displayName
    }

    var recentOutboxOps: [SyncOutboxOp] {
        Array(outbox.suffix(20).reversed())
    }

    func configure(provider: any SyncProvider) {
        self.provider = provider
        Task { await refreshAccountState() }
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

    func syncNow() async {
        await refreshAccountState()
        guard case .ready = accountState else {
            return
        }
        status = .syncing
        lastError = nil
        do {
            _ = try await provider.fetchRemoteChanges(cursor: nil)
            lastSyncDate = Date()
            status = outbox.isEmpty ? .synced : .pendingPush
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

    nonisolated static func sha256Hex(_ text: String) -> String {
        let digest = SHA256.hash(data: Data(text.utf8))
        return digest.map { String(format: "%02x", $0) }.joined()
    }
}
