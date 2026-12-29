use base64::Engine;
use kerno_sync_server::auth::AuthManager;
use kerno_sync_server::protocol::{
    ChangeFeedResponse, ChunkUploadCommitRequest, ChunkUploadInitRequest, ChunkUploadInitResponse,
    ChunkUploadPartRequest, ConflictErrorResponse, DeleteFileRequest, DeviceListResponse,
    DownloadFileResponse, RegisterDeviceRequest, RevokeDeviceRequest, UploadFileRequest,
    UploadFileResponse,
};
use kerno_sync_server::server::{SyncServerState, serve};
use kerno_sync_server::storage::{VaultStorage, sha256_hex};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const TEST_TOKEN: &str = "kerno-test-secret-token-2026";

fn temp_sync_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kerno-sync-srv-{tag}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn spawn_test_server(tag: &str) -> (String, PathBuf) {
    let dir = temp_sync_dir(tag);
    let auth = AuthManager::new(TEST_TOKEN.to_string(), &dir).unwrap();
    let storage = VaultStorage::open(&dir).unwrap();
    let state = Arc::new(SyncServerState { auth, storage });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        let _ = serve(listener, state).await;
    });
    (addr, dir)
}

async fn http_req(
    addr: &str,
    method: &str,
    path: &str,
    token: Option<&str>,
    device_id: Option<&str>,
    body: Option<&[u8]>,
) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let body_bytes = body.unwrap_or(&[]);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body_bytes.len()
    );
    if let Some(t) = token {
        req.push_str(&format!("Authorization: Bearer {t}\r\n"));
    }
    if let Some(d) = device_id {
        req.push_str(&format!("X-Kerno-Device-Id: {d}\r\n"));
    }
    if !body_bytes.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).await.unwrap();
    }
    stream.flush().await.unwrap();

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("valid HTTP response");
    let header_str = String::from_utf8_lossy(&raw[..split]);
    let status: u16 = header_str
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, raw[split + 4..].to_vec())
}

#[tokio::test]
async fn rejects_unauthorized_tokens_revoked_devices_path_traversal_and_bad_checksums() {
    let (addr, dir) = spawn_test_server("security").await;

    // Health is public
    let (code, _) = http_req(&addr, "GET", "/api/v1/health", None, None, None).await;
    assert_eq!(code, 200);

    // Missing or wrong bearer token -> 401
    let (code, _) = http_req(
        &addr,
        "GET",
        "/api/v1/sync/changes?since=0",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(code, 401);
    let (code, _) = http_req(
        &addr,
        "GET",
        "/api/v1/sync/changes?since=0",
        Some("wrong-token-123456"),
        None,
        None,
    )
    .await;
    assert_eq!(code, 401);

    // Path traversal attempts -> 400
    let payload = b"hello";
    let b64 = base64::engine::general_purpose::STANDARD.encode(payload);
    let sha = sha256_hex(payload);
    for evil_path in [
        "../escape.md",
        "/etc/passwd",
        "sub\\..\\bad.md",
        ".git/config",
    ] {
        let up = serde_json::to_vec(&UploadFileRequest {
            rel_path: evil_path.into(),
            content_base64: b64.clone(),
            sha256: sha.clone(),
            expected_rev: None,
            device_id: "dev-a".into(),
        })
        .unwrap();
        let (code, _) = http_req(
            &addr,
            "PUT",
            "/api/v1/sync/files",
            Some(TEST_TOKEN),
            None,
            Some(&up),
        )
        .await;
        assert_eq!(code, 400, "evil path {evil_path} must be rejected");
    }

    // Checksum mismatch -> 400
    let bad_sha = serde_json::to_vec(&UploadFileRequest {
        rel_path: "note.md".into(),
        content_base64: b64.clone(),
        sha256: "0".repeat(64),
        expected_rev: None,
        device_id: "dev-a".into(),
    })
    .unwrap();
    let (code, _) = http_req(
        &addr,
        "PUT",
        "/api/v1/sync/files",
        Some(TEST_TOKEN),
        None,
        Some(&bad_sha),
    )
    .await;
    assert_eq!(code, 400);

    // Register & revoke device -> 403
    let reg = serde_json::to_vec(&RegisterDeviceRequest {
        device_id: "dev-stolen".into(),
        device_name: "Lost iPhone".into(),
    })
    .unwrap();
    let (code, _) = http_req(
        &addr,
        "POST",
        "/api/v1/devices/register",
        Some(TEST_TOKEN),
        None,
        Some(&reg),
    )
    .await;
    assert_eq!(code, 200);

    let rev = serde_json::to_vec(&RevokeDeviceRequest {
        device_id: "dev-stolen".into(),
    })
    .unwrap();
    let (code, _) = http_req(
        &addr,
        "POST",
        "/api/v1/devices/revoke",
        Some(TEST_TOKEN),
        None,
        Some(&rev),
    )
    .await;
    assert_eq!(code, 200);

    let (code, _) = http_req(
        &addr,
        "GET",
        "/api/v1/sync/changes?since=0",
        Some(TEST_TOKEN),
        Some("dev-stolen"),
        None,
    )
    .await;
    assert_eq!(code, 403);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn supports_multi_device_sync_empty_and_large_files_409_conflict_and_tombstone_delete() {
    let (addr, dir) = spawn_test_server("flow").await;

    // 1. Device A uploads note + empty file + 1 MiB large file
    let v1 = b"# Architecture\nInitial content";
    let up1 = serde_json::to_vec(&UploadFileRequest {
        rel_path: "notes/arch.md".into(),
        content_base64: base64::engine::general_purpose::STANDARD.encode(v1),
        sha256: sha256_hex(v1),
        expected_rev: None,
        device_id: "mac-studio".into(),
    })
    .unwrap();
    let (code, body) = http_req(
        &addr,
        "PUT",
        "/api/v1/sync/files",
        Some(TEST_TOKEN),
        None,
        Some(&up1),
    )
    .await;
    assert_eq!(code, 200);
    let r1: UploadFileResponse = serde_json::from_slice(&body).unwrap();
    assert_eq!(r1.seq, 1);

    // Empty file
    let empty_up = serde_json::to_vec(&UploadFileRequest {
        rel_path: "empty.md".into(),
        content_base64: String::new(),
        sha256: sha256_hex(b""),
        expected_rev: None,
        device_id: "mac-studio".into(),
    })
    .unwrap();
    let (code, _) = http_req(
        &addr,
        "PUT",
        "/api/v1/sync/files",
        Some(TEST_TOKEN),
        None,
        Some(&empty_up),
    )
    .await;
    assert_eq!(code, 200);

    // Large 1 MiB file
    let large = vec![b'K'; 1024 * 1024];
    let large_up = serde_json::to_vec(&UploadFileRequest {
        rel_path: "large.md".into(),
        content_base64: base64::engine::general_purpose::STANDARD.encode(&large),
        sha256: sha256_hex(&large),
        expected_rev: None,
        device_id: "mac-studio".into(),
    })
    .unwrap();
    let (code, _) = http_req(
        &addr,
        "PUT",
        "/api/v1/sync/files",
        Some(TEST_TOKEN),
        None,
        Some(&large_up),
    )
    .await;
    assert_eq!(code, 200);

    // 2. Device B pulls incremental changes
    let (code, feed_body) = http_req(
        &addr,
        "GET",
        "/api/v1/sync/changes?since=0",
        Some(TEST_TOKEN),
        Some("iphone-14"),
        None,
    )
    .await;
    assert_eq!(code, 200);
    let feed: ChangeFeedResponse = serde_json::from_slice(&feed_body).unwrap();
    assert_eq!(feed.changes.len(), 3);
    assert_eq!(feed.cursor, 3);

    let (code, dl_body) = http_req(
        &addr,
        "GET",
        "/api/v1/sync/files?path=notes/arch.md",
        Some(TEST_TOKEN),
        Some("iphone-14"),
        None,
    )
    .await;
    assert_eq!(code, 200);
    let dl: DownloadFileResponse = serde_json::from_slice(&dl_body).unwrap();
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(&dl.content_base64)
        .unwrap();
    assert_eq!(decoded, v1);

    // 3. Concurrent edit: Device A updates r1 -> r2; Device B tries to update using stale r1 -> 409 Conflict!
    let v2_a = b"# Architecture\nUpdated by Mac";
    let up_a = serde_json::to_vec(&UploadFileRequest {
        rel_path: "notes/arch.md".into(),
        content_base64: base64::engine::general_purpose::STANDARD.encode(v2_a),
        sha256: sha256_hex(v2_a),
        expected_rev: Some(r1.rev.clone()),
        device_id: "mac-studio".into(),
    })
    .unwrap();
    let (code, body_a) = http_req(
        &addr,
        "PUT",
        "/api/v1/sync/files",
        Some(TEST_TOKEN),
        None,
        Some(&up_a),
    )
    .await;
    assert_eq!(code, 200);
    let r2: UploadFileResponse = serde_json::from_slice(&body_a).unwrap();

    let v2_b = b"# Architecture\nConcurrent edit by iPhone";
    let up_b = serde_json::to_vec(&UploadFileRequest {
        rel_path: "notes/arch.md".into(),
        content_base64: base64::engine::general_purpose::STANDARD.encode(v2_b),
        sha256: sha256_hex(v2_b),
        expected_rev: Some(r1.rev.clone()),
        device_id: "iphone-14".into(),
    })
    .unwrap();
    let (code, conflict_body) = http_req(
        &addr,
        "PUT",
        "/api/v1/sync/files",
        Some(TEST_TOKEN),
        None,
        Some(&up_b),
    )
    .await;
    assert_eq!(code, 409);
    let conflict: ConflictErrorResponse = serde_json::from_slice(&conflict_body).unwrap();
    assert_eq!(conflict.remote_rev, r2.rev);

    // 4. Delete tombstone propagates in incremental feed
    let del = serde_json::to_vec(&DeleteFileRequest {
        rel_path: "notes/arch.md".into(),
        expected_rev: Some(r2.rev),
        device_id: "mac-studio".into(),
    })
    .unwrap();
    let (code, _) = http_req(
        &addr,
        "DELETE",
        "/api/v1/sync/files",
        Some(TEST_TOKEN),
        None,
        Some(&del),
    )
    .await;
    assert_eq!(code, 200);

    let (code, feed2_body) = http_req(
        &addr,
        "GET",
        &format!("/api/v1/sync/changes?since={}", feed.cursor),
        Some(TEST_TOKEN),
        Some("iphone-14"),
        None,
    )
    .await;
    assert_eq!(code, 200);
    let feed2: ChangeFeedResponse = serde_json::from_slice(&feed2_body).unwrap();
    assert_eq!(feed2.changes.len(), 1);
    assert!(feed2.changes[0].deleted);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn benchmark_100_files_http_sync_push_and_feed() {
    let (addr, dir) = spawn_test_server("bench").await;

    let t0 = Instant::now();
    for i in 0..100 {
        let content = format!("# Note {i}\nBody content for Kerno Sync benchmark #{i}\n");
        let up = serde_json::to_vec(&UploadFileRequest {
            rel_path: format!("bench/note-{i:03}.md"),
            content_base64: base64::engine::general_purpose::STANDARD.encode(content.as_bytes()),
            sha256: sha256_hex(content.as_bytes()),
            expected_rev: None,
            device_id: "bench-mac".into(),
        })
        .unwrap();
        let (code, _) = http_req(
            &addr,
            "PUT",
            "/api/v1/sync/files",
            Some(TEST_TOKEN),
            None,
            Some(&up),
        )
        .await;
        assert_eq!(code, 200);
    }
    let push_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let (code, feed_body) = http_req(
        &addr,
        "GET",
        "/api/v1/sync/changes?since=0",
        Some(TEST_TOKEN),
        Some("bench-ios"),
        None,
    )
    .await;
    assert_eq!(code, 200);
    let feed: ChangeFeedResponse = serde_json::from_slice(&feed_body).unwrap();
    let feed_ms = t1.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(feed.changes.len(), 100);

    eprintln!(
        "[SYNC-BENCH-100] push_100_files={push_ms:.2}ms ({:.2}ms/file) | incremental_feed_100={feed_ms:.2}ms",
        push_ms / 100.0
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn supports_resumable_chunked_upload_device_listing_and_replay_protection() {
    let (addr, dir) = spawn_test_server("chunked-replay").await;

    // 1. Register device & verify GET /api/v1/devices lists it
    let reg = serde_json::to_vec(&RegisterDeviceRequest {
        device_id: "mac-pro".into(),
        device_name: "MacBook Pro".into(),
    })
    .unwrap();
    let (code, _) = http_req(
        &addr,
        "POST",
        "/api/v1/devices/register",
        Some(TEST_TOKEN),
        None,
        Some(&reg),
    )
    .await;
    assert_eq!(code, 200);

    let (code, list_body) = http_req(
        &addr,
        "GET",
        "/api/v1/devices",
        Some(TEST_TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(code, 200);
    let devices: DeviceListResponse = serde_json::from_slice(&list_body).unwrap();
    assert_eq!(devices.devices.len(), 1);
    assert_eq!(devices.devices[0].device_id, "mac-pro");

    // 2. Chunked upload (3 chunks of binary PNG-like payload) with simulated disconnect & resume
    let payload: Vec<u8> = (0..(600 * 1024)).map(|i| (i % 251) as u8).collect();
    let full_sha = sha256_hex(&payload);
    let chunks: Vec<&[u8]> = payload.chunks(256 * 1024).collect();
    assert_eq!(chunks.len(), 3);

    let init_req = serde_json::to_vec(&ChunkUploadInitRequest {
        rel_path: "assets/photo.png".into(),
        total_chunks: chunks.len(),
        expected_sha256: full_sha.clone(),
        expected_rev: None,
        device_id: "mac-pro".into(),
    })
    .unwrap();
    let (code, init_body) = http_req(
        &addr,
        "POST",
        "/api/v1/sync/uploads/init",
        Some(TEST_TOKEN),
        None,
        Some(&init_req),
    )
    .await;
    assert_eq!(code, 200);
    let init_resp: ChunkUploadInitResponse = serde_json::from_slice(&init_body).unwrap();
    assert!(init_resp.received_chunks.is_empty());

    // Upload chunk 0, then simulate disconnect and re-init to verify resume reports chunk 0 already received!
    let p0 = serde_json::to_vec(&ChunkUploadPartRequest {
        upload_id: init_resp.upload_id.clone(),
        index: 0,
        chunk_base64: base64::engine::general_purpose::STANDARD.encode(chunks[0]),
        chunk_sha256: sha256_hex(chunks[0]),
        device_id: "mac-pro".into(),
    })
    .unwrap();
    let (code, _) = http_req(
        &addr,
        "PUT",
        "/api/v1/sync/uploads/chunk",
        Some(TEST_TOKEN),
        None,
        Some(&p0),
    )
    .await;
    assert_eq!(code, 200);

    let (code, resume_body) = http_req(
        &addr,
        "POST",
        "/api/v1/sync/uploads/init",
        Some(TEST_TOKEN),
        None,
        Some(&init_req),
    )
    .await;
    assert_eq!(code, 200);
    let resume_resp: ChunkUploadInitResponse = serde_json::from_slice(&resume_body).unwrap();
    assert_eq!(resume_resp.received_chunks, vec![0]);

    // Upload remaining chunks 1 & 2, then commit
    for (idx, chunk) in chunks.iter().enumerate().skip(1) {
        let part = serde_json::to_vec(&ChunkUploadPartRequest {
            upload_id: resume_resp.upload_id.clone(),
            index: idx,
            chunk_base64: base64::engine::general_purpose::STANDARD.encode(chunk),
            chunk_sha256: sha256_hex(chunk),
            device_id: "mac-pro".into(),
        })
        .unwrap();
        let (code, _) = http_req(
            &addr,
            "PUT",
            "/api/v1/sync/uploads/chunk",
            Some(TEST_TOKEN),
            None,
            Some(&part),
        )
        .await;
        assert_eq!(code, 200);
    }

    let commit_req = serde_json::to_vec(&ChunkUploadCommitRequest {
        upload_id: resume_resp.upload_id,
        device_id: "mac-pro".into(),
    })
    .unwrap();
    let (code, commit_body) = http_req(
        &addr,
        "POST",
        "/api/v1/sync/uploads/commit",
        Some(TEST_TOKEN),
        None,
        Some(&commit_req),
    )
    .await;
    assert_eq!(code, 200);
    let committed: UploadFileResponse = serde_json::from_slice(&commit_body).unwrap();
    assert_eq!(committed.sha256, full_sha);

    // Download & verify binary integrity
    let (code, dl_body) = http_req(
        &addr,
        "GET",
        "/api/v1/sync/files?path=assets/photo.png",
        Some(TEST_TOKEN),
        Some("mac-pro"),
        None,
    )
    .await;
    assert_eq!(code, 200);
    let dl: DownloadFileResponse = serde_json::from_slice(&dl_body).unwrap();
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(&dl.content_base64)
        .unwrap();
    assert_eq!(decoded, payload);

    // 3. Replay protection test: same X-Kerno-Nonce sent twice -> second must fail with 403
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let raw_req = format!(
        "GET /api/v1/devices HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {TEST_TOKEN}\r\nX-Kerno-Timestamp: {now_ms}\r\nX-Kerno-Nonce: nonce-unique-12345\r\nConnection: close\r\n\r\n"
    );
    let send_raw = |r: String, a: String| async move {
        let mut s = TcpStream::connect(&a).await.unwrap();
        s.write_all(r.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.unwrap();
        let line = String::from_utf8_lossy(&buf)
            .lines()
            .next()
            .unwrap()
            .to_string();
        line.split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u16>()
            .unwrap()
    };
    assert_eq!(send_raw(raw_req.clone(), addr.clone()).await, 200);
    assert_eq!(send_raw(raw_req, addr.clone()).await, 403);

    // 4. Built-in Web Admin Dashboard (/admin), overview API, and device restore
    let (code, admin_html) = http_req(&addr, "GET", "/admin", None, None, None).await;
    assert_eq!(code, 200);
    assert!(String::from_utf8_lossy(&admin_html).contains("Kerno Sync 管理面板"));

    let (code, _) = http_req(&addr, "GET", "/api/v1/admin/overview", None, None, None).await;
    assert_eq!(code, 401);

    let (code, ov_body) = http_req(
        &addr,
        "GET",
        "/api/v1/admin/overview",
        Some(TEST_TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(code, 200);
    let ov: kerno_sync_server::protocol::AdminOverviewResponse =
        serde_json::from_slice(&ov_body).unwrap();
    assert_eq!(ov.active_files, 1);
    assert_eq!(ov.devices.len(), 1);

    // Revoke then restore device via admin API
    let act = serde_json::to_vec(&RevokeDeviceRequest {
        device_id: "mac-pro".into(),
    })
    .unwrap();
    let (code, _) = http_req(
        &addr,
        "POST",
        "/api/v1/devices/revoke",
        Some(TEST_TOKEN),
        None,
        Some(&act),
    )
    .await;
    assert_eq!(code, 200);
    let (code, _) = http_req(
        &addr,
        "POST",
        "/api/v1/devices/restore",
        Some(TEST_TOKEN),
        None,
        Some(&act),
    )
    .await;
    assert_eq!(code, 200);
    let (code, _) = http_req(
        &addr,
        "GET",
        "/api/v1/sync/changes?since=0",
        Some(TEST_TOKEN),
        Some("mac-pro"),
        None,
    )
    .await;
    assert_eq!(code, 200);

    let _ = std::fs::remove_dir_all(&dir);
}
