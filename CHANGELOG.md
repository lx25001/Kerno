# Changelog

## [0.1.3] - 2026-12-29

### Security
- **Git 参数注入防护**：`git_file_diff` 严格校验 `commit_hash` 为 4–40 位十六进制字符，并设置 4 MiB 输出上限。
- **文件树安全扫描**：`workspace::build_tree` 默认不跟随符号链接，新增目录循环检测、条目上限（10,000）、扫描超时（3s）与无权限错误上报。
- **TOCTOU 缓解与原子授权持久化**：Unix 文件读取与临时文件创建启用 `O_NOFOLLOW`；`AuthorizedPaths::persist_locked` 改用原子写盘并向上传播错误。
- **图片粘贴与 XSS 回归加固**：粘贴图片限制为安全位图格式并校验 `assets/` 符号链接；扩展 `markdown.rs` 恶意 HTML/协议 XSS 回归测试集。

### Data Reliability
- **原子写盘增强**：新增同路径并发写锁、Unix 文件权限保留与重命名后父目录 `sync_all()`。
- **草稿系统 v2**：支持 SHA-256 完整性校验、损坏草稿自动隔离备份（`drafts.corrupt.<ts>.json`）、磁盘更新冲突检测（冲突草稿作为独立副本打开）、单份/总体积上限，并向后兼容 v1 草稿格式。
- **可靠自动保存**：新增 `useAutoSave` Hook，具备单标签页递增 revision 乱序保护、失败保留 dirty 标记、自动退避重试与状态栏手动重试入口。

### Architecture & Performance
- **后端模块化重构**：`src-tauri/src/lib.rs` 从 788 行精简至 140 行，拆分为 `error.rs`、`commands/*`、`services/watcher.rs`。
- **前端模块化重构**：从 `App.tsx` 抽离 `src/lib/errors.ts` 与 `src/hooks/{useTheme,useAutoSave,useKeyboardShortcuts}.ts`。
- **知识库增量内存索引**：新增 `KnowledgeIndex`（按 `mtime_ms` 增量同步），1,000 篇笔记热检索从 15.23ms 降至 5.26ms（约 2.9× 加速）。

### Testing & CI
- Rust 单元测试扩展至 **31 项**（全通过，`cargo clippy --all-targets -- -D warnings` 0 警告）。
- 引入 **Vitest** + React Testing Library 前端单元测试（9 项全通过）。
- 新增 `.github/workflows/ci.yml` 跨平台（Ubuntu / macOS / Windows）持续集成工作流。

## [0.1.2] - 2026-12-29
- Phase 2 安全加固、原子写盘、草稿恢复与性能优化。

## [0.1.1] - 2026-12-28
- Windows `.md/.markdown/.txt` 文件关联注册。

## [0.1.0] - 2026-12-28
- Kerno 初始版本发布。
