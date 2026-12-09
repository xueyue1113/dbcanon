<div align="center">

# gov

**一个人加 AI，把一家企业的数据讲清楚。**

只读连上存量数据库 → 一键扫出数据字典、同名字段和缺口台账 → 人确认 → 发布成 Markdown 知识库。

开源 · 本地优先 · 只读 · 不需要服务端

![Rust](https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white)
![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![License](https://img.shields.io/badge/license-MIT-3DA639)
![Mode](https://img.shields.io/badge/mode-read--only-1F6FEB)
![Local first](https://img.shields.io/badge/data-local--first-6E40C9)

![SQLite](https://img.shields.io/badge/SQLite-003B57?logo=sqlite&logoColor=white)
![Doris](https://img.shields.io/badge/Doris-0052CC?logoColor=white)
![MySQL](https://img.shields.io/badge/MySQL-planned-9CA3AF?logo=mysql&logoColor=white)

</div>

---

## 为什么是 gov

数据库客户端已经够多了，缺的不是又一个能跑 SQL 的窗口——是**把库里的意思整理出来**的那一步。

| | |
| --- | --- |
| **不是数据库客户端**<br>不做行编辑、事务、整库导出。它只读、只整理知识，产出物是能进 Git 的 Markdown。 | **一个人 + 一个 AI 就够**<br>没有账号体系、没有审批流、没有云同步、没有多租户。桌面应用加一条命令行，装在你自己机器上。 |
| **只读写在代码里**<br>连接默认只读，写语句在发出去之前被拦下；不生成可直接执行的修复脚本，只给建议。 | **先出结论，再谈工具**<br>几百张表的库，一次扫描就得到字段清单、同名字段索引和分优先级的问题台账，每条都能定位到表、字段和下一步动作。 |

连接与凭据的做法参考了 [DBX](https://github.com/t8y2/dbx)：单一核心、独立驱动、密码信封加密。gov 的产品方向是数据治理，不是再做一个数据库管理器。

## 核心能力

### 一键扫描

表、视图、字段、注释、主键与唯一键一次扫清；外部注释文件（`annotations.yaml`）可以叠加到扫描结果上。只采元数据与聚合画像，不读业务行。

### 数据字典与缺口台账

- 字段清单：每个字段的表、类型、注释与来源
- 同名字段索引：哪些字段名跨了几张表，注释是否一致
- 缺口分析：缺注释、注释冲突、同名不同义、低信息注释——每条都有严重度、动作和优先级
- 覆盖率口径显式标注：没采到画像就说没采到，不把「没采到」当「没问题」

### Markdown 知识库

每个表生成一页 Markdown，带字段表与证据，可以直接提交进 Git、给同事看、给 AI 读。

### 变更复核

二次扫描对比结构变化，只报新增/变化/消失的对象；人工确认过的结论优先，重扫不会覆盖。

### AI 建议，人确认

可选接入任意 OpenAI 兼容模型：AI 只产「建议对象」，写入结论必须走人工确认路径。没配模型时，规则流程照常可用。

### 只读问数（辅助）

SQL 编辑器、只读安全校验、结果表格与执行历史。用途是验证整理结果，不是产品主线。

### 凭据安全

连接配置存在应用数据目录的本地库 `gov.db`（可用 `GOV_DATA_DIR` 改位置）；密码用 AES-256-GCM 信封加密，主密钥存放在操作系统凭据库（Windows Credential Manager / macOS Keychain / Linux Secret Service）。密码不进环境变量、不进项目目录、不进日志。

## 快速开始

需要 Rust stable 与 Cargo。构建桌面端还需要 Node.js 与 npm（仅构建期）。不需要 Docker、Java 或独立数据库服务。

```bash
git clone https://github.com/xueyue88888888-arch/gov
cd gov

cargo run -p gov-cli -- --help
```

桌面端（Windows 可双击 `启动gov.cmd`，首次会自动构建）：

```bash
bash scripts/build-app.sh
```

然后指向自己的库即可体验完整流程。示例库 `fixtures/messy-demo/` 是虚构的 SQLite 库，埋了四类语义陷阱，用来验证归并规则。

## 安装与构建

```bash
cargo check --workspace
cargo test --workspace
node tests/architecture/no-comments.test.mjs

cd apps/desktop
npm install
npm run build
```

驱动按 Cargo feature 编译：

```bash
cargo check -p gov-cli --no-default-features --features sqlite
cargo check -p gov-cli --no-default-features --features doris
```

- SQLite：内置，默认可用
- Doris：已实现（只读元数据 + 只读查询）
- MySQL：驱动在路线图上，当前为占位 crate

Windows GNU 工具链下打包桌面端需要 `windres`。`scripts/build-app.sh` 会尝试从本机 LLVM 目录复制一份，也可以用 `GOV_LLVM_WINDRES` 指定路径。

## 用自己的真实库跑（只在本机）

- 指向自己的库（只读账号即可）就能体验完整流程：扫描 → 数据字典 → 缺口 → Markdown 知识库。
- 快照、生成资产、导出结果、连接配置和凭据都留在本地数据目录或你指定的输出目录，默认已被 `.gitignore` 排除。
- 不要把真实快照、生成资产或任何客户数据提交进仓库；公开示例与测试只使用 `fixtures/messy-demo` 的合成数据。

## 架构

```text
gov-desktop ─┐
             ├──> gov-core ───> gov-driver ───> gov-types
gov-cli ─────┘       │              ▲
                     ├──> gov-sql ──┘
                     ├──> gov-ai ───> gov-types
                     └──> gov-export ─> gov-types

gov-drivers ─> gov-driver-sqlite / gov-driver-mysql / gov-driver-doris ─> gov-driver + gov-types
```

| 位置 | 职责 |
| --- | --- |
| `crates/gov-types` | 稳定 DTO、错误类型、连接与资产模型 |
| `crates/gov-sql` | 方言、指标抽取、只读安全校验 |
| `crates/gov-driver` | 驱动 trait 与统一查询契约 |
| `crates/gov-driver-sqlite` | SQLite 驱动 |
| `crates/gov-driver-doris` | Doris 驱动 |
| `crates/gov-driver-mysql` | MySQL 驱动（占位，规划中） |
| `crates/gov-drivers` | 驱动注册表 |
| `crates/gov-query` | 只读查询服务、校验、历史与摘要 |
| `crates/gov-core` | 扫描、概念、指标、问题、快照、资产编排 |
| `crates/gov-ai` | 可选 OpenAI 兼容模型适配 |
| `crates/gov-export` | YAML / JSON / CSV / Markdown / HTML 导出 |
| `crates/gov-cli` | 命令行入口 |
| `crates/gov-desktop` | Tauri 2 桌面壳与本地连接存储 |
| `apps/desktop` | Vue 3 + TypeScript 工作台 |

下层不得反向依赖上层：核心不依赖具体数据库 SDK，SQL 模块不连接数据库，桌面端与 CLI 不复制业务逻辑。

## 开发约束

- 源码零注释（Rust / SQL / TS / Vue / CSS / 配置），说明写在 Markdown；`node tests/architecture/no-comments.test.mjs` 会拦截。
- 不把真实客户数据、连接信息、密码或模型密钥提交到仓库；公开测试只使用合成夹具。
- 不用模型输出覆盖人工已确认的概念与指标。
- 不把「解析失败」静默当成「没有问题」。
- 不把「单元测试通过」写成「所有数据库版本已实测」。

## 路线图

- MySQL 驱动实现（连接、元数据、只读执行）
- AI 批量解释与批量复核
- 治理评分与趋势
- 知识库发布：从本地 Markdown 到可检索的静态站

## 许可证

[MIT](LICENSE)。设计参考与第三方代码边界见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

本仓库不包含任何客户数据；示例数据全部为合成。