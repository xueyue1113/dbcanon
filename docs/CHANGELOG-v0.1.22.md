# dbcanon v0.1.22

> AI 基准评测、零信任插件沙箱、极简只读 Web 门户、契约锁定与终局验收 · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心更新

1. **AI 问数评测基准与语义缓存（`crates/dbcanon-eval`）**：
   - 新增 `.dbcanon/evals/*.yaml` 黄金测试集契约、离线评分器（表召回/列召回/只读 SQL 安全/引用落地率加权）、Jaccard 语义查询模板缓存及 `run_synthetic_benchmark` 合成压测引擎。
2. **零信任只读插件沙箱与契约锁定（`crates/dbcanon-plugin`）**：
   - 新增 `.dbcanon/plugins.yaml` 插件清单与 SHA-256 完整性校验，严禁 `write_disk`/`net_connect`/`exec_shell`/`db_write` 越权权限，提供 16MB 内存与步数硬熔断边界。
   - 新增 `.dbcanon/schema-lock.json` 契约版本锁定与兼容性检查（覆盖 10 类 `.dbcanon/*.yaml` 契约）。
3. **零依赖极简只读 Web 门户（`dbcanon serve`）**：
   - 纯 `std::net::TcpListener` 实现，零额外依赖，支持 `/`、`/index.html`、`/api/health`、`/api/tables`、`/api/search?q=...`，默认绑定 `127.0.0.1`，对所有写方法返回 `405 Method Not Allowed`。
4. **CLI 与桌面端全链路打通**：
   - CLI 新增 `dbcanon eval-suite run`、`plugin list|install|verify|enable|disable|remove`、`benchmark`、`migrate` 与 `red-team-check`。
   - 桌面端新增 `studio_cmd.rs`（7 个新 Tauri 命令，总计 **179** 个命令）：`studio_tool_count`、`studio_sanitize_outbound`、`studio_kb_search`、`studio_storage_health`、`studio_plugins_list`、`studio_schema_lock_check`、`studio_benchmark`（兼容默认无 `ai` feature 构建）。
