import { describe, expect, it } from "vitest";
import {
  analyzeMarkdown,
  loadDraftsReport,
  renderMarkdownHtml,
  resolveImageSrc,
} from "../lib/tauri";

describe("tauri browser fallback & helpers", () => {
  it("analyzes headings and CJK/Latin word counts accurately", async () => {
    const res = await analyzeMarkdown("# 标题\n\n你好世界 hello world\n\n## 第二节");
    expect(res.outline).toHaveLength(2);
    expect(res.outline[0].text).toBe("标题");
    expect(res.outline[1].level).toBe(2);
    expect(res.stats.words).toBe(11); // 标题(2) + 你好世界(4) + hello(1) + world(1) + 第二节(3) = 11
    expect(res.stats.lines).toBe(5);
  });

  it("escapes raw HTML tags in fallback renderer", async () => {
    const html = await renderMarkdownHtml("# Hi\n\n<script>alert(1)</script>");
    expect(html).toContain("<h1>Hi</h1>");
    expect(html).not.toContain("<script>");
    expect(html).toContain("&lt;script&gt;");
  });

  it("preserves remote and data URLs in resolveImageSrc", () => {
    expect(resolveImageSrc("https://example.com/a.png", "/ws/doc.md")).toBe(
      "https://example.com/a.png"
    );
    expect(resolveImageSrc("data:image/png;base64,AAA", null)).toBe(
      "data:image/png;base64,AAA"
    );
  });

  it("returns empty draft report cleanly outside Tauri", async () => {
    const report = await loadDraftsReport();
    expect(report.drafts).toEqual([]);
    expect(report.quarantined_corrupt_path).toBeNull();
  });
});
