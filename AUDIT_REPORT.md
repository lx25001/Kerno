# Kerno 全面源码安全与架构审计报告

- **审计对象**：Kerno (`v0.1.1`) — `i:\code\item\gemini\rust\kerno`
- **当前状态**：第一阶段只读审计已完成；**第二阶段安全加固与可靠性修复已完成**（详见 [FIX_REPORT.md](./FIX_REPORT.md)）
- **更新日期**：2026-12-29
- **实测环境**：Windows x64 / Rust `1.99.1` / Node `v26.13.0` / Tauri v2 (`2.13.1`)

> **第二阶段修复状态速览**（完整细节见 [FIX_REPORT.md](./FIX_REPORT.md)）：
> - **[C-1] 已修复**：接入 Rust `ammonia` 白名单 HTML 净化、Mermaid 改为 `strict`、配置严格 Tauri CSP，并补充 XSS 自动化测试。
> - **[C-2] 已修复**：新增 Rust `AuthorizedPaths` 路径授权边界（防 `..` 与符号链接逃逸）、收紧 `assetProtocol` scope、原生对话框收敛至 Rust 端、删除改为系统回收站（`trash` crate）。
> - **[H-1] 已修复**：移除 Windows `cmd /C start`，改用 `url` 严格校验 + Win32 `ShellExecuteW`。
> - **[H-2] 已修复**：实现临时文件 + `sync_all` + `MoveFileExW` / `fs::rename` 原子写盘。
> - **[M-1] / [M-2] 已修复**：切换标签自动 flush 保存、保存失败显式告警、新增异常退出草稿恢复（`drafts.rs`）、跨平台路径规范化去重、外部修改冲突确认。
> - **功能与性能已优化**：重命名联动更新 `[[wikilinks]]` 与同名文件相对路径消歧、单 `EditorView` 复用保留每标签页 Undo 历史与滚动位置、Typst 支持图片与嵌套 LaTeX 花括号、打印补全 KaTeX/Mermaid、`livePreview.ts` 块级扫描缓存、`notify` 350ms 防抖、Git/搜索异步超时化、`cargo clippy --all-targets -- -D warnings` 0 警告、`cargo test` 18/18 通过。
> - **仍待验证/未决项**：`katex`/`mermaid` 2 个 Low 级 `npm audit` 漏洞（需大版本升级）、本机未装 `cargo-audit`、以及真实桌面环境 CSP/崩溃恢复/macOS 真机人工验证。

---

## 1. 项目总体评价

| 评估维度 | 结论 | 说明 |
| :--- | :--- | :--- |
| **能否正常运行** | **可以** | `cargo check`、`cargo test`（10/10）、`tsc --noEmit`、`vite build` 与 Windows NSIS 打包均通过。 |
| **是否适合日常使用** | **修复关键问题后适合** | 仅编辑自己完全信任的本地小型 Markdown 文档时体验流畅；但在打开外部不可信 `.md` 文件时存在严重安全风险。 |
| **是否适合长期存储重要笔记** | **暂不建议（需先加固）** | 存在非原子写盘（`fs::write`）、无崩溃草稿恢复、切换标签取消待执行自动保存、以及永久物理删除（非回收站）等数据安全短板。 |
| **是否存在严重安全问题** | **存在（2 个 Critical、2 个 High）** | 存在「原始 HTML / Mermaid `loose` 模式 XSS + 无 CSP + 无路径边界限制的读写删 IPC」组合利用链，打开恶意 `.md` 文件可导致任意文件读写删除甚至命令执行。 |

### 静态检查与测试实测汇总

| 检查项 | 命令 | 结果 | 备注 |
| :--- | :--- | :--- | :--- |
| Rust 编译检查 | `cargo check` | 通过（0 错误，0 警告） | `3.18s` |
| Rust 单元测试 | `cargo test` | 通过（10 passed / 0 failed） | 仅覆盖核心纯函数，无集成/安全/并发测试 |
| Rust 静态分析 | `cargo clippy --all-targets` | **13 条警告** | 均为 Rust 2024 `clippy::collapsible_if`（分布在 `export.rs`、`git.rs`、`knowledge.rs`、`workspace.rs`、`lib.rs`） |
| Rust 依赖漏洞审计 | `cargo audit` | **待验证（未安装 `cargo-audit`）** | 本机缺少 `cargo-audit` 子命令，未查询 RustSec 漏洞库 |
| TypeScript 类型检查 | `npx tsc --noEmit` | 通过（0 错误） | 严格模式 `strict: true` |
| 前端依赖漏洞审计 | `npm audit` | **2 个 Low 漏洞** | `katex` (`0.16.11`) 与 `mermaid` (`11.4.1`) 关联 `GHSA-238p-pmpm-9mq7` |
| 前端 Lint | `npm run lint` | **未配置** | `package.json` 无 ESLint / Biome 脚本 |

---

## 2. 功能完整性清单

结合 README 声明与实际源代码逐项核验：

| 功能名称 | 是否实现 | 实际代码位置 | 测试情况 | 存在的问题 |
| :--- | :---: | :--- | :--- | :--- |
| 无损所见即所得（Live Preview） | 已实现 | `src/lib/livePreview.ts` | 手工/浏览器实测 | 每次光标移动对全文档拷贝字符串并运行正则，大文件会卡顿；Mermaid 启用 `securityLevel: "loose"` 存在 XSS |
| 三视图切换与分屏同步滚动 | 已实现 | `src/components/MarkdownEditor.tsx`、`PreviewPane.tsx` | 手工实测 | 分屏渲染未对原始 HTML 做 XSS 清洗；同步滚动仅单向（左→右） |
| 深浅色与系统主题同步 | 已实现 | `src-tauri/src/lib.rs:59-111`、`src/App.tsx:261-285` | Windows 实测；macOS/Linux **待验证** | Windows 直接读注册表可靠；macOS/Linux 依赖 `window.theme()` 未在真机验证 |
| 工作区文件树与 CRUD | 已实现 | `src-tauri/src/workspace.rs`、`src/components/Sidebar.tsx` | 单元测试 2 项 | 删除为不可逆物理删除（`remove_dir_all`），未走系统回收站；IPC 未限制工作区范围 |
| 剪贴板粘贴图片 | 已实现 | `src/components/MarkdownEditor.tsx:274-312`、`workspace.rs:171-205` | 未覆盖单测 | 仅校验扩展名白名单，未限制 base64 体积上限；未保存文档会落盘到 `AppData\Local\kerno\assets` 且无清理机制 |
| 双向链接与反向链接 | 部分实现 | `src-tauri/src/knowledge.rs:40-169` | 单元测试 2 项 | 重命名/移动文件**不会更新**其他文档中的 `[[链接]]`；同名文件在不同子目录时会互相遮蔽 |
| 多词相关性全文检索 | 已实现 | `src-tauri/src/knowledge.rs:172-246` | 单元测试 1 项 | 无持久化索引，每次搜索全量遍历读取磁盘；支持中文子串匹配但无分词能力 |
| 内置 Git 历史、Diff 与快照 | 部分实现 | `src-tauri/src/git.rs`、`src/components/Sidebar.tsx:253-286` | **无单元测试** | 仅查看历史与提交快照，**不支持**一键恢复/回滚未提交修改；切换文件连续触发 4 个同步 `git` 子进程且无超时 |
| 独立 HTML 导出 | 部分实现 | `src-tauri/src/markdown.rs:182-270` | 单元测试 1 项 | 仅转义 `<title>`，正文未过滤原始 HTML；导出结果不含 KaTeX/Mermaid 渲染且不打包本地相对路径图片 |
| Typst (`.typ` / `.pdf`) 导出 | 部分实现 | `src-tauri/src/export.rs` | 单元测试 2 项 | **静默丢弃所有图片**（`Tag::Image` 落入 `_ => {}`）；LaTeX 公式转换不支持嵌套花括号（如 `\frac{\sqrt{a}}{b}`） |
| 打印 / 导出 PDF | 部分实现 | `src/App.tsx:619-634` | 未覆盖单测 | 虽修复了长文档虚拟滚动截断，但打印容器未执行 KaTeX 与 Mermaid 渲染，且存在原始 HTML XSS |
| 文件后缀注册与单实例打开 | 已实现 | `src-tauri/tauri.conf.json:41-56`、`nsis/hooks.nsh`、`Info.plist`、`lib.rs:24-56` | Windows 打包通过；macOS **待验证** | Windows 下 `open_default_apps_settings` 仅写 `.md` 没写 `.markdown`；macOS 打包与 Launch Services 注册需在真机验证 |
| 外部文件变更监听 | 已实现 | `src-tauri/src/lib.rs:208-243`、`src/App.tsx:351-380` | 未覆盖单测 | 缺少事件防抖（debounce），批量外部变更会高频重复触发全目录扫描 `listWorkspace` |

> **空函数 / TODO / 死代码检查**：
> - 未发现 `TODO`、`FIXME`、`unimplemented!()` 或空业务函数。
> - **未使用的依赖**：
>   - `src-tauri/Cargo.toml:18`：`anyhow = "1"` 未在任何 Rust 源码中使用。
>   - `src-tauri/Cargo.toml:28`：`tokio = { version = "1", features = ["fs", "sync", "time"] }` 未在任何 Rust 源码中使用（所有命令均为同步函数）。
>   - `package.json:19`：`codemirror` 聚合包未被直接导入（代码均直接导入 `@codemirror/*` 子包）。

---

## 3. 安全漏洞清单

### Critical（严重）

#### [C-1] 恶意 Markdown 文件触发存储型 XSS，进而通过 Tauri IPC 实现任意文件读写删除与命令执行
- **文件位置**：
  - `src-tauri/src/markdown.rs:175-180`（`pulldown_cmark` 原样透传 Markdown 中的原始 HTML）
  - `src/components/PreviewPane.tsx:146`（`dangerouslySetInnerHTML={{ __html: html }}`）
  - `src/App.tsx:897`（打印容器 `dangerouslySetInnerHTML={{ __html: printHtml }}`）
  - `src/lib/livePreview.ts:183` 与 `src/components/PreviewPane.tsx:64`（Mermaid 设置 `securityLevel: "loose"`）
  - `src-tauri/tauri.conf.json:27`（`"csp": null` 完全关闭 CSP）
- **问题原因**：Markdown 中的原始 HTML（如 `<img src=x onerror="...">`）或恶意 Mermaid 节点点击事件未经任何 HTML Sanitizer 清洗，直接注入 WebView DOM；同时 CSP 为 `null`，且 WebView 拥有直接调用全部 Rust IPC 命令的能力。
- **触发条件**：用户用 Kerno 打开任意来源不可信的 `.md` 文件（例如网上下载的文档、他人发来的笔记），并进入分屏预览、触发打印，或文档中包含恶意 Mermaid 代码块。
- **可能造成的影响**：攻击者可在 WebView 中执行任意 JavaScript，进而调用 `read_document`、`write_document`、`delete_document`、`open_external_url` 窃取本机敏感文件（如 SSH 私钥、浏览器配置）、篡改/删除任意目录，甚至结合下述 C-3 漏洞实现本机任意命令执行（RCE）。
- **推荐修复方案**：
  1. 在 Rust 端渲染 HTML 时使用 `ammonia`（或前端使用严格配置的 `DOMPurify`）对输出 HTML 进行白名单净化，彻底剔除 `<script>`、`on*` 事件属性与 `javascript:` 协议。
  2. 将所有 `mermaid.initialize` 中的 `securityLevel` 改为 `"strict"`（或 `"sandbox"`）。
  3. 在 `tauri.conf.json` 中配置严格的 `csp`（禁止内联事件脚本与任意远程脚本执行）。

#### [C-2] Rust 文件系统 IPC 命令缺乏路径边界校验 + `assetProtocol` 开放全盘范围
- **文件位置**：
  - `src-tauri/src/lib.rs:253-286`（`read_document`、`write_document`、`list_workspace`、`create_document`、`create_folder`、`rename_document`、`delete_document`）
  - `src-tauri/src/workspace.rs:94-169`（`fs::read_to_string`、`fs::write`、`fs::remove_dir_all` 直接接受任意路径）
  - `src-tauri/tauri.conf.json:28-31`（`"assetProtocol": { "enable": true, "scope": ["**"] }`）
- **问题原因**：所有文件读写与递归删除命令直接信任前端传入的 `path` 字符串，未校验该路径是否属于用户通过原生对话框授权打开的工作区或文件白名单；`assetProtocol` 的 `scope` 为 `["**"]`，允许 WebView 访问磁盘任意文件。
- **触发条件**：前端一旦出现 XSS（如 C-1）或逻辑缺陷，即可直接调用 `delete_document({ path: "C:\\Users\\..." })` 或 `read_document` 访问工作区之外的任意敏感路径。
- **可能造成的影响**：任意本地文件读取、覆盖或递归永久删除。
- **推荐修复方案**：
  1. 在 Rust 端维护经用户通过原生文件对话框/启动参数授权的 `AuthorizedPaths` 状态（工作区根目录 + 已显式打开的单个文件路径，均经 `canonicalize()` 规范化，防范符号链接穿越）。
  2. 所有文件读写、重命名、删除、搜索命令必须在 Rust 端校验目标路径落在授权边界内；`delete_entry` 优先接入系统回收站（如 `trash` crate）而非 `fs::remove_dir_all`。
  3. 收紧 `assetProtocol` scope，或在工作区打开时动态授权目录 scope。

---

### High（高危）

#### [H-1] Windows 下 `open_external_url` 通过 `cmd /C start` 存在命令注入风险
- **文件位置**：`src-tauri/src/lib.rs:171-197`
- **问题原因**：仅检查 `trimmed.starts_with("http://") || trimmed.starts_with("https://") || trimmed.starts_with("mailto:")`，随后在 Windows 上直接传给 `Command::new("cmd").args(["/C", "start", "", trimmed])`。`cmd.exe` 会解析 URL 中的元字符（`&`、`|`、`^`、`%VAR%`、`"`）。
- **触发条件**：用户在 Windows 上 `Ctrl+点击` 含有特殊字符的 Markdown 链接（如 `[点此](https://example.com/?a=1&calc.exe)`），或分屏预览中直接点击链接。
- **可能造成的影响**：在用户本机执行任意命令或展开敏感环境变量。
- **推荐修复方案**：彻底移除 `cmd /C start`，在 Windows 上改用 Win32 `ShellExecuteW` API 或官方 `tauri-plugin-opener`，并在校验 URL 时使用标准 `url::Url::parse` 严格解析。

#### [H-2] 文件保存非原子写入，异常中断可导致笔记被截断清空
- **文件位置**：`src-tauri/src/workspace.rs:98-105`
- **问题原因**：`write_text_file` 直接调用 `fs::write(path, content)`，该函数会先将目标文件截断为 0 字节再写入新内容。
- **触发条件**：写入过程中发生程序崩溃、系统断电、磁盘空间耗尽或云盘/杀软锁冲突。
- **可能造成的影响**：用户原有 Markdown 笔记被清空为 0 字节或损坏，且无备份可恢复。
- **推荐修复方案**：改为「同目录写入临时文件 → `file.sync_all()` → 原子重命名覆盖（Windows 可用 `ReplaceFileW` 或 `tempfile::NamedTempFile::persist`）」。

---

### Medium（中危）

#### [M-1] 自动保存定时器在快速切换标签页时被静默取消，且无崩溃草稿恢复
- **文件位置**：`src/App.tsx:467-492`
- **问题原因**：自动保存逻辑写在依赖 `activeTab.id` 的 `useEffect` 中，cleanup 会执行 `window.clearTimeout(timer)`。用户在 900ms 防抖窗口内切走标签页时，前一个标签页的保存任务被取消且不再触发；同时未命名的草稿（`!activeTab.path`）完全不会自动落盘，异常退出即丢失。
- **可能造成的影响**：用户误以为开启了「自动保存」便高枕无忧，实际切标签或异常崩溃后丢失近期编辑内容。
- **推荐修复方案**：切标签前立即 flush 待保存脏文档；为所有未保存标签页增加定期本地 WAL/草稿快照（存放在应用本地数据目录），重启时提供恢复提示。

#### [M-2] Windows 路径大小写与分隔符不一致导致同一文件被打开为多个标签页并互相覆盖
- **文件位置**：`src/App.tsx:383`（`tabsRef.current.find((t) => t.path === filePath)`）
- **问题原因**：直接用全等字符串比对路径。在 Windows 上，通过命令行参数、拖拽、对话框或双链打开同一文件时，可能出现盘符大小写或 `/` 与 `\` 差异。
- **可能造成的影响**：同一文件在两个标签页同时编辑，后保存的标签页静默覆盖先保存的内容。
- **推荐修复方案**：在 Rust 端统一返回 `canonicalize`（或去掉 `\\?\` 前缀后的规范化路径），前端在 Windows 上按小写规范化路径去重。

#### [M-3] `export_standalone_html` 正文未做 HTML 净化，导出的 HTML 文件存在存储型 XSS
- **文件位置**：`src-tauri/src/markdown.rs:182-190`
- **问题原因**：仅对 `title` 做了 HTML 实体转义，正文 `body` 直接插入 `pulldown_cmark` 输出的原始 HTML。
- **可能造成的影响**：若将包含恶意 HTML 的 Markdown 导出为 `.html` 发给他人打开，会在接收方浏览器执行脚本。
- **推荐修复方案**：导出 HTML 前同样对 `body` 进行白名单 HTML 净化（或提供显式开关并在默认状态开启安全净化）。

#### [M-4] `save_image_asset` 缺少图片体积限制与冲突防护
- **文件位置**：`src-tauri/src/workspace.rs:171-205`
- **问题原因**：未限制 `base64_data` 大小，粘贴超大图片会一次性分配大块内存；文件名仅用毫秒时间戳，同一毫秒内并发写入会覆盖；另外允许 `"svg"` 扩展名，在结合 XSS/预览场景下 SVG 可内嵌脚本。
- **可能造成的影响**：大剪贴板内容引发内存峰值或卡顿；SVG 附件潜在脚本风险。
- **推荐修复方案**：限制单图大小上限、文件名加入随机后缀或短哈希、对 SVG 禁止作为可执行上下文加载。

---

### Low（低危）

#### [L-1] 前端依赖存在 2 个低危已知漏洞
- **位置**：`package.json:20-22`、`package-lock.json`
- **证据**：`npm audit` 报告 `katex 0.11.0 - 0.18.1`（当前 `0.16.11`）及依赖它的 `mermaid 11.4.1` 存在 `GHSA-238p-pmpm-9mq7`（在已存在原型污染的前提下可绕过 KaTeX trust 限制）。
- **修复建议**：评估升级 `katex` 至 `>= 0.19.4`（注意该版本为大版本变更，需回归测试公式渲染）。

#### [L-2] `export_typst_or_pdf` 临时文件路径仅用毫秒时间戳且未处理并发与图像
- **位置**：`src-tauri/src/export.rs:417-429`
- **问题原因**：临时文件写入 `std::env::temp_dir()` 且无随机数，存在极低概率命名碰撞；同时 `markdown_to_typst` 忽略 `Tag::Image` 导致图片丢失，且 `latex_to_typst_math` 遇到嵌套花括号 `\frac{\sqrt{x}}{y}` 会解析错误。
- **修复建议**：使用 `tempfile` 创建安全临时文件；补充 `Tag::Image` 转译与括号深度匹配的 LaTeX 解析器。

#### [L-3] 剪贴板粘贴与目录操作错误处理在部分路径被静默吞掉
- **位置**：`src/App.tsx:318-319`（`loadFolder` 吞掉异常）、`src/App.tsx:485-487`（自动保存失败静默吞掉）、`src/components/Sidebar.tsx:450`（创建文件失败以外的搜索/Git 调用未展示错误）。
- **影响**：Windows 下文件被其他程序（如 Excel/Word/杀软/只读属性）锁定时，自动保存失败不会提示用户，用户可能误以为已保存成功。
- **修复建议**：自动保存失败必须在状态栏显著告警并保持脏标记。

---

### Info（信息提示）

- **[I-1] `cargo clippy --all-targets` 存在 13 条风格警告**：全部为 `clippy::collapsible_if`，不影响功能但建议清理以保持 CI 零警告。
- **[I-2] 存在 3 个未使用的依赖**：`anyhow`、`tokio`（Rust）、`codemirror`（npm），建议清理以减少编译时间与供应链暴露面。
- **[I-3] `open_default_apps_settings`（`lib.rs:146-163`）在便携版补写注册表时仅注册了 `.md`**，未补写 `.markdown` 等其他后缀。
- **[I-4] `git.rs` 未擅自执行 `git init`、未修改用户 Git 配置、未改写历史提交（`commit -- <file>` 仅提交单文件）**：这一点设计比较克制安全，但若用户正处于 merge/rebase 中间态或存在交互式/阻塞型 Git hook，同步 `Command::output()` 无超时机制会导致卡住。

---

## 4. 稳定性分析

1. **文件保存可靠性（中偏低）**：
   - 使用非原子 `fs::write`（`workspace.rs:104`），且自动保存失败时被 `catch {}` 静默忽略（`App.tsx:485-487`）。
   - 切标签会取消 900ms 防抖保存定时器（`App.tsx:491`）。
2. **异常退出与数据恢复（弱）**：
   - 无本地草稿备份或崩溃恢复机制；未命名文档或未触发自动保存的修改在进程崩溃/断电后会彻底丢失。
   - `onWindowCloseRequested`（`App.tsx:293-307`）能拦截正常关闭，但无法防护强杀进程或系统重启。
3. **文件监听可靠性（中）**：
   - `watch_directory`（`lib.rs:208-243`）基于 `notify::recommended_watcher` 递归监听整个工作区，但没有防抖合并；在外部 `git checkout` 或大量文件变动时会连续触发 `listWorkspace` 与 `readDocument`。
   - 自身保存通过 `lastSelfWriteRef`（900ms 窗口，`App.tsx:359-360`）抑制误报，基本有效，但若磁盘写入耗时超过 900ms（如慢速网络盘/同步盘）仍可能误触发外部变更提示。
4. **Git 操作可靠性（中高）**：
   - 不会擅自 `git init`，不会修改用户 `.gitconfig`，不会执行 `reset --hard` / `rebase` / `push --force` 等破坏性操作。
   - 风险点在于：`quick_snapshot` 在存在慢速/挂起 pre-commit hook 时无超时控制；且无法识别或处理文件删除/重命名后的跨历史 Diff（未传 `--follow`）。
5. **中文输入法（IME）与撤销重做（待真机完整验证）**：
   - 底层使用 CodeMirror 6，原生具备完整的 IME 组合输入与独立历史栈（`history()`），但每次切换标签页 `MarkdownEditor.tsx:249-290` 会销毁并重建 `EditorView`（`useEffect(..., [docId])`），**导致切换标签页后原标签页的撤销/重做历史栈全部丢失**。

---

## 5. 性能分析

### 已实测指标
- **Windows Release 安装包体积**：`3.86 MiB`（`Kerno_0.1.1_x64-setup.exe`，LZMA 压缩）。
- **前端构建产物体积**：主入口 `index-*.js` 为 `79.51 kB`（gzip `24.99 kB`）；`vendor-codemirror` 为 `1,636.13 kB`（gzip `568.04 kB`，包含全量 `@codemirror/language-data` 100+ 语言定义）；`mermaid.core` 为动态按需加载（`680.95 kB`）。
- **Rust 单元测试耗时**：10 项测试 `0.00s`（编译 `1.95s`）。
- **未实测项（明确标记为待验证）**：冷启动毫秒数、常驻内存占用、10MB 超大单文件 FPS、万级文档知识库搜索耗时均未做基准压测，不予编造。

### 代码分析发现的潜在性能瓶颈
1. **大文档 Live Preview 卡顿风险（高）**：`src/lib/livePreview.ts:313-402` 中 `buildBlockDecorations` 在 `tr.docChanged || tr.selection`（每次按键或方向键移动光标）时，都会执行 `state.doc.toString()` 拷贝整篇文档并运行 3 个全文正则。万行级文档上将产生明显主线程卡顿。
2. **大知识库无索引全盘扫描（中）**：`knowledge.rs:64-169`（双链分析）与 `172-246`（全文搜索）每次调用都用 `WalkDir` 遍历目录并逐个 `fs::read_to_string`。文件数上千后搜索和切换文档会有明显磁盘 I/O 延迟。
3. **无防抖的目录监听触发重复全树重建（中）**：`lib.rs:217-237` + `App.tsx:354`，任意 `.md` 变更即重扫整棵目录树。
4. **Git 面板串行拉起 4 个子进程（低-中）**：`git.rs:32-116` 每次切换文件在 Windows 上创建 4 个 `git.exe` 进程，Windows 进程创建开销较大。
5. **切换标签页销毁重建 CodeMirror 实例（低-中）**：`MarkdownEditor.tsx:290` 依赖 `[docId]` 销毁重建编辑器，既丢失 Undo 历史与滚动位置，又增加大文档切换耗时。

---

## 6. 依赖分析

| 生态 | 依赖项 | 当前状态 | 风险/问题说明 |
| :--- | :--- | :--- | :--- |
| Rust | `anyhow = "1"` | 未使用 | 冗余依赖，建议移除 |
| Rust | `tokio = "1"` (`fs, sync, time`) | 未使用 | 冗余依赖，显著增加编译体积与依赖树，建议移除（或真正将阻塞命令迁移至 `async` + `spawn_blocking`） |
| Rust | 其他 Cargo 依赖（`tauri 2.13.1`、`pulldown-cmark 0.12.2`、`notify 7.0.0`、`walkdir 2.5.1`、`winreg 0.56.0`、`base64 0.22.1`） | 均为活跃主流 crate | 本机未安装 `cargo-audit`，RustSec CVE 状态**待验证** |
| npm | `katex ^0.16.11` / `mermaid ^11.4.1` | 存在 2 个 Low 漏洞 | `npm audit` 报告 `GHSA-238p-pmpm-9mq7`（原型污染绕过 trust 限制） |
| npm | `codemirror ^6.0.1` | 未直接引用 | 冗余声明，建议移除 |
| npm | `@codemirror/language-data ^6.5.1` | 体积偏大 | 导致 `vendor-codemirror` 达 `1.63 MB`，可按常用语言动态加载裁剪 |

---

## 7. 修复建议（按优先级排序）

### 必须修复（P0 — 上线/长期使用前阻断项）
1. **根治 XSS → RCE 链**：在 `markdown.rs` 引入 `ammonia`（或前端 `DOMPurify`）净化渲染 HTML；将 Mermaid `securityLevel` 改为 `"strict"`；在 `tauri.conf.json` 配置严格 `csp`。
2. **加固文件系统 IPC 权限边界**：Rust 端建立授权路径白名单校验（含 `canonicalize` 防符号链接穿越）；收紧 `assetProtocol` scope；将 `delete_entry` 改为移入系统回收站（`trash` crate）。
3. **修复 Windows `open_external_url` 命令注入**：放弃 `cmd /C start`，改用 `ShellExecuteW` 或 `tauri-plugin-opener` 并用 `url` crate 严格校验协议与格式。
4. **实现原子写盘与保存失败提示**：`write_text_file` 改为临时文件 + `sync_all` + 原子替换；自动保存失败在 UI 显式提示并保留脏标记；切标签页前 flush 待保存内容。

### 建议修复（P1 — 日常可靠性与体验保障）
1. **保留多标签页编辑器状态（Undo/Redo 与滚动位置）**：为每个标签页缓存 `EditorState` 而非切换即销毁。
2. **增加崩溃草稿恢复机制**：定时将脏文档草稿持久化到本地应用数据目录，异常重启可一键找回。
3. **规范化文件路径去重**：在 Windows 上消除盘符大小写与斜杠差异导致的同文件双开冲突。
4. **优化 `buildBlockDecorations` 性能**：仅扫描可见区间或仅在 `tr.docChanged` 时增量更新块级位置缓存，避免每次光标移动拷贝全文。
5. **补齐打印 PDF 的 KaTeX/Mermaid 渲染与 Typst 图片导出**，修复嵌套花括号公式转译。
6. **为 `notify` 监听增加防抖（300–500ms）**，并将 `git` / `typst` / `search` 改为带超时的异步非阻塞任务。

### 可以优化（P2 — 架构演进与工程洁癖）
1. 重命名文件时支持联动更新工作区内 `[[wikilinks]]`，并解决不同子目录同名文件双链消歧（支持相对路径 `[[dir/note]]`）。
2. 为大型知识库引入内存增量索引或 `tantivy` 倒排索引。
3. 清理 `anyhow`、`tokio`、`codemirror` 冗余依赖，修复 13 条 `clippy::collapsible_if` 警告，在 CI 中加入 `cargo clippy -- -D warnings`、`cargo audit`、`npm audit` 与前端自动化测试。
4. 在 macOS 真机上验证 `Info.plist` UTI 注册、`RunEvent::Opened`、主题同步及 `.dmg` 签名/公证流程。

---

## 8. 最终结论

**综合评级：B — 修复少量问题后可以使用（若面向打开外部不可信文档或作为核心知识库，则须先完成全部 P0 安全与数据持久化修复）。**

- **是否建议作为日常 Markdown 编辑器**：
  - 仅用于编写和查看**自己创建且完全可信的本地中小型 Markdown 文件**时，可以作为轻量尝鲜工具使用；
  - **在修复 [C-1] XSS、[C-2] 任意文件访问与 [H-1] URL 命令注入之前，严禁用于打开他人发来或网上下载的不可信 `.md` 文件**。
- **是否建议作为长期个人知识库**：**暂不建议**。原因在于目前尚无重命名自动更新双链、无同名文件消歧、无持久化搜索索引，且在大文档/大目录场景下尚未完成压测。
- **是否建议存储重要资料**：**在修复 [H-2] 非原子写盘、[M-1] 切标签取消自动保存、崩溃草稿恢复及回收站删除之前，不建议作为唯一存储入口**。
- **使用前必须完成的备份措施**：
  1. 务必将笔记目录纳入 **Git 仓库并定期推送到远端**（或启用 OneDrive / iCloud / Time Machine 等带历史版本的自动备份）；
  2. 在修复 [C-1]/[C-2] 前，不要用 Kerno 打开来源不明的外部 `.md` 文件；
  3. 重要文档编辑完成后，习惯手动按一次 `Ctrl+S`（`⌘+S`）确认标签页橙色未保存圆点消失后再关闭或切换。
