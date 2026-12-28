# Kerno 0.2.0 全面工程质量与安全审计报告（AUDIT_020）

- **审计对象**：`lx25001/Kerno`（基于 `v0.1.2` + `fix/audit-macos-typst-stability` 基线）
- **目标版本**：`0.2.0`
- **审计环境**：macOS 26.7.2 (`arm64`) / Rust `1.99.1` / Node `v24.17.0` / npm `11.11.0`
- **审计日期**：2026-12-29

---

## 一、当前架构与模块职责分析

### 1.1 代码规模概览（共 8,123 行核心源码）

| 模块 | 文件 | 行数 | 当前职责 | 评估 |
| :--- | :--- | ---: | :--- | :--- |
| 前端入口 | `src/App.tsx` | 1,163 | 标签页、工作区、自动保存、草稿恢复、文件监听、主题、快捷键、打印导出 | **职责过重**（巨型组件） |
| 编辑器 | `src/components/MarkdownEditor.tsx` | 513 | CodeMirror 6 实例管理、状态缓存、粘贴图片、格式化 | 职责清晰 |
| Live Preview | `src/lib/livePreview.ts` | 787 | 块级/行内装饰、KaTeX/Mermaid/表格渲染 | 较清晰 |
| 侧边栏 | `src/components/Sidebar.tsx` | 699 | 大纲、文件树、搜索、双链、Git 面板 | 偏长，可保持稳定 |
| IPC 封装 | `src/lib/tauri.ts` | 514 | Tauri invoke / event / dialog 封装与浏览器回退 | 清晰 |
| Rust 入口 | `src-tauri/src/lib.rs` | 788 | 33 个 IPC 命令定义、窗口事件、文件监听线程、启动初始化 | **职责过重**（混合 IPC 与服务逻辑） |
| 权限守卫 | `src-tauri/src/security.rs` | 466 | `AuthorizedPaths`、`resolve_canonical`、URL 校验 | 架构良好，存在 TOCTOU 与持久化静默失败 |
| 工作区 I/O | `src-tauri/src/workspace.rs` | 366 | 文件树、原子写盘、重命名、回收站删除、图片保存 | 文件树跟随符号链接、缺少并发锁与父目录 fsync |
| 知识库 | `src-tauri/src/knowledge.rs` | 633 | 双链解析、重命名同步、多词全文检索 | 每次全盘遍历重读，缺少增量索引 |
| 导出引擎 | `src-tauri/src/export.rs` | 579 | Markdown → Typst / PDF 转译 | 缺少子进程输出上限 |
| Markdown | `src-tauri/src/markdown.rs` | 398 | `pulldown-cmark` 解析、字数统计、`ammonia` 净化 | 需补齐全面 XSS 回归样本 |
| Git 集成 | `src-tauri/src/git.rs` | 177 | 文件历史、Diff、快速快照 | `commit_hash` 存在参数注入风险、无输出上限 |
| 草稿恢复 | `src-tauri/src/drafts.rs` | 86 | 简单 JSON 数组持久化 | 缺少版本号、校验和、损坏隔离与冲突检测 |

---

## 二、已确认问题清单（按优先级）

### P0 级（严重安全 / 路径越权 / 严重数据丢失风险）

#### [P0-1] `git_file_diff` 存在 Git 参数注入风险（`commit_hash` 未校验）
- **涉及文件**：`src-tauri/src/git.rs`（L118–L131）
- **问题原因**：`file_diff` 将前端传入的 `commit_hash` 直接作为 `git show --no-color --format= <hash> -- <file>` 的位置参数，未校验其是否为合法十六进制 commit SHA。
- **触发条件**：若参数以 `-` 开头（例如 `--output=/tmp/pwn` 或 `--ext-diff`），Git 会将其解析为命令行选项而非对象哈希。
- **潜在影响**：在受控 WebView 异常或恶意调用下，可能导致任意文件覆盖或执行外部 diff 工具。
- **修复建议**：严格校验 `commit_hash` 仅允许 4–40 位 ASCII 十六进制字符（`^[0-9a-fA-F]{4,40}$`），拒绝任何以 `-` 开头或含非法字符的输入。
- **验证方式**：新增单元测试验证合法哈希通过、`--output=...` / `-p` / 含空格与分号的参数被拒绝。

#### [P0-2] `workspace.rs::build_tree` 默认跟随符号链接，无循环/数量/时间保护且静默吞错
- **涉及文件**：`src-tauri/src/workspace.rs`（L57–L94）
- **问题原因**：
  1. 使用 `path.is_dir()` 判断目录，会自动跟随符号链接进入工作区外部目录（甚至系统目录或符号链接循环）；
  2. 无单次扫描最大文件数限制与扫描超时保护；
  3. 使用 `entries.flatten()` 静默丢弃权限不足等读取错误。
- **触发条件**：工作区包含指向 `/` 或工作区外部的符号链接、互指符号链接循环、无读取权限的子目录或超大型目录树。
- **潜在影响**：泄露工作区外目录结构、符号链接循环导致指数级扫描卡死 UI、用户无法得知部分目录因权限不足被跳过。
- **修复建议**：改用 `fs::symlink_metadata` 默认不跟随符号链接；记录已访问 `(dev, ino)` 防止目录循环；限制最大深度、最大条目数（如 10,000）与最大耗时（如 3s）；显式返回/记录扫描告警而非静默吞错。
- **验证方式**：新增 7 类目录测试（普通、深层、文件符号链接、外部目录链接、符号链接循环、无权限目录、大型目录）。

#### [P0-3] 文件读写存在 TOCTOU 竞争窗口，且授权持久化 `persist_locked` 静默吞错且非原子写入
- **涉及文件**：`src-tauri/src/security.rs`（L137–L159）、`src-tauri/src/workspace.rs`（L96–L148）
- **问题原因**：
  1. `verify_read` 校验路径后，再由 `fs::read_to_string(path)` 重新按路径打开，Unix 平台未启用 `O_NOFOLLOW`，存在检查与使用之间的符号链接替换窗口（TOCTOU）；
  2. `AuthorizedPaths::persist_locked` 使用 `let _ = fs::write(sf, json)`，既非原子写入，又静默吞掉磁盘满/权限错误。
- **触发条件**：并发替换目标路径为指向敏感文件的符号链接；或本地数据目录不可写/断电导致 `session.json` 损坏。
- **潜在影响**：潜在 TOCTOU 绕过或会话授权数据静默丢失/损坏。
- **修复建议**：
  1. Unix 平台在安全打开读取文件时使用 `OpenOptions::custom_flags(libc::O_NOFOLLOW)`（并对文件句柄二次校验 metadata 非符号链接）；写入临时文件时同样使用 `create_new(true)` + `O_NOFOLLOW`；
  2. `persist_locked` 改用原子写盘并向上返回 `Result<(), String>` 或明确记录/上报持久化错误。
- **验证方式**：新增符号链接拒绝打开测试、TOCTOU 并发测试与持久化失败返回错误测试。

---

### P1 级（重要安全 / 数据一致性 / 核心可靠性问题）

#### [P1-1] 原子写入缺少 Unix 权限保留、父目录 `fsync` 及同路径并发写锁
- **涉及文件**：`src-tauri/src/workspace.rs`（L106–L186）
- **问题原因**：
  1. 新建临时文件未继承原文件的 Unix 权限位（`mode`）；
  2. Unix `fs::rename` 后未对父目录执行 `sync_all()`，断电时目录项可能回滚；
  3. 缺少按路径维度的互斥锁，多线程/并发自动保存与手动保存同时写同一文件时可能产生乱序覆盖。
- **触发条件**：同时触发自动保存、切换标签页刷盘与手动 `Ctrl+S`；或保存带特定权限的文档；或断电异常。
- **潜在影响**：文件权限被重置、并发写入乱序导致旧内容覆盖新内容。
- **修复建议**：引入进程内按规范路径分片的写锁表；写入前读取原文件权限并在替换前恢复；Unix 重命名后 `File::open(parent)?.sync_all()`。
- **验证方式**：新增并发多线程原子写入测试、权限保留测试与失败保留原文件测试。

#### [P1-2] 草稿系统缺少版本号、完整性校验、损坏隔离、大小限制与冲突检测
- **涉及文件**：`src-tauri/src/drafts.rs`（L1–L42）、`src/App.tsx`（L356–L420）
- **问题原因**：
  1. 草稿仅存储无版本 JSON 数组，无 SHA-256 完整性校验；
  2. `drafts.json` 损坏时 `loadDrafts` 返回空数组且未隔离损坏文件；
  3. 未记录磁盘文件最后修改时间（`file_mtime_ms`），恢复时若磁盘文件已更新会直接覆盖内容且无冲突选项；
  4. 无单份/总草稿体积上限；前端 `saveDrafts(...).catch(() => {})` 静默吞错。
- **触发条件**：异常崩溃前草稿写入截断、外部工具修改原文件后重启恢复、或超大文件触发草稿保存失败。
- **潜在影响**：静默丢失未保存草稿，或恢复旧草稿时误覆盖磁盘上更新的内容。
- **修复建议**：升级为 `version: 2` 草稿包格式（向后兼容 v1 数组读取），包含 SHA-256 校验和、`file_mtime_ms`、单份/总大小上限；损坏时自动隔离备份为 `drafts.corrupt.<ts>.json`；恢复时检测磁盘文件是否更新并提供冲突解决交互（恢复草稿 / 保留磁盘 / 另存为）。
- **验证方式**：新增 v1 兼容、损坏隔离、大小超限拦截、异常退出恢复及磁盘更新冲突检测测试。

#### [P1-3] 自动保存缺少并发/乱序保护与显式保存状态及重试机制
- **涉及文件**：`src/App.tsx`（L600–L635）
- **问题原因**：虽然在回调中对比了 `t.content === snapshot`，但缺少单标签页递增版本号（revision）与 in-flight 状态追踪，无法在状态栏明确展示「保存中 / 保存失败（点击重试）」，也没有自动重试退避机制。
- **触发条件**：文件暂时被杀毒软件/同步盘锁定导致自动保存失败，或高频编辑叠加标签页切换。
- **潜在影响**：用户错过短时 Toast 后不知文档未落盘。
- **修复建议**：抽离 `useAutoSave` Hook，维护每标签页的 `saveState`（`idle` / `saving` / `error`）与递增 revision，保存失败保留 dirty 标记、自动退避重试一次并在状态栏提供显式失败标识与手动重试/另存为入口。
- **验证方式**：通过 Vitest 单元测试验证防抖、乱序保护、失败保留 dirty、手动重试与状态转换。

#### [P1-4] 外部子进程（Git / Typst）缺少输出缓冲区上限，且 Git 提交消息缺少安全边界校验
- **涉及文件**：`src-tauri/src/git.rs`（L34–L177）、`src-tauri/src/export.rs`（L462–L484）
- **问题原因**：`cmd.output()` 会无上限读取子进程全部 stdout/stderr，面对超大 Diff 或异常二进制文件可能造成内存暴涨。
- **触发条件**：对超大历史文件执行 `git show` / `git diff`。
- **潜在影响**：后端内存占用激增或 IPC 序列化卡顿。
- **修复建议**：统一封装带输出大小上限（如 4 MiB）的受控输出截断机制，对 Git 参数严格校验并使用 `--` 隔离路径参数。
- **验证方式**：新增特殊字符文件名、非法哈希、超长输出截断测试。

#### [P1-5] Markdown XSS 回归测试覆盖面不足
- **涉及文件**：`src-tauri/src/markdown.rs`（L184–L214, L371–L397）
- **问题原因**：已有 `ammonia` 白名单净化，但测试样本仅覆盖 6 类基础 payload，缺少 `data:text/html`、`vbscript:`、大小写混淆 `JaVaScRiPt:`、`<object>`、`<embed>`、`<form>`、`<style>`、`srcset`、HTML 实体编码绕过以及合法表格/代码块/公式/图片共存回归验证。
- **修复建议**：明确并固化 Markdown HTML 安全策略，扩展全面恶意样本测试集。
- **验证方式**：`cargo test` 全部 XSS 样本测试通过且合法 Markdown 渲染完整保留。

---

### P2 级（架构 / 性能 / 可维护性 / 测试缺口）

#### [P2-1] `App.tsx`（1,163 行）与 `src-tauri/src/lib.rs`（788 行）职责过于集中
- **涉及文件**：`src/App.tsx`、`src-tauri/src/lib.rs`
- **问题原因**：业务状态管理、IPC 路由、目录监听、草稿恢复、快捷键与 UI 渲染高度耦合在单文件中。
- **修复建议**：
  - Rust 后端拆分 `error.rs`、`commands/{mod,document,workspace,export,git,system}.rs`、`services/watcher.rs`；
  - 前端抽离 `src/lib/errors.ts` 与 `src/hooks/{useTheme,useAutoSave,useKeyboardShortcuts,useWorkspace}.ts`。

#### [P2-2] 知识库全文搜索与双链分析缺少增量内存索引
- **涉及文件**：`src-tauri/src/knowledge.rs`（L71–L340）
- **问题原因**：每次搜索或编辑都会重新 `WalkDir` 遍历并全量读取磁盘文件。笔记数量达到 1,000–10,000 篇时磁盘 I/O 与延迟会显著放大。
- **修复建议**：先对 1,000 / 10,000 篇文档进行真实基准测量，再引入基于 `mtime` 增量更新的内存 `KnowledgeIndex`（含元数据索引、反链索引与全文索引），并支持单文件增量更新/删除同步与全量重建。

#### [P2-3] 统一错误体系缺失，前端存在多处静默 `.catch(() => {})`
- **涉及文件**：`src-tauri/src/*.rs`、`src/App.tsx`（多处）、`src/components/PreviewPane.tsx`（L147）
- **问题原因**：后端全部返回纯 `String` 错误，前端未按错误类别映射，且 `watchDirectory`、`saveDrafts`、`openExternalUrl` 等处存在静默吞错。
- **修复建议**：Rust 定义结构化 `KernoError`（区分 `NotFound`/`PermissionDenied`/`Unauthorized`/`InvalidWorkspace`/`CorruptData`/`SaveFailed`/`ExportFailed`/`GitFailed`/`Timeout` 等），前端提供统一 `formatError` 与关键失败告警。

#### [P2-4] 自动化测试与 CI 体系缺口
- **涉及文件**：`package.json`、`.github/workflows/`
- **问题原因**：无前端单元测试框架（Vitest），无 E2E 测试，缺少 PR/Push 自动 CI（仅有 tag 触发的 `release.yml`）。
- **修复建议**：引入 Vitest 编写核心前端单元测试；新增 `.github/workflows/ci.yml` 覆盖 Windows & macOS 构建、Rust 测试、Clippy、TypeScript 检查、Vitest 与依赖审计。

---

### P3 级（依赖 / 跨平台 / 文档规范）

#### [P3-1] `npm audit` 存在 2 个低危公告（`katex` / `mermaid`）
- **涉及文件**：`package.json`、`package-lock.json`
- **详情**：`GHSA-238p-pmpm-9mq7`（Low，KaTeX `< 0.18.2`：已存在原型链污染时可绕过 `trust` 限制；当前 `katex` 0.16.11，且 Kerno 未开启 `trust: true`）。需评估安全升级可行性并记录。

#### [P3-2] 工程文档缺失与版本号统一
- **涉及文件**：项目根目录、`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`
- **问题原因**：缺少 `ARCHITECTURE.md`、`SECURITY.md`、`TESTING.md`、`CONTRIBUTING.md`、`CHANGELOG.md`。

---

## 三、修改优先级与执行路线图

1. **阶段二（P0 & P1 安全加固）**：修复 `P0-1`（Git 参数注入）、`P0-2`（文件树符号链接/循环/限额/超时）、`P0-3`（Unix `O_NOFOLLOW` TOCTOU + 原子授权持久化）、`P1-4`（子进程输出上限）、`P1-5`（全面 XSS 回归测试）。
2. **阶段三（P1 数据可靠性）**：修复 `P1-1`（原子写盘权限保留 + 父目录 fsync + 同路径并发锁）、`P1-2`（v2 草稿校验/损坏隔离/冲突检测）、`P1-3`（自动保存状态/revision/重试）。
3. **阶段四（P2 架构重构）**：拆分 `src-tauri/src/{error,commands,services}` 与 `src/hooks/*`，建立统一错误体系。
4. **阶段五（P2 知识库索引与基准测试）**：实测 1,000 / 10,000 篇文档搜索与双链耗时，落地增量内存 `KnowledgeIndex` 并对比实测数据。
5. **阶段六（自动化测试与 CI）**：引入 Vitest、补齐 Rust/前端测试、配置 `.github/workflows/ci.yml`、运行 `cargo fmt` / `cargo clippy` / `npm audit`。
6. **阶段七（0.2.0 发布准备与文档）**：统一升级版本号至 `0.2.0`，补全全部工程文档与 `FIX_REPORT_020.md`，完成 macOS 0.2.0 正式构建验证并如实标注 Windows 待验证项。
