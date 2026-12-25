# dbcanon v0.1.17

> 发布方式：Git Tag `v0.1.17`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心改进（Polish）

1. **应用内更新日志查看器**：
   - 在「设置 -> 更新」新增离线更新日志查看器，支持折叠版本卡片、原始 Markdown 查看（`VimViewer`）、一键复制与跳转 GitHub Releases。
2. **CLI 与 MCP 接入引导升级**：
   - 在「设置 -> CLI / MCP」完善常用 CLI 命令速查（扫描、巡检、导出报告、启动 MCP）、三步接入 MCP 引导，以及可执行路径、配置路径与启动命令的一键复制与失败提示。
3. **全工作台布局、交互与并发细节修复**：
   - 修复问题分栏与语义分栏拖拽限制（含窄屏与 `clientWidth === 0` 回退守卫）、`resize.ts` 指针捕获与光标清理、多处 `minmax(0, 1fr)` 网格溢出，以及导出分组样式与 CJK 标签防换行。
   - 修复血缘图/查询补全/表详情 ER 卡片中文显示宽度截断、血缘分页与滚轮缩放小地图同步、`Ctrl/Cmd+F` 弹窗守卫、SQL 转义引号高亮与 `CSS.escape` 定位。
   - 修复设置与连接向导 `<KeepAlive>` 脏状态与放弃确认、`tryCopyText` 错误反馈、`reactive`/`Map` 清理接缝问题，并补齐概览/巡检/字段标准/AI 请求/敏感分诊/CLI 加载的过期请求序列守卫。
4. **版本元数据对齐**：
   - 同步 `Cargo.toml`、`Cargo.lock`、`apps/desktop/package.json`、`crates/dbcanon-desktop/tauri.conf.json`、`README.md`、`README.zh-CN.md` 至 `0.1.17`。
