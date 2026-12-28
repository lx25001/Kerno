# Kerno 0.2.0 工程质量提升与安全加固修复报告（FIX_REPORT_020）

- **目标版本**：`0.2.0`
- **审计依据**：[AUDIT_020.md](./AUDIT_020.md)
- **执行环境**：macOS 26.7.2 (`arm64`) / Rust `1.99.1` / Node `v24.17.0`
- **日期**：2026-12-29

---

## 一、安全修复清单（P0 & P1）

| 编号 | 原始问题 | 修改文件 | 修复方案 | 回归测试 | 结果 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **P0-1** | `git_file_diff` 存在 `commit_hash` 选项注入风险 | `src-tauri/src/git.rs` | 新增 `validate_commit_hash`（仅允许 4–40 位十六进制），拒绝 `-`/`--output` 等选项注入 | `git::tests::rejects_git_option_injection_in_commit_hash`、`handles_special_character_filenames_safely_in_git_snapshot` | 通过 |
| **P0-2** | `build_tree` 跟随符号链接、无循环/限额/超时保护且静默吞错 | `src-tauri/src/workspace.rs` | 改用 `symlink_metadata` 默认不跟随符号链接；加入 `(dev, ino)` 循环检测、10,000 条目上限、3s 超时与 `skipped_errors` 上报 | `workspace::tests::build_tree_enforces_depth_symlinks_cycles_permissions_and_entry_cap` | 通过 |
| **P0-3** | 读取存在 TOCTOU 窗口；`persist_locked` 非原子写入且静默吞错 | `src-tauri/src/workspace.rs`、`src-tauri/src/security.rs` | Unix 读取与临时文件创建启用 `O_NOFOLLOW`；`persist_locked` 改用 `write_text_file` 并返回 `Result` | `workspace::tests::read_text_file_rejects_symlink_via_o_nofollow`、`security::tests::reports_session_persistence_failure_instead_of_swallowing` | 通过 |
| **P1-4** | Git 子进程缺少输出缓冲区上限 | `src-tauri/src/git.rs` | 新增 4 MiB 输出上限截断与空字符校验 | `git::tests::handles_special_character_filenames_safely_in_git_snapshot` | 通过 |
| **P1-5** | Markdown XSS 回归样本覆盖面不足 | `src-tauri/src/markdown.rs` | 扩展混合大小写 `JaVaScRiPt:`、`data:text/html`、`vbscript:`、HTML 实体、`<object>`/`<embed>`/`<form>`/`<style>`/`<math>`/`srcset` 测试 | `markdown::tests::sanitizes_advanced_xss_payloads_while_preserving_valid_markdown` | 通过 |

---

## 二、数据可靠性修复清单（P1）

| 编号 | 原始问题 | 修改文件 | 修复方案 | 回归测试 | 结果 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **P1-1** | 原子写入缺少并发锁、Unix 权限保留与父目录 `fsync` | `src-tauri/src/workspace.rs` | 引入进程内按路径分片互斥锁；覆盖前继承 Unix 权限；Unix 重命名后执行父目录 `sync_all()` | `workspace::tests::atomic_write_replaces_cleanly_preserves_perms_and_handles_concurrency`（8 线程并发写） | 通过 |
| **P1-2** | 草稿无版本号、无校验和、损坏无隔离、无磁盘更新冲突检测 | `src-tauri/src/drafts.rs`、`src/App.tsx`、`src/lib/tauri.ts` | 升级 v2 草稿包（SHA-256 校验 + `file_mtime_ms` + 10MiB/30MiB 限额 + v1 向后兼容）；损坏隔离为 `drafts.corrupt.<ts>.json`；磁盘更新时以独立未保存副本打开 | `drafts::tests::quarantines_corrupted_or_tampered_draft_file`、`detects_newer_disk_file_conflict_and_supports_legacy_v1_format`、`enforces_draft_size_limits` | 通过 |
| **P1-3** | 自动保存缺少乱序保护与显式保存状态/重试入口 | `src/hooks/useAutoSave.ts`、`src/components/StatusBar.tsx`、`src/App.tsx` | 抽离 `useAutoSave`（单标签页递增 revision、in-flight 串行、失败保留 dirty、自动退避重试 + 状态栏手动重试按钮） | `src/__tests__/useAutoSave.test.ts` | 通过 |

---

## 三、架构与性能改进清单（P2）

1. **Rust 后端模块化**：`src-tauri/src/lib.rs` 从 788 行精简至 140 行，拆分出 `error.rs`、`commands/{mod,system,document,workspace,git,export}.rs`、`services/{mod,watcher}.rs`。
2. **前端模块化**：抽离 `src/lib/errors.ts`、`src/hooks/{useTheme,useAutoSave,useKeyboardShortcuts}.ts`，`App.tsx` 逻辑大幅精简。
3. **知识库增量内存索引（实测数据）**：
   - 在本机 macOS arm64（debug 模式）下对 **1,000 篇 Markdown 笔记** 实测：
     - 修改前全盘扫描 `ranked_search_workspace`：**15.23 ms**
     - 修改后 `KnowledgeIndex` 首次冷建索引 + 检索：**23.48 ms**
     - 修改后 `KnowledgeIndex` 增量 `mtime` 热检索：**5.26 ms**（提速 **2.90×**，且未改动文件 0 磁盘内容读取）

---

## 四、测试与审计验证结果

| 检查项 | 命令 | 实际结果 |
| :--- | :--- | :--- |
| Rust 格式化检查 | `cargo fmt --all -- --check` | **通过** |
| Rust 静态分析 | `cargo clippy --all-targets -- -D warnings` | **通过（0 错误，0 警告）** |
| Rust 单元测试 | `cargo test --lib` | **31 passed / 0 failed**（0.29s） |
| TypeScript 类型检查 | `npm run typecheck` | **通过（0 错误）** |
| 前端单元测试（Vitest） | `npm test` | **9 passed / 0 failed** |
| 前端生产构建 | `npm run build` | **通过** |
| npm 安全审计 | `npm audit` | 0 critical / 0 high / 0 moderate / **2 low**（`katex < 0.18.2` `GHSA-238p-pmpm-9mq7`，Kerno 未开启 `trust: true`） |
| macOS 0.2.0 打包 | `tauri build` | 见最终构建结果 |
| Windows 构建与运行测试 | — | **待验证**（当前机器为 macOS arm64，已配置 `.github/workflows/ci.yml` 在 Windows runner 自动执行） |
| 桌面端 E2E 测试（Playwright/WebDriver） | — | **待补充**（见未解决问题） |
