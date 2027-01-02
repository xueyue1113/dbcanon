<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**Lightweight, local-first, read-only, Git-native open-source data governance, auto-lineage, static Web data portal, and AI Agent MCP workbench.**

A single pure-Rust binary + ~13 MB desktop app (zero OpenSSL, **7 native read-only drivers**, built-in CLI/MCP with lockstep auto-upgrades) that replaces heavy Kafka/Elasticsearch data catalog stacks—featuring **SQLite FTS5 large-catalog search**, **true SSE streaming AI Studio + AST read-only SQL guard + true cancel**, **dbt / DolphinScheduler / query-log auto-lineage & table heat**, **single-file interactive Web Data Portal**, **Golden SQL benchmark (`50.0% → 95.8%`, +45.8 pp, 97/100)**, **1-click built-in warehouse Demo**, and **52 default / 53 full local MCP tools + 13 Resources + 4 Prompts**.

![Release](https://img.shields.io/badge/release-v0.1.37-10b981?style=flat-square)
![License](https://img.shields.io/badge/license-Apache--2.0%20%2B%20NOTICE-2563eb?style=flat-square)
![MCP](https://img.shields.io/badge/MCP-52%20default%20%2F%2053%20full%20tools%20%7C%2013%20resources-7c3aed?style=flat-square)
![TLS](https://img.shields.io/badge/TLS-pure%20Rust%20(zero%20OpenSSL)-0f172a?style=flat-square)
![CI](https://img.shields.io/github/actions/workflow/status/xueyue1113/dbcanon/ci.yml?branch=main&style=flat-square&label=CI)

**Apache-2.0 + NOTICE · Local-First · Read-Only by Construction · Zero OpenSSL · 21 Rust Crates**

[English](README.md) · [简体中文](README.zh-CN.md) · [llms.txt](llms.txt) · [Releases](https://github.com/xueyue1113/dbcanon/releases) · [Roadmap](ROADMAP.md) · [Contributing](CONTRIBUTING.md)

> **If dbcanon saves you time or replaces a heavy catalog stack, please star the repo on GitHub to help others discover it!**

</div>

## UI Preview

![dbcanon Desktop — Data Assets Overview](docs/assets/workbench-overview-en.png)

![dbcanon Desktop — Issue Triage Workbench](docs/assets/workbench-issues-en.png)

## Why dbcanon? (Lightweight Alternative to Heavy Data Catalogs)

Most open-source data governance platforms (OpenMetadata, DataHub, Apache Atlas) require **Kubernetes, Elasticsearch, Kafka, and 8–32 GB of RAM** before you can document a single table. Meanwhile, AI coding agents hallucinate SQL against undocumented columns and fail to map business terms to English schemas.

**dbcanon** solves both with first-principles engineering: **one native Rust binary + compact Tauri 2 desktop app with bundled CLI/MCP** that reads metadata only (never business rows), commits every standard, classification, and review to deterministic Git YAML, exports a **zero-backend interactive Web portal** for business teams, and serves **53 local MCP tools + 13 Resources + 4 Prompts** directly to Claude Code, Cursor, Codex, Windsurf, WorkBuddy, and Antigravity.

| Capability | **dbcanon (v0.1.37)** | OpenMetadata | DataHub | dbt Docs | SchemaSpy |
| --- | --- | --- | --- | --- | --- |
| **Deployment & Footprint** | **Single Rust binary + ~13 MB desktop app (built-in CLI/MCP, zero ops)** | JVM + Search + DB + Airflow (4–8+ GB) | Kafka + ES + GMS (8–16+ GB) | Python CLI / Cloud | JVM + JDBC JAR |
| **First-Minute Experience** | **1-Click Built-in 12-Table Retail DW Demo Sandbox** | Multi-service install | Multi-service install | Existing dbt repo | Live DB required |
| **Read-Only Safety** | **3-layer**: SQL AST whitelist + read-only session + timeout | Connector-dependent | Ingestion-dependent | Read/Write transforms | JDBC metadata read |
| **Auto-Lineage & Table Heat** | **AST + AI 40-batch cleaning + dbt `manifest.json` + DolphinScheduler JSON + Query Log heat/zombie tables** | Server ingestion | Server ingestion | dbt models only | None |
| **Business Team Portal** | **Zero-backend single-file interactive Web Data Portal (`dbcanon portal export`)** | Requires web server | Requires web server | Static docs | Static HTML |
| **AI & MCP Integration** | **52 default / 53 full MCP tools (annotations + compact JSON) + 13 Resources + 4 Prompts + True SSE AI Studio + Golden SQL Eval** | Hosted MCP server | Hosted MCP server | None built-in | None |
| **Desktop ↔ Agent Sync** | **Live focus auto-reload + safe JSON/TOML MCP merge + 1-click `mcp --verify` self-test** | Web UI | Web UI | Manual rebuild | Manual rebuild |
| **Compliance & Open Standards** | **6 compliance packs (PIPL/DSL/GDPR/SOC2/PCI-DSS/HIPAA)** + ODCS v3.0.2, dbt, SARIF 2.1.0, DBML, `llms.txt` | Enterprise addons | Enterprise addons | `manifest.json` | HTML / XML |

## What's New in v0.1.35 – v0.1.37

- **v0.1.37 — 7-Driver Parity, Atomic AI Request Write-Back & DSN Redaction Hardening**:
  - **7-Driver Dialect Consistency**: Complete dialect parity across PostgreSQL, MySQL, SQLite, Apache Doris, StarRocks, ClickHouse, and SQL Server (T-SQL masking view SQL with `[ident]` / `HASHBYTES` / `LEFT` / `RIGHT` / `CONCAT`, SQL fence recognition in lineage & KB parser, and OLAP/T-SQL table modeling DDL types).
  - **Atomic AI Request Write-Back & Optimistic Locking**: `apply_note` validates target table/column existence against the latest snapshot, persists notes first before marking requests `resolved`, and supports optional `expected_updated_at` conflict detection.
  - **DSN Redaction Coverage**: Full redaction for `starrocks://`, `mssql://`, `sqlserver://`, and `doris://` in both Studio outbound sanitizer and business-safe export presets.
- **v0.1.36 — Native Pure-Rust StarRocks & SQL Server Drivers, FTS5 Search & True SSE AI Studio**:
  - **7 Native Zero-OpenSSL Drivers**: Promoted **StarRocks** and **SQL Server (T-SQL)** to first-class native pure-Rust read-only drivers alongside PostgreSQL, MySQL, SQLite, Apache Doris, and ClickHouse.
  - **SQLite FTS5 Large-Catalog Search**: Fast full-text search scaling cleanly to large enterprise catalogs.
  - **True SSE Streaming AI Studio**: Real token streaming with AST read-only SQL guardrails and true request cancellation.
- **v0.1.35 — Auto-Lineage, Static Web Portal, Measurable AI Moat & 1-Click Demo**:
  - **Zero-Intrusion Auto-Lineage & Table Heat**: Native parsers for **dbt `manifest.json`** (with Jinja `ref()`/`source()` normalization) and **DolphinScheduler / workflow JSON**; Query Log analyzer (`JSONL`/`CSV`/`SQL` + read-only PG/MySQL/ClickHouse/Doris templates) computing Hot/Warm/Cold/Zombie tiers, real frequent JOIN pairs, and inferred lineage (`dbcanon lineage import-query-log`, MCP `get_table_heat_and_joins`).
  - **Zero-Ops Interactive Web Data Portal**: `dbcanon portal export` & 1-click Desktop export generate a **single self-contained, zero-CDN `index.html`** with Light/Dark mode, bilingual synonym search, inline SVG lineage DAG, glossary & metrics, query heat, and copyable MCP config—deploy to GitHub Pages / Nginx or open offline.
  - **Measurable AI Knowledge Base**: 60+ group Chinese↔English warehouse synonym recall across MCP & in-app AI; **Metric-to-SQL compiler** (`dbcanon standard compile-metric`, MCP `compile_metric_sql`, 1-click compile to Query Workbench); **Golden SQL AI Benchmark** (`dbcanon eval golden`, MCP `run_golden_sql_eval`) proving **`50.0% → 95.8% (+45.8 pp, 97/100)`** table recall on the built-in retail warehouse.
  - **1-Click Built-in Demo Sandbox & Parallel macOS Release**: Launch a full 12-table 5-layer retail DW sandbox (`ODS → DWD → DWS → ADS → DIM`) in 1 click (`dbcanon demo init` or Desktop welcome CTA); parallelized macOS matrix release builds reusing prebuilt CLI artifacts.

## 9 Integrated Desktop Workspaces

1. **Overview**: 6-dimension governance scorecard, warehouse layer & bus matrix, AI-Readiness score, compliance coverage, and **1-click Built-in Warehouse Demo** onboarding.
2. **Tables & Views**: Searchable catalog, modeling roles & logical FK confirmation, masking view SQL drafts, What-If column impact, quality rules, and 5-language entity codegen.
3. **Issue List & AI Requests**: Keyboard-driven triage, cross-table sync, governance waivers, and external-AI human-review queue with 1-click table/column note write-back.
4. **Semantic Check**: Sample-based consistency verification, reusable presets, and direct handoff to AI Studio & Lineage.
5. **Data Lineage**: Deterministic SQL AST + resilient 40-batch AI cleaning + **dbt `manifest.json` / DolphinScheduler JSON / Query Log heat & zombie detection**, project cleaning rules, and security taint overlay.
6. **Patrol & Archives**: Scheduled snapshot diffs, Git auto-commit, bloat/shadow table diagnostics, and 1-click AI drift interpretation.
7. **Read-Only Query Workbench**: Multi-tab SQL console guarded by `dbcanon-sql` AST whitelist, Privacy Demo masking, saved SQL library, and **1-click "Analyze SQL in Lineage"**.
8. **Export Center**: **Single-file Interactive Web Data Portal**, offline HTML dictionary, Obsidian/Wiki vault, Dify/RAG chunks, Excel CSV, ODCS v3.0.2, dbt `schema.yml`, Great Expectations, and SodaCL.
9. **AI Studio (`Ctrl/Cmd+9`)**: Lightweight collapsible AI workbench sharing the same full project-asset & semantic-recall context as MCP, plus **Golden SQL AI Benchmark** and 1-click "Save as Saved SQL" / YAML apply.

## 7 Native Supported Databases (Pure Rust, Zero OpenSSL)

| Native Driver | Cargo Feature | Default Port | Compatible Wire-Protocol Engines |
| --- | --- | --- | --- |
| **SQLite** | `sqlite` (default) | Local file | SQLite 3 (with FTS5 large-catalog search) |
| **PostgreSQL** | `postgres` | `5432` | Redshift, CockroachDB, Greenplum, KingbaseES, openGauss, Neon, Supabase |
| **MySQL** | `mysql` | `3306` | MariaDB, TiDB, OceanBase (MySQL mode), PolarDB, PlanetScale |
| **Apache Doris** | `doris` | `9030` | Doris 2.x / 3.x |
| **StarRocks** | `starrocks` | `9030` | StarRocks 3.x |
| **ClickHouse** | `clickhouse` | `8123` / `8443` | ClickHouse Cloud, self-hosted ClickHouse |
| **SQL Server** | `sqlserver` | `1433` | Microsoft SQL Server / Azure SQL (T-SQL) |

## 52 Default / 53 Full Local MCP Tools · 13 Fixed Resources · 4 Prompts

Built right into the desktop app (no separate download) or run standalone via CLI:

```bash
dbcanon mcp ./demo-project --verify
dbcanon mcp ./demo-project
```

- **Smart Context & Bilingual Recall**: `assemble_task_context`, `get_project_assets`, `search_semantics`, `list_tables` (paginated + compact), `describe_table`, `get_traps`, `get_metrics`, `lookup_glossary_and_metrics`, `get_warehouse_architecture`, `get_governance_scorecard`, `find_join_path`, `propose_table_model`
- **Metrics, Heat & AI Eval**: `compile_metric_sql`, `resolve_metric_sql`, `verify_sql_metric_alignment`, `explain_metric`, `get_table_heat_and_joins`, `run_golden_sql_eval`
- **Lineage & Impact**: `get_table_lineage`, `list_lineage_issues`, `lineage_impact`, `get_column_impact`, `get_lineage_feedback`, `trace_column_lineage`, `analyze_column_impact`, `plan_backfill_dag`
- **Desktop Asset & Governance Tools**: `list_saved_sql`, `get_patrol_history`, `get_semantic_audit`, `list_governance_waivers`, `get_masking_view_sql`, `lint_sql_governance`, `audit_sql_security_risk`, `validate_ai_generated_sql`, `lint_ddl_draft`, `check_compliance_gap`, `locate_data_subject_columns`, `get_table_quality_status`, `find_bloat_tables`, `audit_field_standards`, `check_custom_rules`, `diff_environments`, `audit_oltp_to_ods_parity`, `get_governance_conflicts`, `search_ai_kb`, `search_knowledge_base`, `read_knowledge_doc`, `list_ai_requests`
- **Safe Local-Workspace Write/Propose Tools (`readOnlyHint: false`, never touch live DBs)**: `request_human_review`, `save_sql_query`, `propose_annotation_note` (never overwrites confirmed human notes), `save_lineage_cleaning_rule`
- **Opt-In Query (`--allow-readonly-query`)**: `query_readonly` (AST whitelist guarded)
- **Native Resources (`dbcanon://...`)**: `project/assets`, `project/traps`, `project/scorecard`, `project/heat`, `lineage/summary`, `lineage/rules`, `queries/saved`, `patrol/latest`, `ai-requests/open`, `semantic/audit`, `governance/waivers`, `standards/glossary`, `eval/golden`, plus dynamic `dbcanon://table/<name>`

## 30-Second Quick Start

```bash
dbcanon demo init ./demo-project
dbcanon portal export --project-dir ./demo-project
dbcanon standard compile-metric --project-dir ./demo-project --metric gmv
dbcanon eval golden --project-dir ./demo-project
dbcanon mcp ./demo-project --verify
```

Or scan your own database directly:

```bash
dbcanon scan --driver sqlite --database ./your.db --project-dir ./my-catalog
dbcanon lineage import-query-log --project-dir ./my-catalog --input ./query_log.jsonl
dbcanon portal export --project-dir ./my-catalog --out ./dist/portal
dbcanon mcp ./my-catalog
```

## Frequently Asked Questions (FAQ)

**What is the best lightweight open-source alternative to OpenMetadata or DataHub?**
If you want governance, auto-lineage, query heat, data contracts, PII classification, an interactive Web portal for business users, and local MCP for AI Agents without deploying Kubernetes, Kafka, or Elasticsearch, **dbcanon** delivers all of them in a single pure-Rust binary + desktop app.

**Does dbcanon ever modify my production database or send raw business rows to LLMs?**
No. All database access passes a strict read-only AST whitelist (`dbcanon-sql`), read-only sessions, and query timeouts. AI Studio includes an outbound secret/PII sanitizer, optional schema pseudonymization (`T_01.C_01`), and an Air-Gapped local-only mode.

**How does dbcanon prove it improves AI SQL accuracy?**
Run `dbcanon eval golden --project-dir <dir>` (or click **"Eval AI KB"** in AI Studio). It benchmarks raw table-name baseline recall against dbcanon's bilingual synonym + annotation + glossary + saved-SQL engine on your real queries and metrics (e.g., `50.0% → 95.8%` on the built-in retail warehouse).

## Build from Source

```bash
cargo test --workspace --exclude dbcanon-desktop
cargo test -p dbcanon-cli --all-features
cd apps/desktop && npm install && npx vue-tsc --noEmit && npm test && npm run build
```

## License & Commercial Attribution

`dbcanon` is licensed under **Apache License 2.0 + `NOTICE` mandatory attribution**. Commercial use, redistribution, and derivative works are permitted provided that author attribution (`薛岳`) and `NOTICE` are retained. See [LICENSE](LICENSE), [NOTICE](NOTICE), and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

---

<div align="center">

**If dbcanon helps your team, please leave a Star ⭐ to support lightweight, local-first open-source data governance!**

</div>
