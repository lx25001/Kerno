# Kerno 架构说明（v0.2.0）

## 1. 总体架构

Kerno 采用 **Rust + Tauri v2 后端** 与 **React 18 + TypeScript + CodeMirror 6 前端** 分离架构：

```text
React UI (src/)
├── App.tsx                  # 顶层布局与页面协调
├── hooks/                   # 独立业务 Hook
│   ├── useTheme.ts          # 深浅色 / 系统主题实时同步
│   ├── useAutoSave.ts       # 防抖、revision 乱序保护、失败重试与保存状态
│   └── useKeyboardShortcuts.ts # 跨平台全局快捷键
├── components/              # 纯 UI 与交互组件
│   ├── MarkdownEditor.tsx   # 单例 CodeMirror 6 视图 + 多标签页状态缓存与清理
│   ├── PreviewPane.tsx      # 分屏实时预览（KaTeX / Mermaid 取消守卫）
│   ├── Sidebar.tsx          # 大纲 / 工作区文件树 / 搜索 / 双链 / Git 面板
│   ├── TitleBar.tsx         # 原生窗口标题栏与标签页
│   ├── StatusBar.tsx        # 快捷格式栏、保存状态与字数统计
│   └── CommandPalette.tsx   # 命令与快速文件面板
└── lib/
    ├── tauri.ts             # 统一 IPC 调用与浏览器回退层
    ├── livePreview.ts       # CodeMirror 6 实时预览引擎（跳过代码块）
    └── errors.ts            # 后端结构化错误码解析与用户友好提示

Rust Core (src-tauri/src/)
├── lib.rs                   # Tauri Builder、状态注册与窗口生命周期（~140 行）
├── error.rs                 # 统一结构化错误类型 KernoError ([CODE] 前缀)
├── commands/                # 薄 IPC 命令层（仅做参数校验与服务调度）
│   ├── system.rs            # 平台、主题、文件对话框授权、外链打开
│   ├── document.rs          # 文档读写、创建/重命名/删除、草稿、Markdown 分析
│   ├── workspace.rs         # 工作区文件树、监听、全文检索、双链分析
│   ├── git.rs               # Git 历史、Diff、快照（异步 + 超时）
│   └── export.rs            # HTML / Typst / PDF 导出（异步 + 超时）
├── services/
│   └── watcher.rs           # 基于 notify 的 350ms 防抖合批文件监听
├── security.rs              # 集中式路径授权守卫 AuthorizedPaths & URL 白名单
├── workspace.rs             # 安全文件树、O_NOFOLLOW 读取、并发锁原子写盘
├── drafts.rs                # v2 草稿持久化（SHA-256 校验、损坏隔离、冲突检测）
├── knowledge.rs             # 增量内存 KnowledgeIndex（mtime 追踪）、双链与重命名同步
├── markdown.rs              # pulldown-cmark 解析、字数统计与 ammonia HTML 净化
├── export.rs                # Markdown → Typst / PDF 转译引擎
└── git.rs                   # 参数校验与输出限额的 Git 子进程封装
```

## 2. 核心数据流与可靠性保障

1. **权限授权流**：所有文件/目录选择均由 Rust 原生对话框、CLI 参数、拖拽或 macOS `RunEvent::Opened` 进入 `AuthorizedPaths`，经规范化后原子持久化到 `$APPLOCALDATA/kerno/session.json`。
2. **原子保存流**：前端 `useAutoSave` 通过单标签页递增 revision 防止异步乱序；后端 `write_text_file` 经同路径互斥锁 → 同目录临时文件（Unix `O_NOFOLLOW` + 权限继承）→ `sync_all()` → 原子替换（Windows `MoveFileExW` / Unix `rename` + 父目录 `sync_all()`）。
3. **草稿恢复流**：未保存标签页定期写入 v2 `drafts.json`（含 SHA-256 校验和与磁盘 `file_mtime_ms`）。重启加载时校验完整性（损坏自动隔离为 `drafts.corrupt.<ts>.json`），若磁盘原文件较草稿更新，则以独立未保存副本打开草稿，避免覆盖磁盘最新内容。
4. **知识库增量索引**：`KnowledgeIndex` 按文件 `mtime_ms` 增量更新，未修改文档无需重复磁盘读取；写盘、重命名、删除操作自动触发单文件失效或重建。
