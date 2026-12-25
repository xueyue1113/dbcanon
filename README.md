<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**Lightweight, local-first, read-only, Git-native open-source data governance, SQL lineage, data contract, and AI Studio workbench.**

A single pure-Rust binary (zero OpenSSL) that replaces heavy Kafka/Elasticsearch data catalog stacks for solo engineers and teams—featuring column-level SQL lineage, L1–L4 security & PII taint tracking, ODCS v3.0.2 & dbt contracts, CI SARIF gates, BYO remote storage & knowledge base, **39 zero-credential MCP tools**, and an independent **AI Studio** desktop workspace.

![Release](https://img.shields.io/badge/release-v0.1.22-10b981?style=flat-square)
![License](https://img.shields.io/badge/license-Apache--2.0%20%2B%20NOTICE-2563eb?style=flat-square)
![MCP](https://img.shields.io/badge/MCP-39%20read--only%20tools-7c3aed?style=flat-square)
![TLS](https://img.shields.io/badge/TLS-pure%20Rust%20(zero%20OpenSSL)-0f172a?style=flat-square)
![CI](https://img.shields.io/github/actions/workflow/status/xueyue1113/dbcanon/ci.yml?branch=main&style=flat-square&label=CI)

**Apache-2.0 + NOTICE · Local-First · Read-Only by Construction · Zero OpenSSL · 20 Rust Crates**

[English](README.md) · [简体中文](README.zh-CN.md) · [llms.txt](llms.txt) · [Changelog](docs/CHANGELOG-v0.1.22.md) · [Roadmap](ROADMAP.md) · [Contributing](CONTRIBUTING.md)

> **If dbcanon saves you time or replaces a heavy catalog stack, please star the repo on GitHub to help others discover it!**

</div>

## UI Preview

![dbcanon Desktop — Data Assets Overview](docs/assets/workbench-overview-en.png)

![dbcanon Desktop — Issue Triage Workbench](docs/assets/workbench-issues-en.png)

## Why dbcanon? (Lightweight Alternative to Heavy Data Catalogs)

Most open-source data governance platforms (OpenMetadata, DataHub, Apache Atlas) require **Kubernetes, Elasticsearch, Kafka, and 8–32 GB of RAM** before you can document a single table. Meanwhile, AI coding agents hallucinate SQL against undocumented columns and accidentally leak PII into prompts.

**dbcanon** solves both with first-principles engineering: **one native Rust binary + compact Tauri 2 desktop app** that reads metadata only (never business rows), commits every standard, classification, and review to deterministic Git-friendly YAML, and serves **39 local zero-credential MCP tools** directly to Claude Code, Cursor, Codex, Windsurf, and Antigravity.

| Capability | **dbcanon** | OpenMetadata | DataHub | dbt Docs | Atlas | SchemaSpy |
| --- | --- | --- | --- | --- | --- | --- |
| **Deployment & Memory** | **Single Rust binary + ~7 MB desktop app (low RAM)** | JVM + Search + DB + Airflow (4–8+ GB) | Kafka + ES + GMS microservices (8–16+ GB) | Python CLI / Cloud | Go binary (DDL migrations) | JVM + JDBC JAR |
| **Read-Only Safety** | **3-layer**: SQL AST whitelist + read-only session + timeout | Connector-dependent | Ingestion-dependent | Read/Write transforms | Schema apply tool | JDBC metadata read |
| **Lineage & Taint** | **Table & column AST lineage + L3/L4 taint propagation + sanitization detection** | Server ingestion | Server ingestion | dbt models only | None | None |
| **Data Governance & Standards** | **Git-native YAML**: glossary, codesets, metrics, layers, waivers, approval policies | DB-backed UI state | DB-backed UI state | dbt `meta` tags | None | None |
| **Compliance & Security** | **6 built-in packs** (PIPL, DSL, GDPR, SOC2, PCI-DSS, HIPAA) + SHA-256 evidence bundle | Enterprise addons | Enterprise addons | None | None | None |
| **BYO Storage & Local KB** | **Local / SFTP / S3 / WebDAV / Git / HTTP VFS + E2EE + CJK BM25/Int8 Hybrid KB** | External DB/Search | External DB/Search | Static site | None | Static HTML |
| **AI & MCP Integration** | **Built-in AI Studio tab + 39 zero-credential MCP tools + outbound sanitizer** | Hosted MCP server | Hosted MCP server | None built-in | None | None |
| **Open Standards** | **ODCS v3.0.2**, **dbt `schema.yml`**, **SARIF 2.1.0**, **OpenMetadata JSON**, **DBML**, **PlantUML**, `llms.txt` | OpenMetadata JSON | GraphQL / GMS | `manifest.json` | HCL / SQL | HTML / XML |

## 9 Integrated Desktop Workspaces

1. **Overview**: 6-dimension governance scorecard, warehouse layer & bus matrix, AI-Readiness score, FinOps domain attribution, and compliance pack coverage pills.
2. **Tables & Views**: Searchable catalog, modeling roles & implicit FK confirmation, masking view SQL drafts, What-If column impact, quality rule recommendations, and 5-language entity codegen (Rust / TypeScript / Python / Go / Java).
3. **Issue List**: Keyboard-driven triage, risk-weighted prioritization, cross-table sync preview, undo, and time-bounded governance waivers.
4. **Semantic Check**: Sample-based consistency verification, reusable presets, and one-click write-back notes.
5. **Data Lineage**: Deterministic SQL table/column lineage, placeholder preprocessing, ghost-table reconciliation, batch review, and security taint overlay banner.
6. **Patrol & Archives**: Scheduled snapshot diffs, Git auto-commit, bloat & shadow table diagnostics, and downstream blast-radius notifications.
7. **Read-Only Query Workbench**: Multi-tab SQL console guarded by the `dbcanon-sql` AST whitelist with non-destructive L3/L4 display masking (Privacy Demo mode).
8. **Export Center**: Offline HTML Data Dictionary, Obsidian/Wiki vault, Dify/RAG chunks, Feishu/Notion import pack, Excel UTF-8 BOM CSV, ODCS v3.0.2, dbt `schema.yml`, Great Expectations, SodaCL, and static HTML catalog portal.
9. **AI Studio (`Ctrl/Cmd+9`)**: Independent 3-column AI workbench with 5 personas, 6 slash commands (`/explain-table`, `/trace-metric`, `/draft-sql`, `/audit-security`, `/review-ddl`, `/diagnose-diff`), `@` asset mention autocomplete, tool-call traces, grounded citations, actionable YAML diff cards, Governance Council mode, Model Arena compare, context pinboard, and outbound privacy verification.

## What's New in v0.1.19 – v0.1.22

- **v0.1.19 — Active Security & Column-Level Lineage**: Declarative `masking.yaml`, `quality.yaml`, `sla.yaml`, `retention.yaml`, `lineage-overrides.yaml`, `waivers.yaml`, `project.yaml`; AST column lineage with sanitizer detection; L3/L4 taint propagation; Mod 11-2 / Luhn / USCC check digits; 7 masking algorithms; semantic 3-way YAML merge driver; Great Expectations & SodaCL export.
- **v0.1.20 — Federation, Compliance Packs & Static Portal**: `federation.yaml`, `approval-policy.yaml`, `profiles/*.yaml`, `detectors/*.yaml`, `consumers.yaml`; 6 built-in compliance packs (PIPL, DSL, GDPR, SOC2, PCI-DSS, HIPAA) with SHA-256 evidence bundles; DSAR data subject map; OLTP-to-ODS parity check; Kahn backfill DAG; AI-Readiness score; zero-backend static catalog portal (`dbcanon portal build`).
- **v0.1.21 — AI Studio, BYO Storage VFS & Hybrid KB**: Independent 9th tab (`AiWorkspacePage.vue`), `dbcanon-storage` (Local, SFTP, S3-compatible, WebDAV, Git Remote, HTTP read-only + offline cache + ETag conflict guard + optional AES-256-GCM E2EE), `dbcanon-kb` (MD/TXT/CSV/JSON parser, CJK BM25 + Int8 quantized vector RRF fusion, secret scanning, doc-schema drift), `StorageMountModal.vue`, and `size-budget.json` CI gate.
- **v0.1.22 — Eval Suite, Zero-Trust Plugins & Read-Only Web Portal**: `dbcanon-eval` (golden YAML eval suites, Jaccard semantic query cache, synthetic benchmark), `dbcanon-plugin` (SHA-256 verified declarative rules/detectors, strictly zero disk-write/network/shell permissions, 16 MB memory & step bounds), `.dbcanon/schema-lock.json`, `dbcanon red-team-check`, and zero-dependency `dbcanon serve --readonly`.

## Supported Databases (Pure Rust, Zero OpenSSL)

| Native Driver | Cargo Feature | Default Port | Compatible Wire-Protocol Engines |
| --- | --- | --- | --- |
| **SQLite** | `sqlite` (default) | Local file | SQLite 3 |
| **PostgreSQL** | `postgres` | `5432` | Redshift, CockroachDB, Greenplum, KingbaseES, openGauss, Neon, Supabase |
| **MySQL** | `mysql` | `3306` | MariaDB, TiDB, OceanBase (MySQL mode), PolarDB, PlanetScale |
| **Apache Doris** | `doris` | `9030` | StarRocks |
| **ClickHouse** | `clickhouse` | `8123` / `8443` | ClickHouse Cloud, self-hosted ClickHouse |

## 39 Zero-Credential MCP Tools

Connect Claude Code, Cursor, Codex, Windsurf, or Antigravity straight to your local Git directory without database credentials:

```bash
dbcanon mcp ./demo-project
```

- **Catalog, Standards & Modeling**: `list_tables`, `describe_table`, `search_semantics`, `get_traps`, `get_metrics`, `lookup_glossary_and_metrics`, `get_warehouse_architecture`, `get_governance_scorecard`, `find_join_path`, `propose_table_model`, `resolve_metric_sql`, `verify_sql_metric_alignment`
- **Lineage & Impact**: `get_table_lineage`, `list_lineage_issues`, `lineage_impact`, `get_column_impact`, `get_lineage_feedback`, `trace_column_lineage`, `analyze_column_impact`, `plan_backfill_dag`
- **Security, Compliance & Quality**: `lint_sql_governance`, `audit_sql_security_risk`, `validate_ai_generated_sql`, `lint_ddl_draft`, `check_compliance_gap`, `locate_data_subject_columns`, `get_table_quality_status`, `find_bloat_tables`, `audit_field_standards`, `check_custom_rules`
- **Federation, Collaboration & Knowledge Base**: `diff_environments`, `audit_oltp_to_ods_parity`, `request_human_review`, `list_ai_requests`, `search_ai_kb`, `explain_metric`, `get_governance_conflicts`, `search_knowledge_base`, `read_knowledge_doc`
- **Opt-In Query**: `query_readonly` is exposed **only** when `--allow-readonly-query` is explicitly passed and remains guarded by the `dbcanon-sql` AST whitelist.

## 30-Second Quick Start

```bash
sqlite3 demo.db < fixtures/messy-demo/schema.sql
sqlite3 demo.db < fixtures/messy-demo/seed.sql

cargo run -p dbcanon-cli -- scan demo.db --project-dir ./demo-project
cargo run -p dbcanon-cli -- doctor ./demo-project
cargo run -p dbcanon-cli -- security audit --project-dir ./demo-project
cargo run -p dbcanon-cli -- compliance check --project-dir ./demo-project --pack pipl --out-dir ./evidence
cargo run -p dbcanon-cli -- portal build --project-dir ./demo-project --out ./dist/catalog
cargo run -p dbcanon-cli -- serve --project-dir ./demo-project --port 8080 --readonly
```

## Key CLI Commands

| Command | Purpose |
| --- | --- |
| `dbcanon scan` / `doctor` / `report` | Scan metadata, diagnose project health, build offline HTML dictionary & `llms.txt` |
| `dbcanon standard lint\|init\|mine\|verify-sql` | Manage glossary/codesets/metrics, mine drafts, check SQL metric alignment |
| `dbcanon model check\|export\|lint-ddl` | Modeling checks, Mermaid/DBML export, shift-left DDL security linting |
| `dbcanon lineage analyze\|check\|export\|trace\|backfill-plan` | Table & column lineage, sanitization check, topological backfill DAG |
| `dbcanon security audit` / `red-team-check` | Extended sensitive scan, quasi-identifiers, taint report, automated self-test |
| `dbcanon compliance check` | Evaluate PIPL/DSL/GDPR/SOC2/PCI-DSS/HIPAA packs with `SHA256SUMS.txt` |
| `dbcanon quality run` | Evaluate `quality.yaml` and export Great Expectations / SodaCL |
| `dbcanon gate` / `contract` / `diff` / `patrol` | CI SARIF 2.1.0 gates, ODCS v3.0.2 & dbt contracts, drift diffs, scheduled patrol |
| `dbcanon federation sync-check` / `pr review-bot` / `team digest` | Cross-DB parity, PR review comments, weekly governance digest |
| `dbcanon storage status\|test\|sync\|migrate\|export-manifest` | Manage BYO Local/SFTP/S3/WebDAV/Git/HTTP mounts and sanitized manifests |
| `dbcanon kb-source scan\|index\|doctor` | Secret scan, CJK BM25 indexing, doc-schema drift checks |
| `dbcanon portal build` / `serve --readonly` | Zero-backend static catalog site & lightweight `GET`/`HEAD`-only HTTP server |
| `dbcanon eval-suite run` / `benchmark` / `plugin` / `migrate` | AI eval suites, synthetic scaling benchmark, SHA-256 plugins, schema lock |
| `dbcanon mcp <DIR>` | Start zero-credential stdio MCP server (39 tools by default) |

## Frequently Asked Questions (FAQ)

**What is the best lightweight open-source alternative to OpenMetadata or DataHub?**
If you want governance, lineage, data contracts, PII classification, and AI/MCP integration without deploying Kubernetes, Kafka, or Elasticsearch, **dbcanon** delivers these in a single pure-Rust binary and desktop app with Git-native YAML storage.

**Does dbcanon ever modify my production database or send raw business rows to LLMs?**
No. All database access passes a strict read-only AST whitelist (`dbcanon-sql`), read-only sessions, and query timeouts. AI Studio includes an outbound secret/PII sanitizer, optional schema pseudonymization (`T_01.C_01`), and an Air-Gapped local-only mode.

**Can I store governance configs and my knowledge base on my own server or S3?**
Yes. `dbcanon-storage` supports Local, SFTP, S3-compatible (MinIO/OSS/COS/R2), WebDAV, Git Remote, and read-only HTTP backends with offline caching, ETag optimistic locking, and optional AES-256-GCM client-side encryption.

**How does dbcanon work with Claude Code, Cursor, Codex, or Windsurf?**
Run `dbcanon mcp ./your-project` to expose **39 read-only local MCP tools** straight from Git-tracked YAML and snapshot metadata—zero database credentials required.

## Build from Source

```bash
cargo test --workspace --exclude dbcanon-desktop
cargo test -p dbcanon-cli --all-features
cd apps/desktop && npm install && npm run typecheck && npm test && npm run build
```

## License & Commercial Attribution

`dbcanon` is licensed under **Apache License 2.0 + `NOTICE` mandatory attribution**. Commercial use, redistribution, and derivative works are permitted provided that author attribution (`薛岳`) and `NOTICE` are retained. See [LICENSE](LICENSE), [NOTICE](NOTICE), and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

---

<div align="center">

**If dbcanon helps you or your team, please give it a Star ⭐ on GitHub — every star helps more engineers discover lightweight, local-first data governance!**

</div>
