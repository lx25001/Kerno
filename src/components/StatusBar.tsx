import {
  AlignCenter,
  Bold,
  CheckSquare,
  Cloud,
  Code,
  Download,
  FileType2,
  Heading2,
  Italic,
  Link,
  List,
  Printer,
  Quote,
  Sigma,
  Table,
} from "lucide-react";
import type { SaveStatusKind } from "../hooks/useAutoSave";
import type { DocStats } from "../types";
import type { FormatAction } from "./MarkdownEditor";

interface StatusBarProps {
  stats: DocStats;
  autoSave: boolean;
  onToggleAutoSave: () => void;
  saveStatus?: SaveStatusKind;
  saveError?: string | null;
  onRetrySave?: () => void;
  typewriterMode: boolean;
  onToggleTypewriter: () => void;
  fontSize: number;
  onResetZoom: () => void;
  onFormat: (action: FormatAction) => void;
  onExportHtml: () => void;
  onExportTypst: () => void;
  onPrintPdf: () => void;
  onOpenSync?: () => void;
  statusMessage: string | null;
}

export function StatusBar({
  stats,
  autoSave,
  onToggleAutoSave,
  saveStatus = "idle",
  saveError = null,
  onRetrySave,
  typewriterMode,
  onToggleTypewriter,
  fontSize,
  onResetZoom,
  onFormat,
  onExportHtml,
  onExportTypst,
  onPrintPdf,
  onOpenSync,
  statusMessage,
}: StatusBarProps) {
  return (
    <footer className="kerno-statusbar">
      <div className="kerno-statusbar-left">
        <button className="kerno-mini-btn" onClick={() => onFormat("h2")} title="二级标题">
          <Heading2 size={13} />
        </button>
        <button className="kerno-mini-btn" onClick={() => onFormat("bold")} title="粗体">
          <Bold size={13} />
        </button>
        <button className="kerno-mini-btn" onClick={() => onFormat("italic")} title="斜体">
          <Italic size={13} />
        </button>
        <button className="kerno-mini-btn" onClick={() => onFormat("code")} title="行内代码">
          <Code size={13} />
        </button>
        <button className="kerno-mini-btn" onClick={() => onFormat("quote")} title="引用">
          <Quote size={13} />
        </button>
        <button className="kerno-mini-btn" onClick={() => onFormat("ul")} title="列表">
          <List size={13} />
        </button>
        <button className="kerno-mini-btn" onClick={() => onFormat("task")} title="任务项">
          <CheckSquare size={13} />
        </button>
        <button className="kerno-mini-btn" onClick={() => onFormat("table")} title="插入表格">
          <Table size={13} />
        </button>
        <button className="kerno-mini-btn" onClick={() => onFormat("math")} title="插入公式">
          <Sigma size={13} />
        </button>
        <button className="kerno-mini-btn" onClick={() => onFormat("link")} title="插入链接">
          <Link size={13} />
        </button>
      </div>

      <div className="kerno-statusbar-right">
        {statusMessage && <span className="kerno-status-toast">{statusMessage}</span>}

        {saveStatus === "saving" && (
          <span className="kerno-status-pill" aria-live="polite">
            保存中…
          </span>
        )}
        {saveStatus === "error" && (
          <button
            className="kerno-status-pill is-active"
            onClick={onRetrySave}
            title={saveError ?? "保存失败，点击重试"}
          >
            保存失败 · 点击重试
          </button>
        )}

        <button
          className={`kerno-status-pill ${typewriterMode ? "is-active" : ""}`}
          onClick={onToggleTypewriter}
          title="打字机居中模式"
        >
          <AlignCenter size={12} />
          <span>打字机</span>
        </button>

        <button
          className={`kerno-status-pill ${autoSave ? "is-active" : ""}`}
          onClick={onToggleAutoSave}
          title="切换自动保存"
        >
          自动保存: {autoSave ? "开" : "关"}
        </button>

        <button className="kerno-status-pill" onClick={onExportHtml} title="导出独立 HTML">
          <Download size={12} />
          <span>HTML</span>
        </button>

        <button className="kerno-status-pill" onClick={onExportTypst} title="导出 Typst (.typ / .pdf)">
          <FileType2 size={12} />
          <span>Typst</span>
        </button>

        <button className="kerno-status-pill" onClick={onPrintPdf} title="打印 / 导出 PDF">
          <Printer size={12} />
          <span>PDF</span>
        </button>

        {onOpenSync && (
          <button className="kerno-status-pill" onClick={onOpenSync} title="Kerno Sync 跨设备同步">
            <Cloud size={12} />
            <span>同步</span>
          </button>
        )}

        <span className="kerno-stat-sep" />
        <button
          className="kerno-status-pill"
          onClick={onResetZoom}
          title="点击重置字号 (Ctrl+0)"
        >
          {fontSize}px
        </button>
        <span className="kerno-stat-item">{stats.words} 字</span>
        <span className="kerno-stat-item">{stats.lines} 行</span>
        <span className="kerno-stat-item">约 {stats.reading_minutes} 分钟</span>
      </div>
    </footer>
  );
}
