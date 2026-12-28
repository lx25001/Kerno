import Foundation

enum SyncStatus: String, Codable {
    case localOnly
    case synced
    case pendingPush
    case syncing
    case conflict
    case offline

    var label: String {
        switch self {
        case .localOnly: return "仅本地"
        case .synced: return "已同步"
        case .pendingPush: return "待同步"
        case .syncing: return "同步中…"
        case .conflict: return "有冲突"
        case .offline: return "离线队列"
        }
    }
}

enum SyncOpKind: String, Codable {
    case upsertFile
    case renameFile
    case deleteFile
    case upsertAsset
}

struct SyncOutboxOp: Identifiable, Codable {
    let id: UUID
    let kind: SyncOpKind
    let relativePath: String
    let contentSHA256: String?
    let createdAtMs: Int64
    var retryCount: Int
}

struct SyncFileRecord: Codable {
    let docId: UUID
    var relativePath: String
    var contentSHA256: String
    var baseSHA256: String?
    var remoteRev: String?
    var localMtimeMs: Int64
    var status: SyncStatus
}

struct RemoteChange: Codable {
    let relativePath: String
    let remoteRev: String
    let deleted: Bool
}

struct RemoteChangeBatch: Codable {
    let nextCursor: String?
    let changes: [RemoteChange]
}

enum SyncAccountState: Equatable {
    case disconnected
    case ready(providerName: String, accountLabel: String)
    case authExpired
    case offline
}
