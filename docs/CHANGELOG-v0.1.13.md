# dbcanon v0.1.13

> 发布方式：Git Tag `v0.1.13`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心改进

1. **GitHub Actions 与发布流水线加固**：
   - 将 `release.yml` 中并发占用 2 台 `macos-latest` runner 的 Intel/ARM CLI 构建合并为 **1 台 runner 串行构建**，并统一配置 `timeout-minutes: 45`，显著降低 macOS 平台取消概率。
   - 为 `ci.yml` 中全部 3 个矩阵任务（`Rust & Architecture`、`Desktop Frontend`、`Desktop Rust`）补齐 `continue-on-error: ${{ matrix.os == 'macos-latest' }}`，避免因 macOS 托管 runner 队列取消而误标红。
   - 升级全部 GitHub Actions 大版本：`actions/setup-node@v7`、`actions/checkout@v7`、`actions/upload-artifact@v6`、`actions/download-artifact@v7`、`softprops/action-gh-release@v3`。
2. **血缘工作台体验修复**：
   - 新增 `preEgoSnapshot` / `exitEgoGraph` 与画布左上角「返回全图」悬浮药丸，支持 `Esc` 一键退回聚焦。
   - 新增 `lineageSessionStore` 跨页面会话暂存与未保存提示条，切换页面不再丢失未保存分析结果。
   - `lineage.css` 将 3 处 `--dc-surface-1` 别名规范化为根令牌 `--dc-surface`。
3. **全局浮层与快捷键防串扰**：
   - `AppShell`、`SideRail`、`IssuesPage`、`PatrolPage`、`PiiTriageDrawer`、`QueryPage`、`TablePage`、`TopBar` 统一接入 `hasOpenModal()` / `isTop()` / `registerDismissable()` 优先级栈，并修复折叠态按 `/` 自动展开侧边栏。
4. **版本元数据对齐**：
   - 同步 `Cargo.toml`、`Cargo.lock`、`apps/desktop/package.json`、`crates/dbcanon-desktop/tauri.conf.json`、`README.md`、`README.zh-CN.md` 至 `0.1.13`。
