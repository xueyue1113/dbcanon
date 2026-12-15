<div align="center">

# dbcanon

**面向 AI 编程工具与存量数据库的 Git 原生语义上下文层。**

只读连接数据库 → 提取结构、语义问题与人工确认的字段含义→ 发布供 Cursor、Claude Code、Codex、Windsurf 与 Antigravity 读取的上下文与零凭据 MCP 服务。

开源 · 本地优先 · 构造级只读 · 默认零凭据 MCP

[English](README.md) · [简体中文](README.zh-CN.md)

</div>

---

## 为什么是 dbcanon

AI 编程助手在知道表和字段真实含义时能高效地写出准确 SQL；而在面对同名异义字段、未标注的临时/备份表、或互相冲突的指标定义时，极易产生静默错误。

`dbcanon` 只采集**元数据与聚合画像**（不读业务行），识别语义问题与含义冲突，在重扫时保留人工已确认结论，并生成适合提交到 Git 的 Markdown、`llms.txt`、`traps.md`、`schema.json`、`registry.yaml`，同时内置**默认零凭据的只读 MCP 服务**。

- **构造级只读**：所有即席或 MCP 只读查询在到达驱动前必须经过 `dbcanon-sql` 的 AST 白名单校验；`fixes.md` 仅输出纯文本修复建议，不生成可执行写脚本。
- **默认零凭据 MCP**：`dbcanon mcp <dir>` 默认仅读取本地上下文产物，不连接数据库、不使用任何数据库凭据；仅在显式开启 `--allow-readonly-query` 时才暴露受 AST 白名单与行数/字节/超时限制保护的 `query_readonly`。
- **纯 Rust TLS（零 OpenSSL）**：PostgreSQL、MySQL 与 Apache Doris 驱动均采用 `sqlx` + `tls-rustls-ring`，不依赖系统 `openssl` 或 `openssl-sys`。
- **人工确认优先**：执行 `dbcanon scan --diff` 或 `dbcanon diff` 时，已确认的概念、字段映射、指标与已处理问题不会被重扫覆盖。
- **桌面端四个工作区**：数据资产总览、只读查询、问题清单、巡查与留档；字段备注按（表，字段）写入 `annotations.yaml`，重扫不覆盖。所有核心能力（导出、AI、通知、外部 Agent）归口在设置页。
- **导出矩阵**：一键生成单文件离线 `dictionary.html`、`remediation.md`（含可复制的 `COMMENT ON` / `ALTER TABLE ... COMMENT` 草稿）、`field-inventory.csv`，以及给 AI 的 `llms.txt`、`traps.md`、`schema.json`、`AGENTS.md`、`CLAUDE.md` 与 Cursor 规则。字典页顶部直接给出**缺表注释与缺字段注释的数量**，可点击筛选、按表名深链接（`#表名`）、关键词高亮（`Ctrl+K` / `Esc`）、关联图与下游引用，并可一键导出「字段缺口清单 CSV」交给源库维护方；全部离线可用，支持直接打印。
- **内置 AI 协作（可选 `ai` feature）**：为缺失注释批量起草，草稿一律标记「AI 草稿待确认」，可逐条或按表／整个项目一键采纳后才落为备注（批量采纳只写一次注册表）；模型调用只发送表结构元数据（经 `assert_metadata_payload` 守卫），API Key 仅存系统钥匙串。
- **治理门禁**：`dbcanon gate <项目>` 校验字段注释覆盖率、冲突、未处置问题与快照时效，阈值读 `gate.json` 或命令行参数，未通过返回非零退出码供 CI 拦截交付；总览页展示门禁结论，并以巡查留档绘制覆盖率治理进度趋势。
- **巡查与留档**：对比上次留档、按保留份数清理（可 Pin 保护）、可选自动 `git commit`、按策略发送邮件或 Webhook（密码与地址只进钥匙串）；应用开启时按计划自动执行并提供托盘入口，关闭后可导出 Windows / macOS / Linux 三平台系统定时任务兜底。
- **外部 Agent 一键配置**：检测本机 `dbcanon` CLI，为 Claude Code、Cursor、Codex、Windsurf 与 Antigravity 生成 `mcpServers` 配置并写入项目；`--allow-readonly-query` 默认关闭。

## 支持的数据库

| 驱动 | Cargo Feature | 默认端口 | TLS | 状态 |
| --- | --- | --- | --- | --- |
| SQLite | `sqlite`（默认） | — | 本地文件 | 内置 |
| PostgreSQL | `postgres` | `5432` | `sqlx` + `rustls` | 已支持 |
| MySQL | `mysql` | `3306` | `sqlx` + `rustls` | 已支持 |
| Apache Doris | `doris` | `9030` | `sqlx` + `rustls` | 已支持 |

## 快速开始

需要 Rust stable 与 Cargo；构建桌面端需要 Node.js 与 npm。

```bash
git clone https://github.com/xueyue88888888-arch/dbcanon
cd dbcanon

cargo run -p dbcanon-cli -- --help
```

### 1. 扫描数据库并生成 AI 上下文

```bash
cargo run -p dbcanon-cli -- scan \
  --url sqlite://fixtures/messy-demo/demo.db \
  --project-dir ./my-db-canon \
  --lang zh \
  --for claude,cursor,agents
```

使用全部数据库驱动编译并导出：

```bash
cargo run -p dbcanon-cli --all-features -- assets generate \
  --url "postgres://readonly_user@localhost:5432/analytics" \
  --out ./my-db-canon \
  --lang en \
  --for claude,cursor,agents
```

数据库密码通过环境变量（`DBCANON_POSTGRES_PASSWORD`、`DBCANON_MYSQL_PASSWORD`、`DBCANON_DORIS_PASSWORD`）或系统凭据库提供；密码绝不写入项目目录、`connection.json`、导出的上下文文件或日志。

### 2. 启动零凭据 MCP 服务

```bash
dbcanon mcp ./my-db-canon
```

默认只暴露 5 个本地只读上下文工具：`list_tables`、`describe_table`、`search_semantics`、`get_traps`、`get_metrics`。详见 [docs/mcp.md](docs/mcp.md)。

### 3. 增量变更对比（保留人工确认）

```bash
dbcanon scan --url sqlite://app.db --project-dir ./my-db-canon --diff
dbcanon diff ./my-db-canon
```

## 构建桌面端

```bash
bash scripts/build-app.sh          # release 构建，输出 target/release/dbcanon-desktop.exe
bash scripts/build-app.sh --debug  # 开发用 debug 构建
bash scripts/package-app.sh --release  # release + NSIS 安装包，输出 dist-release/
```

Windows 上 GNU windres 无法在含中文的路径下工作（`-I` 参数会被转成 ANSI 乱码，cpp 报 `Bad file descriptor`）。脚本会把 target 目录映射到 `%LOCALAPPDATA%\dbcanon\target\dbcanon-target-<hash>`（可用 `DBCANON_TARGET_LINK_BASE` 改基目录，或用 `DBCANON_TARGET_LINK` 指定完整路径）下的 junction，指向 `target/`，让编译器拿到的资源路径全是 ASCII；项目本身可以放在任意中文路径。

`[profile.release]` 使用 `opt-level="s"` + `lto="thin"` + `codegen-units=16` + `panic="unwind"` + `strip="symbols"`：单文件约 15 MB、NSIS 安装包约 4.5 MB。不要改回 `lto=true` + `codegen-units=1` + `panic="abort"`，那组配置构建慢，且在这台机器上它的构建会死在 Windows 资源编译这一步。

## 发布更新

桌面端内置 Tauri 更新插件。启动时（以及运行中每隔几小时）检查
`https://xueyue.zckj.store/dl/dbcanon/latest.json`，发现新版本就弹出提示，显示版本号与更新说明，并提供**立即更新 / 稍后**。
升级会下载安装包、校验签名后静默安装并重启，`%APPDATA%\dbcanon` 里的本地数据库（连接、已确认口径）都会保留。

更新分发走项目自己的服务器（`https://xueyue.zckj.store/dl/dbcanon/`，static host 当静态文件服务），GitHub 只作为代码开源 home。发布一个新版本：

1. 改 `crates/dbcanon-desktop/tauri.conf.json` 里的 `version`。
2. 构建带签名的安装包和更新清单：
   ```bash
   bash scripts/package-app.sh --release
   ```
   产物在 `dist-release/`：`dbcanon_<版本>_x64-setup.exe`、它的 `.exe.sig`、以及更新器读取的 `latest.json`。
3. 把产物推上服务器（走 VPN 内网）：
   ```bash
   bash scripts/publish-release.sh
   ```
   它把安装包、签名和 `latest.json` scp 到 `root@10.0.0.1`（密钥 `~/.ssh/deploy_key`）的 `/srv/updates/app/`，
   并校验公网地址已能取到新版本。static host 的 `/dl/dbcanon/*` 路由映射该目录；`latest.json` 走 `no-cache`，安装包走一年 immutable 缓存。

更新包格式：Windows 上 Tauri v2 的 NSIS 更新器直接接受带签名的 `-setup.exe`（把它写到临时文件后用 `/UPDATE` 静默安装），
不需要 `.nsis.zip`。更新器会先用 `tauri.conf.json` 里的公钥校验安装包签名，校验不过就拒绝安装。

## 常用开发与验证命令

```bash
cargo test --workspace --exclude dbcanon-desktop
cargo test -p dbcanon-cli --all-features
cargo clippy --workspace --exclude dbcanon-desktop --all-targets -- -D warnings
node tests/architecture/no-comments.test.mjs
node tests/architecture/dependency-check.mjs
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
```

## 更多文档

- [架构与 Crate 单向依赖](docs/architecture.md)
- [MCP 服务与 AI 工具集成](docs/mcp.md)
- [巡查、留档与通知](docs/patrol.md)
- [治理门禁](docs/gate.md)
- [安全模型与只读边界](docs/security.md)
- [新增数据库驱动指南](docs/adding-a-driver.md)
- [贡献指南](CONTRIBUTING.md)
- [安全策略](SECURITY.md)
- [第三方声明](THIRD-PARTY-NOTICES.md)

## 作者

薛岳 — xueyue88888888@gmail.com

## 许可证

[MIT](LICENSE)
