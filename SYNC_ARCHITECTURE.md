# Kerno Sync 独立自主同步架构说明（v1.1）

**Kerno Sync** 是完全独立设计、独立实现、不依赖任何第三方同步二进制或专有协议的本地优先（Local-First）跨设备同步系统，原生支持 **Kerno 桌面端（macOS / Windows）** 与 **Kerno iOS 客户端**。

---

## 1. 核心架构

```text
Desktop (src-tauri/src/sync.rs + sync_crypto.rs) ──┐
                                                   ├── HTTP/HTTPS + Bearer + 防重放头 ──▶ kerno-sync-server (sync-server/)
iOS (KernoCloudSyncProvider.swift + SyncCrypto) ───┘      (Kerno Sync Protocol v1.1)       ├── AuthManager (恒定时间 Token + 防重放 Nonce + 设备列表/撤销)
                                                                                           └── VaultStorage (SHA-256 + 原子落盘 + 分块断点续传 + seq 游标 + 墓碑)
```

## 2. 同步协议（REST JSON `/api/v1`）

| 接口 | 方法 | 说明 | 安全与一致性保障 |
| :--- | :--- | :--- | :--- |
| `/api/v1/health` | `GET` | 健康检查与协议版本 | 公开端点，不泄露内部路径或密钥 |
| `/api/v1/devices` | `GET` | 查询全部已注册设备及状态 | 需 Bearer Token + 防重放校验，用于桌面/iOS 设备管理 UI |
| `/api/v1/devices/register` | `POST` | 注册/心跳设备身份 | 需 Bearer Token |
| `/api/v1/devices/revoke` | `POST` | 撤销指定 `device_id` | 撤销后后续请求返回 `403 Forbidden` |
| `/api/v1/sync/changes?since=<seq>` | `GET` | 按单调递增游标拉取增量变更 | 过滤已撤销设备，返回新 `cursor` 与变更/删除墓碑 |
| `/api/v1/sync/files?path=<rel>` | `GET` | 下载文件内容（Base64 + SHA-256） | 严格相对路径校验，下载后客户端二次验证 SHA-256 并解密 |
| `/api/v1/sync/files` | `PUT` | 单次上传文件（≤ 256 KiB） | SHA-256 校验、乐观锁冲突返回 `409 Conflict` |
| `/api/v1/sync/files` | `DELETE` | 软删除并生成墓碑记录 | 递增 `seq` 传播删除，避免离线设备复活已删文档 |
| `/api/v1/sync/uploads/init` | `POST` | 初始化/续传大文件分块会话（> 256 KiB） | 基于 `(rel_path, expected_sha256)` 生成确定性 `upload_id`，返回已收分块列表 |
| `/api/v1/sync/uploads/chunk` | `PUT` | 上传单个分块并校验分块 SHA-256 | 原子写入 `.part` 文件，断线重连后跳过已传分块 |
| `/api/v1/sync/uploads/commit` | `POST` | 合并分块、校验整文件 SHA-256 并原子提交 | 乐观锁冲突检测（`409`），成功后清理临时分块目录 |

## 3. 端到端加密（E2EE）与安全边界

1. **零知识客户端加密（AES-256-GCM + PBKDF2-HMAC-SHA256）**：
   - 桌面端使用 Rust `ring` (`src-tauri/src/sync_crypto.rs`)，iOS 端使用 `CommonCrypto` + `CryptoKit` (`ios/Kerno/Sync/SyncCrypto.swift`)。
   - 密钥派生：`PBKDF2-HMAC-SHA256`，100,000 次迭代，固定盐 `kerno-sync-e2ee-v1`，派生 32 字节 AES-256 密钥。
   - 密文线格式：`KERNO_ENC_V1:`（13 字节魔数）`||` 12 字节 CSPRNG 随机 Nonce `||` AES-256-GCM 密文 `||` 16 字节认证 Tag。
   - 跨端互通已通过真实 Swift `CryptoKit` 密文向量在 Rust 单元测试 `decrypts_real_ios_cryptokit_ciphertext_vector` 中永久固化验证。
   - 向后兼容：未携带 `KERNO_ENC_V1:` 前缀的历史明文载荷自动透传。
2. **防重放保护（Anti-Replay）**：
   - 客户端在每次受保护请求中附带 `X-Kerno-Timestamp`（毫秒时间戳）与 `X-Kerno-Nonce`（128-bit CSPRNG 随机十六进制串）。
   - 服务端 `AuthManager::check_replay` 拒绝超过 ±5 分钟时间窗或重复出现的 Nonce（返回 `403 Forbidden` / `REPLAY_REJECTED`）。
3. **二进制图片附件同步**：
   - 桌面端与 iOS 端均支持同步 Markdown 文档及 `png/jpg/jpeg/gif/webp` 图片资源（单文件上限 16 MiB，大于 256 KiB 自动切换分块断点续传，且全程支持 E2EE 加密与 `O_NOFOLLOW` 符号链接防护）。

## 4. 三方冲突与数据保护策略

1. **旁路元数据**：桌面端将同步状态保存在 `$APPLOCALDATA/kerno/sync_state_<hash>.json`（凭据与 E2EE 口令独立存储于 `0o600` 权限的 `sync_credentials.json`）；iOS 端将 Token 与 E2EE 口令存入 **iOS Keychain**，变更队列保存在 `Application Support/kerno/sync_outbox.json`。用户的 Markdown 工作区 100% 保持纯净。
2. **绝不静默覆盖**：当本地存在未同步修改（`local_sha256 != base_sha256`）且远端版本已更新（或上传收到 `409 Conflict`）时，自动将远端内容落盘为 `<stem>.conflict.<device>.<timestamp>.<ext>`，完整保留双方数据。
3. **安全删除传播**：收到远端删除墓碑时，仅在本地文件未被修改时移入系统回收站；若本地有未同步修改，则保留本地文件并报告冲突。

## 5. 启动自托管同步服务

```bash
cd sync-server
KERNO_SYNC_TOKEN="replace-with-at-least-12-char-secret" \
KERNO_SYNC_BIND="0.0.0.0:8787" \
KERNO_SYNC_DATA_DIR="./kerno-sync-data" \
cargo run --release
```

在桌面端底部状态栏点击「同步」或在 iOS「设置 → Kerno Sync」中填入服务器地址、Token 及可选的端到端加密口令即可开始跨设备同步。
