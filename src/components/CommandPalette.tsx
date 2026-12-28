import { useEffect, useMemo, useState } from "react";
import {
  AlignCenter,
  Clock,
  Columns2,
  Download,
  Eye,
  FileCode2,
  FilePlus2,
  FileText,
  FileType2,
  Focus,
  FolderOpen,
  Link2,
  Monitor,
  Moon,
  PanelLeft,
  Printer,
  Save,
  Search,
  Sun,
  Type,
} from "lucide-react";
import { openDefaultAppsSettings } from "../lib/tauri";
import type {
  EditorMode,
  FileNode,
  FontFamilyPref,
  ThemePreference,
} from "../types";

export interface PaletteCommand {
  id: string;
  label: string;
  hint?: string;
  icon: React.ReactNode;
  run: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  isMac: boolean;
  onClose: () => void;
  fileTree: FileNode[];
  recentFiles: string[];
  onOpenFile: (path: string) => void;
  onNewFile: () => void;
  onSaveAs: () => void;
  onOpenFolder: () => void;
  onToggleSidebar: () => void;
  onToggleFocus: () => void;
  onToggleTypewriter: () => void;
  onChangeMode: (mode: EditorMode) => void;
  onChangeTheme: (pref: ThemePreference) => void;
  onChangeFontFamily: (font: FontFamilyPref) => void;
  onExportHtml: () => void;
  onExportTypst: (asPdf: boolean) => void;
  onPrintPdf: () => void;
}

function flattenFiles(nodes: FileNode[], out: FileNode[] = []): FileNode[] {
  for (const n of nodes) {
    if (n.is_dir) {
      flattenFiles(n.children, out);
    } else {
      out.push(n);
    }
  }
  return out;
}

export function CommandPalette({
  open,
  isMac,
  onClose,
  fileTree,
  recentFiles,
  onOpenFile,
  onNewFile,
  onSaveAs,
  onOpenFolder,
  onToggleSidebar,
  onToggleFocus,
  onToggleTypewriter,
  onChangeMode,
  onChangeTheme,
  onChangeFontFamily,
  onExportHtml,
  onExportTypst,
  onPrintPdf,
}: CommandPaletteProps) {
  const [query, setQuery] = useState("");
  const [selectedIndex, setSelectedIndex] = useState(0);

  useEffect(() => {
    if (open) {
      setQuery("");
      setSelectedIndex(0);
    }
  }, [open]);

  const items = useMemo<PaletteCommand[]>(() => {
    const actions: PaletteCommand[] = [
      {
        id: "theme-system",
        label: "主题：跟随系统",
        hint: "主题",
        icon: <Monitor size={15} />,
        run: () => onChangeTheme("system"),
      },
      {
        id: "theme-light",
        label: "主题：浅色模式",
        hint: "主题",
        icon: <Sun size={15} />,
        run: () => onChangeTheme("light"),
      },
      {
        id: "theme-dark",
        label: "主题：深色模式",
        hint: "主题",
        icon: <Moon size={15} />,
        run: () => onChangeTheme("dark"),
      },
      {
        id: "font-sans",
        label: "字体：现代无衬线 (Sans)",
        hint: "排版",
        icon: <Type size={15} />,
        run: () => onChangeFontFamily("sans"),
      },
      {
        id: "font-serif",
        label: "字体：书卷衬线 (Serif)",
        hint: "排版",
        icon: <Type size={15} />,
        run: () => onChangeFontFamily("serif"),
      },
      {
        id: "font-mono",
        label: "字体：等宽极客 (Mono)",
        hint: "排版",
        icon: <Type size={15} />,
        run: () => onChangeFontFamily("mono"),
      },
      {
        id: "mode-wysiwyg",
        label: "视图：所见即所得预览",
        hint: "视图",
        icon: <Eye size={15} />,
        run: () => onChangeMode("wysiwyg"),
      },
      {
        id: "mode-split",
        label: "视图：双栏分屏",
        hint: "视图",
        icon: <Columns2 size={15} />,
        run: () => onChangeMode("split"),
      },
      {
        id: "mode-source",
        label: "视图：纯源码模式",
        hint: "视图",
        icon: <FileCode2 size={15} />,
        run: () => onChangeMode("source"),
      },
      {
        id: "toggle-focus",
        label: "切换专注模式",
        hint: "专注",
        icon: <Focus size={15} />,
        run: onToggleFocus,
      },
      {
        id: "toggle-typewriter",
        label: "切换打字机居中模式",
        hint: "打字机",
        icon: <AlignCenter size={15} />,
        run: onToggleTypewriter,
      },
      {
        id: "toggle-sidebar",
        label: "切换侧边栏",
        hint: "布局",
        icon: <PanelLeft size={15} />,
        run: onToggleSidebar,
      },
      {
        id: "new-file",
        label: "新建文档",
        hint: "文件",
        icon: <FilePlus2 size={15} />,
        run: onNewFile,
      },
      {
        id: "save-as",
        label: "另存为…",
        hint: "文件",
        icon: <Save size={15} />,
        run: onSaveAs,
      },
      {
        id: "open-folder",
        label: "打开工作区文件夹",
        hint: "工作区",
        icon: <FolderOpen size={15} />,
        run: onOpenFolder,
      },
      {
        id: "export-html",
        label: "导出为独立 HTML",
        hint: "导出",
        icon: <Download size={15} />,
        run: onExportHtml,
      },
      {
        id: "export-typst",
        label: "导出为 Typst 排版源码 (.typ)",
        hint: "导出",
        icon: <FileType2 size={15} />,
        run: () => onExportTypst(false),
      },
      {
        id: "export-typst-pdf",
        label: "通过 Typst 编译导出 PDF",
        hint: "导出",
        icon: <FileType2 size={15} />,
        run: () => onExportTypst(true),
      },
      {
        id: "print-pdf",
        label: "打印 / 导出 PDF",
        hint: "导出",
        icon: <Printer size={15} />,
        run: onPrintPdf,
      },
      ...(!isMac
        ? [
            {
              id: "default-apps",
              label: "设为默认 Markdown 编辑器（打开系统默认应用设置）",
              hint: "系统",
              icon: <Link2 size={15} />,
              run: () => {
                openDefaultAppsSettings().catch(() => {});
              },
            },
          ]
        : []),
    ];

    const recentItems = recentFiles.slice(0, 6).map<PaletteCommand>((p) => ({
      id: `recent-${p}`,
      label: p.split(/[/\\]/).filter(Boolean).pop() || p,
      hint: "最近",
      icon: <Clock size={14} />,
      run: () => onOpenFile(p),
    }));

    const files = flattenFiles(fileTree).map<PaletteCommand>((f) => ({
      id: `file-${f.path}`,
      label: f.name,
      hint: "文件",
      icon: <FileText size={15} />,
      run: () => onOpenFile(f.path),
    }));

    const all = [...recentItems, ...files, ...actions];
    const q = query.trim().toLowerCase();
    if (!q) return all.slice(0, 16);
    return all
      .filter(
        (item) =>
          item.label.toLowerCase().includes(q) ||
          (item.hint && item.hint.toLowerCase().includes(q))
      )
      .slice(0, 16);
  }, [
    isMac,
    fileTree,
    recentFiles,
    query,
    onOpenFile,
    onNewFile,
    onSaveAs,
    onOpenFolder,
    onToggleSidebar,
    onToggleFocus,
    onToggleTypewriter,
    onChangeMode,
    onChangeTheme,
    onChangeFontFamily,
    onExportHtml,
    onExportTypst,
    onPrintPdf,
  ]);

  if (!open) return null;

  const execute = (item: PaletteCommand | undefined) => {
    if (!item) return;
    item.run();
    onClose();
  };

  return (
    <div className="kerno-palette-backdrop" onClick={onClose}>
      <div
        className="kerno-palette"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            onClose();
          } else if (e.key === "ArrowDown") {
            e.preventDefault();
            setSelectedIndex((i) => Math.min(i + 1, Math.max(0, items.length - 1)));
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            setSelectedIndex((i) => Math.max(i - 1, 0));
          } else if (e.key === "Enter") {
            e.preventDefault();
            execute(items[selectedIndex]);
          }
        }}
      >
        <div className="kerno-palette-input-row">
          <Search size={15} />
          <input
            autoFocus
            type="text"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelectedIndex(0);
            }}
            placeholder="搜索命令、最近文档或工作区文件…"
          />
        </div>
        <div className="kerno-palette-list">
          {items.length === 0 ? (
            <div className="kerno-empty-hint">未找到匹配项</div>
          ) : (
            items.map((item, idx) => (
              <button
                key={item.id}
                className={`kerno-palette-item ${idx === selectedIndex ? "is-selected" : ""}`}
                onMouseEnter={() => setSelectedIndex(idx)}
                onClick={() => execute(item)}
              >
                <span className="kerno-palette-item-left">
                  {item.icon}
                  <span>{item.label}</span>
                </span>
                {item.hint && <span className="kerno-palette-hint">{item.hint}</span>}
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
