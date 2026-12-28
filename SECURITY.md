# Kerno 安全模型与漏洞报告规范（SECURITY）

## 1. 安全设计原则

1. **后端零信任路径校验**：前端传入的所有路径均视为不可信输入，所有文件读写、创建、重命名、删除、搜索、双链及 Git 命令必须通过 `src-tauri/src/security.rs` 中的 `AuthorizedPaths` 强校验。
2. **路径穿越与符号链接防护**：
   - `resolve_canonical` 在访问磁盘前即拒绝 `..` 组件；
   - 文件树扫描（`workspace::build_tree`）默认使用 `symlink_metadata` 不跟随符号链接，并强制深度、条目数（10,000）与扫描耗时（3s）上限及目录循环检测；
   - Unix 平台读取文件与创建临时文件使用 `O_NOFOLLOW` 缓解 TOCTOU 符号链接替换风险；
   - 删除操作统一使用系统回收站（`trash`），且严格禁止删除工作区根目录。
3. **Markdown XSS 防护**：
   - 后端使用 `ammonia` 默认拒绝白名单净化所有渲染 HTML，剔除 `<script>`、`<iframe>`、`<svg>`、`<object>`、`<embed>`、`<form>`、`<style>`、`<math>`、事件属性与 `javascript:`/`vbscript:`/`data:text/html` 协议；
   - 前端 Mermaid 强制 `securityLevel: "strict"`；
   - Tauri WebView 启用严格 CSP（`script-src 'self'; object-src 'none'; frame-ancestors 'none'`）；
   - 剪贴板粘贴图片仅允许安全位图格式（`png/jpg/jpeg/gif/webp`），拒绝原始 `svg` 并校验 `assets/` 非越权符号链接。
4. **外部进程与 URL 安全**：
   - 外部 URL 仅允许 `http` / `https` / `mailto` 协议并拒绝控制字符，Windows 通过 `ShellExecuteW`、macOS 通过 `open --` 启动，不经过 shell；
   - Git 命令严格使用参数数组与 `--` 分隔符，`commit_hash` 仅允许 4–40 位十六进制字符，防止选项注入；所有子进程调用均带超时与输出上限（4 MiB）。

## 2. 报告安全问题

如发现安全漏洞，请勿在公开 Issue 中披露利用细节，请通过 GitHub Security Advisories 或联系维护者提交复现步骤与影响范围。
