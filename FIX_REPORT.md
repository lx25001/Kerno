# Kerno 第二阶段安全加固与可靠性修复报告

- **项目**：Kerno (`i:\code\item\gemini\rust\kerno`)
- **修复依据**：[AUDIT_REPORT.md](./AUDIT_REPORT.md)
- **执行日期**：2026-12-29
- **总览**：严格按 4 个阶段完成全部 Critical / High 安全漏洞、数据可靠性、核心功能短板与关键性能瓶颈修复，并通过 `cargo check`、`cargo test`（18/18）、`cargo clippy --all-targets -- -D warnings`（0 警告）、`npx tsc --noEmit`、`npm run build`。

---

## 一、第一阶段：Critical & High 安全与原子写盘修复

### 1. [C-1] Markdown XSS / Mermaid `loose` / 无 CSP
- **修复前问题**：`pulldown_cmark` 透传原始 HTML 直接注入 `PreviewPane` 与打印容器的 `dangerouslySetInnerHTML`；Mermaid 使用 `securityLevel: "loose"`；`tauri.conf.json` 中 `csp: null`，打开恶意 `.md` 文件可在 Tauri WebView 中执行脚本。
- **修复方案**：
  - 在 Rust 端引入 `ammonia = "4"`，在 `markdown.rs` 新增 `sanitize_markdown_html` 白名单净化器，剔除 `<script>`、`<iframe>`、`<svg>`、`on*` 事件属性与 `javascript:` 协议，统一作用于分屏预览、打印预览与独立 HTML 导出。
  - 将 `livePreview.ts` 与 `PreviewPane.tsx` 中所有 `mermaid.initialize` 改为 `securityLevel: "strict"`。
  - 在 `tauri.conf.json` 配置严格 `csp`（`script-src 'self'`、`object-src 'none'`、`frame-ancestors 'none'`）。
- **修改文件**：`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`src-tauri/src/markdown.rs`、`src/lib/livePreview.ts`、`src/components/PreviewPane.tsx`。
- **新增测试**：`markdown::tests::sanitizes_malicious_markdown_html_xss`。

### 2. [C-2] 任意文件访问 / 符号链接穿越 / 永久物理删除 / 全盘 `assetProtocol`
- **修复前问题**：Rust 文件读写/删除 IPC 未校验路径边界；`delete_entry` 直接调用 `fs::remove_dir_all` 永久删除；`assetProtocol.scope` 为 `["**"]`。
- **修复方案**：
  - 新增 `src-tauri/src/security.rs` 统一实现 `AuthorizedPaths`：所有读写、创建、重命名、删除、搜索、双链与 Git 命令均在 Rust 端通过 `resolve_canonical` + `is_within_root` 强校验，拦截 `..` 路径穿越、符号链接越权逃逸与删除工作区根目录。
  - 将文件/目录选择及保存对话框收敛至 Rust 端（`pick_and_authorize_file`、`pick_and_authorize_folder`、`pick_and_authorize_save_path`），并直接拦截 `WindowEvent::DragDrop`、CLI 参数与 macOS `RunEvent::Opened` 在 Rust 端授权并动态授予 `asset_protocol_scope().allow_directory(...)`。
  - 收紧 `tauri.conf.json` 静态 `assetProtocol.scope` 为 `["$APPLOCALDATA/kerno/assets/**"]`。
  - 引入 `trash = "5"`，将 `delete_entry` 改为移入系统回收站（Windows Recycle Bin / macOS Trash），并在前端确认框同步文案。
  - 增加剪贴板粘贴图片体积上限校验（~18 MB）。
- **修改文件**：`src-tauri/src/security.rs`（新增）、`src-tauri/src/lib.rs`、`src-tauri/src/workspace.rs`、`src-tauri/tauri.conf.json`、`src/lib/tauri.ts`、`src/components/Sidebar.tsx`、`src/App.tsx`。
- **新增测试**：`security::tests::blocks_arbitrary_path_read_write_and_delete`、`security::tests::blocks_symlink_escape_outside_workspace`。

### 3. [H-1] Windows `open_external_url` 命令注入
- **修复前问题**：Windows 上调用 `cmd /C start "" <url>`，`cmd.exe` 会解析 `&`、`|`、`^`、`%VAR%` 等元字符，存在命令注入风险。
- **修复方案**：
  - 在 `security.rs` 新增 `validate_external_url`（基于 `url = "2"` 严格解析并校验 `http` / `https` / `mailto` 协议及非法控制字符）与 `open_url_safely`。
  - Windows 改为直接调用 Win32 `ShellExecuteW`（`windows-sys`），彻底移除 `cmd /C start`；macOS 使用 `open -- <url>`。
  - `open_default_apps_settings` 同步改为 `ShellExecuteW`，并补全 `.markdown` 后缀的 `OpenWithProgids`。
- **修改文件**：`src-tauri/src/security.rs`、`src-tauri/src/lib.rs`。
- **新增测试**：`security::tests::validates_external_urls_and_rejects_dangerous_schemes`。

### 4. [H-2] 非原子写盘导致崩溃清空文件
- **修复前问题**：`write_text_file` 直接使用 `fs::write`，异常中断会导致目标文档被截断为 0 字节。
- **修复方案**：改为「同目录创建唯一临时文件 `.kerno-tmp-<pid>-<nanos>` → `write_all` + `sync_all()` → 释放句柄 → 原子替换（Windows 使用 `MoveFileExW` + `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`，Unix 使用 `fs::rename`）」，任意环节失败自动清理临时文件并保留原文件完整。
- **修改文件**：`src-tauri/src/workspace.rs`。
- **新增测试**：`workspace::tests::atomic_write_replaces_cleanly_and_preserves_original_on_error`。

---

## 二、第二阶段：数据可靠性修复（M-1、M-2）

- **修复前问题**：
  - 900ms 自动保存定时器在快速切换标签页时被 `useEffect` cleanup 取消，且失败时被 `catch {}` 静默吞掉；
  - 无异常退出草稿恢复机制；
  - Windows 路径大小写/斜杠差异可导致同一文件打开多个标签页互相覆盖；
  - 外部文件修改与本地未保存内容冲突时仅弹短 Toast，缺少显式冲突选择。
- **修复方案**：
  - 新增 `src-tauri/src/drafts.rs`（基于原子写盘保存 `$APPLOCALDATA/kerno/drafts.json`），所有脏标签页每 1.8s 持久化草稿快照，正常关闭清理草稿，异常退出后下次启动弹窗一键恢复。
  - 新增 `flushAutoSaveTab`：切换标签页前立即落盘待保存内容；保存失败通过 Toast 明确告警并保持脏标记，绝不静默吞错。
  - 新增 `normalizePathKey`（去除 `\\?\`、统一斜杠、Windows 下不区分大小写）用于标签页去重、监听匹配与自写防抖。
  - 外部修改冲突时弹出原生确认框，由用户明确选择「加载外部版本」或「保留当前编辑」。
- **修改文件**：`src-tauri/src/drafts.rs`（新增）、`src-tauri/src/lib.rs`、`src/lib/tauri.ts`、`src/App.tsx`。
- **新增测试**：`drafts::tests::saves_recovers_and_clears_unsaved_drafts`。

---

## 三、第三阶段：功能缺陷修复

- **文件重命名联动更新双向链接 & 同名文件消歧**：
  - `knowledge.rs` 新增 `update_wikilinks_on_rename`，在 `rename_document` 后自动原子更新工作区内所有 `[[OldName]]` / `[[OldName|Alias]]` 引用；
  - `analyze_workspace_links` 同时索引相对路径（如 `[[dirA/Notes]]` 与 `[[dirB/Notes]]`），解决不同目录同名文件冲突。
- **保留每个标签页的 Undo/Redo 历史与滚动位置**：
  - 重构 `MarkdownEditor.tsx`，挂载单个长期复用的 `EditorView`，通过 `stateCacheRef`（`Map<docId, { state, scrollTop }>`）在切换标签页时 `view.setState(...)` 缓存并恢复完整撤销栈与滚动位置，不再销毁重建实例。
- **Typst 导出支持图片与嵌套 LaTeX 花括号**：
  - `export.rs` 新增 `find_matching_brace` 括号深度匹配与递归转换，正确处理 `\frac{\sqrt{a + b}}{c^{2}}` 等嵌套公式；新增 `Tag::Image` 转译为 `#figure(image("...", width: 88%))`。
- **PDF 打印补全 KaTeX & Mermaid 渲染**：
  - `App.tsx` 中 `handlePrintPdf` 在打印容器内对已净化的 HTML 执行 KaTeX 公式与 Mermaid（`strict` 模式）渲染。
- **修改文件**：`src-tauri/src/knowledge.rs`、`src-tauri/src/lib.rs`、`src-tauri/src/export.rs`、`src/components/MarkdownEditor.tsx`、`src/App.tsx`。
- **新增测试**：`knowledge::tests::updates_wikilinks_across_workspace_on_rename_and_disambiguates_same_names`、`export::tests::transpiles_nested_latex_braces_and_images_to_typst`。

---

## 四、第四阶段：性能优化与静态检查清零

- **Live Preview 块级扫描缓存**：`src/lib/livePreview.ts` 拆分为 `blockSpansField`（仅在 `tr.docChanged` 时扫描块级公式/Mermaid/表格）与 `liveBlockPreviewField`（光标移动时零全文拷贝、零正则匹配）。
- **文件监听 350ms 防抖合批**：`src-tauri/src/lib.rs` 中 `watch_directory` 对高频事件去重合并，每 350ms 批量推送一次 `kerno://file-changed`。
- **Git 与搜索命令异步非阻塞 + 超时保护**：`search_in_workspace`、`analyze_links`（10s 超时）、`git_file_history`、`git_file_diff`（12s 超时）、`git_quick_snapshot`（15s 超时）全部迁移至 `async fn` + `tokio::task::spawn_blocking` + `tokio::time::timeout`。
- **Clippy 与依赖清理**：移除未使用的 `anyhow`，修复全部 13 条 `clippy` 警告，`cargo clippy --all-targets -- -D warnings` 零警告通过。
- **修改文件**：`src/lib/livePreview.ts`、`src-tauri/src/lib.rs`、`src-tauri/src/git.rs`、`src-tauri/src/knowledge.rs`、`src-tauri/src/markdown.rs`、`src-tauri/src/workspace.rs`、`src-tauri/src/export.rs`。

---

## 五、最终测试执行结果

| 检查项 | 命令 | 实际结果 |
| :--- | :--- | :--- |
| Rust 编译 | `cargo check` | 通过（0 错误，0 警告，1.10s） |
| Rust 单元测试 | `cargo test` | **18 passed / 0 failed**（0.03s） |
| Rust 严格静态分析 | `cargo clippy --all-targets -- -D warnings` | **通过（0 错误，0 警告，2.21s）** |
| TypeScript 类型检查 | `npx tsc --noEmit` | 通过（0 错误） |
| 前端生产构建 | `npm run build` | 通过（4.81s，主入口 `83.08 kB` / gzip `26.09 kB`） |

---

## 六、尚未解决的问题（如实列明）

1. **上游 npm 依赖 Low 漏洞**：`katex@0.16.11` 与 `mermaid@11.4.1` 关联 `GHSA-238p-pmpm-9mq7`（2 个 Low 级别）。修复需升级至存在破坏性变更的 `katex@0.19.4`，按「不擅自跨大版本升级依赖」原则暂未强升。
2. **RustSec 漏洞库检查**：本机未安装 `cargo-audit`，尚未在本地执行 `cargo audit`（建议在 CI 中安装并运行）。
3. **超大知识库（万级文件）持久化倒排索引**：当前搜索已异步化且带 10s 超时，但底层仍为 `WalkDir` 实时扫描，万级文件库后续可按需接入 `tantivy`。
4. **前端自动化 E2E 测试**：安全与可靠性自动化测试当前全部覆盖在 Rust 单元测试层（18 项）；前端 UI 交互（如切换标签并发自动保存、Mermaid 恶意节点在浏览器 DOM 中的实际渲染拦截）尚无 Playwright/Vitest 自动化用例。

---

## 七、需要人工验证的清单

虽然全部静态检查与 18 项 Rust 自动化测试已通过，但以下项目仍建议在发版前进行人工实机验证：
1. **CSP 兼容性实测**：在 `tauri dev` / Release 桌面窗口中打开含本地相对路径图片（`assets/...`）、KaTeX 公式与 Mermaid 图表的文档，确认严格 CSP 下所有资源均正常加载无控制台拦截。
2. **异常退出草稿恢复实测**：新建未命名文档或编辑已保存文档后直接通过任务管理器强杀进程，重新打开 Kerno 确认弹出恢复对话框且内容完整。
3. **回收站删除实测**：在工作区侧边栏删除测试文件，确认文件出现在 Windows 回收站 / macOS 废纸篓中且可还原。
4. **Windows `ShellExecuteW` 外链跳转实测**：`Ctrl+点击` 含 `&` 参数的链接，确认浏览器正常打开且无 `cmd.exe` 黑框闪烁。
5. **macOS 真机验证**：通过 GitHub Actions 生成 `.dmg` 后在 macOS 真机验证 `Info.plist` UTI 关联、双击打开与主题同步。
