<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**面向 AI 编程工具与存量数据库的 Git 原生语义上下文层。**

只读连接数据库 → 提取结构、语义问题与人工确认的字段含义 → 发布供 Cursor、Claude Code、Codex、Windsurf 与 Antigravity 读取的上下文与零凭据 MCP 服务。

开源 · 本地优先 · 构造级只读 · 默认零凭据 MCP

[English](README.md) · [简体中文](README.zh-CN.md)

<br />

[![在线演示](https://img.shields.io/badge/%E5%9C%A8%E7%BA%BF%E6%BC%94%E7%A4%BA-%E6%89%93%E5%BC%80%E7%A6%BB%E7%BA%BF%E6%95%B0%E6%8D%AE%E5%AD%97%E5%85%B8-2f81f7?style=for-the-badge)](https://xueyue1113.github.io/dbcanon/)

</div>

---

## 视觉演示

无需安装，立即体验：**[在线演示 — 交互式离线数据字典](https://xueyue1113.github.io/dbcanon/)**（每次推送自动由 `fixtures/messy-demo` 生成）。

> 下面两张截图由项目维护，补齐前先保留占位说明：
>
> - `[待补充截图: docs/assets/workbench-overview.png — 桌面端资产总览与治理门禁界面]`
> - `[待补充截图: docs/assets/dictionary-html.png — 离线单文件数据字典 dictionary.html 效果]`

## 为什么是 dbcanon

AI 编程助手在知道表和字段真实含义时能高效地写出准确 SQL；而在面对同名异义字段、未标注的临时/备份表、或互相冲突的指标定义时，极易产生静默错误。

`dbcanon` 只采集**元数据与聚合画像**（不读业务行），识别语义问题与含义冲突，在重扫时保留人工已确认结论，并生成适合提交到 Git 的 Markdown、`llms.txt`、`traps.md`、`schema.json`、`registry.yaml`，同时内置**默认零凭据的只读 MCP 服务**。

- **构造级只读**：仅顶层 `SELECT` 与非递归 `WITH` 可通过 `dbcanon-sql` 的 AST 白名单；`EXPLAIN`、`SHOW`、`WITH RECURSIVE`、`SELECT ... INTO`、行锁、正则运算符与写语句一律拒绝；`fixes.md` 仅输出纯文本修复建议。
- **默认零凭据 MCP**：`dbcanon mcp <dir>` 默认仅读取本地上下文产物，不连接数据库、不使用任何数据库凭据；仅在显式开启 `--allow-readonly-query` 时才暴露受 AST 白名单与行数/字节/超时限制保护的 `query_readonly`。
- **纯 Rust TLS（零 OpenSSL）**：PostgreSQL、MySQL 与 Apache Doris 驱动均采用 `sqlx` + `tls-rustls-ring`，不依赖系统 `openssl` 或 `openssl-sys`。
- **人工确认优先**：执行 `dbcanon scan --diff` 或 `dbcanon diff` 时，已确认的概念、字段映射、指标与已处理问题不会被重扫覆盖。
- **桌面端四个工作区**：数据资产总览、只读查询、问题清单、巡查与留档；字段备注按（表，字段）写入 `annotations.yaml`，重扫不覆盖。所有核心能力（导出、AI、通知、外部 Agent）归口在设置页。
- **导出矩阵**：一键生成单文件离线 `dictionary.html`、`remediation.md`（含可复制的 `COMMENT ON` / `ALTER TABLE ... COMMENT` 草稿）、`field-inventory.csv`，以及给 AI 的 `llms.txt`、`traps.md`、`schema.json`、`AGENTS.md`、`CLAUDE.md` 与 Cursor 规则。字典页顶部直接给出**缺表注释与缺字段注释的数量**，可点击筛选、按表名深链接（`#表名`）、关键词高亮（`Ctrl+K` / `Esc`）、关联图与下游引用，并可一键导出「字段缺口清单 CSV」交给源库维护方；全部离线可用，支持直接打印。
- **治理门禁与治理账本**：`dbcanon gate <项目>` 校验字段注释覆盖率、缺注释统计、冲突、未处置问题与快照时效，阈值读 `gate.json` 或命令行参数，未通过返回非零退出码供 CI 拦截交付；总览页展示门禁结论、真实扫描时间，并以巡查留档绘制覆盖率治理进度趋势。
- **巡查与留档**：对比上次留档、按保留份数清理（可 Pin 保护）、可选自动 `git commit`、按策略发送邮件或 Webhook（密码与地址只进钥匙串）；应用开启时按计划自动执行并提供托盘入口，关闭后可导出 Windows / macOS / Linux 三平台系统定时任务兜底。
- **内置 AI 协作（可选 `ai` feature）**：为缺失注释按表或整个项目分批起草，草稿一律标记「AI 草稿待确认」，可逐条、按表或整个项目一键采纳后才落为备注（批量采纳只写一次注册表）；模型调用只发送表结构元数据（经 `assert_metadata_payload` 守卫），API Key 仅存系统钥匙串。
- **外部 Agent 一键配置**：检测本机 `dbcanon` CLI，为 Claude Code、Cursor、Codex、Windsurf 与 Antigravity 生成 `mcpServers` 配置并写入项目；`--allow-readonly-query` 默认关闭。

## 支持的数据库

| 驱动 | Cargo Feature | 默认端口 | TLS | 状态 |
| --- | --- | --- | --- | --- |
| SQLite | `sqlite`（默认） | — | 本地文件 | 内置 |
| PostgreSQL | `postgres` | `5432` | `sqlx` + `rustls` | 已支持 |
| MySQL | `mysql` | `3306` | `sqlx` + `rustls` | 已支持 |
| Apache Doris | `doris` | `9030` | `sqlx` + `rustls` | 已支持 |

## 快速开始

### 方式 A — 直接安装预编译产物（推荐）

无需 Rust 工具链。产物由 [Release 工作流](.github/workflows/release.yml) 在 Windows、macOS、Linux 三端构建并附加到 [GitHub Releases](https://github.com/xueyue1113/dbcanon/releases)：

| 平台 | 桌面端 | CLI |
| --- | --- | --- |
| Windows x64 | `dbcanon_<version>_x64-setup.exe` | `dbcanon-x86_64-pc-windows-msvc.zip` |
| macOS（arm64 / x64） | `dbcanon_<version>_*.dmg` | `dbcanon-aarch64-apple-darwin.tar.gz`、`dbcanon-x86_64-apple-darwin.tar.gz` |
| Linux x86_64 | `dbcanon_<version>_amd64.AppImage` / `.deb` | `dbcanon-x86_64-unknown-linux-gnu.tar.gz` |

安装桌面端，或解压 CLI 压缩包并把 `dbcanon` 放进 `PATH`。同一发布页还提供 `SHA256SUMS.txt`、`latest.json`（应用内更新使用）与更新签名文件。

```bash
dbcanon --help
```

### 方式 B — 30 秒体验内置 Demo

仓库自带一个合成的小型「存量老库」。用预编译 CLI 直接扫描它，不需要连接真实服务器：

```bash
dbcanon scan \
  --url sqlite://fixtures/messy-demo/demo.db \
  --project-dir ./my-db-canon \
  --lang zh \
  --for claude,cursor,agents
```

产物包含注册表、`llms.txt`、`traps.md`、`schema.json`、各 AI 工具规则文件，以及可交互的 `dictionary.html` 与报告包。随后用这些产物启动零凭据 MCP：

```bash
dbcanon mcp ./my-db-canon
```

默认只暴露 5 个本地只读上下文工具：`list_tables`、`describe_table`、`search_semantics`、`get_traps`、`get_metrics`（Cursor / Claude Code / Codex 配置片段见 [docs/mcp.md](docs/mcp.md)）。可选的下一步：

```bash
dbcanon gate ./my-db-canon --min-column-coverage 60   # CI 门禁，未通过返回非零退出码
dbcanon scan --url sqlite://app.db --project-dir ./my-db-canon --diff
dbcanon diff ./my-db-canon
```

连接网络数据库时，密码通过环境变量（`DBCANON_POSTGRES_PASSWORD`、`DBCANON_MYSQL_PASSWORD`、`DBCANON_DORIS_PASSWORD`）或系统凭据库提供；密码绝不写入项目目录、`connection.json`、导出的上下文文件或日志。

### 方式 C — 从源码构建

见下文 [从源码构建与开发](#从源码构建与开发)。

## 生成的产物

| 产物 | 用途 |
| --- | --- |
| `llms.txt` | 精简的数据库概览、表索引、已确认概念与陷阱入口 |
| `traps.md` | 指标口径冲突、语义问题、跨表同名字段，以及应避开的临时/备份表 |
| `schema.json` | 经过校验的机器可读结构与语义契约（`schema_version: "v0.01"`） |
| `registry.yaml` | 人工确认的 canon、概念、字段映射、指标与问题状态 |
| `dictionary.html` | 单文件离线数据字典：缺注释计数、筛选、深链接、关联图与缺口清单 CSV |
| `knowledge/tables/*.md` | 每张表的 Markdown 文档，便于 Git 审阅与 AI 检索 |
| `.cursor/rules/db-context.mdc`、`CLAUDE.md`、`AGENTS.md`、`mcp.example.json` | 指定 `--for` 时生成的工具集成文件 |

## 从源码构建与开发

需要 Rust stable 与 Cargo；构建桌面端前端需要 Node.js 22 与 npm。

```bash
git clone https://github.com/xueyue1113/dbcanon
cd dbcanon

cargo run -p dbcanon-cli -- --help
cargo run -p dbcanon-cli -- scan \
  --url sqlite://fixtures/messy-demo/demo.db \
  --project-dir ./my-db-canon \
  --for claude,cursor,agents
```

使用全部数据库驱动编译并导出：

```bash
cargo run -p dbcanon-cli --all-features -- assets generate \
  --url "postgres://readonly_user@localhost:5432/analytics" \
  --out ./my-db-canon \
  --lang zh \
  --for claude,cursor,agents
```

### 桌面端

```bash
npm --prefix apps/desktop ci
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
cargo test -p dbcanon-desktop

bash scripts/build-app.sh               # release 构建，输出 target/release/dbcanon-desktop.exe
bash scripts/build-app.sh --debug       # 开发用 debug 构建
bash scripts/package-app.sh --release   # release + 安装包，输出 dist-release/
```

Windows 上 GNU windres 无法在含中文的路径下工作（`-I` 参数会被转成 ANSI 乱码，cpp 报 `Bad file descriptor`）。脚本会把 target 目录映射到 `%LOCALAPPDATA%\dbcanon\target\dbcanon-target-<hash>`（可用 `DBCANON_TARGET_LINK_BASE` 改基目录，或用 `DBCANON_TARGET_LINK` 指定完整路径）下的 junction，指向 `target/`，让编译器拿到的资源路径全是 ASCII；项目本身可以放在任意中文路径。

`[profile.release]` 使用 `opt-level="s"` + `lto="thin"` + `codegen-units=16` + `panic="unwind"` + `strip="symbols"`：单文件约 15 MB、当前 NSIS 安装包约 5.5 MB。不要改回 `lto=true` + `codegen-units=1` + `panic="abort"`，那组配置构建慢，且在这台机器上它的构建会死在 Windows 资源编译这一步。

### 验证

```bash
cargo test --workspace --exclude dbcanon-desktop
cargo test -p dbcanon-cli --all-features
cargo clippy --workspace --exclude dbcanon-desktop --all-targets -- -D warnings
node tests/architecture/no-comments.test.mjs
node tests/architecture/dependency-check.mjs
npm --prefix apps/desktop test
```

## 更新

GitHub Releases 是统一的更新来源。发布构建内置更新端点 `https://github.com/xueyue1113/dbcanon/releases/latest/download/latest.json`；桌面端在设置 → 更新管理中检查并原地安装已签名的更新。维护者可在本地打包前设置 `DBCANON_UPDATE_ENDPOINT`（或 `GOV_UPDATE_ENDPOINT`）指向镜像；仓库不包含任何服务器凭据。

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
