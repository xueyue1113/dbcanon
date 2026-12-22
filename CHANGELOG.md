# Changelog

All notable changes to **dbcanon** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added
- **Native ClickHouse Read-Only Driver (`dbcanon-driver-clickhouse`)**: Pure-Rust HTTP `JSONCompact` transport reusing workspace `reqwest` + `rustls` (zero new third-party dependencies), with 3-layer read-only protection (`SqlDialect::ClickHouse` AST guard, `readonly=1` + `cancel_http_readonly_queries_on_client_close=1`, and `query_id` + `KILL QUERY` cancellation).
- **Multi-Database Wire-Protocol Support**: Unified engine presets and 13-scheme URL/IPv6 parsing covering MariaDB, TiDB, OceanBase, PolarDB, StarRocks, Amazon Redshift, CockroachDB, Greenplum, KingbaseES, openGauss, and ClickHouse.
- **L1–L4 Security Classification, Data Owner & PII Confirmation Workflow**:
  - Atomic `governance.yaml` storage with deterministic sorted tags, cross-platform atomic save, and automatic UTC `reviewed_at` audit timestamps.
  - Three-state PII review (`suspected` → `confirmed` / `dismissed`) linked directly to sample-value masking in AI exports and remediation docs.
  - Schema drift auditing (`audit_governance`) and safe stale-entry pruning (`prune_stale_governance`).
- **Open Data Standards & CI Interoperability**:
  - `dbcanon contract` exporter for Linux Foundation Bitol **ODCS v3.0.2** YAML contracts and **dbt v2 `schema.yml`**.
  - `dbcanon gate` upgrades: `--max-unconfirmed-pii`, `--max-unowned-sensitive`, `--sarif <FILE>` (SARIF 2.1.0 for GitHub Code Scanning), `--markdown` (PR scorecard), `--github-annotations`, and reusable `docs/ci-governance-gate.yml`.
- **CLI Policy Workbench & Project Diagnostics**:
  - `dbcanon policy` (`status`, `audit --strict`, `set-table`, `confirm-pii`, `dismiss-pii`, `prune-stale`).
  - `dbcanon doctor` read-only health check covering compiled drivers, snapshot integrity, `governance.yaml` drift, PII/owner backlog, `gate.json`, and `registry.yaml`.
- **AI-Native MCP Governance Tools**: Added `lint_sql_governance` (pre-execution AI SQL safety & PII audit), `find_join_path` (shortest-path BFS join discovery), and enriched `describe_table` with L1–L4, Owner, PII, and mask policies.
- **Desktop Governance UI & Performance**:
  - `O(T + I)` inverted-token catalog indexing in `dbcanon-desktop`.
  - Redesigned `ConnWizard.vue`, `OverviewPage.vue` (with live Security Classification & Compliance Posture card, clickable PII/unowned queues, and one-click drift pruning), `IssuesPage.vue`, `TablePage.vue` inline governance workbench, and `ExportSheet.vue` one-click ODCS / dbt / SARIF bar.
- **Global Open-Source Community Kit**: Rewritten `README.md` & `README.zh-CN.md` with architecture comparison tables, expanded `CONTRIBUTING.md`, `ROADMAP.md`, `CODE_OF_CONDUCT.md`, and `.github/` Issue/PR/Driver/Good-First-Issue templates.

### Changed
- Removed legacy `gov` function/subcommand naming across CLI and desktop crates (`model_error_to_dbcanon`, `KeyringKeyProvider::default_store`, `issue_governance_row`, `mapping_governance_row`, `dbcanon policy`).
- Pruned 226 dead and 10 duplicate CSS blocks (`-1,419` lines) from `apps/desktop/src/styles/app.css`.
- Added `dbcanon-driver-clickhouse` to `tests/architecture/dependency-check.mjs`.
