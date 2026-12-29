use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub service: String,
    pub version: String,
    pub protocol_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRecord {
    pub device_id: String,
    pub device_name: String,
    pub revoked: bool,
    pub registered_at_ms: u64,
    pub last_seen_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterDeviceRequest {
    pub device_id: String,
    pub device_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevokeDeviceRequest {
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncChangeEntry {
    pub seq: u64,
    pub rel_path: String,
    pub rev: String,
    pub sha256: String,
    pub size_bytes: usize,
    pub deleted: bool,
    pub updated_at_ms: u64,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeFeedResponse {
    pub cursor: u64,
    pub changes: Vec<SyncChangeEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadFileRequest {
    pub rel_path: String,
    pub content_base64: String,
    pub sha256: String,
    pub expected_rev: Option<String>,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadFileResponse {
    pub seq: u64,
    pub rev: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadFileResponse {
    pub rel_path: String,
    pub rev: String,
    pub sha256: String,
    pub content_base64: String,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteFileRequest {
    pub rel_path: String,
    pub expected_rev: Option<String>,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictErrorResponse {
    pub error: String,
    pub code: String,
    pub remote_rev: String,
    pub remote_sha256: String,
    pub remote_deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceListResponse {
    pub devices: Vec<DeviceRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkUploadInitRequest {
    pub rel_path: String,
    pub total_chunks: usize,
    pub expected_sha256: String,
    pub expected_rev: Option<String>,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkUploadInitResponse {
    pub upload_id: String,
    pub received_chunks: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkUploadPartRequest {
    pub upload_id: String,
    pub index: usize,
    pub chunk_base64: String,
    pub chunk_sha256: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkUploadCommitRequest {
    pub upload_id: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminOverviewResponse {
    pub version: String,
    pub protocol_version: u32,
    pub cursor: u64,
    pub total_files: usize,
    pub active_files: usize,
    pub deleted_files: usize,
    pub total_bytes: u64,
    pub devices: Vec<DeviceRecord>,
    pub files: Vec<SyncChangeEntry>,
}
