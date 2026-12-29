use crate::auth::AuthManager;
use crate::protocol::{
    AdminOverviewResponse, ChunkUploadCommitRequest, ChunkUploadInitRequest,
    ChunkUploadPartRequest, DeleteFileRequest, DeviceListResponse, ErrorResponse, HealthResponse,
    RegisterDeviceRequest, RevokeDeviceRequest, UploadFileRequest,
};
use crate::storage::{StorageError, VaultStorage};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

const MAX_HTTP_BODY_BYTES: usize = 30 * 1024 * 1024; // 30 MiB (covers 20 MiB base64 payload)
const ADMIN_UI_HTML: &str = include_str!("admin_ui.html");

pub struct SyncServerState {
    pub auth: AuthManager,
    pub storage: VaultStorage,
}

pub async fn serve(listener: TcpListener, state: Arc<SyncServerState>) -> std::io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let st = state.clone();
        tokio::spawn(async move {
            let _ = handle_connection(stream, st).await;
        });
    }
}

async fn handle_connection(
    mut stream: TcpStream,
    state: Arc<SyncServerState>,
) -> std::io::Result<()> {
    let mut header_buf = Vec::with_capacity(4096);
    let mut temp = [0u8; 2048];
    let header_end;
    loop {
        let n = stream.read(&mut temp).await?;
        if n == 0 {
            return Ok(());
        }
        header_buf.extend_from_slice(&temp[..n]);
        if let Some(pos) = find_subsequence(&header_buf, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if header_buf.len() > 64 * 1024 {
            write_json(
                &mut stream,
                431,
                "Request Header Fields Too Large",
                &ErrorResponse {
                    error: "请求头过大".into(),
                    code: "BAD_REQUEST".into(),
                },
            )
            .await?;
            return Ok(());
        }
    }

    let header_text = String::from_utf8_lossy(&header_buf[..header_end - 4]);
    let mut lines = header_text.lines();
    let Some(request_line) = lines.next() else {
        return Ok(());
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");

    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_length: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if content_length > MAX_HTTP_BODY_BYTES {
        write_json(
            &mut stream,
            413,
            "Payload Too Large",
            &ErrorResponse {
                error: "请求体超过上限".into(),
                code: "PAYLOAD_TOO_LARGE".into(),
            },
        )
        .await?;
        return Ok(());
    }

    let mut body = header_buf[header_end..].to_vec();
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let to_read = remaining.min(16384);
        let mut chunk = vec![0u8; to_read];
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_length);

    let parsed_url = Url::parse(&format!("http://localhost{raw_target}"))
        .unwrap_or_else(|_| Url::parse("http://localhost/").unwrap());
    let path = parsed_url.path();
    let query: HashMap<String, String> = parsed_url.query_pairs().into_owned().collect();

    if method == "GET" && (path == "/" || path == "/admin" || path == "/admin/") {
        return write_html(&mut stream, ADMIN_UI_HTML).await;
    }

    if method == "GET" && path == "/api/v1/health" {
        return write_json(
            &mut stream,
            200,
            "OK",
            &HealthResponse {
                status: "ok".into(),
                service: "kerno-sync-server".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                protocol_version: 1,
            },
        )
        .await;
    }

    if !state
        .auth
        .verify_bearer(headers.get("authorization").map(String::as_str))
    {
        return write_json(
            &mut stream,
            401,
            "Unauthorized",
            &ErrorResponse {
                error: "鉴权失败：无效的 Bearer Token".into(),
                code: "UNAUTHORIZED".into(),
            },
        )
        .await;
    }

    if let Err(msg) = state.auth.check_replay(
        headers.get("x-kerno-timestamp").map(String::as_str),
        headers.get("x-kerno-nonce").map(String::as_str),
    ) {
        return write_json(
            &mut stream,
            403,
            "Forbidden",
            &ErrorResponse {
                error: msg,
                code: "REPLAY_REJECTED".into(),
            },
        )
        .await;
    }

    match (method, path) {
        ("GET", "/api/v1/admin/overview") => {
            let devices = match state.auth.list_devices() {
                Ok(d) => d,
                Err(e) => return write_bad_request(&mut stream, &e).await,
            };
            match state.storage.snapshot_overview() {
                Ok((cursor, files)) => {
                    let active_files = files.iter().filter(|f| !f.deleted).count();
                    let deleted_files = files.len().saturating_sub(active_files);
                    let total_bytes: u64 = files
                        .iter()
                        .filter(|f| !f.deleted)
                        .map(|f| f.size_bytes as u64)
                        .sum();
                    write_json(
                        &mut stream,
                        200,
                        "OK",
                        &AdminOverviewResponse {
                            version: env!("CARGO_PKG_VERSION").into(),
                            protocol_version: 1,
                            cursor,
                            total_files: files.len(),
                            active_files,
                            deleted_files,
                            total_bytes,
                            devices,
                            files,
                        },
                    )
                    .await
                }
                Err(err) => write_storage_error(&mut stream, err).await,
            }
        }
        ("GET", "/api/v1/devices") => match state.auth.list_devices() {
            Ok(devices) => {
                write_json(&mut stream, 200, "OK", &DeviceListResponse { devices }).await
            }
            Err(e) => write_bad_request(&mut stream, &e).await,
        },
        ("POST", "/api/v1/devices/register") => {
            let Ok(req) = serde_json::from_slice::<RegisterDeviceRequest>(&body) else {
                return write_bad_request(&mut stream, "无效的设备注册 JSON").await;
            };
            match state.auth.register_device(req.device_id, req.device_name) {
                Ok(rec) => write_json(&mut stream, 200, "OK", &rec).await,
                Err(e) => write_bad_request(&mut stream, &e).await,
            }
        }
        ("POST", "/api/v1/devices/revoke") => {
            let Ok(req) = serde_json::from_slice::<RevokeDeviceRequest>(&body) else {
                return write_bad_request(&mut stream, "无效的撤销请求 JSON").await;
            };
            match state.auth.revoke_device(&req.device_id) {
                Ok(()) => {
                    write_json(
                        &mut stream,
                        200,
                        "OK",
                        &serde_json::json!({ "revoked": true }),
                    )
                    .await
                }
                Err(e) => write_bad_request(&mut stream, &e).await,
            }
        }
        ("POST", "/api/v1/devices/restore") => {
            let Ok(req) = serde_json::from_slice::<RevokeDeviceRequest>(&body) else {
                return write_bad_request(&mut stream, "无效的恢复请求 JSON").await;
            };
            match state.auth.restore_device(&req.device_id) {
                Ok(()) => {
                    write_json(
                        &mut stream,
                        200,
                        "OK",
                        &serde_json::json!({ "restored": true }),
                    )
                    .await
                }
                Err(e) => write_bad_request(&mut stream, &e).await,
            }
        }
        ("GET", "/api/v1/sync/changes") => {
            if let Some(dev) = headers.get("x-kerno-device-id")
                && let Err(e) = state.auth.verify_device_allowed(dev)
            {
                return write_forbidden(&mut stream, &e).await;
            }
            let since: u64 = query.get("since").and_then(|s| s.parse().ok()).unwrap_or(0);
            match state.storage.list_changes(since) {
                Ok(feed) => write_json(&mut stream, 200, "OK", &feed).await,
                Err(err) => write_storage_error(&mut stream, err).await,
            }
        }
        ("GET", "/api/v1/sync/files") => {
            if let Some(dev) = headers.get("x-kerno-device-id")
                && let Err(e) = state.auth.verify_device_allowed(dev)
            {
                return write_forbidden(&mut stream, &e).await;
            }
            let Some(rel) = query.get("path") else {
                return write_bad_request(&mut stream, "缺少 path 查询参数").await;
            };
            match state.storage.download_file(rel) {
                Ok(file) => write_json(&mut stream, 200, "OK", &file).await,
                Err(err) => write_storage_error(&mut stream, err).await,
            }
        }
        ("PUT", "/api/v1/sync/files") => {
            let Ok(req) = serde_json::from_slice::<UploadFileRequest>(&body) else {
                return write_bad_request(&mut stream, "无效的上传 JSON").await;
            };
            if let Err(e) = state.auth.verify_device_allowed(&req.device_id) {
                return write_forbidden(&mut stream, &e).await;
            }
            match state.storage.upload_file(
                &req.rel_path,
                &req.content_base64,
                &req.sha256,
                req.expected_rev.as_deref(),
                &req.device_id,
            ) {
                Ok(resp) => write_json(&mut stream, 200, "OK", &resp).await,
                Err(err) => write_storage_error(&mut stream, err).await,
            }
        }
        ("DELETE", "/api/v1/sync/files") => {
            let Ok(req) = serde_json::from_slice::<DeleteFileRequest>(&body) else {
                return write_bad_request(&mut stream, "无效的删除 JSON").await;
            };
            if let Err(e) = state.auth.verify_device_allowed(&req.device_id) {
                return write_forbidden(&mut stream, &e).await;
            }
            match state.storage.delete_file(
                &req.rel_path,
                req.expected_rev.as_deref(),
                &req.device_id,
            ) {
                Ok(resp) => write_json(&mut stream, 200, "OK", &resp).await,
                Err(err) => write_storage_error(&mut stream, err).await,
            }
        }
        ("POST", "/api/v1/sync/uploads/init") => {
            let Ok(req) = serde_json::from_slice::<ChunkUploadInitRequest>(&body) else {
                return write_bad_request(&mut stream, "无效的分块初始化 JSON").await;
            };
            if let Err(e) = state.auth.verify_device_allowed(&req.device_id) {
                return write_forbidden(&mut stream, &e).await;
            }
            match state.storage.init_chunk_upload(
                &req.rel_path,
                req.total_chunks,
                &req.expected_sha256,
                req.expected_rev,
                &req.device_id,
            ) {
                Ok(resp) => write_json(&mut stream, 200, "OK", &resp).await,
                Err(err) => write_storage_error(&mut stream, err).await,
            }
        }
        ("PUT", "/api/v1/sync/uploads/chunk") => {
            let Ok(req) = serde_json::from_slice::<ChunkUploadPartRequest>(&body) else {
                return write_bad_request(&mut stream, "无效的分块上传 JSON").await;
            };
            if let Err(e) = state.auth.verify_device_allowed(&req.device_id) {
                return write_forbidden(&mut stream, &e).await;
            }
            match state.storage.put_chunk(
                &req.upload_id,
                req.index,
                &req.chunk_base64,
                &req.chunk_sha256,
            ) {
                Ok(()) => {
                    write_json(
                        &mut stream,
                        200,
                        "OK",
                        &serde_json::json!({ "ok": true, "index": req.index }),
                    )
                    .await
                }
                Err(err) => write_storage_error(&mut stream, err).await,
            }
        }
        ("POST", "/api/v1/sync/uploads/commit") => {
            let Ok(req) = serde_json::from_slice::<ChunkUploadCommitRequest>(&body) else {
                return write_bad_request(&mut stream, "无效的分块提交 JSON").await;
            };
            if let Err(e) = state.auth.verify_device_allowed(&req.device_id) {
                return write_forbidden(&mut stream, &e).await;
            }
            match state
                .storage
                .commit_chunk_upload(&req.upload_id, &req.device_id)
            {
                Ok(resp) => write_json(&mut stream, 200, "OK", &resp).await,
                Err(err) => write_storage_error(&mut stream, err).await,
            }
        }
        _ => {
            write_json(
                &mut stream,
                404,
                "Not Found",
                &ErrorResponse {
                    error: "未知同步接口".into(),
                    code: "NOT_FOUND".into(),
                },
            )
            .await
        }
    }
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

async fn write_bad_request(stream: &mut TcpStream, msg: &str) -> std::io::Result<()> {
    write_json(
        stream,
        400,
        "Bad Request",
        &ErrorResponse {
            error: msg.into(),
            code: "BAD_REQUEST".into(),
        },
    )
    .await
}

async fn write_forbidden(stream: &mut TcpStream, msg: &str) -> std::io::Result<()> {
    write_json(
        stream,
        403,
        "Forbidden",
        &ErrorResponse {
            error: msg.into(),
            code: "DEVICE_REVOKED".into(),
        },
    )
    .await
}

async fn write_storage_error(stream: &mut TcpStream, err: StorageError) -> std::io::Result<()> {
    match err {
        StorageError::BadRequest(msg) => write_bad_request(stream, &msg).await,
        StorageError::NotFound(msg) => {
            write_json(
                stream,
                404,
                "Not Found",
                &ErrorResponse {
                    error: msg,
                    code: "NOT_FOUND".into(),
                },
            )
            .await
        }
        StorageError::Conflict(conflict) => write_json(stream, 409, "Conflict", &conflict).await,
        StorageError::Internal(msg) => {
            write_json(
                stream,
                500,
                "Internal Server Error",
                &ErrorResponse {
                    error: msg,
                    code: "INTERNAL_ERROR".into(),
                },
            )
            .await
        }
    }
}

async fn write_html(stream: &mut TcpStream, html: &str) -> std::io::Result<()> {
    let body = html.as_bytes();
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

async fn write_json<T: Serialize>(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    payload: &T,
) -> std::io::Result<()> {
    let body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(&body).await?;
    stream.flush().await
}
