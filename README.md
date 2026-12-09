# gov

**一个人加 AI，把一家企业的数据讲清楚。**

gov 是一个开源、轻量、本地优先的桌面工具（桌面端 + 命令行）：只读连上一个存量数据库，把散落的表、字段、注释和 SQL 整理成一份可复核的数据字典与缺口台账，再由人确认，最后发布成 Markdown 知识库。

不需要服务端、不需要账号、不需要云同步。连接配置和密码只留在你自己的机器上。

## 它不是什么

- **不是 DBX 的克隆**。连接与凭据的底座参考了 [DBX](https://github.com/t8y2/dbx) 的做法（单一核心、独立驱动、密码信封加密），但产品方向是数据治理，不是数据库客户端。
- **不是通用数据库客户端**。不提供行编辑、事务、导出整库这类能力；它只读、只整理知识。
- **不是多团队平台**。没有账号体系、审批流、权限平台、多租户。一个人的工作台，AI 是助手。

## 核心能力

| 能力 | 说明 |
| --- | --- |
| 只读连接 | SQLite、MySQL、Doris，按 Cargo feature 编译；未编译的驱动不注册、不显示。写入语句在发出前被拦截。 |
| 一键盘点 | 表、视图、字段、注释、主键与唯一键一次扫清；外部注释文件可叠加。 |
| 数据字典与缺口 | 字段清单、同名字段索引、注释缺失与冲突、低信息注释，每条都可定位、有严重度、有下一步。 |
| Markdown 知识库 | 每个表生成一页 Markdown，带字段表与证据；可直接进 Git。 |
| 变更复核 | 二次扫描对比结构变化，人工确认优先，重扫不覆盖已确认结论。 |
| AI 建议、人确认 | 可选接入 OpenAI 兼容模型，只产出「建议」；写入结论必须经过人工确认。未配置模型时规则流程照常可用。 |

只读问数（SQL 编辑器 + 结果表格）是辅助能力，用来验证整理结果，不是产品主线。

## 只读边界

- 只读连接、只读元数据、只读查询；不执行写操作，不产出可直接执行的修复脚本。
- 只采集元数据与聚合画像，不采集业务行数据。
- 采集失败、画像缺失会显式标注，不把「没采到」当成「没有问题」。

## 用自己的真实库跑（只在本机）

- 指向自己的库（只读账号即可）就能体验完整流程：扫描 → 数据字典 → 缺口 → Markdown 知识库。
- 快照、生成资产、导出结果、连接配置和凭据都留在本地数据目录或你指定的输出目录，默认已被 `.gitignore` 排除。
- 不要把真实快照、生成资产或任何客户数据提交进仓库；公开示例与测试只使用 `fixtures/messy-demo` 的合成数据。

## 快速开始

构建要求：Rust stable + Cargo；构建桌面前端需要 Node.js 与 npm（仅构建期）。不需要 Docker、Java 或独立数据库服务。

```bash
cargo check --workspace
cargo test --workspace
node tests/architecture/no-comments.test.mjs
cargo run -p gov-cli -- --help
```

默认只启用 SQLite 驱动，其他驱动按需开启：

```bash
cargo check -p gov-cli --no-default-features --features mysql
cargo check -p gov-cli --no-default-features --features doris
```

## 运行桌面应用

生产运行（内嵌前端、独立进程、含 Doris 驱动，打开即用）：

```bash
bash scripts/build-app.sh
target/release/gov-desktop.exe
```

Windows 下可直接双击仓库根目录的 `启动gov.cmd`（缺失时会自动构建再启动）。

开发运行（前端热更新，需要两个终端）：

```bash
cd apps/desktop && npm install && npm run dev
cargo run -p gov-desktop --features doris
```

说明：`cargo build` 的 debug 版是开发模式，会去连 `http://localhost:1420`；要独立运行请用上面的 release 构建。Windows GNU 工具链若在 `windres` 资源编译阶段报错，执行一次 `cargo clean -p gov-desktop` 后重试即可。

`fixtures/messy-demo/` 是一个虚构的 SQLite 库，故意埋了四类语义陷阱（同义不同名、同注释不同义、通用注释、同名不同义），用来验证归并规则。示例数据全部是合成数据。

## 连接与凭据

- 连接配置存在应用数据目录的本地库 `gov.db`（可用 `GOV_DATA_DIR` 改位置）。
- 密码用 AES-256-GCM 信封加密写入本地库，主密钥存放在操作系统凭据库（Windows Credential Manager / macOS Keychain / Linux Secret Service）；明文只在建立连接时短暂存在内存。
- 密码不进环境变量、不进项目目录、不进配置文件、不进日志。
- 只读是默认也是唯一模式。
- 命令行与无头场景保留 `GOV_DORIS_PASSWORD` 作为兜底，不是产品默认路径。

## 目录与依赖方向

```text
gov-desktop ─┐
             ├──> gov-core ───> gov-driver ───> gov-types
gov-cli ─────┘       │              ▲
                     ├──> gov-sql ──┘
                     ├──> gov-ai ───> gov-types
                     └──> gov-export ─> gov-types

gov-drivers ─> gov-driver-sqlite / gov-driver-mysql / gov-driver-doris ─> gov-driver + gov-types
```

```text
crates/
  gov-types/          稳定 DTO、错误类型、连接与资产模型
  gov-sql/            方言、指标抽取、只读安全校验
  gov-driver/         驱动 trait 与统一查询契约
  gov-driver-sqlite/  SQLite 驱动
  gov-driver-mysql/   MySQL 驱动
  gov-driver-doris/   Doris 驱动
  gov-drivers/        驱动注册表
  gov-query/          只读查询服务、校验、历史与摘要
  gov-core/           扫描、概念、指标、问题、快照、资产编排
  gov-ai/             可选 OpenAI 兼容模型适配
  gov-export/         YAML / JSON / CSV / Markdown / HTML 导出
  gov-cli/            命令行入口
  gov-desktop/        Tauri 2 桌面壳与本地连接存储
apps/desktop/         Vue 3 + TypeScript 工作台
fixtures/messy-demo/  虚构的 SQLite 示例库
tests/architecture/   依赖方向与零注释检查
```

下层不得反向依赖上层：核心不依赖具体数据库 SDK，SQL 模块不连接数据库，桌面端与 CLI 不复制业务逻辑。

## 开发约束

- 源码零注释（Rust / SQL / TS / Vue / CSS / 配置），说明写在 Markdown；`node tests/architecture/no-comments.test.mjs` 会拦截。
- 不把真实客户数据、连接信息、密码或模型密钥提交到仓库；公开测试只使用合成夹具。
- 不用模型输出覆盖人工已确认的概念与指标。
- 不把「解析失败」静默当成「没有问题」。
- 不把「单元测试通过」写成「所有数据库版本已实测」。

## 许可证

[MIT](LICENSE)。设计参考与第三方代码边界见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

本仓库不包含任何客户数据；示例数据全部为合成。