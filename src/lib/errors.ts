export type KernoErrorCode =
  | "NOT_FOUND"
  | "FILE_LOCKED"
  | "PERMISSION_DENIED"
  | "UNAUTHORIZED"
  | "INVALID_WORKSPACE"
  | "CORRUPT_DATA"
  | "SAVE_FAILED"
  | "EXPORT_FAILED"
  | "GIT_FAILED"
  | "INVALID_INPUT"
  | "TIMEOUT"
  | "IO_ERROR"
  | "UNKNOWN";

export interface ParsedKernoError {
  code: KernoErrorCode;
  message: string;
  raw: string;
}

const KNOWN_CODES: ReadonlySet<string> = new Set([
  "NOT_FOUND",
  "FILE_LOCKED",
  "PERMISSION_DENIED",
  "UNAUTHORIZED",
  "INVALID_WORKSPACE",
  "CORRUPT_DATA",
  "SAVE_FAILED",
  "EXPORT_FAILED",
  "GIT_FAILED",
  "INVALID_INPUT",
  "TIMEOUT",
  "IO_ERROR",
]);

const CODE_LABELS: Record<KernoErrorCode, string> = {
  NOT_FOUND: "文件不存在",
  FILE_LOCKED: "文件被占用",
  PERMISSION_DENIED: "权限不足",
  UNAUTHORIZED: "未授权路径",
  INVALID_WORKSPACE: "工作区无效",
  CORRUPT_DATA: "数据损坏",
  SAVE_FAILED: "保存失败",
  EXPORT_FAILED: "导出失败",
  GIT_FAILED: "Git 操作失败",
  INVALID_INPUT: "输入无效",
  TIMEOUT: "操作超时",
  IO_ERROR: "磁盘读写错误",
  UNKNOWN: "操作失败",
};

export function parseKernoError(err: unknown): ParsedKernoError {
  const raw = err instanceof Error ? err.message : String(err ?? "");
  const match = /^\[([A-Z_]+)\]\s*(.*)$/s.exec(raw.trim());
  if (match && KNOWN_CODES.has(match[1])) {
    return {
      code: match[1] as KernoErrorCode,
      message: match[2].trim() || CODE_LABELS[match[1] as KernoErrorCode],
      raw,
    };
  }
  return {
    code: "UNKNOWN",
    message: raw.trim() || CODE_LABELS.UNKNOWN,
    raw,
  };
}

export function getKernoErrorLabel(code: KernoErrorCode): string {
  return CODE_LABELS[code];
}

export function formatKernoError(err: unknown): string {
  const parsed = parseKernoError(err);
  if (parsed.code === "UNKNOWN") {
    return parsed.message;
  }
  const label = CODE_LABELS[parsed.code];
  return parsed.message.startsWith(label)
    ? parsed.message
    : `${label}: ${parsed.message}`;
}
