# Kerno Sync 独立自主同步架构说明（v1）

**Kerno Sync** 是完全独立设计、独立实现、不依赖任何第三方同步二进制或专有协议的本地优先（Local-First）跨设备同步系统，原生支持 **Kerno 桌面端（macOS / Windows）** 与 **Kerno iOS 客户端**。

---

## 1. 核心架构

```text
Desktop (src-tauri/src/sync.rs) ──┐
                                  ├── HTTPS / HTTP + Bearer Token ──▶ kerno-sync-server (sync-server/)
iOS (KernoCloudSyncProvider.swift)┘       (Kerno Sync Protocol v1)        ├── AuthManager (恒定时间 Token + 设备撤销)
                                                                          └── VaultStorage (SHA-256 + 原子落盘 + seq 游标 + 墓碑)
```

## 2. 同步协议（REST JSON `/api/v1`）

| 接口 | 方法 | 说明 | 安全与一致性保障 |
| :--- | :--- | :--- | :--- |
| `/api/v1/health` | `GET` | 健康检查与协议版本 | 公开端点，不泄露内部路径或密钥 |
| `/api/v1/devices/register` | `POST` | 注册/心跳设备身份 | 需 Bearer Token |
| `/api/v1/devices/revoke` | `POST` | 撤销指定 `device_id` | 撤销后后续请求返回 `403 Forbidden` |
| `/api/v1/sync/changes?since=<seq>` | `GET` | 按单调递增游标拉取增量变更 | 过滤已撤销设备，返回新 `cursor` 与变更/删除墓碑 |
| `/api/v1/sync/files?path=<rel>` | `GET` | 下载文件内容（Base64 + SHA-256） | 严格相对路径校验，下载后客户端二次验证 SHA-256 |
| `/api/v1/sync/files` | `PUT` | 上传文件（带 `expected_rev`） | 20 MiB 限额、SHA-256 校验、乐观锁冲突返回 `409 Conflict` |
| `/api/v1/sync/files` | `DELETE` | 软删除并生成墓碑记录 | 递增 `seq` 传播删除，避免离线设备复活已删文档 |

## 3. 三方冲突与数据保护策略

1. **旁路元数据**：桌面端将同步状态保存在 `$APPLOCALDATA/kerno/sync_state_<hash>.json`（凭据独立存储于 `0o600` 权限的 `sync_credentials.json`）；iOS 端将 Token 存入 **iOS Keychain**，变更队列保存在 `Application Support/kerno/sync_outbox.json`。用户的 Markdown 工作区 100% 保持纯净。
2. **绝不静默覆盖**：当本地存在未同步修改（`local_sha256 != base_sha256`）且远端版本已更新（或上传收到 `409 Conflict`）时，自动将远端内容落盘为 `<stem>.conflict.<device>.<timestamp>.md`，完整保留双方数据。
3. **安全删除传播**：收到远端删除墓碑时，仅在本地文件未被修改时移入系统回收站；若本地有未同步修改，则保留本地文件并报告冲突。

## 4. 启动自托管同步服务

```bash
cd sync-server
KERNO_SYNC_TOKEN="replace-with-at-least-12-char-secret" \
KERNO_SYNC_BIND="0.0.0.0:8787" \
KERNO_SYNC_DATA_DIR="./kerno-sync-data" \
cargo run --release
```

在桌面端底部状态栏点击「同步」或在 iOS「设置 → Kerno Sync」中填入服务器地址与 Token 即可开始跨设备同步。
