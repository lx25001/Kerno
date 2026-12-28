import { describe, expect, it } from "vitest";
import { formatKernoError, parseKernoError } from "../lib/errors";

describe("Kerno error parser & formatter", () => {
  it("parses structured backend error codes accurately", () => {
    const parsed = parseKernoError("[PERMISSION_DENIED] 无权限读取文件: EACCES");
    expect(parsed.code).toBe("PERMISSION_DENIED");
    expect(parsed.message).toBe("无权限读取文件: EACCES");
    expect(formatKernoError(parsed.raw)).toContain("权限不足");
  });

  it("handles file lock, timeout, unauthorized, and corrupt data codes", () => {
    expect(parseKernoError("[FILE_LOCKED] busy").code).toBe("FILE_LOCKED");
    expect(parseKernoError("[TIMEOUT] Git 历史查询超时").code).toBe("TIMEOUT");
    expect(parseKernoError("[UNAUTHORIZED] 拒绝访问未授权路径").code).toBe("UNAUTHORIZED");
    expect(parseKernoError("[CORRUPT_DATA] invalid utf-8").code).toBe("CORRUPT_DATA");
  });

  it("falls back cleanly for untagged errors", () => {
    const parsed = parseKernoError(new Error("Network offline"));
    expect(parsed.code).toBe("UNKNOWN");
    expect(formatKernoError(parsed.raw)).toBe("Network offline");
  });
});
