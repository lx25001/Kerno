# Kerno 全量工程审计报告（Desktop + iOS + Kerno Sync）

- **项目地址**：`https://github.com/lx25001/Kerno`
- **当前基线**：`v0.1.3`（桌面端主干）+ `iOS` 分支（原生 SwiftUI 移动端）
- **审计日期**：2026-12-29
- **实测环境**：macOS 26.7.2 (`arm64`) / Rust `1.99.1` / Node `v24.17.0` / Xcode `27.2` / iPhone 14 Pro Max 真机

---

## 一、完整项目地图

```text
Kerno/
├── src/                        # 桌面端前端（React 18 + TS + CodeMirror 6 + Vitest）
│   ├── App.tsx                 # 主界面编排
│   ├── hooks/                  # useTheme, useAutoSave, useKeyboardShortcuts
│   ├── components/             # MarkdownEditor, PreviewPane, Sidebar, TitleBar, StatusBar, CommandPalette
│   ├── lib/                    # tauri.ts, livePreview.ts, errors.ts
│   └── __tests__/              # Vitest 单元测试（9 项）
├── src-tauri/src/              # 桌面端 Rust 内核（Tauri v2）
│   ├── lib.rs                  # 应用入口、状态注册、事件绑定（140 行）
│   ├── error.rs                # 统一结构化错误 KernoError
│   ├── commands/               # document, workspace, export, git, system
│   ├── services/watcher.rs     # 350ms 防抖目录监听
│   ├── security.rs             # AuthorizedPaths 权限守卫、URL 白名单、原子会话持久化
│   ├── workspace.rs            # 无跟随符号链接文件树、O_NOFOLLOW 读取、并发锁原子写盘
│   ├── drafts.rs               # v2 草稿（SHA-256 校验、损坏隔离、磁盘更新冲突检测）
│   ├── knowledge.rs            # mtime 增量内存索引 KnowledgeIndex、双链与重命名同步
│   ├── markdown.rs             # pulldown-cmark + ammonia XSS 净化
│   ├── export.rs               # Markdown → Typst / PDF 转译
│   └── git.rs                  # 选项注入防护与 4 MiB 输出限额的 Git 集成
├── ios/Kerno/                  # 原生 SwiftUI iOS 客户端（已通过真机部署验证）
│   ├── Theme/KernoTheme.swift  # 暖白/深炭黑/跟随系统（UIWindow 即时生效）
│   ├── Models/                 # MarkdownDocument（大纲、字数、双链、搜索模型）
│   ├── Storage/                # WorkspaceStore（子文件夹、重命名联动双链、反链、回收站）、ExportService
│   ├── Sync/                   # 预埋 SyncProvider 协议、SyncEngine、持久化 Outbox
│   └── Views/                  # ContentView, SidebarView, EditorView, MarkdownPreviewView, SettingsView
├── sync-server/                # [待建设] 独立自主研发的 Kerno Sync 服务端（Rust）
└── .github/workflows/          # ci.yml（跨平台检查）, release.yml（多端发布）
```

---

## 二、既有安全与可靠性基线复核

截至 `v0.1.3` + `iOS` 分支，以下关键风险已通过代码与自动化测试闭环：
- **Markdown XSS（已闭环）**：Rust `ammonia` 白名单净化 + Mermaid `strict` + Tauri 严格 CSP + 2 组恶意样本测试。
- **路径越权与 TOCTOU（已闭环）**：`AuthorizedPaths` 统一校验 + `build_tree` 默认不跟随符号链接/循环检测/10,000 条目与 3s 超时上限 + Unix `O_NOFOLLOW` 读取与临时文件创建 + 原子 `session.json` 持久化报错。
- **命令与参数注入（已闭环）**：Windows `ShellExecuteW` / macOS `open --` 外链启动；`git_file_diff` 严格十六进制 `commit_hash` 白名单与 4 MiB 输出上限。
- **数据防丢（已闭环）**：同路径互斥锁原子写盘 + Unix 权限保留 + 父目录 `fsync` + v2 SHA-256 草稿校验/损坏隔离/冲突副本 + `useAutoSave` revision 防乱序与手动重试。
- **知识库性能（已闭环）**：`KnowledgeIndex` 增量 `mtime` 索引（1,000 篇文档热检索 `15.23ms -> 5.26ms`，提速 2.90×）。

---

## 三、本轮审计新发现与待建核心缺口

| 编号 | 优先级 | 涉及模块 | 问题与缺口描述 | 修复与建设计划 | 验证方式 |
| :--- | :---: | :--- | :--- | :--- | :--- |
| **SYNC-1** | **P0** | 全局 / `sync-server/` | 缺少独立自主研发的 **Kerno Sync 服务端** 与标准化跨端同步协议，桌面端与 iOS 端无法真实双向同步 | 新建纯 Rust 独立服务 `sync-server/`（HTTP/JSON REST `/api/v1/sync/*`），支持多工作区/Vault 隔离、单调递增游标 `seq`、原子落盘与软删除墓碑 | 服务端单元测试 + 多端真实 HTTP 端到端集成测试 |
| **SYNC-2** | **P0** | `sync-server/`、`src-tauri/src/sync.rs` | 同步服务端与客户端面临路径穿越、未授权访问、超大文件 DoS 与并发写覆盖风险 | 服务端强制恒定时间 Bearer Token 鉴权、严格相对路径白名单校验（拒绝 `..`/绝对路径/隐藏目录）、单文件 20 MiB 限额、SHA-256 校验、乐观锁 `expected_rev`（409 Conflict） | 路径穿越、错误 Token、409 冲突、墓碑传播自动化回归测试 |
| **SYNC-3** | **P1** | `src-tauri/src/sync.rs`、`src/App.tsx` | 桌面端尚未接入 Kerno Sync 引擎与同步配置/状态界面 | 新增 `src-tauri/src/sync.rs`（旁路 `sync_state.json` 三方冲突检测，冲突自动落盘 `.conflict.<device>.<ts>.md` 绝不静默覆盖）+ `commands/sync.rs` + 前端同步状态与配置弹窗 | Rust 端到端双设备同步 + 冲突保留测试 + Vitest + `tsc` |
| **SYNC-4** | **P1** | `ios/Kerno/Sync/`、`SettingsView.swift` | iOS 端目前仅接入 `LocalOnlySyncProvider` 占位，且同步 Token 需要安全持久化 | 新增基于 `URLSession` 的 `KernoCloudSyncProvider` 对接同一 `/api/v1/sync/*` 协议；新增 `KeychainStore` 将同步 Token 存入 iOS Keychain；完善 `SyncEngine.syncNow()` 双向推送/拉取/冲突副本生成 | Xcode 真机编译部署（iPhone 14 Pro Max）+ 协议对齐验证 |
| **ENV-1** | **P2** | CI / 跨平台 | 当前主机为 macOS arm64，无法本机运行 Windows 实测；本机未安装 `cargo-audit`；`npm audit` 有 2 条 `katex` Low 级提醒 | 如实记录环境限制，确保所有跨平台代码通过 `cargo clippy -D warnings` 与 `.github/workflows/ci.yml` 门禁 | 明确标注已验证项与待验证项，绝不伪造结果 |

---

## 四、分阶段执行计划

1. **阶段一（已完成）**：全量项目地图建立与 `AUDIT_REPORT.md` 落地。
2. **阶段二**：研发独立 Rust 同步服务 `sync-server/`（含核心协议引擎、安全鉴权、乐观锁冲突、软删除墓碑、原子存储与完整端到端测试 + 吞吐/延迟性能基准）。
3. **阶段三**：桌面端集成 Kerno Sync（`src-tauri/src/sync.rs` + `commands/sync.rs` + 前端 `StatusBar` 同步状态与配置弹窗 + 端到端双设备同步与冲突回归测试）。
4. **阶段四**：iOS 端集成 Kerno Sync（`KeychainStore` + `KernoCloudSyncProvider` + 完整双向 `SyncEngine` + `SettingsView` 服务器/Token/立即同步 UI + 真机部署验证）。
5. **阶段五**：全量回归测试（Rust 桌面 + Sync Server + Vitest + TypeScript + Clippy + Fmt + Xcode iOS）、性能实测、更新 `SYNC_ARCHITECTURE.md` / `ARCHITECTURE.md` / `FIX_REPORT.md` 并推送至 GitHub。
