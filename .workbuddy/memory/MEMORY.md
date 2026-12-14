# dbcanon 项目长期约定

## 导出物品牌标识（2026-12-14 用户明确要求，必须长期遵守）

- **所有导出的 HTML 都必须带 dbcanon 产品标识**：包括 `dict.html` / `dictionary.html`、`issues.html`、`coverage.html`，以及后续新增的任何 HTML 报告。
- 标识实现：`crates/dbcanon-export/src/brand.rs` 提供 `MARK`（内联 SVG 图标）、`PRODUCT_NAME`、`PRODUCT_VERSION`（取自 `CARGO_PKG_VERSION`）、`BRAND_STYLE`、`brand_bar(hint)`。
- 交互字典把品牌条放在 `#app` 第一行（数据驱动：`bn/bv/bm` 字段 + `brandBar()`），静态报告注入 `header` 顶部，页脚同时带「由 dbcanon vX 生成」。
- 新增页面/渲染器时复用 `brand::brand_bar`，并在单测中断言 `class="brandbar"`、`>dbcanon<` 与版本号。

## 更新与发布

- 版本单一来源：`Cargo.toml [workspace.package]`、`apps/desktop/package.json`、`crates/dbcanon-desktop/tauri.conf.json` 必须一致，用 `node scripts/check-versions.mjs` 校验、`node scripts/set-version.mjs <ver>` 修改。
- 应用内更新：设置 → 更新管理，检查更新后显示版本说明与「下载并安装」，安装完成由 Rust 侧 `app.restart()` 重启。
- 发布：`bash scripts/package-app.sh --release` 产出 `dist-release/`，再 `bash scripts/publish-release.sh` 上传清单与安装包（默认走 VPN 内网的 root@10.0.0.1，可用环境变量覆盖）。

## 构建环境

- 工作区路径含中文，`cargo` 需 `CARGO_TARGET_DIR=C:/dbcanon-target`（或走 `scripts/target-dir.sh` 的 junction），否则 `dlltool` 报错。
- 零注释守卫扫描 `scripts/*.mjs`：新增 Node 脚本不得包含任何注释。

## 发布策略（2026-12-15 用户指示）

- **暂不发布远端更新**：不执行 `scripts/publish-release.sh`，不再尝试推送到 `xueyue.zckj.store`。
- 版本升级一律「本地构建 + 本地覆盖安装」：`bash scripts/package-app.sh --release` 后用 `dbcanon_<ver>_x64-setup.exe /S /D=D:/Program Files\dbcanon`。
- 交付时说明本地已装版本号与提交号即可，不承诺线上可用。
