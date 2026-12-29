use crate::auth::now_ms;
use crate::protocol::{
    ChangeFeedResponse, ChunkUploadInitResponse, ConflictErrorResponse, DownloadFileResponse,
    SyncChangeEntry, UploadFileResponse,
};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

pub const MAX_BLOB_BYTES: usize = 20 * 1024 * 1024; // 20 MiB per synced file

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct VaultManifest {
    seq: u64,
    entries: HashMap<String, SyncChangeEntry>,
}

pub enum StorageError {
    BadRequest(String),
    NotFound(String),
    Conflict(ConflictErrorResponse),
    Internal(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ChunkSessionMeta {
    upload_id: String,
    rel_path: String,
    total_chunks: usize,
    expected_sha256: String,
    expected_rev: Option<String>,
    device_id: String,
    created_at_ms: u64,
}

pub struct VaultStorage {
    blobs_dir: PathBuf,
    chunks_dir: PathBuf,
    manifest_path: PathBuf,
    state: Mutex<VaultManifest>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Strictly validates a relative vault path: rejects traversal (`..`), absolute paths,
/// backslashes, control characters, and hidden system directories.
pub fn validate_rel_path(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err(StorageError::BadRequest("路径长度非法".into()));
    }
    if trimmed.contains('\\') || trimmed.starts_with('/') || trimmed.chars().any(|c| c.is_control())
    {
        return Err(StorageError::BadRequest(
            "路径包含非法字符或绝对路径前缀".into(),
        ));
    }
    let path = Path::new(trimmed);
    let mut clean_parts = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." || s == ".git" || s == ".kerno-sync" {
                    return Err(StorageError::BadRequest("路径包含禁止的目录段".into()));
                }
                clean_parts.push(s.to_string());
            }
            _ => return Err(StorageError::BadRequest("禁止路径穿越或非标准路径".into())),
        }
    }
    if clean_parts.is_empty() {
        return Err(StorageError::BadRequest("路径不能为空".into()));
    }
    Ok(clean_parts.join("/"))
}

fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| StorageError::Internal(format!("创建存储目录失败: {e}")))?;
    }
    let tmp = target.with_extension(format!("tmp-{}-{}", std::process::id(), now_ms()));
    let write_res: Result<(), StorageError> = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| StorageError::Internal(format!("创建临时块失败: {e}")))?;
        f.write_all(bytes)
            .map_err(|e| StorageError::Internal(format!("写入临时块失败: {e}")))?;
        f.sync_all()
            .map_err(|e| StorageError::Internal(format!("同步临时块失败: {e}")))?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fs::rename(&tmp, target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        StorageError::Internal(format!("原子替换块失败: {e}"))
    })
}

impl VaultStorage {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        let blobs_dir = data_dir.join("blobs");
        let chunks_dir = data_dir.join("chunks");
        fs::create_dir_all(&blobs_dir).map_err(|e| format!("创建 blobs 目录失败: {e}"))?;
        fs::create_dir_all(&chunks_dir).map_err(|e| format!("创建 chunks 目录失败: {e}"))?;
        let manifest_path = data_dir.join("manifest.json");
        let manifest = if manifest_path.exists() {
            let raw = fs::read_to_string(&manifest_path)
                .map_err(|e| format!("读取 manifest 失败: {e}"))?;
            serde_json::from_str::<VaultManifest>(&raw)
                .map_err(|e| format!("解析 manifest 失败: {e}"))?
        } else {
            VaultManifest::default()
        };
        Ok(Self {
            blobs_dir,
            chunks_dir,
            manifest_path,
            state: Mutex::new(manifest),
        })
    }

    fn blob_path(&self, rel_path: &str) -> PathBuf {
        // Content-addressed by rel_path hash so OS filename length/case rules never collide
        let key = sha256_hex(rel_path.as_bytes());
        self.blobs_dir.join(format!("{key}.blob"))
    }

    fn persist_manifest(&self, guard: &VaultManifest) -> Result<(), StorageError> {
        let json = serde_json::to_vec_pretty(guard)
            .map_err(|e| StorageError::Internal(format!("序列化 manifest 失败: {e}")))?;
        atomic_write_bytes(&self.manifest_path, &json)
    }

    pub fn list_changes(&self, since_seq: u64) -> Result<ChangeFeedResponse, StorageError> {
        let guard = self
            .state
            .lock()
            .map_err(|_| StorageError::Internal("存储锁异常".into()))?;
        let mut changes: Vec<SyncChangeEntry> = guard
            .entries
            .values()
            .filter(|e| e.seq > since_seq)
            .cloned()
            .collect();
        changes.sort_by_key(|e| e.seq);
        Ok(ChangeFeedResponse {
            cursor: guard.seq,
            changes,
        })
    }

    pub fn snapshot_overview(&self) -> Result<(u64, Vec<SyncChangeEntry>), StorageError> {
        let guard = self
            .state
            .lock()
            .map_err(|_| StorageError::Internal("存储锁异常".into()))?;
        let mut files: Vec<SyncChangeEntry> = guard.entries.values().cloned().collect();
        files.sort_by_key(|e| std::cmp::Reverse(e.updated_at_ms));
        Ok((guard.seq, files))
    }

    pub fn download_file(&self, raw_path: &str) -> Result<DownloadFileResponse, StorageError> {
        let rel = validate_rel_path(raw_path)?;
        let guard = self
            .state
            .lock()
            .map_err(|_| StorageError::Internal("存储锁异常".into()))?;
        let Some(entry) = guard.entries.get(&rel) else {
            return Err(StorageError::NotFound("远端文件不存在".into()));
        };
        if entry.deleted {
            return Ok(DownloadFileResponse {
                rel_path: rel,
                rev: entry.rev.clone(),
                sha256: entry.sha256.clone(),
                content_base64: String::new(),
                deleted: true,
            });
        }
        let bytes = fs::read(self.blob_path(&rel))
            .map_err(|e| StorageError::Internal(format!("读取远端文件内容失败: {e}")))?;
        let actual_sha = sha256_hex(&bytes);
        if actual_sha != entry.sha256 {
            return Err(StorageError::Internal("远端文件校验和不匹配".into()));
        }
        Ok(DownloadFileResponse {
            rel_path: rel,
            rev: entry.rev.clone(),
            sha256: entry.sha256.clone(),
            content_base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
            deleted: false,
        })
    }

    pub fn upload_file(
        &self,
        raw_path: &str,
        content_base64: &str,
        declared_sha256: &str,
        expected_rev: Option<&str>,
        device_id: &str,
    ) -> Result<UploadFileResponse, StorageError> {
        let rel = validate_rel_path(raw_path)?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(content_base64)
            .map_err(|e| StorageError::BadRequest(format!("Base64 解码失败: {e}")))?;
        if bytes.len() > MAX_BLOB_BYTES {
            return Err(StorageError::BadRequest("文件超过 20 MiB 同步上限".into()));
        }
        let actual_sha = sha256_hex(&bytes);
        if actual_sha != declared_sha256.trim().to_ascii_lowercase() {
            return Err(StorageError::BadRequest("SHA-256 完整性校验失败".into()));
        }

        let mut guard = self
            .state
            .lock()
            .map_err(|_| StorageError::Internal("存储锁异常".into()))?;

        if let Some(existing) = guard.entries.get(&rel) {
            // Idempotent no-op if identical content already stored
            if !existing.deleted && existing.sha256 == actual_sha {
                return Ok(UploadFileResponse {
                    seq: existing.seq,
                    rev: existing.rev.clone(),
                    sha256: existing.sha256.clone(),
                });
            }
            let expected_matches = match expected_rev {
                Some(exp) => exp == existing.rev,
                None => existing.deleted,
            };
            if !expected_matches {
                return Err(StorageError::Conflict(ConflictErrorResponse {
                    error: "远端版本已更新，存在同步冲突".into(),
                    code: "SYNC_CONFLICT".into(),
                    remote_rev: existing.rev.clone(),
                    remote_sha256: existing.sha256.clone(),
                    remote_deleted: existing.deleted,
                }));
            }
        }

        atomic_write_bytes(&self.blob_path(&rel), &bytes)?;
        guard.seq += 1;
        let seq = guard.seq;
        let rev = format!("r{seq}-{}", &actual_sha[..8]);
        let entry = SyncChangeEntry {
            seq,
            rel_path: rel.clone(),
            rev: rev.clone(),
            sha256: actual_sha.clone(),
            size_bytes: bytes.len(),
            deleted: false,
            updated_at_ms: now_ms(),
            device_id: device_id.to_string(),
        };
        guard.entries.insert(rel, entry);
        self.persist_manifest(&guard)?;

        Ok(UploadFileResponse {
            seq,
            rev,
            sha256: actual_sha,
        })
    }

    pub fn delete_file(
        &self,
        raw_path: &str,
        expected_rev: Option<&str>,
        device_id: &str,
    ) -> Result<UploadFileResponse, StorageError> {
        let rel = validate_rel_path(raw_path)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| StorageError::Internal("存储锁异常".into()))?;

        if let Some(existing) = guard.entries.get(&rel) {
            if existing.deleted {
                return Ok(UploadFileResponse {
                    seq: existing.seq,
                    rev: existing.rev.clone(),
                    sha256: existing.sha256.clone(),
                });
            }
            if let Some(exp) = expected_rev
                && exp != existing.rev
            {
                return Err(StorageError::Conflict(ConflictErrorResponse {
                    error: "删除冲突：远端文件已被其他设备修改".into(),
                    code: "SYNC_CONFLICT".into(),
                    remote_rev: existing.rev.clone(),
                    remote_sha256: existing.sha256.clone(),
                    remote_deleted: existing.deleted,
                }));
            }
        }

        let _ = fs::remove_file(self.blob_path(&rel));
        guard.seq += 1;
        let seq = guard.seq;
        let rev = format!("r{seq}-deleted");
        let entry = SyncChangeEntry {
            seq,
            rel_path: rel.clone(),
            rev: rev.clone(),
            sha256: String::new(),
            size_bytes: 0,
            deleted: true,
            updated_at_ms: now_ms(),
            device_id: device_id.to_string(),
        };
        guard.entries.insert(rel, entry);
        self.persist_manifest(&guard)?;

        Ok(UploadFileResponse {
            seq,
            rev,
            sha256: String::new(),
        })
    }

    pub fn init_chunk_upload(
        &self,
        raw_path: &str,
        total_chunks: usize,
        expected_sha256: &str,
        expected_rev: Option<String>,
        device_id: &str,
    ) -> Result<ChunkUploadInitResponse, StorageError> {
        let rel = validate_rel_path(raw_path)?;
        if total_chunks == 0 || total_chunks > 256 {
            return Err(StorageError::BadRequest(
                "分块数量必须在 1..=256 之间".into(),
            ));
        }
        let clean_sha = expected_sha256.trim().to_ascii_lowercase();
        if clean_sha.len() != 64 || !clean_sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(StorageError::BadRequest("无效的 expected_sha256".into()));
        }
        // Deterministic upload_id per (rel_path, expected_sha256) so disconnected clients can resume!
        let upload_id = sha256_hex(format!("{rel}:{clean_sha}").as_bytes())[..24].to_string();
        let sess_dir = self.chunks_dir.join(&upload_id);
        fs::create_dir_all(&sess_dir)
            .map_err(|e| StorageError::Internal(format!("创建分块会话目录失败: {e}")))?;

        let meta_path = sess_dir.join("meta.json");
        if !meta_path.exists() {
            let meta = ChunkSessionMeta {
                upload_id: upload_id.clone(),
                rel_path: rel,
                total_chunks,
                expected_sha256: clean_sha,
                expected_rev,
                device_id: device_id.to_string(),
                created_at_ms: now_ms(),
            };
            let json = serde_json::to_vec_pretty(&meta)
                .map_err(|e| StorageError::Internal(format!("序列化分块元数据失败: {e}")))?;
            atomic_write_bytes(&meta_path, &json)?;
        }

        let mut received = Vec::new();
        for idx in 0..total_chunks {
            if sess_dir.join(format!("{idx}.part")).is_file() {
                received.push(idx);
            }
        }
        Ok(ChunkUploadInitResponse {
            upload_id,
            received_chunks: received,
        })
    }

    pub fn put_chunk(
        &self,
        upload_id: &str,
        index: usize,
        chunk_base64: &str,
        chunk_sha256: &str,
    ) -> Result<(), StorageError> {
        if upload_id.len() != 24 || !upload_id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(StorageError::BadRequest("无效的 upload_id".into()));
        }
        let sess_dir = self.chunks_dir.join(upload_id);
        let meta_path = sess_dir.join("meta.json");
        let meta_raw = fs::read_to_string(&meta_path)
            .map_err(|_| StorageError::NotFound("分块上传会话不存在".into()))?;
        let meta: ChunkSessionMeta = serde_json::from_str(&meta_raw)
            .map_err(|e| StorageError::Internal(format!("解析分块元数据失败: {e}")))?;
        if index >= meta.total_chunks {
            return Err(StorageError::BadRequest("分块索引越界".into()));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(chunk_base64)
            .map_err(|e| StorageError::BadRequest(format!("分块 Base64 解码失败: {e}")))?;
        if sha256_hex(&bytes) != chunk_sha256.trim().to_ascii_lowercase() {
            return Err(StorageError::BadRequest("分块 SHA-256 校验失败".into()));
        }
        atomic_write_bytes(&sess_dir.join(format!("{index}.part")), &bytes)
    }

    pub fn commit_chunk_upload(
        &self,
        upload_id: &str,
        device_id: &str,
    ) -> Result<UploadFileResponse, StorageError> {
        if upload_id.len() != 24 || !upload_id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(StorageError::BadRequest("无效的 upload_id".into()));
        }
        let sess_dir = self.chunks_dir.join(upload_id);
        let meta_path = sess_dir.join("meta.json");
        let meta_raw = fs::read_to_string(&meta_path)
            .map_err(|_| StorageError::NotFound("分块上传会话不存在".into()))?;
        let meta: ChunkSessionMeta = serde_json::from_str(&meta_raw)
            .map_err(|e| StorageError::Internal(format!("解析分块元数据失败: {e}")))?;

        let mut combined = Vec::new();
        for idx in 0..meta.total_chunks {
            let part_path = sess_dir.join(format!("{idx}.part"));
            let part = fs::read(&part_path)
                .map_err(|_| StorageError::BadRequest(format!("缺少分块 #{idx}")))?;
            if combined.len() + part.len() > MAX_BLOB_BYTES {
                return Err(StorageError::BadRequest("合并文件超过 20 MiB 上限".into()));
            }
            combined.extend_from_slice(&part);
        }

        let b64 = base64::engine::general_purpose::STANDARD.encode(&combined);
        let res = self.upload_file(
            &meta.rel_path,
            &b64,
            &meta.expected_sha256,
            meta.expected_rev.as_deref(),
            device_id,
        );
        if res.is_ok() {
            let _ = fs::remove_dir_all(&sess_dir);
        }
        res
    }
}
