import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { confirm } from "@tauri-apps/plugin-dialog";
import type {
  AnalysisResult,
  DocLinks,
  FileNode,
  GitStatusInfo,
  PlatformInfo,
  ResolvedTheme,
  SearchMatch,
  ThemePreference,
} from "../types";

export function isTauriEnv(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function confirmAction(
  message: string,
  title = "Kerno"
): Promise<boolean> {
  if (!isTauriEnv()) {
    return window.confirm(message);
  }
  return confirm(message, { title, kind: "warning" });
}

export interface TrustedSession {
  workspace_root: string | null;
  open_files: string[];
}

export async function getTrustedSession(): Promise<TrustedSession> {
  if (!isTauriEnv()) {
    return { workspace_root: null, open_files: [] };
  }
  try {
    return await invoke<TrustedSession>("get_trusted_session");
  } catch {
    return { workspace_root: null, open_files: [] };
  }
}

export async function getPlatformInfo(): Promise<PlatformInfo> {
  if (!isTauriEnv()) {
    const ua = navigator.userAgent.toLowerCase();
    return {
      os: ua.includes("mac") ? "macos" : ua.includes("win") ? "windows" : "linux",
      version: "0.1.0",
    };
  }
  return invoke<PlatformInfo>("get_platform_info");
}

export async function getSystemTheme(): Promise<ResolvedTheme> {
  if (!isTauriEnv()) {
    return window.matchMedia("(prefers-color-scheme: dark)").matches
      ? "dark"
      : "light";
  }
  try {
    const t = await invoke<string>("get_system_theme");
    return t === "dark" ? "dark" : "light";
  } catch {
    return window.matchMedia("(prefers-color-scheme: dark)").matches
      ? "dark"
      : "light";
  }
}

export async function setWindowTheme(mode: ThemePreference): Promise<ResolvedTheme> {
  if (!isTauriEnv()) {
    if (mode === "light" || mode === "dark") return mode;
    return window.matchMedia("(prefers-color-scheme: dark)").matches
      ? "dark"
      : "light";
  }
  try {
    const osTheme = await invoke<string>("set_window_theme", { mode });
    return osTheme === "dark" ? "dark" : "light";
  } catch {
    return getSystemTheme();
  }
}

export async function onSystemThemeChanged(
  handler: (theme: ResolvedTheme) => void
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<string>("kerno://system-theme-changed", (event) => {
    handler(event.payload === "dark" ? "dark" : "light");
  });
}

export async function isDefaultMarkdownApp(): Promise<boolean> {
  if (!isTauriEnv()) return true;
  try {
    return await invoke<boolean>("is_default_markdown_app");
  } catch {
    return true;
  }
}

export async function openDefaultAppsSettings(): Promise<void> {
  if (!isTauriEnv()) return;
  return invoke<void>("open_default_apps_settings");
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!isTauriEnv()) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  return invoke<void>("open_external_url", { url });
}

export async function watchDirectory(root: string): Promise<void> {
  if (!isTauriEnv()) return;
  return invoke<void>("watch_directory", { root });
}

export async function onFileChanged(
  handler: (paths: string[]) => void
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<string[]>("kerno://file-changed", (event) => {
    handler(event.payload);
  });
}

export async function onFileDrop(
  handler: (paths: string[]) => void
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  try {
    return await getCurrentWindow().onDragDropEvent((event) => {
      if (event.payload.type === "drop" && event.payload.paths.length > 0) {
        handler(event.payload.paths);
      }
    });
  } catch {
    return () => {};
  }
}

export async function onWindowCloseRequested(
  handler: () => Promise<boolean>
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return getCurrentWindow().onCloseRequested(async (event) => {
    const allowClose = await handler();
    if (!allowClose) {
      event.preventDefault();
    }
  });
}

export interface DraftEntry {
  id: string;
  title: string;
  path: string | null;
  content: string;
  updated_at_ms: number;
  file_mtime_ms?: number | null;
  disk_newer?: boolean;
}

export interface DraftLoadReport {
  drafts: DraftEntry[];
  quarantined_corrupt_path: string | null;
}

export async function saveDrafts(drafts: DraftEntry[]): Promise<void> {
  if (!isTauriEnv()) return;
  return invoke<void>("save_drafts", { drafts });
}

export async function loadDrafts(): Promise<DraftEntry[]> {
  if (!isTauriEnv()) return [];
  try {
    return await invoke<DraftEntry[]>("load_drafts");
  } catch {
    return [];
  }
}

export async function loadDraftsReport(): Promise<DraftLoadReport> {
  if (!isTauriEnv()) {
    return { drafts: [], quarantined_corrupt_path: null };
  }
  return invoke<DraftLoadReport>("load_drafts_report");
}

export async function clearDrafts(): Promise<void> {
  if (!isTauriEnv()) return;
  return invoke<void>("clear_drafts");
}

export async function takePendingFiles(): Promise<string[]> {
  if (!isTauriEnv()) return [];
  return invoke<string[]>("take_pending_files");
}

export async function onOpenFiles(
  handler: (files: string[]) => void
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<string[]>("kerno://open-files", (event) => {
    handler(event.payload);
  });
}

export async function readDocument(path: string): Promise<string> {
  if (!isTauriEnv()) return "";
  return invoke<string>("read_document", { path });
}

export async function getDocumentMtime(path: string): Promise<number | null> {
  if (!isTauriEnv()) return null;
  try {
    return await invoke<number | null>("get_document_mtime", { path });
  } catch {
    return null;
  }
}

export async function writeDocument(path: string, content: string): Promise<void> {
  if (!isTauriEnv()) return;
  return invoke<void>("write_document", { path, content });
}

export async function listWorkspace(root: string): Promise<FileNode[]> {
  if (!isTauriEnv()) return [];
  return invoke<FileNode[]>("list_workspace", { root });
}

export async function createDocument(dir: string, name: string): Promise<string> {
  return invoke<string>("create_document", { dir, name });
}

export async function createFolder(dir: string, name: string): Promise<string> {
  return invoke<string>("create_folder", { dir, name });
}

export async function renameDocument(
  oldPath: string,
  newName: string
): Promise<string> {
  return invoke<string>("rename_document", { oldPath, newName });
}

export async function deleteDocument(path: string): Promise<void> {
  return invoke<void>("delete_document", { path });
}

export async function closeDocument(path: string): Promise<void> {
  if (!isTauriEnv()) return;
  return invoke<void>("close_document", { path });
}

export async function savePastedImage(
  docPath: string | null,
  base64Data: string,
  ext: string
): Promise<string> {
  return invoke<string>("save_pasted_image", {
    docPath,
    base64Data,
    ext,
  });
}

export function resolveImageSrc(rawSrc: string, docPath: string | null): string {
  const trimmed = rawSrc.trim();
  if (/^(https?:|data:|asset:|tauri:)/i.test(trimmed)) {
    return trimmed;
  }
  if (!isTauriEnv()) return trimmed;

  const isAbs = /^[A-Za-z]:[/\\]/.test(trimmed) || trimmed.startsWith("/");
  if (isAbs) {
    return convertFileSrc(trimmed);
  }
  if (docPath) {
    const sep = docPath.includes("\\") ? "\\" : "/";
    const idx = Math.max(docPath.lastIndexOf("/"), docPath.lastIndexOf("\\"));
    const dir = idx >= 0 ? docPath.slice(0, idx) : "";
    const cleanRel = trimmed.replace(/^\.\/+/, "");
    return convertFileSrc(`${dir}${sep}${cleanRel}`);
  }
  return trimmed;
}

export async function searchInWorkspace(
  root: string,
  query: string
): Promise<SearchMatch[]> {
  if (!isTauriEnv()) return [];
  return invoke<SearchMatch[]>("search_in_workspace", { root, query });
}

export async function analyzeLinks(
  root: string,
  activePath: string | null,
  activeContent: string
): Promise<DocLinks> {
  if (!isTauriEnv()) return { outgoing: [], backlinks: [] };
  return invoke<DocLinks>("analyze_links", {
    root,
    activePath,
    activeContent,
  });
}

export async function gitFileHistory(path: string): Promise<GitStatusInfo> {
  if (!isTauriEnv()) {
    return { is_repo: false, branch: "", dirty: false, commits: [] };
  }
  return invoke<GitStatusInfo>("git_file_history", { path });
}

export async function gitFileDiff(
  path: string,
  commitHash: string | null
): Promise<string> {
  if (!isTauriEnv()) return "";
  return invoke<string>("git_file_diff", { path, commitHash });
}

export async function gitQuickSnapshot(
  path: string,
  message: string
): Promise<string> {
  return invoke<string>("git_quick_snapshot", { path, message });
}

export async function analyzeMarkdown(content: string): Promise<AnalysisResult> {
  if (!isTauriEnv()) {
    const lines = content.split("\n");
    const outline = lines
      .map((line, idx) => {
        const m = /^(#{1,6})\s+(.+)$/.exec(line.trim());
        if (!m) return null;
        return {
          level: m[1].length,
          text: m[2].trim(),
          line: idx + 1,
          id: m[2].trim().toLowerCase().replace(/\s+/g, "-"),
        };
      })
      .filter((x): x is NonNullable<typeof x> => x !== null);
    const words = (content.match(/[\u4e00-\u9fff]|[A-Za-z0-9_'-]+/g) || []).length;
    return {
      outline,
      stats: {
        words,
        chars: content.length,
        chars_no_space: content.replace(/\s/g, "").length,
        lines: lines.length,
        reading_minutes: words === 0 ? 0 : Math.ceil(words / 260),
      },
    };
  }
  return invoke<AnalysisResult>("analyze_markdown", { content });
}

function browserFallbackMarkdownToHtml(md: string): string {
  const esc = (s: string) =>
    s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const inline = (s: string) =>
    esc(s)
      .replace(/`([^`]+)`/g, "<code>$1</code>")
      .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
      .replace(/~~([^~]+)~~/g, "<del>$1</del>")
      .replace(/\*([^*]+)\*/g, "<em>$1</em>")
      .replace(/\[([^\]]+)\]\(([^)]+)\)/g, '<a href="$2">$1</a>');

  const lines = md.split("\n");
  const out: string[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (line.trim().startsWith("```")) {
      const lang = line.trim().slice(3).trim();
      const buf: string[] = [];
      i++;
      while (i < lines.length && !lines[i].trim().startsWith("```")) {
        buf.push(esc(lines[i]));
        i++;
      }
      out.push(
        `<pre><code class="${lang ? `language-${lang}` : ""}">${buf.join("\n")}</code></pre>`
      );
      i++;
      continue;
    }
    if (/^#{1,6}\s+/.test(line)) {
      const m = /^(#{1,6})\s+(.+)$/.exec(line)!;
      const lvl = m[1].length;
      out.push(`<h${lvl}>${inline(m[2])}</h${lvl}>`);
      i++;
      continue;
    }
    if (/^(-{3,}|\*{3,})$/.test(line.trim())) {
      out.push("<hr />");
      i++;
      continue;
    }
    if (line.trim().startsWith(">")) {
      out.push(`<blockquote><p>${inline(line.replace(/^\s*>\s?/, ""))}</p></blockquote>`);
      i++;
      continue;
    }
    if (
      line.trim().startsWith("|") &&
      i + 1 < lines.length &&
      /^\|[\s:|-]+\|$/.test(lines[i + 1].trim())
    ) {
      const splitRow = (r: string) =>
        r.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
      const headers = splitRow(line);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && lines[i].trim().startsWith("|")) {
        rows.push(splitRow(lines[i]));
        i++;
      }
      const ths = headers.map((h) => `<th>${inline(h)}</th>`).join("");
      const trs = rows
        .map((r) => `<tr>${headers.map((_, idx) => `<td>${inline(r[idx] || "")}</td>`).join("")}</tr>`)
        .join("");
      out.push(`<table><thead><tr>${ths}</tr></thead><tbody>${trs}</tbody></table>`);
      continue;
    }
    if (/^\s*-\s+\[([ xX])\]\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*-\s+\[([ xX])\]\s+/.test(lines[i])) {
        const m = /^\s*-\s+\[([ xX])\]\s+(.+)$/.exec(lines[i])!;
        const checked = m[1].toLowerCase() === "x" ? "checked" : "";
        items.push(`<li><input type="checkbox" disabled ${checked} /> ${inline(m[2])}</li>`);
        i++;
      }
      out.push(`<ul>${items.join("")}</ul>`);
      continue;
    }
    if (line.trim() === "") {
      i++;
      continue;
    }
    out.push(`<p>${inline(line)}</p>`);
    i++;
  }
  return out.join("\n");
}

export async function renderMarkdownHtml(content: string): Promise<string> {
  if (!isTauriEnv()) {
    return browserFallbackMarkdownToHtml(content);
  }
  return invoke<string>("render_markdown_html", { content });
}

export async function exportHtmlFile(
  path: string,
  title: string,
  content: string,
  dark: boolean
): Promise<void> {
  if (!isTauriEnv()) return;
  return invoke<void>("export_html_file", { path, title, content, dark });
}

export async function exportTypstFile(
  path: string,
  title: string,
  content: string,
  docPath: string | null = null
): Promise<string> {
  return invoke<string>("export_typst_file", { path, title, content, docPath });
}

export interface SyncPublicConfig {
  enabled: boolean;
  server_url: string;
  device_id: string;
  device_name: string;
  has_token: boolean;
  has_e2ee: boolean;
  last_sync_ms: number | null;
  last_error: string | null;
  tracked_files: number;
}

export interface SyncDeviceInfo {
  device_id: string;
  device_name: string;
  revoked: boolean;
  registered_at_ms: number;
  last_seen_ms: number;
}

export interface SyncReport {
  pushed: number;
  pulled: number;
  deleted_local: number;
  deleted_remote: number;
  conflicts: string[];
  cursor: number;
  synced_at_ms: number;
}

export async function syncGetStatus(): Promise<SyncPublicConfig> {
  if (!isTauriEnv()) {
    return {
      enabled: false,
      server_url: "http://106.75.8.157:8787",
      device_id: "browser-dev",
      device_name: "Browser",
      has_token: false,
      has_e2ee: false,
      last_sync_ms: null,
      last_error: null,
      tracked_files: 0,
    };
  }
  return invoke<SyncPublicConfig>("sync_get_status");
}

export async function syncConfigure(
  enabled: boolean,
  serverUrl: string,
  token: string | null,
  deviceName: string,
  e2eePassphrase?: string | null
): Promise<SyncPublicConfig> {
  return invoke<SyncPublicConfig>("sync_configure", {
    enabled,
    serverUrl,
    token,
    deviceName,
    e2eePassphrase: e2eePassphrase ?? null,
  });
}

export async function syncNow(root: string): Promise<SyncReport> {
  return invoke<SyncReport>("sync_now", { root });
}

export async function syncListDevices(): Promise<SyncDeviceInfo[]> {
  return invoke<SyncDeviceInfo[]>("sync_list_devices");
}

export async function syncRevokeDevice(deviceId: string): Promise<void> {
  return invoke<void>("sync_revoke_device", { deviceId });
}

export async function syncTestConnection(
  serverUrl: string,
  token: string | null
): Promise<string> {
  return invoke<string>("sync_test_connection", { serverUrl, token });
}

export async function pickMarkdownFile(): Promise<string | null> {
  if (!isTauriEnv()) return null;
  return invoke<string | null>("pick_and_authorize_file");
}

export async function pickWorkspaceFolder(): Promise<string | null> {
  if (!isTauriEnv()) return null;
  return invoke<string | null>("pick_and_authorize_folder");
}

export async function pickSavePath(
  defaultName: string,
  ext: "md" | "html" | "typ" | "pdf" = "md"
): Promise<string | null> {
  if (!isTauriEnv()) return null;
  return invoke<string | null>("pick_and_authorize_save_path", {
    defaultName,
    ext,
  });
}

export async function setNativeWindowTitle(title: string): Promise<void> {
  if (!isTauriEnv()) {
    document.title = title;
    return;
  }
  try {
    await getCurrentWindow().setTitle(title);
  } catch {
    // noop
  }
}

export async function windowMinimize(): Promise<void> {
  if (!isTauriEnv()) return;
  await getCurrentWindow().minimize();
}

export async function windowToggleMaximize(): Promise<boolean> {
  if (!isTauriEnv()) return false;
  const win = getCurrentWindow();
  await win.toggleMaximize();
  return win.isMaximized();
}

export async function windowClose(): Promise<void> {
  if (!isTauriEnv()) return;
  await getCurrentWindow().close();
}

export async function windowStartDragging(): Promise<void> {
  if (!isTauriEnv()) return;
  await getCurrentWindow().startDragging();
}
