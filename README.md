<div align="center">

<img src="public/kerno-icon.svg" alt="Kerno" width="88" height="88" />

# Kerno

**Minimalist, Rust-Powered Markdown Editor with End-to-End Encrypted Sync (Windows, macOS & iOS)**

**基于 Rust + Tauri v2 构建的极简高性能跨平台 Markdown 编辑器，内置 Kerno Sync 端到端加密多端同步**

[中文介绍](#中文介绍) · [English](#english)

</div>

---

## 中文介绍

**Kerno** 是一款追求 Typora 级纯净写作体验、同时在性能、知识库管理、多端同步与工程安全性上全面超越传统 Electron 编辑器的开源 Markdown 工具。桌面端采用 **Rust + Tauri v2 + CodeMirror 6 + React**，iOS 端采用原生 **SwiftUI**，并内置独立可自托管的 **Kerno Sync** 端到端加密同步服务（Windows 正式安装包仅约 **5.3 MiB**）。

### 核心特性

- **无损所见即所得（Live Preview）**
  - 光标移出自动渲染标题、粗体、斜体、删除线、行内代码、引用、分隔线、任务复选框、**GFM 表格（支持单元格内行内格式）**、**KaTeX 数学公式**、**Mermaid 流程图**与**本地/网络行内图片**；
  - 光标移入自动展开原始 Markdown 语法，100% 不改写、不破坏纯文本源码。
- **三视图模式与沉浸写作**
  - 一键切换 **预览 / 分屏 / 源码** 三种模式（`Ctrl+/` / `⌘/`），分屏模式采用「左源码 + 右实时渲染」并支持**按比例同步滚动**；
  - 内置 **专注模式**（`Ctrl+Shift+F` / `⌘Shift+F`，淡化非当前编辑段落与块级元素）与 **打字机居中模式**；
  - 支持 **无衬线 / 书卷衬线 / 等宽** 三种排版字体及动态字号缩放（`Ctrl+=` / `Ctrl+-` / `Ctrl+0`）。
- **深浅色主题与操作系统实时同步**
  - 内置暖白纸面（浅色）、深炭黑（深色）与 **跟随系统** 三态切换；
  - Windows 直接读取系统注册表 `AppsUseLightTheme` 并监听原生主题变更事件，macOS 对接原生窗口主题，系统切换配色即刻同步（含 Mermaid 图表与查找栏同步适配）。
- **知识库能力：双向链接与相关性全文检索**
  - 原生支持 `[[笔记名]]` 与 `[[笔记名|别名]]` 双链语法，`Ctrl+点击`（macOS `⌘+点击`）直接跳转或一键新建笔记；
  - 侧边栏「双链」面板实时展示当前文档的**出链**与**反向链接**；
  - Rust 多词加权全文检索，按文件名、标题、正文相关性排序，毫秒级定位工作区内容。
- **内置 Git 历史、Diff 与快速快照**
  - 侧边栏「Git 历史」面板自动识别仓库分支与未提交变更，支持查看未提交 Diff、任意历史提交 Diff，以及一键提交文档快照。
- **出版级多格式导出与完整打印**
  - 一键导出独立自包含 **HTML**（内置深浅色排版样式）；
  - 内置 Rust **Markdown → Typst (`.typ`)** 转译器（支持中文字体配置、表格、代码块及 LaTeX 行内/块级公式转译），系统安装 `typst` CLI 时可直接编译输出 PDF；
  - 专用完整排版打印通道，彻底避免虚拟滚动导致的长文档打印截断问题。
- **Kerno Sync 端到端加密多端同步（Windows / macOS / iOS）**
  - 内置独立可自托管的 Rust 同步服务端（`sync-server/`）与零依赖 Web 管理后台（`/admin`），支持设备注册、吊销与恢复；
  - 支持 **AES-256-GCM 端到端加密（E2EE）**、大文件断点分片上传、二进制图片/附件同步、防重放保护与三方冲突安全副本保留；
  - 桌面端状态栏内置同步入口（支持一键测试连接、手动/自动同步与设备管理），并附带原生 SwiftUI iOS 客户端（`ios/`）。
- **原生桌面集成（Windows & macOS）**
  - 支持 `.md` / `.markdown` / `.mdown` / `.mkd` / `.mkdn` / `.mdwn` / `.txt` **文件后缀关联**与单实例接管（双击文件自动在已有窗口以新标签页打开）；
  - Windows 自定义 NSIS 安装引导支持中英文选择、自定义安装路径、当前用户/所有用户模式及资源管理器右键「使用 Kerno 打开」；
  - 支持文件拖放打开、剪贴板截图 `Ctrl+V` 自动保存到同级 `assets/` 目录、外部修改监听（`notify`）、重启自动恢复工作区与标签页、未保存关闭与删除二次确认。

### 常用快捷键

| 功能 | Windows | macOS |
| :--- | :--- | :--- |
| 命令面板（快速切换文件/主题/字体/导出） | `Ctrl + P` | `⌘ + P` |
| 保存 / 另存为 | `Ctrl + S` / `Ctrl + Shift + S` | `⌘ + S` / `⌘ + Shift + S` |
| 打开文件 / 新建标签页 / 关闭标签页 | `Ctrl + O` / `Ctrl + N` / `Ctrl + W` | `⌘ + O` / `⌘ + N` / `⌘ + W` |
| 切换 预览 / 分屏 / 源码 模式 | `Ctrl + /` | `⌘ + /` |
| 切换侧边栏 | `Ctrl + \` | `⌘ + \` |
| 切换专注模式 | `Ctrl + Shift + F` | `⌘ + Shift + F` |
| 查找与替换 | `Ctrl + F` | `⌘ + F` |
| 放大 / 缩小 / 重置字号 | `Ctrl + =` / `Ctrl + -` / `Ctrl + 0` | `⌘ + =` / `⌘ + -` / `⌘ + 0` |
| 打开外链或跳转双链 | `Ctrl + 点击` | `⌘ + 点击` |

### 技术架构

```text
kerno/
├── public/                  # 极简 SVG 主图标与 .md 文档图标
├── src/
│   ├── components/          # MarkdownEditor / PreviewPane / TitleBar / Sidebar / StatusBar / CommandPalette / SyncModal
│   ├── hooks/               # useTheme / useAutoSave / useKeyboardShortcuts
│   ├── lib/                 # CodeMirror 6 Live Preview 引擎、错误处理与 Tauri IPC 封装
│   └── styles/              # 深浅色主题变量与印刷级排版样式
├── src-tauri/
│   ├── nsis/                # 自定义 Windows NSIS 安装向导素材与右键菜单钩子
│   └── src/
│       ├── commands/        # 模块化 IPC 命令（document / workspace / git / export / sync / system）
│       ├── services/        # 防抖文件监听服务（watcher.rs）
│       ├── security.rs      # 后端路径授权沙箱与安全外部链接
│       ├── drafts.rs        # v2 SHA-256 崩溃恢复草稿系统
│       ├── sync.rs          # Kerno Sync 桌面客户端引擎（分片上传、冲突副本、Windows 原子替换）
│       ├── sync_crypto.rs   # AES-256-GCM 端到端加密模块
│       ├── markdown.rs      # pulldown-cmark 大纲解析、ammonia XSS 净化与 HTML 导出
│       ├── knowledge.rs     # 增量内存索引（KnowledgeIndex）、双向链接与相关性全文搜索
│       ├── git.rs           # Git 历史记录、Diff 与快速快照
│       ├── export.rs        # Markdown -> Typst (含 LaTeX 公式与图片) 导出引擎
│       └── workspace.rs     # 安全文件树、原子写盘、回收站删除与剪贴板图片归档
├── sync-server/             # 独立 Rust Kerno Sync 服务端与内置 /admin Web 管理台
└── ios/                     # 原生 SwiftUI iOS 客户端（支持 Keychain 与 Kerno Sync）
```

### 开发与构建

```bash
# 1. 安装前端依赖
npm install

# 2. 运行 Rust 后端单元测试
cd src-tauri && cargo test --lib && cd ..

# 3. 启动桌面开发模式（Windows / macOS）
npm run tauri dev

# 4. 打包安装包（Windows 生成自定义 NSIS .exe，macOS 生成 .dmg）
npm run tauri build -- --bundles nsis   # Windows
npm run tauri build                     # macOS
```

---

## English

**Kerno** is a minimalist, high-performance, cross-platform Markdown editor built with **Rust**, **Tauri v2**, and **CodeMirror 6** on desktop, paired with a native **SwiftUI** iOS app and a self-hostable end-to-end encrypted **Kerno Sync** server — shipping as a ~**5.3 MiB** Windows installer.

### Key Features

- **Lossless Live Preview (WYSIWYG)**
  - Seamlessly renders headings, bold, italic, strikethrough, inline code, blockquotes, horizontal rules, interactive task checkboxes, **GFM tables (with inline cell formatting)**, **KaTeX math**, **Mermaid diagrams**, and **local/remote inline images** when the cursor is outside;
  - Instantly reveals raw Markdown syntax when the cursor enters, keeping your plain-text source 100% untouched.
- **Three View Modes & Focused Writing**
  - Cycle effortlessly between **Preview**, **Split** (source on left + live rendered preview on right with **synchronized scrolling**), and **Source** modes (`Ctrl+/` / `⌘/`);
  - Includes **Focus Mode** (`Ctrl+Shift+F` / `⌘Shift+F`) to dim surrounding paragraphs/blocks and **Typewriter Mode** to keep the active line vertically centered;
  - Switch between **Sans**, **Serif**, and **Mono** typography with live font zoom (`Ctrl+=` / `Ctrl+-` / `Ctrl+0`).
- **Native Light / Dark / System Theme Sync**
  - Instant switching between warm-paper Light, deep-charcoal Dark, and **Follow System** themes;
  - Reads Windows `AppsUseLightTheme` directly from the registry and subscribes to native OS `ThemeChanged` events on Windows and macOS, automatically updating Mermaid diagrams and search panels.
- **Knowledge Base: Bi-Directional Links & Ranked Search**
  - Supports `[[Note]]` and `[[Note|Alias]]` wikilinks with `Ctrl+Click` / `⌘+Click` navigation or one-click note creation;
  - Dedicated **Links** sidebar panel displaying **Outgoing Links** and **Backlinks** across the workspace;
  - Fast Rust multi-term full-text search ranking filename, heading, and body matches.
- **Built-In Git History, Diff & Quick Snapshots**
  - Detects Git repositories automatically, displays active branch and file commit history, previews uncommitted or commit-level diffs, and lets you commit snapshots in one click.
- **Publication-Grade Exports & Full-Document Printing**
  - Export self-contained **HTML** with built-in light/dark editorial stylesheets;
  - Built-in Rust **Markdown → Typst (`.typ`)** transpiler (with CJK font stack, tables, raw code blocks, and LaTeX-to-Typst math conversion) plus direct PDF compilation when the `typst` CLI is installed;
  - Dedicated full-document print pipeline that avoids CodeMirror viewport virtualization truncation on long files.
- **Kerno Sync: End-to-End Encrypted Multi-Device Sync (Windows, macOS & iOS)**
  - Includes a standalone self-hostable Rust sync server (`sync-server/`) with a zero-dependency Web Admin Dashboard (`/admin`) for device management, revocation, and restoration;
  - Supports **AES-256-GCM E2EE**, resumable chunked uploads, binary asset sync, replay protection, and non-destructive conflict copies;
  - Built-in desktop sync settings modal with connection testing, paired with the native SwiftUI iOS client (`ios/`).
- **First-Class Windows & macOS Integration**
  - Native file associations for `.md`, `.markdown`, `.mdown`, `.mkd`, `.mkdn`, `.mdwn`, and `.txt` with single-instance tab forwarding;
  - Custom Windows NSIS installer wizard featuring bilingual language selection, custom install path, per-user / all-users install modes, and Explorer right-click `"Open with Kerno"` integration;
  - Drag-and-drop file opening, clipboard image paste (`Ctrl+V` saved automatically into `assets/`), live external file watcher (`notify`), session restore on relaunch, and confirmation guards for deletions and unsaved tabs.

### Quick Start

```bash
# Install frontend dependencies
npm install

# Run Rust backend unit tests
cd src-tauri && cargo test --lib && cd ..

# Run in desktop development mode
npm run tauri dev

# Build release installer
npm run tauri build -- --bundles nsis   # Windows (.exe)
npm run tauri build                     # macOS (.dmg)
```

### License

MIT
