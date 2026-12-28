# 贡献指南（CONTRIBUTING）

欢迎向 Kerno 提交 Issue 与 Pull Request！

## 开发流程

1. Fork 仓库并创建特性/修复分支（如 `feat/...` 或 `fix/...`）。
2. 提交前请确保以下全部检查通过：
   ```bash
   npm run typecheck
   npm test
   npm run build
   cd src-tauri && cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test --lib
   ```
3. 所有安全或数据可靠性相关改动必须附带回归测试。
4. 禁止无故静默吞掉关键业务错误（空 `catch {}` / `.catch(() => {})`）或绕过 `AuthorizedPaths` 校验。
