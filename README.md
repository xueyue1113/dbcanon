<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**Local-first, read-only, Git-native database governance and AI data contract workbench.**

Connect read-only to your databases, classify L1–L4 security levels and PII with UTC audit trails, enforce CI gates with SARIF 2.1.0, export ODCS v3.0.2 & dbt `schema.yml` contracts, and serve a zero-credential MCP server with SQL governance guardrails for Claude Code, Cursor, Codex, Windsurf, and Antigravity.

**Open Source (MIT) · Local-First · Read-Only by Construction · Low Memory · Zero OpenSSL**

~5.6 MB desktop installer · ~0.7 s cold start · < 50 MB RAM · 16,000-field dictionary in ~58 ms

[English](README.md) · [简体中文](README.zh-CN.md) · [Roadmap](ROADMAP.md) · [Contributing](CONTRIBUTING.md)

</div>

## Why dbcanon

Modern data teams face two painful extremes: heavyweight metadata platforms that demand Elasticsearch, Kafka, and gigabytes of RAM before you document a single table—or ad-hoc spreadsheets and AI coding agents guessing from undocumented columns and leaking PII into prompts.

`dbcanon` takes a first-principles approach: **one tiny native Rust binary** that reads metadata only (never business rows), stores every human decision in deterministic Git-friendly YAML, and plugs straight into your existing CI/CD, data contracts, and AI coding workflows.

- **Read-only by construction**: Every ad-hoc or MCP query passes the `dbcanon-sql` AST whitelist (top-level `SELECT` and non-recursive `WITH` only) plus driver-level read-only session enforcement (`readonly=1` for ClickHouse HTTP, read-only transactions for SQLx/SQLite). Write SQL, DDL, `EXPLAIN`, `SHOW`, `INTO OUTFILE`, and row locks are rejected before reaching any database.
- **L1–L4 Security Classification, Data Owners & PII Workflow**: Assign table/column security levels (`L1` Public to `L4` Restricted), Data Owners, business domains, and sorted tags in `governance.yaml`. Three-state PII confirmation (`suspected` → `confirmed` / `dismissed`) records reviewer identity and UTC `reviewed_at` timestamps, detects schema drift (`stale_tables` / `stale_columns`), and automatically masks sensitive sample values across AI exports and remediation docs.
- **Open Data Standards Out of the Box**: Export governed catalogs to Linux Foundation Bitol **ODCS v3.0.2** YAML contracts and **dbt v2 `schema.yml`** (with `not_null` / `unique` tests and governance `meta`) via `dbcanon contract`.
- **CI/CD Policy Gate with SARIF 2.1.0 & PR Scorecards**: `dbcanon gate` enforces comment coverage, conflict limits, snapshot freshness, zero unconfirmed PII, and zero unowned L3/L4 tables—emitting native **SARIF 2.1.0** for GitHub Code Scanning / Security tab, GitHub Actions `::error::` annotations, and Markdown PR scorecards (`docs/ci-governance-gate.yml`).
- **Zero-Credential AI-Native MCP Server**: `dbcanon mcp <dir>` serves `list_tables`, `describe_table` (enriched with L1–L4, Owner, PII, and mask policies), `search_semantics`, `get_traps`, `get_metrics`, `lint_sql_governance` (pre-execution AI SQL safety & PII audit), `find_join_path` (shortest-path BFS join discovery), `lineage_impact` (blast-radius hubs and ego-graphs), `search_ai_kb` / `explain_metric` (security-filtered AI Knowledge Base retrieval), and `get_governance_conflicts` (PII and policy contradiction checks) straight from local Git files—no database credentials required.
- **One-Command Diagnostics (`dbcanon doctor`)**: Verifies compiled read-only drivers, snapshot integrity, `governance.yaml` syntax & drift, PII/owner backlog, `gate.json` status, and `registry.yaml` readiness with concrete next-step commands.
- **Pure-Rust TLS & Low Memory Footprint**: Zero `openssl` / `openssl-sys` dependencies; `O(T + I)` inverted-token catalog indexing; single-file offline HTML dictionary renders 16,000+ fields in ~58 ms.

## Architecture & Ecosystem Comparison

| Capability | **dbcanon** | OpenMetadata | DataHub | dbt Docs | Atlas | SchemaSpy |
| --- | --- | --- | --- | --- | --- | --- |
| **Deployment & RAM** | Single Rust binary + optional ~5.6 MB desktop app (< 50 MB RAM) | JVM + Search + DB + Airflow (4–8+ GB RAM) | Microservices + Kafka + ES + GMS (8–16+ GB RAM) | Python CLI / Cloud (project-scoped) | Single Go binary (schema migrations) | JVM + JDBC JAR |
| **Read-Only Guarantee** | 3-layer: AST whitelist + read-only session + query kill hook | Connector-dependent | Ingestion-dependent | Read/Write transforms | Schema DDL apply tool | JDBC metadata read |
| **Git-Native & Drift Audit** | `registry.yaml` + `governance.yaml` + stale-entry audit & prune | DB-backed UI state | DB-backed UI state | Git YAML for dbt models only | HCL/SQL migration state | Stateless HTML regen |
| **PII & L1–L4 Masking** | Built-in L1–L4, Owner, 3-state PII + UTC audit + export masking | Enterprise profiler & tags | Tags & glossary | Manual `meta` tags | None | None |
| **Open Standards** | **ODCS v3.0.2**, **dbt `schema.yml`**, **SARIF 2.1.0**, `llms.txt` | OpenMetadata JSON schema | GraphQL / GMS models | dbt `manifest.json` | HCL / SQL | HTML / XML |
| **AI & MCP Guardrails** | Zero-credential MCP + `lint_sql_governance` + `find_join_path` | Hosted MCP (requires server) | Hosted MCP (requires server) | None built-in | None | None |
| **Multi-DB Reach** | 5 native engines + 10+ wire-compatible dialects | 90+ connectors (heavy) | 80+ connectors (heavy) | Warehouse adapters | 10+ SQL engines | JDBC drivers |

## Supported Databases & Wire-Protocol Ecosystem

`dbcanon` ships 5 native pure-Rust read-only drivers and supports 10+ compatible enterprise engines through wire-protocol adapters:

| Native Driver | Cargo Feature | Default Port | Transport & TLS | Compatible Engines (Wire-Protocol) |
| --- | --- | --- | --- | --- |
| **SQLite** | `sqlite` (default) | Local file | Embedded `rusqlite` | SQLite 3 |
| **PostgreSQL** | `postgres` | `5432` | `sqlx` + `rustls` | Amazon Redshift, CockroachDB, Greenplum, KingbaseES, openGauss, Neon, Supabase |
| **MySQL** | `mysql` | `3306` | `sqlx` + `rustls` | MariaDB, TiDB, OceanBase (MySQL mode), PolarDB, PlanetScale |
| **Apache Doris** | `doris` | `9030` | `sqlx` + `rustls` | StarRocks |
| **ClickHouse** | `clickhouse` | `8123` / `8443` | HTTP `JSONCompact` + `rustls` | ClickHouse Cloud, self-hosted ClickHouse |

Want another native driver (DuckDB, Snowflake, BigQuery, Trino, Oracle, SQL Server)? Open a [New Driver Request](.github/ISSUE_TEMPLATE/new_driver_request.yml) or follow our 5-step driver guide in [CONTRIBUTING.md](CONTRIBUTING.md).

## 30-Second Quick Start

### 1. Run on the bundled synthetic demo (no database server needed)

```bash
sqlite3 demo.db < fixtures/messy-demo/schema.sql
sqlite3 demo.db < fixtures/messy-demo/seed.sql

cargo run -p dbcanon-cli -- scan demo.db --project-dir ./demo-project
cargo run -p dbcanon-cli -- doctor ./demo-project
cargo run -p dbcanon-cli -- report ./demo-project
```

### 2. Classify L1–L4, confirm PII, and audit drift from CLI

```bash
dbcanon policy set-table ./demo-project --table orders --level L3 --owner data-platform --domain commerce --tags core,revenue
dbcanon policy confirm-pii ./demo-project --table users --column mobile_phone --category phone --mask partial --by alice
dbcanon policy audit ./demo-project --strict
dbcanon policy prune-stale ./demo-project --dry-run
```

### 3. Enforce CI Gate (SARIF 2.1.0 + PR Scorecard) & Export Contracts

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

### 4. Connect AI Coding Agents via Zero-Credential MCP

```bash
dbcanon mcp ./demo-project
```

Exposed MCP tools: `list_tables`, `describe_table`, `search_semantics`, `get_traps`, `get_metrics`, `lint_sql_governance`, `find_join_path`, `lineage_impact`, `search_ai_kb`, `explain_metric`, `get_governance_conflicts` (plus opt-in `query_readonly` only when `--allow-readonly-query` is passed).

## CLI Command Reference

| Command | Purpose |
| --- | --- |
| `dbcanon drivers` | List compiled read-only database drivers in this binary |
| `dbcanon scan` | Scan catalog metadata (and optional aggregate profiles) into a project directory |
| `dbcanon doctor [DIR]` | Run read-only diagnostics on drivers, snapshot, `governance.yaml`, `gate.json`, and registry |
| `dbcanon policy <subcmd>` | Manage L1–L4 levels, Data Owners, PII confirmations (`confirm-pii`/`dismiss-pii`), `status`, `audit`, `prune-stale` |
| `dbcanon gate <DIR>` | Evaluate governance thresholds; export JSON, Markdown scorecard, GitHub annotations, and SARIF 2.1.0 |
| `dbcanon contract <DIR>` | Export ODCS v3.0.2 YAML contracts or dbt v2 `schema.yml` |
| `dbcanon report <DIR>` | Build offline `dictionary.html`, `remediation.md`, `llms.txt`, `traps.md`, `schema.json`, and agent rules |
| `dbcanon mcp <DIR>` | Start stdio read-only MCP server with SQL governance linting and join-path discovery |
| `dbcanon diff` | Compare snapshots or registries to inspect schema drift |
| `dbcanon patrol` | Archive snapshots, diff against previous runs, retain/prune history, commit to Git, and notify |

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

- **Roadmap**: See [ROADMAP.md](ROADMAP.md) for v0.1–v1.0 milestones and open co-creation tracks.
- **Contributing**: Read [CONTRIBUTING.md](CONTRIBUTING.md) for the workspace architecture, 5-step driver guide, and PR checklist.
- **Good First Issues**: Check [Good First Issues](.github/ISSUE_TEMPLATE/good_first_issue.md) or browse issues labeled `good first issue` and `help wanted`.
- **Security**: Report vulnerabilities privately via [SECURITY.md](SECURITY.md).
- **Code of Conduct**: All contributors participate under [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## License

MIT License — see [LICENSE](LICENSE) and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
