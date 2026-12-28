# Kerno 测试指南（TESTING）

## 1. Rust 后端测试与静态检查

```bash
cd src-tauri
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --lib
```

覆盖范围：
- 文件授权、路径穿越、符号链接逃逸与会话持久化失败上报（`security::tests`）
- 文件树安全（深度/符号链接/外部链接/循环/无权限目录/大目录限额）、`O_NOFOLLOW` 读取、并发原子写入与 Unix 权限保留（`workspace::tests`）
- Markdown XSS 过滤与高级绕过样本（`markdown::tests`）
- Git 选项注入防护与特殊字符文件名快照（`git::tests`）
- Typst 嵌套 LaTeX、命令边界与单行块级公式（`export::tests`）
- 草稿 v2 校验和、损坏隔离、磁盘更新冲突检测、v1 兼容与体积上限（`drafts::tests`）
- 知识库增量索引一致性、代码块跳过、重命名同步与 1,000 篇文档性能基准（`knowledge::tests`）

## 2. 前端测试与类型检查

```bash
npm run typecheck
npm test
npm run build
npm audit --audit-level=moderate
```

## 3. 跨平台 CI

`.github/workflows/ci.yml` 在每次 Push 和 PR 时自动运行：
- Ubuntu：TypeScript 类型检查、Vitest 单元测试、Vite 生产构建、`npm audit`
- macOS & Windows 矩阵：`cargo fmt --check`、`cargo clippy -- -D warnings`、`cargo test --lib`
