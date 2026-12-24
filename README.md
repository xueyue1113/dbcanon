<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**Local-first, read-only, Git-native database governance and AI data contract workbench.**

Connect read-only to your databases, trace deterministic SQL lineage, classify L1–L4 security levels and PII with UTC audit trails, enforce CI gates with SARIF 2.1.0, export ODCS v3.0.2 & dbt `schema.yml` contracts, and serve a zero-credential MCP server for Claude Code, Cursor, Codex, Windsurf, and Antigravity.

![Release](https://img.shields.io/badge/release-v0.1.15-10b981?style=flat-square)
![License](https://img.shields.io/badge/license-Apache--2.0%20%2B%20NOTICE-2563eb?style=flat-square)
![TLS](https://img.shields.io/badge/TLS-pure%20Rust%20(zero%20OpenSSL)-0f172a?style=flat-square)
![CI](https://img.shields.io/github/actions/workflow/status/xueyue1113/dbcanon/ci.yml?branch=main&style=flat-square&label=CI)

**Apache-2.0 + NOTICE · Local-First · Read-Only by Construction · Low Memory · Zero OpenSSL**

~5.6 MB desktop installer · ~0.7 s cold start · < 50 MB RAM · 16,000-field dictionary in ~58 ms

[English](README.md) · [简体中文](README.zh-CN.md) · [Changelog](docs/CHANGELOG-v0.1.15.md) · [Roadmap](docs/ROADMAP.md) · [Vision & Trust](docs/VISION-AND-TRUST.md) · [Contributing](CONTRIBUTING.md)

> If dbcanon helps you or your team, please consider giving it a Star ⭐ on GitHub!

</div>

## UI Preview

![dbcanon Desktop — Data Assets Overview](docs/assets/workbench-overview-en.png)

![dbcanon Desktop — Issue Triage Workbench](docs/assets/workbench-issues-en.png)

## Why dbcanon

Modern data teams face two painful extremes: heavyweight metadata platforms that demand Elasticsearch, Kafka, and gigabytes of RAM before you document a single table—or ad-hoc spreadsheets and AI coding agents guessing from undocumented columns and leaking PII into prompts.

`dbcanon` takes a first-principles approach: **one tiny native Rust binary** that reads metadata only (never business rows), stores every human decision in deterministic Git-friendly YAML, and plugs straight into your existing CI/CD, data contracts, and AI coding workflows.

| Pillar | What `v0.1.15` Delivers |
| --- | --- |
| **Read-Only Security by Construction** | Every ad-hoc or MCP query passes the `dbcanon-sql` AST whitelist (single top-level `SELECT` or non-recursive `WITH` only) plus driver-level read-only sessions and query timeouts. Write SQL, DDL, `EXPLAIN`, `SHOW`, `INTO OUTFILE`, and row locks are rejected before reaching any database. Credentials live in the OS keyring. |
| **5 Native Pure-Rust Drivers** | PostgreSQL, MySQL, Apache Doris, ClickHouse, and SQLite with pure-Rust `rustls` TLS and zero OpenSSL dependency, covering 10+ wire-compatible engines. |
| **Deterministic SQL Lineage** | Preprocesses scheduler placeholders, parses SQL deterministically into table and column formula chains, reconciles ghost tables, deduplicates issues, and supports batch review plus single-script AI repair. |
| **L1–L4, Data Owners & PII Audit** | Manage table/column `L1`–`L4` levels, owners, domains, and tags in `governance.yaml`. Three-state PII confirmation (`suspected` → `confirmed` / `dismissed`) records reviewer identity and UTC `reviewed_at` timestamps and automatically masks exports. |
| **Open Standards & CI Policy Gate** | Export and validate Linux Foundation Bitol **ODCS v3.0.2** YAML (`dbcanon contract --check`) and export **dbt v2 `schema.yml`**. Run `dbcanon gate` & `dbcanon diff --env-from/--env-to --markdown` in CI to emit **SARIF 2.1.0**, GitHub Actions annotations, and Markdown PR scorecards. |
| **Dual-Theme Design System** | **Apple Liquid Glass** (light) and **Smoked Obsidian** (dark), paired with 4 accent palettes (`emerald`, `sapphire`, `graphite`, `amber`) and 2 density modes (`comfortable`, `compact`). |
| **Zero-Credential MCP Server** | `dbcanon mcp <dir>` serves **19 read-only/local MCP tools** straight from local Git files—no database credentials required (optional opt-in `query_readonly`). |

## Core Workspaces

`dbcanon` organizes database governance into 8 cohesive desktop workspaces backed by Git-friendly files:

1. **Overview (Today's Action Desk)**: Health metrics, effective meaning coverage, source comment coverage, status/owner filters, and copy-ready PR summaries.
2. **Tables & Views**: Browsable catalog with ego upstream/downstream lineage cards and Git-persisted field note metadata (`updated_at` / `updated_by`).
3. **Issue List**: Streaming keyboard-driven triage across conflicts, evidence-backed prefills, and suggestions, with cross-table sync preview and undo.
4. **Semantic Check**: Sample-based consistency checks with reusable template presets and one-click write-back notes.
5. **Data Lineage**: Deterministic SQL parser with placeholder preprocessing, ghost-table reconciliation, column formula chains, batch review, and single-script AI repair.
6. **Patrol & Archives**: Scheduled snapshot archiving, schema drift diffs, Git auto-commit, and downstream DWS/ADS blast-radius linked notifications.
7. **Read-Only Query Workbench**: Multi-tab SQL console guarded by the `dbcanon-sql` AST whitelist and driver read-only sessions.
8. **Export Center**: Five flagship export presets with `L1`–`L4` ceiling filtering and `BusinessSafe` masking audience.

## Flagship Export Presets (5 Scenarios)

| Preset | Output Directory | Highlights |
| --- | --- | --- |
| **Offline HTML Data Dictionary 2.0** | `report/` (`报告/` in zh) | Single-file offline portal with dual theme, `Cmd/Ctrl+K` quick search, mini-lineage SVG, Business/Dev view toggle, and print stylesheet. |
| **Obsidian / Wiki Knowledge Base** | `kb-wiki/` | Bi-directional `[[wikilink]]` Markdown vault with YAML frontmatter and structured table dossiers. |
| **Dify / RAG Vector Knowledge Base** | `kb-rag/` | Chunk-safe Markdown splitting tuned for retrieval pipelines with SHA-256 manifest checksums. |
| **Feishu / Notion Clean Import** | `kb-feishu-notion/` | Sanitized, import-ready Markdown hierarchy tailored for team wikis and docs platforms. |
| **Excel CSV Bundle** | `csv-bundle/` | UTF-8 BOM CSV deliverables ready to open directly in Excel without encoding glitches. |

All presets support audience-aware **`BusinessSafe` masking** and `L1`–`L4` security ceiling filtering so sensitive metadata never leaks to unintended readers or RAG indexes.

## Architecture & Ecosystem Comparison

| Capability | **dbcanon** | OpenMetadata | DataHub | dbt Docs | Atlas | SchemaSpy |
| --- | --- | --- | --- | --- | --- | --- |
| **Deployment & RAM** | Single Rust binary + ~5.6 MB desktop app (< 50 MB RAM) | JVM + Search + DB + Airflow (4–8+ GB RAM) | Microservices + Kafka + ES + GMS (8–16+ GB RAM) | Python CLI / Cloud (project-scoped) | Single Go binary (schema migrations) | JVM + JDBC JAR |
| **Read-Only Guarantee** | 3-layer: AST whitelist + read-only session + query timeout | Connector-dependent | Ingestion-dependent | Read/Write transforms | Schema DDL apply tool | JDBC metadata read |
| **Git-Native & Drift Audit** | `registry.yaml` + `governance.yaml` + stale-entry audit & prune | DB-backed UI state | DB-backed UI state | Git YAML for dbt models only | HCL/SQL migration state | Stateless HTML regen |
| **PII & L1–L4 Masking** | Built-in L1–L4, Owner, 3-state PII + UTC audit + `BusinessSafe` exports | Enterprise profiler & tags | Tags & glossary | Manual `meta` tags | None | None |
| **Open Standards** | **ODCS v3.0.2**, **dbt `schema.yml`**, **SARIF 2.1.0**, `llms.txt` | OpenMetadata JSON schema | GraphQL / GMS models | dbt `manifest.json` | HCL / SQL | HTML / XML |
| **AI & MCP Guardrails** | Zero-credential MCP (19 tools) + `lint_sql_governance` + lineage, impact, feedback & Policy-as-Code tools | Hosted MCP (requires server) | Hosted MCP (requires server) | None built-in | None | None |
| **Multi-DB Reach** | 5 native engines + 10+ wire-compatible dialects | 90+ connectors (heavy) | 80+ connectors (heavy) | Warehouse adapters | 10+ SQL engines | JDBC drivers |

## Supported Databases & Wire-Protocol Ecosystem

`dbcanon` ships 5 native pure-Rust read-only drivers with zero OpenSSL dependencies:

| Native Driver | Cargo Feature | Default Port | Transport & TLS | Compatible Engines (Wire-Protocol) |
| --- | --- | --- | --- | --- |
| **SQLite** | `sqlite` (default) | Local file | Embedded `rusqlite` | SQLite 3 |
| **PostgreSQL** | `postgres` | `5432` | `sqlx` + `rustls` | Amazon Redshift, CockroachDB, Greenplum, KingbaseES, openGauss, Neon, Supabase |
| **MySQL** | `mysql` | `3306` | `sqlx` + `rustls` | MariaDB, TiDB, OceanBase (MySQL mode), PolarDB, PlanetScale |
| **Apache Doris** | `doris` | `9030` | `sqlx` + `rustls` | StarRocks |
| **ClickHouse** | `clickhouse` | `8123` / `8443` | HTTP `JSONCompact` + `rustls` | ClickHouse Cloud, self-hosted ClickHouse |

Want another native driver (DuckDB, Snowflake, BigQuery, Trino, Oracle, SQL Server)? Open a [New Driver Request](.github/ISSUE_TEMPLATE/driver_request.yml) or follow our 5-step driver guide in [CONTRIBUTING.md](CONTRIBUTING.md).

## Zero-Credential MCP Server

Start the stdio MCP server straight from your local Git-tracked project directory—no database credentials required:

```bash
dbcanon mcp ./demo-project
```

`v0.1.15` exposes **20 read-only/local MCP tools** by default (verified against `crates/dbcanon-cli/src/mcp/schema.rs`):

- **Catalog & Semantics**: `list_tables`, `describe_table`, `search_semantics`, `get_traps`, `get_metrics`
- **Lineage, Impact & Feedback**: `get_table_lineage`, `list_lineage_issues`, `lineage_impact`, `get_column_impact`, `get_lineage_feedback`
- **AI-to-Human Governance, Rules & Federation**: `request_human_review`, `list_ai_requests`, `audit_field_standards`, `check_custom_rules`, `diff_environments` *(new in v0.1.15)*
- **AI Governance & KB Guardrails**: `lint_sql_governance`, `find_join_path`, `search_ai_kb`, `explain_metric`, `get_governance_conflicts`
- **Opt-In Query**: `query_readonly` is exposed **only** when `--allow-readonly-query` is explicitly passed, and remains guarded by the `dbcanon-sql` AST whitelist and row/timeout clamps.

## 30-Second Quick Start

### 1. Run on the bundled synthetic demo (no database server needed)

```bash
sqlite3 demo.db < fixtures/messy-demo/schema.sql
sqlite3 demo.db < fixtures/messy-demo/seed.sql

cargo run -p dbcanon-cli -- scan demo.db --project-dir ./demo-project
cargo run -p dbcanon-cli -- doctor ./demo-project
cargo run -p dbcanon-cli -- report ./demo-project
```

### 2. Analyze, check, and export SQL lineage from CLI

```bash
dbcanon lineage analyze ./demo-project ./sql-scripts
dbcanon lineage check ./demo-project
dbcanon lineage export ./demo-project --format mermaid
```

### 3. Classify L1–L4, confirm PII, and audit drift

```bash
dbcanon policy set-table ./demo-project --table orders --level L3 --owner data-platform --domain commerce --tags core,revenue
dbcanon policy confirm-pii ./demo-project --table users --column mobile_phone --category phone --mask partial --by alice
dbcanon policy audit ./demo-project --strict
dbcanon policy prune-stale ./demo-project --dry-run
```

### 4. Enforce CI Gate (SARIF 2.1.0 + PR Scorecard) & Export Contracts

```bash
dbcanon gate ./demo-project \
  --min-column-coverage 80 \
  --max-unconfirmed-pii 0 \
  --max-unowned-sensitive 0 \
  --sarif ./governance-gate.sarif \
  --github-annotations \
  --markdown

dbcanon contract ./demo-project --format odcs --out ./contracts/odcs
dbcanon contract ./demo-project --format dbt --out ./contracts/schema.yml
```

## CLI Command Reference

| Command | Purpose |
| --- | --- |
| `dbcanon drivers` | List compiled read-only database drivers in this binary |
| `dbcanon scan` | Scan catalog metadata (and optional aggregate profiles) into a project directory |
| `dbcanon doctor [DIR]` | Run read-only diagnostics on drivers, snapshot, `governance.yaml`, `gate.json`, and registry |
| `dbcanon lineage <subcmd>` | Run `analyze`, `check`, or `export` (Mermaid / CSV / Markdown) on SQL lineage graphs |
| `dbcanon policy <subcmd>` | Manage L1–L4 levels, Data Owners, PII confirmations (`confirm-pii`/`dismiss-pii`), `status`, `audit`, `prune-stale` |
| `dbcanon gate <DIR>` | Evaluate governance thresholds; export JSON, Markdown scorecard, GitHub annotations, and SARIF 2.1.0 |
| `dbcanon contract <DIR>` | Export ODCS v3.0.2 YAML contracts or dbt v2 `schema.yml` |
| `dbcanon report <DIR>` | Build offline `dictionary.html`, `remediation.md`, `llms.txt`, `traps.md`, `schema.json`, and agent rules |
| `dbcanon mcp <DIR>` | Start stdio read-only MCP server (13 tools by default; opt-in `query_readonly`) |
| `dbcanon diff` | Compare snapshots or registries to inspect schema drift |
| `dbcanon patrol` | Archive snapshots, diff against previous runs, retain/prune history, commit to Git, and notify with downstream impact radius |

## Build from Source & Development

```bash
cargo test --workspace --exclude dbcanon-desktop
cargo test -p dbcanon-cli --all-features
cargo test -p dbcanon-desktop

cd apps/desktop
npm install
npm run typecheck
npm test
npm run build
```

For Windows non-ASCII checkout paths, build the desktop bundle via:

```bash
bash scripts/build-app.sh
bash scripts/package-app.sh --release
```

## Community & Co-Creation

`dbcanon` is built in the open for data engineers, DBAs, analytics engineers, and AI platform teams worldwide.

- **Changelog**: See [docs/CHANGELOG-v0.1.2.md](docs/CHANGELOG-v0.1.2.md) (and [v0.1.1](docs/CHANGELOG-v0.1.1.md), [v0.1.0](docs/CHANGELOG-v0.1.0.md)).
- **Roadmap**: See [ROADMAP.md](ROADMAP.md) for milestones and open co-creation tracks.
- **Contributing**: Read [CONTRIBUTING.md](CONTRIBUTING.md) for workspace architecture, the 5-step driver guide, and PR checklist.
- **Good First Issues**: Check [Good First Issues](.github/ISSUE_TEMPLATE/good_first_issue.md) or browse issues labeled `good first issue` and `help wanted`.
- **Security**: Report vulnerabilities privately via [SECURITY.md](SECURITY.md).
- **Code of Conduct**: All contributors participate under [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## License & Commercial Attribution

`dbcanon` is licensed under the **Apache License 2.0 + `NOTICE` mandatory attribution**.

- Commercial use, redistribution, and derivative works are permitted under Apache-2.0, **provided that author attribution (`薛岳`) and the `NOTICE` file are retained**.
- For commercial white-labeling (removing UI attribution) or enterprise collaboration, please contact the author directly.
- See [LICENSE](LICENSE), [NOTICE](NOTICE), and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for details.

---

<div align="center">

**If dbcanon helps you or your team, please consider giving it a Star ⭐ on GitHub!**

</div>
