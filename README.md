<div align="center">

<img src="public/kerno-icon.svg" alt="Kerno" width="84" height="84" />

# Kerno

Rust + Tauri v2 编写的跨平台 Markdown 编辑器，内置 Kerno Sync 多端同步。

A lightweight cross-platform Markdown editor built with Rust, Tauri v2, and Kerno Sync.

[中文](#中文) · [English](#english)

</div>

---

## 中文

**Kerno** 是一个轻量、干净的本地 Markdown 编辑器，桌面端基于 **Rust + Tauri v2 + CodeMirror 6 + React**，同时提供原生 **SwiftUI iOS 客户端** 和可自托管的 **Kerno Sync** 同步服务。

### 主要功能

- **实时预览（Live Preview）**
  - 光标离开后渲染标题、粗斜体、代码、引用、任务列表、GFM 表格、KaTeX 公式、Mermaid 图表与图片；
  - 光标移入即还原为原始 Markdown 文本，不改写文件内容。
- **多种编辑视图**
  - 支持 **预览 / 分屏 / 源码** 切换（`Ctrl+/` / `⌘/`），分屏支持同步滚动；
  - 提供专注模式（`Ctrl+Shift+F` / `⌘Shift+F`）、打字机居中、字体切换（无衬线 / 衬线 / 等宽）与字号缩放。
- **深浅色主题**
  - 支持浅色、深色与跟随系统，Windows 和 macOS 切换系统主题时自动同步。
- **知识库与搜索**
  - 支持 `[[双链]]` 与 `[[双链|别名]]`、`Ctrl+点击`（macOS `⌘+点击`）跳转或新建文档，以及出链/反链面板；
  - 内置增量内存索引，支持按文件名、标题和正文的全文检索。
- **内置 Git 历史**
  - 自动识别工作区 Git 仓库，查看分支、提交记录、未提交 Diff，支持一键提交快照。
- **导出与打印**
  - 支持导出独立 HTML、Markdown 转 Typst（`.typ`，支持公式与图片，安装 `typst` 后可直接出 PDF），以及完整文档打印。
- **Kerno Sync 多端同步（Windows / macOS / iOS）**
  - 附带独立 Rust 同步服务（`sync-server/`）和内置 `/admin` 管理页面，支持设备管理、吊销与恢复；
  - 支持 AES-256-GCM 端到端加密、大文件分片上传、图片/附件同步，冲突时自动保留副本，不覆盖原文件；
  - 桌面端状态栏可直接配置同步，`ios/` 目录为原生 SwiftUI iOS 客户端。
- **桌面端集成**
  - 支持 `.md` / `.markdown` / `.txt` 文件关联与单实例多标签打开；
  - 支持拖放打开、剪贴板截图 `Ctrl+V` 自动存到同级 `assets/`、外部文件变更监听、崩溃草稿恢复与安全回收站删除。

### 常用快捷键

| 功能 | Windows | macOS |
| :--- | :--- | :--- |
| 命令面板 | `Ctrl + P` | `⌘ + P` |
| 保存 / 另存为 | `Ctrl + S` / `Ctrl + Shift + S` | `⌘ + S` / `⌘ + Shift + S` |
| 打开 / 新建 / 关闭标签页 | `Ctrl + O` / `Ctrl + N` / `Ctrl + W` | `⌘ + O` / `⌘ + N` / `⌘ + W` |
| 切换 预览 / 分屏 / 源码 | `Ctrl + /` | `⌘ + /` |
| 切换侧边栏 | `Ctrl + \` | `⌘ + \` |
| 专注模式 | `Ctrl + Shift + F` | `⌘ + Shift + F` |
| 查找与替换 | `Ctrl + F` | `⌘ + F` |
| 调整字号 | `Ctrl + =` / `Ctrl + -` / `Ctrl + 0` | `⌘ + =` / `⌘ + -` / `⌘ + 0` |
| 打开外链 / 跳转双链 | `Ctrl + 点击` | `⌘ + 点击` |

### 目录结构

```text
kerno/
├── public/                  # 图标资源
├── src/
│   ├── components/          # 编辑器、预览、标题栏、侧边栏、状态栏、命令面板、同步弹窗
│   ├── hooks/               # 主题、自动保存、快捷键
│   ├── lib/                 # CodeMirror 6 实时预览与 Tauri IPC 封装
│   └── styles/              # 主题变量与样式
├── src-tauri/
│   ├── nsis/                # Windows NSIS 安装脚本与右键菜单配置
│   └── src/
│       ├── commands/        # IPC 命令模块（document / workspace / git / export / sync / system）
│       ├── services/        # 文件监听服务
│       ├── security.rs      # 路径授权校验与外部链接安全打开
│       ├── drafts.rs        # v2 崩溃恢复草稿（SHA-256 校验）
│       ├── sync.rs          # Kerno Sync 桌面客户端
│       ├── sync_crypto.rs   # AES-256-GCM 端到端加密
│       ├── markdown.rs      # 大纲解析、字数统计、XSS 净化与 HTML 导出
│       ├── knowledge.rs     # 增量索引、双向链接与全文搜索
│       ├── git.rs           # Git 历史、Diff 与快照
│       ├── export.rs        # Markdown 转 Typst 导出
│       └── workspace.rs     # 文件树、原子写盘与图片保存
├── sync-server/             # 独立 Rust 同步服务端与 /admin 管理页
└── ios/                     # 原生 SwiftUI iOS 客户端
```

### 本地开发与打包

```bash
# 安装依赖
npm install

# 运行测试
npm test
cd src-tauri && cargo test --lib && cd ..

# 启动开发模式
npm run tauri dev

# 打包客户端
npm run tauri build -- --bundles nsis   # Windows
npm run tauri build                     # macOS
```

---

## English

**Kerno** is a lightweight, local-first Markdown editor built with **Rust**, **Tauri v2**, **CodeMirror 6**, and **React** on desktop, paired with a native **SwiftUI** iOS client and a self-hostable **Kerno Sync** server.

### Features

- **Live Preview**: Renders headings, inline formatting, task checkboxes, GFM tables, KaTeX math, Mermaid diagrams, and images inline while keeping raw Markdown untouched when editing.
- **View Modes**: Switch between Preview, Split (with synchronized scrolling), and Source (`Ctrl+/` / `⌘/`), plus Focus Mode, Typewriter Mode, and font/size controls.
- **Theme Sync**: Light, Dark, and Follow System themes synced with Windows and macOS system appearance.
- **Knowledge Base & Search**: `[[wikilinks]]`, outgoing/backlinks panel, and an incremental in-memory full-text search index.
- **Built-in Git**: Branch/commit history, uncommitted & commit diffs, and one-click snapshots.
- **Export & Print**: Standalone HTML, Rust Markdown-to-Typst (`.typ` with math & image support), and full-document PDF printing.
- **Kerno Sync (Windows / macOS / iOS)**: Standalone Rust sync server (`sync-server/`) with a built-in `/admin` dashboard, AES-256-GCM E2EE, chunked uploads, binary assets, conflict copies, and a native SwiftUI iOS app (`ios/`).
- **Desktop Integration**: `.md` / `.markdown` / `.txt` file associations, single-instance tab opening, drag-and-drop, clipboard image paste into `assets/`, file watching, crash-recovery drafts, and OS Recycle Bin deletion.

### Development

```bash
npm install
npm test
cd src-tauri && cargo test --lib && cd ..

npm run tauri dev
npm run tauri build -- --bundles nsis   # Windows
npm run tauri build                     # macOS
```

### License

MIT
