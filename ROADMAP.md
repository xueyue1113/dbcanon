# dbcanon Public Roadmap

`dbcanon` aims to become the default local-first, read-only, Git-native data governance and AI data contract standard for engineering teams worldwide.

Every milestone is guided by three criteria: **real production reliability**, **minimal memory & zero operational tax**, and **open ecosystem interoperability**.

## v0.1 — Governance Foundation & Open Standards (Current)

- [x] 5 native pure-Rust read-only drivers: SQLite, PostgreSQL, MySQL, Apache Doris, ClickHouse (HTTP `JSONCompact`)
- [x] Wire-protocol support for MariaDB, TiDB, OceanBase, PolarDB, StarRocks, Redshift, CockroachDB, Greenplum, KingbaseES, openGauss
- [x] Table & column L1–L4 security classification, Data Owner, business domain tags, 3-state PII confirmation with UTC `reviewed_at` audit trail, and export masking
- [x] Schema drift audit & safe pruning (`dbcanon policy audit`, `dbcanon policy prune-stale`)
- [x] One-command project diagnostics (`dbcanon doctor`)
- [x] Open Data Contract Standard (**ODCS v3.0.2**) and **dbt v2 `schema.yml`** exporters (`dbcanon contract`)
- [x] CI Governance Gate with **SARIF 2.1.0** Code Scanning output, GitHub Annotations, and Markdown PR scorecards
- [x] AI-native zero-credential MCP server with `lint_sql_governance` and `find_join_path`
- [x] `O(T + I)` inverted-token catalog indexing and redesigned governance desktop UI

## v0.2 — Zero-Friction Distribution & Cloud Warehouses (`Help Wanted`)

- [ ] Prebuilt multi-platform CLI & Desktop releases (macOS Apple Silicon/Intel, Linux x64/arm64, Windows x64) via `cargo-dist`
- [ ] Package managers: Homebrew (`brew install dbcanon`), Scoop, Winget, and distroless Docker image for CI
- [ ] Official GitHub Action (`xueyue1113/dbcanon-action`) wrapping `policy audit`, `gate --sarif`, and `contract`
- [ ] Native read-only **DuckDB** driver for local Parquet/Iceberg/Delta analytics governance (`good first issue` / driver track)
- [ ] Native read-only **Snowflake**, **BigQuery**, and **Trino / Presto** HTTP/REST drivers
- [ ] Desktop batch PII triage drawer (bulk confirm, dismiss, assign owner, prune stale entries)

## v0.3 — Multi-Database Federation & Policy Packs (`RFC Welcome`)

- [ ] Cross-database glossary & unified entity federation across OLTP + OLAP warehouses
- [ ] Shareable compliance policy packs (GDPR, HIPAA, SOC2, PIPL, PCI-DSS) as versioned YAML bundles
- [ ] Additional contract targets: Great Expectations, SodaCL, and Apache Iceberg catalog metadata sync
- [ ] GitLab CI, Azure DevOps, and Bitbucket Pipelines turnkey templates

## v1.0 — Global Open-Source Standard

- [ ] Stable v1.0 schema guarantees for `registry.yaml`, `governance.yaml`, and `gate.json`
- [ ] Plugin interface for custom organizational PII detectors and masking policies
- [ ] Multilingual community documentation and contributor governance council

## How to Co-Create

Pick any unchecked item above, open a `[RFC]` or `New Driver Request` issue, or grab a `good first issue`—we welcome first-time Rust, TypeScript, SQL, and documentation contributors alike.
