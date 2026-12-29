import { useEffect, useRef, useState } from "react";
import {
  Check,
  Columns2,
  Command,
  Eye,
  FileCode2,
  Focus,
  FolderOpen,
  Maximize2,
  Minus,
  Monitor,
  Moon,
  PanelLeft,
  Plus,
  Save,
  Sun,
  X,
} from "lucide-react";
import {
  windowClose,
  windowMinimize,
  windowStartDragging,
  windowToggleMaximize,
} from "../lib/tauri";
import type { EditorMode, TabDoc, ThemePreference } from "../types";

interface TitleBarProps {
  isMac: boolean;
  sidebarOpen: boolean;
  onToggleSidebar: () => void;
  focusMode: boolean;
  onToggleFocus: () => void;
  onOpenPalette: () => void;
  tabs: TabDoc[];
  activeTabId: string;
  onSelectTab: (id: string) => void;
  onCloseTab: (id: string) => void;
  onNewTab: () => void;
  onOpenFile: () => void;
  onSaveFile: () => void;
  mode: EditorMode;
  onChangeMode: (mode: EditorMode) => void;
  themePref: ThemePreference;
  onChangeTheme: (pref: ThemePreference) => void;
}

export function TitleBar({
  isMac,
  sidebarOpen,
  onToggleSidebar,
  focusMode,
  onToggleFocus,
  onOpenPalette,
  tabs,
  activeTabId,
  onSelectTab,
  onCloseTab,
  onNewTab,
  onOpenFile,
  onSaveFile,
  mode,
  onChangeMode,
  themePref,
  onChangeTheme,
}: TitleBarProps) {
  const [themeMenuOpen, setThemeMenuOpen] = useState(false);
  const themeMenuRef = useRef<HTMLDivElement | null>(null);
  const modKey = isMac ? "⌘" : "Ctrl+";

  useEffect(() => {
    if (!themeMenuOpen) return;
    const onDocClick = (e: MouseEvent) => {
      if (!themeMenuRef.current?.contains(e.target as Node)) {
        setThemeMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", onDocClick);
    return () => window.removeEventListener("mousedown", onDocClick);
  }, [themeMenuOpen]);

  const handleDragMouseDown = (e: React.MouseEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement;
    if (target.closest("button, input, .kerno-tab, .kerno-theme-menu")) return;
    windowStartDragging();
  };

  return (
    <header
      className={`kerno-titlebar ${isMac ? "is-mac" : "is-win"}`}
      data-tauri-drag-region
      onMouseDown={handleDragMouseDown}
      onDoubleClick={(e) => {
        const target = e.target as HTMLElement;
        if (!target.closest("button, .kerno-tab, .kerno-theme-menu")) {
          windowToggleMaximize();
        }
      }}
    >
      {/* Left controls: macOS leaves space for native traffic lights */}
      <div className="kerno-titlebar-left">
        {!isMac && (
          <div className="kerno-brand" title="Kerno">
            <img src="/kerno-icon.svg" alt="Kerno" className="kerno-brand-icon" />
          </div>
        )}
        <button
          type="button"
          tabIndex={-1}
          className={`kerno-icon-btn ${sidebarOpen ? "is-active" : ""}`}
          onClick={onToggleSidebar}
          title={`切换侧边栏 (${modKey}\\)`}
        >
          <PanelLeft size={16} />
        </button>
        <button
          type="button"
          tabIndex={-1}
          className="kerno-icon-btn"
          onClick={onOpenFile}
          title={`打开文件 (${modKey}O)`}
        >
          <FolderOpen size={15} />
        </button>
        <button
          type="button"
          tabIndex={-1}
          className="kerno-icon-btn"
          onClick={onSaveFile}
          title={`保存 (${modKey}S)`}
        >
          <Save size={15} />
        </button>
      </div>

      {/* Center: minimalist document tabs */}
      <div
        className="kerno-tabs"
        data-tauri-drag-region
        onDoubleClick={(e) => {
          if (e.target === e.currentTarget) {
            e.stopPropagation();
            onNewTab();
          }
        }}
      >
        {tabs.map((tab) => {
          const isDirty = tab.content !== tab.savedContent;
          const isActive = tab.id === activeTabId;
          return (
            <div
              key={tab.id}
              className={`kerno-tab ${isActive ? "is-active" : ""}`}
              onClick={() => onSelectTab(tab.id)}
              onAuxClick={(e) => {
                if (e.button === 1 && tabs.length > 1) {
                  e.preventDefault();
                  onCloseTab(tab.id);
                }
              }}
              title={tab.path ?? tab.title}
            >
              <span className="kerno-tab-title">{tab.title}</span>
              {isDirty && <span className="kerno-tab-dirty" aria-label="未保存" />}
              {tabs.length > 1 && (
                <button
                  className="kerno-tab-close"
                  onClick={(e) => {
                    e.stopPropagation();
                    onCloseTab(tab.id);
                  }}
                  title="关闭标签页"
                >
                  <X size={12} />
                </button>
              )}
            </div>
          );
        })}
        <button
          className="kerno-icon-btn kerno-tab-add"
          onClick={onNewTab}
          title={`新建文档 (${modKey}N)`}
        >
          <Plus size={14} />
        </button>
      </div>

      {/* Right controls: Mode + Focus + Palette + Theme menu + Windows buttons */}
      <div className="kerno-titlebar-right">
        <div className="kerno-mode-group" role="group" aria-label="编辑模式">
          <button
            className={`kerno-mode-btn ${mode === "wysiwyg" ? "is-active" : ""}`}
            onClick={() => onChangeMode("wysiwyg")}
            title={`所见即所得 (${modKey}/)`}
          >
            <Eye size={14} />
            <span>预览</span>
          </button>
          <button
            className={`kerno-mode-btn ${mode === "split" ? "is-active" : ""}`}
            onClick={() => onChangeMode("split")}
            title="双栏分屏"
          >
            <Columns2 size={14} />
            <span>分屏</span>
          </button>
          <button
            className={`kerno-mode-btn ${mode === "source" ? "is-active" : ""}`}
            onClick={() => onChangeMode("source")}
            title="源码模式"
          >
            <FileCode2 size={14} />
            <span>源码</span>
          </button>
        </div>

        <button
          className={`kerno-icon-btn ${focusMode ? "is-active" : ""}`}
          onClick={onToggleFocus}
          title={`专注模式 (${modKey}Shift+F)`}
        >
          <Focus size={15} />
        </button>

        <button
          className="kerno-icon-btn"
          onClick={onOpenPalette}
          title={`命令面板 (${modKey}P)`}
        >
          <Command size={15} />
        </button>

        <div className="kerno-theme-wrap" ref={themeMenuRef}>
          <button
            className={`kerno-icon-btn kerno-theme-btn ${themeMenuOpen ? "is-active" : ""}`}
            onClick={() => setThemeMenuOpen((v) => !v)}
            title="切换主题"
          >
            {themePref === "light" && <Sun size={15} />}
            {themePref === "dark" && <Moon size={15} />}
            {themePref === "system" && <Monitor size={15} />}
          </button>

          {themeMenuOpen && (
            <div className="kerno-theme-menu">
              {(
                [
                  { id: "light", label: "浅色模式", icon: <Sun size={14} /> },
                  { id: "dark", label: "深色模式", icon: <Moon size={14} /> },
                  { id: "system", label: "跟随系统", icon: <Monitor size={14} /> },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  className={`kerno-theme-option ${themePref === opt.id ? "is-active" : ""}`}
                  onClick={() => {
                    onChangeTheme(opt.id);
                    setThemeMenuOpen(false);
                  }}
                >
                  <span className="kerno-theme-option-left">
                    {opt.icon}
                    <span>{opt.label}</span>
                  </span>
                  {themePref === opt.id && <Check size={13} />}
                </button>
              ))}
            </div>
          )}
        </div>

        {!isMac && (
          <div className="kerno-win-controls">
            <button
              className="kerno-win-btn"
              onClick={() => windowMinimize()}
              title="最小化"
            >
              <Minus size={14} />
            </button>
            <button
              className="kerno-win-btn"
              onClick={() => windowToggleMaximize()}
              title="最大化 / 还原"
            >
              <Maximize2 size={12} />
            </button>
            <button
              className="kerno-win-btn is-close"
              onClick={() => windowClose()}
              title="关闭"
            >
              <X size={14} />
            </button>
          </div>
        )}
      </div>
    </header>
  );
}
