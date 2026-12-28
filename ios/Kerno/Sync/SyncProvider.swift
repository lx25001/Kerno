import Foundation

/// Pluggable sync backend protocol.
/// Future backends (iCloud / CloudKit, WebDAV, S3, Git, or Kerno Cloud) only need to conform to this protocol.
protocol SyncProvider: Sendable {
    var providerID: String { get }
    var displayName: String { get }

    func accountState() async -> SyncAccountState
    func fetchRemoteChanges(cursor: String?) async throws -> RemoteChangeBatch
    func downloadBlob(relativePath: String, rev: String) async throws -> Data
    func uploadBlob(relativePath: String, data: Data, expectedBaseRev: String?) async throws -> String
    func deleteRemote(relativePath: String, expectedBaseRev: String?) async throws
}

/// Default no-op provider for local-first mode before a remote sync service is configured.
struct LocalOnlySyncProvider: SyncProvider {
    let providerID = "local-only"
    let displayName = "仅本地存储"

    func accountState() async -> SyncAccountState {
        .disconnected
    }

    func fetchRemoteChanges(cursor: String?) async throws -> RemoteChangeBatch {
        RemoteChangeBatch(nextCursor: cursor, changes: [])
    }

    func downloadBlob(relativePath: String, rev: String) async throws -> Data {
        Data()
    }

    func uploadBlob(relativePath: String, data: Data, expectedBaseRev: String?) async throws -> String {
        "local"
    }

    func deleteRemote(relativePath: String, expectedBaseRev: String?) async throws {}
}
