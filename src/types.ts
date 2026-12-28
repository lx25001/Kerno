export interface HeadingItem {
  level: number;
  text: string;
  line: number;
  id: string;
}

export interface DocStats {
  words: number;
  chars: number;
  chars_no_space: number;
  lines: number;
  reading_minutes: number;
}

export interface AnalysisResult {
  outline: HeadingItem[];
  stats: DocStats;
}

export interface FileNode {
  name: string;
  path: string;
  is_dir: boolean;
  children: FileNode[];
}

export interface SearchMatch {
  path: string;
  name: string;
  line: number;
  snippet: string;
}

export interface OutgoingLink {
  target: string;
  alias: string | null;
  resolved_path: string | null;
}

export interface BacklinkItem {
  source_path: string;
  source_name: string;
  line: number;
  snippet: string;
}

export interface DocLinks {
  outgoing: OutgoingLink[];
  backlinks: BacklinkItem[];
}

export interface GitCommit {
  hash: string;
  short_hash: string;
  date: string;
  author: string;
  message: string;
}

export interface GitStatusInfo {
  is_repo: boolean;
  branch: string;
  dirty: boolean;
  commits: GitCommit[];
}

export interface PlatformInfo {
  os: "windows" | "macos" | "linux" | string;
  version: string;
}

export type EditorMode = "wysiwyg" | "source" | "split";
export type ThemePreference = "system" | "light" | "dark";
export type ResolvedTheme = "light" | "dark";
export type FontFamilyPref = "sans" | "serif" | "mono";

export interface TabDoc {
  id: string;
  title: string;
  path: string | null;
  content: string;
  savedContent: string;
}
