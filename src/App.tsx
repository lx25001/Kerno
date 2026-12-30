import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import katex from "katex";
import { FileCheck2, X } from "lucide-react";
import { AlertModal, type AlertDialogState } from "./components/AlertModal";
import { CommandPalette } from "./components/CommandPalette";
import {
  MarkdownEditor,
  type FormatAction,
  type MarkdownEditorHandle,
} from "./components/MarkdownEditor";
import { PreviewPane } from "./components/PreviewPane";
import { Sidebar } from "./components/Sidebar";
import { StatusBar } from "./components/StatusBar";
import { SyncModal } from "./components/SyncModal";
import { TitleBar } from "./components/TitleBar";
import { useAutoSave } from "./hooks/useAutoSave";
import { useKeyboardShortcuts } from "./hooks/useKeyboardShortcuts";
import { useTheme } from "./hooks/useTheme";
import {
  formatKernoError,
  getKernoErrorLabel,
  parseKernoError,
} from "./lib/errors";
import {
  analyzeMarkdown,
  clearDrafts,
  closeDocument,
  confirmAction,
  createDocument,
  exportHtmlFile,
  exportTypstFile,
  getDocumentMtime,
  getPlatformInfo,
  getTrustedSession,
  isDefaultMarkdownApp,
  listWorkspace,
  loadDraftsReport,
  onFileChanged,
  onOpenFiles,
  onWindowCloseRequested,
  openDefaultAppsSettings,
  pickMarkdownFile,
  pickSavePath,
  pickWorkspaceFolder,
  readDocument,
  renderMarkdownHtml,
  resolveImageSrc,
  saveDrafts,
  setNativeWindowTitle,
  takePendingFiles,
  watchDirectory,
  writeDocument,
} from "./lib/tauri";
import type {
  DocStats,
  EditorMode,
  FileNode,
  FontFamilyPref,
  HeadingItem,
  TabDoc,
} from "./types";

const WELCOME_DOC = `# 欢迎使用 Kerno

**Kerno** 是一款由 **Rust + Tauri v2** 驱动的极简高性能 Markdown 编辑器，原生支持 **Windows** 与 **macOS**，并已配置 \`.md / .markdown / .txt\` 文件后缀关联。

---

## 核心能力

- [x] **无损所见即所得**：光标移出即刻渲染标题、表格、公式、Mermaid 与图片，移入自动展开源码
- [x] **深浅色与系统主题同步**：右上角主题菜单支持浅色 / 深色 / 跟随系统，实时同步操作系统配色
- [x] **知识库与 Git 历史**：支持 \`[[双向链接]]\`、多词相关性全文检索、Git 快照提交与 Diff 查看
- [x] **Typst 出版级导出**：一键导出独立 HTML、Typst 排版源码（\`.typ\`）或 PDF

## 表格实时渲染

| 特性 | Kerno (Rust) | 传统 Electron 编辑器 |
| :--- | :---: | ---: |
| 内存占用 | 极低 | 偏高 |
| 双向链接与 Git 历史 | 原生内置 | 依赖插件或无 |
| 源码零污染 | 100% 保持 | 偶发改写 |

## 数学公式与流程图

行内公式 $E = mc^2$ 与块级公式：

$$
\\int_{-\\infty}^{\\infty} e^{-x^2} \\, dx = \\sqrt{\\pi}
$$

\`\`\`mermaid
graph LR
  A[Rust 内核] --> B[pulldown-cmark & Typst 导出]
  A --> C[双向链接 & Git 历史]
  A --> D[极简 Live Preview 画布]
\`\`\`

> 试试按 \`Ctrl+P\`（macOS \`⌘P\`）打开命令面板，或切换「打字机居中」与「专注模式」。
`;

function extractFileName(filePath: string): string {
  return filePath.split(/[/\\]/).filter(Boolean).pop() || "未命名.md";
}

function normalizePathKey(filePath: string, isMac: boolean): string {
  const stripped = filePath.replace(/^\\\\\?\\/, "");
  return isMac ? stripped : stripped.replace(/\//g, "\\").toLowerCase();
}

function findFileByTarget(nodes: FileNode[], targetLower: string): string | null {
  for (const n of nodes) {
    if (n.is_dir) {
      const hit = findFileByTarget(n.children, targetLower);
      if (hit) return hit;
    } else {
      const nameLower = n.name.toLowerCase();
      const stemLower = nameLower.replace(/\.(md|markdown|txt)$/i, "");
      if (stemLower === targetLower || nameLower === targetLower) {
        return n.path;
      }
    }
  }
  return null;
}

export function App() {
  const [isMac, setIsMac] = useState(
    () => typeof navigator !== "undefined" && navigator.userAgent.toLowerCase().includes("mac")
  );
  const isMacRef = useRef(isMac);
  isMacRef.current = isMac;
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [sidebarWidth, setSidebarWidth] = useState(() => {
    const saved = Number(localStorage.getItem("kerno-sidebar-width"));
    return saved >= 180 && saved <= 420 ? saved : 256;
  });
  const [focusMode, setFocusMode] = useState(false);
  const [typewriterMode, setTypewriterMode] = useState(
    () => localStorage.getItem("kerno-typewriter") === "1"
  );
  const [fontSize, setFontSize] = useState(() => {
    const saved = Number(localStorage.getItem("kerno-font-size"));
    return saved >= 12 && saved <= 24 ? saved : 16;
  });
  const [fontFamily, setFontFamily] = useState<FontFamilyPref>(() => {
    const saved = localStorage.getItem("kerno-font-family");
    if (saved === "sans" || saved === "serif" || saved === "mono") return saved;
    return "sans";
  });
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [syncModalOpen, setSyncModalOpen] = useState(false);
  const [alertDialog, setAlertDialog] = useState<AlertDialogState | null>(null);
  const [mode, setMode] = useState<EditorMode>("wysiwyg");
  const [autoSave, setAutoSave] = useState(
    () => localStorage.getItem("kerno-autosave") !== "0"
  );
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [showDefaultBanner, setShowDefaultBanner] = useState(false);
  const [scrollRatio, setScrollRatio] = useState(0);
  const [activeLine, setActiveLine] = useState(1);
  const [printHtml, setPrintHtml] = useState<string | null>(null);
  const lastSelfWriteRef = useRef<Map<string, number>>(new Map());
  const lastKnownMtimeRef = useRef<Map<string, number>>(new Map());
  const reloadInFlightRef = useRef(false);
  const { themePref, setThemePref, resolvedTheme } = useTheme();

  const [tabs, setTabs] = useState<TabDoc[]>([
    {
      id: "welcome",
      title: "欢迎使用 Kerno.md",
      path: null,
      content: WELCOME_DOC,
      savedContent: WELCOME_DOC,
    },
  ]);
  const [activeTabId, setActiveTabId] = useState("welcome");
  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;

  const [recentFiles, setRecentFiles] = useState<string[]>(() => {
    try {
      const parsed = JSON.parse(localStorage.getItem("kerno-recent-files") || "[]");
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  });

  const [outline, setOutline] = useState<HeadingItem[]>([]);
  const [stats, setStats] = useState<DocStats>({
    words: 0,
    chars: 0,
    chars_no_space: 0,
    lines: 1,
    reading_minutes: 0,
  });

  const [workspaceRoot, setWorkspaceRoot] = useState<string | null>(() =>
    localStorage.getItem("kerno-workspace")
  );
  const [fileTree, setFileTree] = useState<FileNode[]>([]);

  const editorRef = useRef<MarkdownEditorHandle | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  const activeTab = useMemo(
    () => tabs.find((t) => t.id === activeTabId) ?? tabs[0],
    [tabs, activeTabId]
  );

  const showToast = useCallback((msg: string) => {
    setStatusMessage(msg);
    if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = window.setTimeout(() => setStatusMessage(null), 2600);
  }, []);

  const showErrorDialog = useCallback((err: unknown, title = "操作失败") => {
    const parsed = parseKernoError(err);
    const badge =
      parsed.code !== "UNKNOWN" ? getKernoErrorLabel(parsed.code) : undefined;
    setAlertDialog({
      title,
      badge,
      message: parsed.message,
      tone: "error",
    });
  }, []);

  const recordRecentFile = useCallback((filePath: string) => {
    setRecentFiles((prev) => {
      const next = [filePath, ...prev.filter((p) => p !== filePath)].slice(0, 12);
      localStorage.setItem("kerno-recent-files", JSON.stringify(next));
      return next;
    });
  }, []);

  // Persist user preferences
  useEffect(() => {
    localStorage.setItem("kerno-sidebar-width", String(sidebarWidth));
  }, [sidebarWidth]);

  useEffect(() => {
    localStorage.setItem("kerno-typewriter", typewriterMode ? "1" : "0");
  }, [typewriterMode]);

  useEffect(() => {
    localStorage.setItem("kerno-font-size", String(fontSize));
  }, [fontSize]);

  useEffect(() => {
    localStorage.setItem("kerno-font-family", fontFamily);
  }, [fontFamily]);

  useEffect(() => {
    localStorage.setItem("kerno-autosave", autoSave ? "1" : "0");
  }, [autoSave]);

  // Platform detection & Windows default .md association check
  useEffect(() => {
    getPlatformInfo().then((info) => {
      setIsMac(info.os === "macos");
    });

    const checkDefault = () => {
      if (localStorage.getItem("kerno-dismiss-default-banner") === "1") {
        setShowDefaultBanner(false);
        return;
      }
      isDefaultMarkdownApp().then((isDefault) => {
        setShowDefaultBanner(!isDefault);
      });
    };

    checkDefault();
    window.addEventListener("focus", checkDefault);
    return () => window.removeEventListener("focus", checkDefault);
  }, []);

  // Update native window title
  useEffect(() => {
    const dirty = activeTab.content !== activeTab.savedContent ? " *" : "";
    setNativeWindowTitle(`${activeTab.title}${dirty} — Kerno`);
  }, [activeTab.title, activeTab.content, activeTab.savedContent]);

  // Window close guard for unsaved tabs; clears crash drafts on clean exit
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    onWindowCloseRequested(async () => {
      const dirtyTabs = tabsRef.current.filter((t) => t.content !== t.savedContent);
      if (dirtyTabs.length === 0) {
        await clearDrafts().catch(() => {});
        return true;
      }
      const allow = await confirmAction(
        `当前有 ${dirtyTabs.length} 个未保存的文档，确定要放弃更改并关闭 Kerno 吗？`,
        "未保存的更改"
      );
      if (allow) {
        await clearDrafts().catch(() => {});
      }
      return allow;
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten?.();
  }, []);

  const loadFolder = useCallback(
    async (dir: string) => {
      try {
        const tree = await listWorkspace(dir);
        setWorkspaceRoot(dir);
        localStorage.setItem("kerno-workspace", dir);
        setFileTree(tree);
        watchDirectory(dir).catch(() => {});
      } catch {
        // Stored folder may no longer exist
      }
    },
    []
  );

  // Restore Rust-authorized workspace, open file tabs, and crash-recovery drafts on startup
  useEffect(() => {
    getTrustedSession().then((session) => {
      if (session.workspace_root) {
        loadFolder(session.workspace_root);
      }
      if (session.open_files.length > 0) {
        session.open_files.forEach((p) => openFileByPath(p));
      }
    });

    loadDraftsReport()
      .then(async (report) => {
        if (report.quarantined_corrupt_path) {
          showToast("检测到损坏的草稿文件，已自动隔离备份");
        }
        const drafts = report.drafts;
        if (drafts.length === 0) return;

        const hasDiskConflict = drafts.some((d) => d.disk_newer);
        const promptMsg = hasDiskConflict
          ? `检测到上次异常退出留下的 ${drafts.length} 份未保存草稿，且部分原文件在磁盘上已有更新。\n\n点击「确定」安全恢复（冲突草稿将作为未保存副本打开，不会直接覆盖磁盘文件）；点击「取消」放弃草稿。`
          : `检测到上次异常退出留下的 ${drafts.length} 份未保存草稿，是否立即恢复？`;

        const ok = await confirmAction(promptMsg, "恢复未保存草稿");
        if (!ok) {
          await clearDrafts().catch((err) => showToast(formatKernoError(err)));
          return;
        }
        setTabs((prev) => {
          const next = [...prev];
          for (const d of drafts) {
            if (d.disk_newer) {
              // Preserve disk file untouched; open conflicting draft as a separate unsaved copy
              next.push({
                id: `recovered-conflict-${d.id}-${Date.now()}`,
                title: `${d.title} (恢复草稿)`,
                path: null,
                content: d.content,
                savedContent: "",
              });
              continue;
            }
            const idx = d.path
              ? next.findIndex(
                  (t) =>
                    t.path &&
                    normalizePathKey(t.path, isMacRef.current) ===
                      normalizePathKey(d.path!, isMacRef.current)
                )
              : -1;
            if (idx >= 0) {
              next[idx] = { ...next[idx], content: d.content };
            } else {
              next.push({
                id: `recovered-${d.id}-${Date.now()}`,
                title: d.title,
                path: d.path,
                content: d.content,
                savedContent: "",
              });
            }
          }
          return next;
        });
        showToast(
          hasDiskConflict
            ? `已恢复 ${drafts.length} 份草稿（冲突项已作为独立副本打开）`
            : `已恢复 ${drafts.length} 份未保存草稿`
        );
      })
      .catch((err) => showErrorDialog(err, "草稿恢复失败"));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Periodic crash-recovery draft snapshot for all dirty tabs
  useEffect(() => {
    const dirty = tabs.filter((t) => t.content !== t.savedContent);
    const timer = window.setTimeout(() => {
      if (dirty.length === 0) {
        clearDrafts().catch(() => {});
        return;
      }
      const now = Date.now();
      saveDrafts(
        dirty.map((t) => ({
          id: t.id,
          title: t.title,
          path: t.path,
          content: t.content,
          updated_at_ms: now,
        }))
      ).catch(() => {});
    }, 1800);
    return () => window.clearTimeout(timer);
  }, [tabs]);

  // External file change listener via Rust notify
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    onFileChanged(async (changedPaths) => {
      if (disposed) return;
      if (workspaceRoot) {
        listWorkspace(workspaceRoot)
          .then((tree) => setFileTree(tree))
          .catch(() => {});
      }
      for (const changed of changedPaths) {
        const changedKey = normalizePathKey(changed, isMac);
        const lastSelf = lastSelfWriteRef.current.get(changedKey) ?? 0;
        if (Date.now() - lastSelf < 900) continue;

        const openTab = tabsRef.current.find(
          (t) => t.path && normalizePathKey(t.path, isMac) === changedKey
        );
        if (!openTab) continue;
        try {
          const fresh = await readDocument(changed);
          const mtime = await getDocumentMtime(changed);
          if (mtime !== null) {
            lastKnownMtimeRef.current.set(changedKey, mtime);
          }
          if (fresh === openTab.content) continue;
          if (openTab.content === openTab.savedContent) {
            setTabs((prev) =>
              prev.map((t) =>
                t.id === openTab.id
                  ? { ...t, content: fresh, savedContent: fresh }
                  : t
              )
            );
            showToast(`已同步外部变更: ${openTab.title}`);
          } else {
            const reload = await confirmAction(
              `文档「${openTab.title}」在外部被修改，且您当前有未保存更改。\n\n点击「确定」加载外部最新版本（放弃当前未保存内容）；点击「取消」保留当前编辑。`,
              "外部修改冲突"
            );
            if (reload) {
              setTabs((prev) =>
                prev.map((t) =>
                  t.id === openTab.id
                    ? { ...t, content: fresh, savedContent: fresh }
                    : t
                )
              );
              showToast(`已加载外部版本: ${openTab.title}`);
            }
          }
        } catch {
          // Ignore deleted/inaccessible file
        }
      }
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [workspaceRoot, isMac, showToast]);

  const reloadOpenTabsFromDisk = useCallback(
    async (options?: { promptOnDirty?: boolean; reason?: string }) => {
      if (reloadInFlightRef.current) return;
      reloadInFlightRef.current = true;
      try {
        const promptOnDirty = options?.promptOnDirty ?? true;
        const reason = options?.reason ?? "外部修改";
        const snapshot = tabsRef.current.filter((t) => Boolean(t.path));
        let reloadedCount = 0;

        for (const tab of snapshot) {
          if (!tab.path) continue;
          const key = normalizePathKey(tab.path, isMacRef.current);
          const lastSelf = lastSelfWriteRef.current.get(key) ?? 0;
          if (Date.now() - lastSelf < 900) continue;

          try {
            const fresh = await readDocument(tab.path);
            const mtime = await getDocumentMtime(tab.path);
            if (mtime !== null) {
              lastKnownMtimeRef.current.set(key, mtime);
            }
            const latest = tabsRef.current.find((t) => t.id === tab.id);
            if (!latest || fresh === latest.content) continue;

            if (latest.content === latest.savedContent) {
              setTabs((prev) =>
                prev.map((t) =>
                  t.id === latest.id
                    ? { ...t, content: fresh, savedContent: fresh }
                    : t
                )
              );
              reloadedCount += 1;
            } else if (promptOnDirty) {
              const reload = await confirmAction(
                `文档「${latest.title}」已因${reason}产生新内容，且您当前有未保存更改。\n\n点击「确定」加载磁盘最新版本（放弃当前未保存内容）；点击「取消」保留当前编辑。`,
                "文件更新冲突"
              );
              if (reload) {
                setTabs((prev) =>
                  prev.map((t) =>
                    t.id === latest.id
                      ? { ...t, content: fresh, savedContent: fresh }
                      : t
                  )
                );
                reloadedCount += 1;
              }
            }
          } catch {
            // Ignore deleted or temporarily inaccessible file
          }
        }

        if (reloadedCount > 0 && options?.reason) {
          showToast(`已刷新 ${reloadedCount} 个已打开文档`);
        }
      } finally {
        reloadInFlightRef.current = false;
      }
    },
    [showToast]
  );

  // Re-check open tabs when returning focus to the window (covers external edits outside watched folder)
  useEffect(() => {
    const onFocus = () => {
      void reloadOpenTabsFromDisk({ promptOnDirty: true });
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [reloadOpenTabsFromDisk]);

  // Lightweight mtime poll on active file so external AI/editor writes refresh live
  // even when Kerno stays focused and no workspace folder is open
  useEffect(() => {
    const activePath = activeTab.path;
    if (!activePath) return;
    let cancelled = false;
    const key = normalizePathKey(activePath, isMacRef.current);

    void getDocumentMtime(activePath).then((mtime) => {
      if (!cancelled && mtime !== null && !lastKnownMtimeRef.current.has(key)) {
        lastKnownMtimeRef.current.set(key, mtime);
      }
    });

    const timer = window.setInterval(async () => {
      if (cancelled || document.hidden || reloadInFlightRef.current) return;
      const lastSelf = lastSelfWriteRef.current.get(key) ?? 0;
      if (Date.now() - lastSelf < 900) return;

      const mtime = await getDocumentMtime(activePath);
      if (cancelled || mtime === null) return;
      const prev = lastKnownMtimeRef.current.get(key);
      if (prev === undefined) {
        lastKnownMtimeRef.current.set(key, mtime);
        return;
      }
      if (mtime !== prev) {
        lastKnownMtimeRef.current.set(key, mtime);
        await reloadOpenTabsFromDisk({ promptOnDirty: true, reason: "外部修改" });
      }
    }, 1500);

    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [activeTab.path, reloadOpenTabsFromDisk]);

  const openFileByPath = useCallback(
    async (filePath: string, jumpLine?: number) => {
      const targetKey = normalizePathKey(filePath, isMacRef.current);
      const existing = tabsRef.current.find(
        (t) => t.path && normalizePathKey(t.path, isMacRef.current) === targetKey
      );
      if (existing) {
        setActiveTabId(existing.id);
        if (existing.path && existing.content === existing.savedContent) {
          readDocument(existing.path)
            .then((fresh) => {
              if (fresh !== existing.content) {
                setTabs((prev) =>
                  prev.map((t) =>
                    t.id === existing.id && t.content === t.savedContent
                      ? { ...t, content: fresh, savedContent: fresh }
                      : t
                  )
                );
              }
            })
            .catch(() => {});
        }
        if (jumpLine) {
          window.setTimeout(() => editorRef.current?.scrollToLine(jumpLine), 40);
        }
        return;
      }
      try {
        const content = await readDocument(filePath);
        const newTab: TabDoc = {
          id: `file-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
          title: extractFileName(filePath),
          path: filePath,
          content,
          savedContent: content,
        };
        setTabs((prev) => {
          if (
            prev.length === 1 &&
            prev[0].id === "welcome" &&
            prev[0].content === prev[0].savedContent
          ) {
            return [newTab];
          }
          return [...prev, newTab];
        });
        setActiveTabId(newTab.id);
        recordRecentFile(filePath);
        if (jumpLine) {
          window.setTimeout(() => editorRef.current?.scrollToLine(jumpLine), 60);
        }
      } catch (err) {
        showErrorDialog(err, "无法打开文件");
      }
    },
    [recordRecentFile, showErrorDialog]
  );

  // Open [[wikilink]] (jump to existing note or create in workspace)
  const handleOpenWikiLink = useCallback(
    async (target: string) => {
      const hit = findFileByTarget(fileTree, target.toLowerCase());
      if (hit) {
        await openFileByPath(hit);
        return;
      }
      if (!workspaceRoot) {
        showToast(`未找到「${target}」，请先打开工作区文件夹`);
        return;
      }
      const ok = await confirmAction(
        `工作区中尚无「${target}.md」，是否立即创建并打开？`,
        "新建双链笔记"
      );
      if (!ok) return;
      try {
        const created = await createDocument(workspaceRoot, `${target}.md`);
        await loadFolder(workspaceRoot);
        await openFileByPath(created);
      } catch (err) {
        showErrorDialog(err, "创建双链笔记失败");
      }
    },
    [fileTree, workspaceRoot, openFileByPath, loadFolder, showToast, showErrorDialog]
  );

  // Handle OS file-association opens & drag-and-drop (authorized and emitted by Rust)
  useEffect(() => {
    let unlistenOpen: (() => void) | null = null;

    takePendingFiles().then((files) => {
      files.forEach((f) => openFileByPath(f));
    });

    onOpenFiles((files) => {
      files.forEach((f) => openFileByPath(f));
    }).then((fn) => {
      unlistenOpen = fn;
    });

    return () => {
      unlistenOpen?.();
    };
  }, [openFileByPath]);

  // Rust-powered outline & word stats analysis
  useEffect(() => {
    let active = true;
    const timer = window.setTimeout(() => {
      analyzeMarkdown(activeTab.content).then((res) => {
        if (active) {
          setOutline(res.outline);
          setStats(res.stats);
        }
      });
    }, 100);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [activeTab.content]);

  const normalizeKey = useCallback(
    (p: string) => normalizePathKey(p, isMacRef.current),
    []
  );

  const handleBeforeWrite = useCallback((normalizedKey: string) => {
    lastSelfWriteRef.current.set(normalizedKey, Date.now());
  }, []);

  const handleSavedSnapshot = useCallback((tabId: string, snapshot: string) => {
    setTabs((prev) =>
      prev.map((t) =>
        t.id === tabId && t.content === snapshot
          ? { ...t, savedContent: snapshot }
          : t
      )
    );
  }, []);

  const { activeSaveState, flushAutoSaveTab, retrySaveTab } = useAutoSave({
    autoSave,
    activeTab,
    normalizeKey,
    onBeforeWrite: handleBeforeWrite,
    onSavedSnapshot: handleSavedSnapshot,
    onErrorToast: showToast,
  });

  const handleSelectTab = useCallback(
    (nextTabId: string) => {
      if (nextTabId === activeTabId) return;
      const current = tabsRef.current.find((t) => t.id === activeTabId);
      flushAutoSaveTab(current);
      setActiveTabId(nextTabId);
    },
    [activeTabId, flushAutoSaveTab]
  );

  const handleSave = useCallback(
    async (forceSaveAs = false) => {
      let targetPath = forceSaveAs ? null : activeTab.path;
      if (!targetPath) {
        targetPath = await pickSavePath(activeTab.title, "md");
        if (!targetPath) return;
      }
      try {
        lastSelfWriteRef.current.set(normalizePathKey(targetPath, isMacRef.current), Date.now());
        await writeDocument(targetPath, activeTab.content);
        const newTitle = extractFileName(targetPath);
        setTabs((prev) =>
          prev.map((t) =>
            t.id === activeTab.id
              ? {
                  ...t,
                  path: targetPath,
                  title: newTitle,
                  savedContent: activeTab.content,
                }
              : t
          )
        );
        recordRecentFile(targetPath);
        showToast(forceSaveAs ? "已另存为" : "已保存");
      } catch (err) {
        showErrorDialog(err, "保存文件失败");
      }
    },
    [activeTab, recordRecentFile, showToast, showErrorDialog]
  );

  const handleNewTab = useCallback(() => {
    const id = `untitled-${Date.now()}`;
    const newTab: TabDoc = {
      id,
      title: "未命名.md",
      path: null,
      content: "",
      savedContent: "",
    };
    setTabs((prev) => [...prev, newTab]);
    setActiveTabId(id);
  }, []);

  const handleCloseTab = useCallback(
    async (id: string) => {
      const target = tabsRef.current.find((t) => t.id === id);
      if (!target || tabsRef.current.length <= 1) return;
      if (target.content !== target.savedContent) {
        const ok = await confirmAction(
          `文档「${target.title}」有未保存的更改，确定要关闭并放弃更改吗？`,
          "关闭未保存标签页"
        );
        if (!ok) return;
      }
      if (target.path) {
        closeDocument(target.path).catch(() => {});
      }
      setTabs((prev) => {
        if (prev.length <= 1) return prev;
        const idx = prev.findIndex((t) => t.id === id);
        const next = prev.filter((t) => t.id !== id);
        if (activeTabId === id) {
          const fallback = next[Math.max(0, idx - 1)] ?? next[0];
          setActiveTabId(fallback.id);
        }
        return next;
      });
    },
    [activeTabId]
  );

  const handleOpenFileDialog = useCallback(async () => {
    const selected = await pickMarkdownFile();
    if (selected) {
      await openFileByPath(selected);
    }
  }, [openFileByPath]);

  const handleOpenFolder = useCallback(async () => {
    const dir = await pickWorkspaceFolder();
    if (dir) {
      await loadFolder(dir);
    }
  }, [loadFolder]);

  const handleExportHtml = useCallback(async () => {
    const defaultName =
      activeTab.title.replace(/\.(md|markdown|txt)$/i, "") + ".html";
    const outPath = await pickSavePath(defaultName, "html");
    if (!outPath) return;
    try {
      await exportHtmlFile(
        outPath,
        activeTab.title,
        activeTab.content,
        resolvedTheme === "dark"
      );
      showToast("已导出 HTML");
    } catch (err) {
      showErrorDialog(err, "导出 HTML 失败");
    }
  }, [activeTab, resolvedTheme, showToast, showErrorDialog]);

  const handleExportTypst = useCallback(
    async (asPdf = false) => {
      const ext = asPdf ? "pdf" : "typ";
      const defaultName =
        activeTab.title.replace(/\.(md|markdown|txt)$/i, "") + `.${ext}`;
      const outPath = await pickSavePath(defaultName, ext);
      if (!outPath) return;
      try {
        const msg = await exportTypstFile(
          outPath,
          activeTab.title,
          activeTab.content,
          activeTab.path
        );
        showToast(msg);
      } catch (err) {
        showErrorDialog(err, "导出 Typst 失败");
      }
    },
    [activeTab, showToast, showErrorDialog]
  );

  const handlePrintPdf = useCallback(async () => {
    try {
      const rawHtml = await renderMarkdownHtml(activeTab.content);
      const doc = new DOMParser().parseFromString(rawHtml, "text/html");
      doc.querySelectorAll<HTMLImageElement>("img[src]").forEach((img) => {
        const src = img.getAttribute("src");
        if (src) img.src = resolveImageSrc(src, activeTab.path);
      });

      // Render Mermaid blocks in strict mode for print PDF
      const mermaidBlocks = doc.querySelectorAll<HTMLElement>("pre > code.language-mermaid");
      if (mermaidBlocks.length > 0) {
        const { default: mermaid } = await import("mermaid");
        mermaid.initialize({
          startOnLoad: false,
          theme: "neutral",
          securityLevel: "strict",
        });
        for (const codeEl of Array.from(mermaidBlocks)) {
          const pre = codeEl.parentElement;
          if (!pre) continue;
          const id = `kerno-print-mmd-${Math.random().toString(36).slice(2, 9)}`;
          try {
            const { svg } = await mermaid.render(id, codeEl.textContent || "");
            const wrapper = doc.createElement("div");
            wrapper.className = "kerno-cm-mermaid";
            wrapper.innerHTML = svg;
            pre.replaceWith(wrapper);
          } catch {
            // Keep source block if invalid
          }
        }
      }

      // Render KaTeX math ($...$ and $$...$$) for print PDF
      const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT);
      const textNodes: Text[] = [];
      let cur = walker.nextNode();
      while (cur) {
        const tag = cur.parentElement?.tagName;
        if (tag !== "CODE" && tag !== "PRE" && cur.nodeValue?.includes("$")) {
          textNodes.push(cur as Text);
        }
        cur = walker.nextNode();
      }
      for (const node of textNodes) {
        const text = node.nodeValue || "";
        const re = /(\$\$[\s\S]+?\$\$|(?<!\$)\$(?!\$)[^$\n]+?(?<!\$)\$(?!\$))/g;
        if (!re.test(text)) continue;
        re.lastIndex = 0;
        const frag = doc.createDocumentFragment();
        let lastIdx = 0;
        let m: RegExpExecArray | null;
        while ((m = re.exec(text)) !== null) {
          if (m.index > lastIdx) {
            frag.appendChild(doc.createTextNode(text.slice(lastIdx, m.index)));
          }
          const raw = m[0];
          const isBlock = raw.startsWith("$$");
          const formula = isBlock ? raw.slice(2, -2).trim() : raw.slice(1, -1).trim();
          const span = doc.createElement(isBlock ? "div" : "span");
          span.className = isBlock ? "kerno-cm-math-block" : "kerno-cm-math-inline";
          try {
            katex.render(formula, span, { displayMode: isBlock, throwOnError: false });
          } catch {
            span.textContent = raw;
          }
          frag.appendChild(span);
          lastIdx = re.lastIndex;
        }
        if (lastIdx < text.length) {
          frag.appendChild(doc.createTextNode(text.slice(lastIdx)));
        }
        node.replaceWith(frag);
      }

      setPrintHtml(doc.body.innerHTML);
      window.setTimeout(() => {
        window.print();
        window.setTimeout(() => setPrintHtml(null), 500);
      }, 100);
    } catch {
      window.print();
    }
  }, [activeTab.content, activeTab.path]);

  const handleCycleMode = useCallback(() => {
    setMode((prev) =>
      prev === "wysiwyg" ? "split" : prev === "split" ? "source" : "wysiwyg"
    );
  }, []);

  const handleStartResize = useCallback(
    (e: React.MouseEvent) => {
      e.preventDefault();
      const startX = e.clientX;
      const startW = sidebarWidth;
      const onMove = (ev: MouseEvent) => {
        const next = Math.max(180, Math.min(420, startW + (ev.clientX - startX)));
        setSidebarWidth(next);
      };
      const onUp = () => {
        window.removeEventListener("mousemove", onMove);
        window.removeEventListener("mouseup", onUp);
      };
      window.addEventListener("mousemove", onMove);
      window.addEventListener("mouseup", onUp);
    },
    [sidebarWidth]
  );

  useKeyboardShortcuts({
    isMac,
    activeTabId,
    canCloseTab: () => tabsRef.current.length > 1,
    onSave: handleSave,
    onOpenFile: handleOpenFileDialog,
    onNewTab: handleNewTab,
    onCloseTab: handleCloseTab,
    onTogglePalette: () => setPaletteOpen((v) => !v),
    onToggleFocus: () => setFocusMode((v) => !v),
    onToggleSidebar: () => setSidebarOpen((v) => !v),
    onCycleMode: handleCycleMode,
    onZoomIn: () => setFontSize((s) => Math.min(24, s + 1)),
    onZoomOut: () => setFontSize((s) => Math.max(12, s - 1)),
    onZoomReset: () => setFontSize(16),
  });

  const handleDocChange = useCallback(
    (nextValue: string) => {
      setTabs((prev) =>
        prev.map((t) => (t.id === activeTab.id ? { ...t, content: nextValue } : t))
      );
    },
    [activeTab.id]
  );

  const handleFormat = useCallback((action: FormatAction) => {
    editorRef.current?.applyFormat(action);
  }, []);

  const handleFileRenamed = useCallback((oldPath: string, newPath: string) => {
    const mac = isMacRef.current;
    const oldKey = normalizePathKey(oldPath, mac);
    const sep = mac ? "/" : "\\";
    const oldPrefix = oldKey.endsWith(sep) ? oldKey : `${oldKey}${sep}`;
    setTabs((prev) =>
      prev.map((t) => {
        if (!t.path) return t;
        const tabKey = normalizePathKey(t.path, mac);
        if (tabKey === oldKey) {
          return { ...t, path: newPath, title: extractFileName(newPath) };
        }
        if (tabKey.startsWith(oldPrefix)) {
          const relSuffix = t.path.slice(oldPath.length);
          const updatedPath = `${newPath}${relSuffix}`;
          return { ...t, path: updatedPath, title: extractFileName(updatedPath) };
        }
        return t;
      })
    );
  }, []);

  const handleFileDeleted = useCallback(
    (path: string) => {
      const mac = isMacRef.current;
      const delKey = normalizePathKey(path, mac);
      const sep = mac ? "/" : "\\";
      const delPrefix = delKey.endsWith(sep) ? delKey : `${delKey}${sep}`;
      const affectedIds = new Set(
        tabsRef.current
          .filter((t) => {
            if (!t.path) return false;
            const tabKey = normalizePathKey(t.path, mac);
            return tabKey === delKey || tabKey.startsWith(delPrefix);
          })
          .map((t) => t.id)
      );
      if (affectedIds.size === 0) return;

      setTabs((prev) => {
        const next = prev.filter((t) => !affectedIds.has(t.id));
        if (next.length === 0) {
          const fallbackTab: TabDoc = {
            id: `untitled-${Date.now()}`,
            title: "未命名.md",
            path: null,
            content: "",
            savedContent: "",
          };
          setActiveTabId(fallbackTab.id);
          return [fallbackTab];
        }
        if (affectedIds.has(activeTabId)) {
          setActiveTabId(next[0].id);
        }
        return next;
      });
    },
    [activeTabId]
  );

  const openDocIds = useMemo(() => tabs.map((t) => t.id), [tabs]);

  return (
    <div className="kerno-app">
      <TitleBar
        isMac={isMac}
        sidebarOpen={sidebarOpen}
        onToggleSidebar={() => setSidebarOpen((v) => !v)}
        focusMode={focusMode}
        onToggleFocus={() => setFocusMode((v) => !v)}
        onOpenPalette={() => setPaletteOpen(true)}
        tabs={tabs}
        activeTabId={activeTab.id}
        onSelectTab={handleSelectTab}
        onCloseTab={handleCloseTab}
        onNewTab={handleNewTab}
        onOpenFile={handleOpenFileDialog}
        onSaveFile={() => handleSave(false)}
        mode={mode}
        onChangeMode={setMode}
        themePref={themePref}
        onChangeTheme={setThemePref}
      />

      {showDefaultBanner && (
        <div className="kerno-default-banner" role="status">
          <span className="kerno-default-banner-text">
            <FileCheck2 size={14} />
            <span>Kerno 尚未设为 .md 默认编辑器，点击右侧可在系统设置中一键设为默认。</span>
          </span>
          <div className="kerno-default-banner-actions">
            <button
              className="kerno-banner-primary"
              onClick={() => openDefaultAppsSettings().catch(() => {})}
            >
              设为默认
            </button>
            <button
              className="kerno-banner-link"
              onClick={() => {
                localStorage.setItem("kerno-dismiss-default-banner", "1");
                setShowDefaultBanner(false);
              }}
            >
              不再提示
            </button>
            <button
              className="kerno-icon-btn"
              onClick={() => setShowDefaultBanner(false)}
              title="暂时关闭"
            >
              <X size={13} />
            </button>
          </div>
        </div>
      )}

      <div className="kerno-body">
        <Sidebar
          open={sidebarOpen}
          width={sidebarWidth}
          outline={outline}
          activeLine={activeLine}
          onJumpToLine={(line) => editorRef.current?.scrollToLine(line)}
          workspaceRoot={workspaceRoot}
          fileTree={fileTree}
          activeFilePath={activeTab.path}
          activeContent={activeTab.content}
          onOpenFolder={handleOpenFolder}
          onRefreshFolder={() => workspaceRoot && loadFolder(workspaceRoot)}
          onSelectFile={(path, line) => openFileByPath(path, line)}
          onOpenWikiLink={handleOpenWikiLink}
          onFileRenamed={handleFileRenamed}
          onFileDeleted={handleFileDeleted}
          onNotify={showToast}
        />
        {sidebarOpen && (
          <div
            className="kerno-sidebar-resizer"
            onMouseDown={handleStartResize}
            title="拖动调节侧边栏宽度"
          />
        )}

        <main className={`kerno-main ${mode === "split" ? "is-split" : ""}`}>
          <MarkdownEditor
            ref={editorRef}
            docId={activeTab.id}
            openDocIds={openDocIds}
            docPath={activeTab.path}
            value={activeTab.content}
            mode={mode}
            theme={resolvedTheme}
            focusMode={focusMode}
            typewriterMode={typewriterMode}
            fontSize={fontSize}
            fontFamily={fontFamily}
            onChange={handleDocChange}
            onScrollRatio={mode === "split" ? setScrollRatio : undefined}
            onActiveLineChange={setActiveLine}
            onOpenWikiLink={handleOpenWikiLink}
            onNotify={showToast}
          />
          {mode === "split" && (
            <PreviewPane
              content={activeTab.content}
              docPath={activeTab.path}
              theme={resolvedTheme}
              scrollRatio={scrollRatio}
            />
          )}
        </main>
      </div>

      {printHtml !== null && (
        <article
          className="kerno-print-only kerno-preview-content"
          dangerouslySetInnerHTML={{ __html: printHtml }}
        />
      )}

      <StatusBar
        stats={stats}
        autoSave={autoSave}
        onToggleAutoSave={() => setAutoSave((v) => !v)}
        saveStatus={activeSaveState.status}
        saveError={activeSaveState.errorMessage}
        onRetrySave={() => void retrySaveTab(activeTab)}
        typewriterMode={typewriterMode}
        onToggleTypewriter={() => setTypewriterMode((v) => !v)}
        fontSize={fontSize}
        onResetZoom={() => setFontSize(16)}
        onFormat={handleFormat}
        onExportHtml={handleExportHtml}
        onExportTypst={() => handleExportTypst(false)}
        onPrintPdf={handlePrintPdf}
        onOpenSync={() => setSyncModalOpen(true)}
        statusMessage={statusMessage}
      />

      <AlertModal dialog={alertDialog} onClose={() => setAlertDialog(null)} />

      <SyncModal
        open={syncModalOpen}
        workspaceRoot={workspaceRoot}
        onClose={() => setSyncModalOpen(false)}
        onSyncCompleted={() => {
          if (workspaceRoot) {
            void loadFolder(workspaceRoot);
          }
          void reloadOpenTabsFromDisk({ promptOnDirty: true, reason: "Kerno Sync 同步" });
        }}
        onNotify={showToast}
      />

      <CommandPalette
        open={paletteOpen}
        isMac={isMac}
        onClose={() => setPaletteOpen(false)}
        fileTree={fileTree}
        recentFiles={recentFiles}
        onOpenFile={(p) => openFileByPath(p)}
        onNewFile={handleNewTab}
        onSaveAs={() => handleSave(true)}
        onOpenFolder={handleOpenFolder}
        onToggleSidebar={() => setSidebarOpen((v) => !v)}
        onToggleFocus={() => setFocusMode((v) => !v)}
        onToggleTypewriter={() => setTypewriterMode((v) => !v)}
        onChangeMode={setMode}
        onChangeTheme={setThemePref}
        onChangeFontFamily={setFontFamily}
        onExportHtml={handleExportHtml}
        onExportTypst={handleExportTypst}
        onPrintPdf={handlePrintPdf}
      />
    </div>
  );
}

export default App;
