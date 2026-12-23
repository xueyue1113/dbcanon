# Contributing to dbcanon

Thank you for helping build **dbcanon** into a global, local-first open-source standard for database governance and AI data contracts.

## Engineering Principles

Every contribution should uphold four non-negotiable engineering standards:

1. **High Value, Zero Bloat**: Every feature must solve a concrete day-to-day pain point for data governance engineers, DBAs, or AI platform teams. Avoid redundant abstractions or unrequested config knobs.
2. **Low Memory & High Throughput**: Prefer streaming, `O(N + M)` indexing, and zero-copy transforms so `dbcanon` stays fast on 10,000+ column catalogs within a tiny RAM footprint.
3. **Read-Only by Construction**: Never execute or emit mutating SQL (`INSERT`, `UPDATE`, `DELETE`, DDL, `PRAGMA`, `COPY`, `INTO OUTFILE`). Every query path must pass `dbcanon_sql::safety::check_readonly_sql`.
4. **Pure-Rust Portability**: Never introduce `openssl` or `openssl-sys`. Reuse workspace `rustls` / `reqwest` / `sqlx` dependencies instead of pulling in heavy duplicate SDKs.

## Prerequisites

- Rust stable toolchain (`rustfmt`, `clippy`)
- Node.js 20+ and npm (for architecture checks and `apps/desktop`)

## Workspace Architecture

| Crate / Directory | Responsibility |
| --- | --- |
| `crates/dbcanon-types` | Zero-dependency shared domain types (catalog, governance L1–L4/PII, errors, time) |
| `crates/dbcanon-sql` | Read-only SQL AST whitelist, dialect guards, and SQL parsing |
| `crates/dbcanon-driver` | Driver trait and capability definitions (no database SDKs) |
| `crates/dbcanon-driver-*` | Isolated native read-only drivers (`sqlite`, `mysql`, `postgres`, `doris`, `clickhouse`) |
| `crates/dbcanon-drivers` | Feature-gated driver factory registry |
| `crates/dbcanon-query` | Read-only query execution engine with row/byte/timeout limits |
| `crates/dbcanon-core` | Project layout, catalog snapshots, governance audit/prune, CI gate & SARIF, concepts |
| `crates/dbcanon-export` | Offline `dictionary.html`, ODCS v3.0.2, dbt `schema.yml`, masked AI assets, remediation |
| `crates/dbcanon-cli` | CLI binary (`scan`, `doctor`, `policy`, `gate`, `contract`, `report`, `mcp`, `diff`, `patrol`) |
| `crates/dbcanon-desktop` | Tauri 2 desktop backend commands and OS keyring secret store |
| `apps/desktop` | Vue 3.5 + TypeScript 5.7 + Vite 6 desktop frontend |

## Repository Guardrails

Before opening a pull request, verify all five guardrails:

1. **Unidirectional Crate DAG**: Run `node tests/architecture/dependency-check.mjs`.
   - `dbcanon-types` has zero internal or database SDK dependencies.
   - `dbcanon-sql` depends only on `dbcanon-types`, `sqlparser`, and `serde`.
   - `dbcanon-driver` defines driver traits without database SDK dependencies.
   - `dbcanon-core` must not directly depend on `rusqlite`, `sqlx`, or driver crates (except dev-dependencies).
   - Default features must not pull in `sqlx`, `mysql`, `postgres`, `doris`, `clickhouse`, or `dbcanon-ai` / `reqwest`.
   - No `openssl` or `openssl-sys` anywhere in the dependency graph.
2. **Zero-Comment Policy**: Run `node tests/architecture/no-comments.test.mjs`.
   - Zero comments in SQL, TypeScript, JavaScript, Vue, CSS, TOML, JSON, YAML, and HTML files (including `.github/workflows/*.yml` and `.github/ISSUE_TEMPLATE/*.yml`).
   - In Rust source files, only `///` doc comments, `//!` inner doc comments, and `// SAFETY:` comments are permitted. Block comments (`/* ... */`) are disallowed.
3. **Bilingual i18n Parity**: Every new key in `apps/desktop/src/v3/i18n.ts` must exist in both `ZH` and `EN`, with zero CJK characters in `EN` (except `settingLangZh`).
4. **Secret Hygiene**: Never persist, print, or log database passwords or model API keys.
5. **Synthetic Fixtures Only**: Use only synthetic data such as `fixtures/messy-demo/` in tests and docs. Never commit real schemas, snapshots, connection files, or customer data.

## How to Add a New Read-Only Database Driver (5 Steps)

Community driver adapters are one of the highest-impact ways to grow `dbcanon`:

1. **Register Dialect & Kind**: Add the variant to `DriverKind` in `crates/dbcanon-types/src/lib.rs` (with aliases and `wire_family()`) and `SqlDialect` in `crates/dbcanon-sql`.
2. **Create `crates/dbcanon-driver-<engine>`**: Implement `Driver` and `DriverFactory` using a pure-Rust transport (e.g., HTTP JSON or `rustls` wire protocol) with 3-layer read-only protection (AST check + read-only session parameter + query cancel/timeout).
3. **Wire Feature Flag**: Add the optional dependency and feature flag in `crates/dbcanon-drivers`, `crates/dbcanon-cli`, `crates/dbcanon-desktop`, and add the crate to `tests/architecture/dependency-check.mjs`.
4. **Add Mock / Integration Tests**: Cover catalog introspection, read-only rejection, and type bounds without requiring an external live server in unit tests.
5. **Expose in UI & URL Parser**: Add the engine preset in `apps/desktop/src/v3/dbEngines.ts` and URL scheme parsing in `apps/desktop/src/v3/connUrl.ts`.

## Good First Issues & Community Co-Creation

New to `dbcanon`? Great starter areas include:

- **PII Heuristic Rules**: Adding locale-aware PII column patterns (EU IBAN, Japan My Number, UK NI, US SSN/EIN) with false-positive tests in `crates/dbcanon-types/src/governance.rs`.
- **Contract Exporters**: Extending ODCS v3.0.2 SLA/quality blocks or adding Great Expectations / SodaCL exporters in `crates/dbcanon-export/src/contracts.rs`.
- **Driver Adapters**: Building DuckDB, Snowflake, BigQuery, or Trino read-only drivers.
- **CI Integrations**: Adding GitLab CI, Azure DevOps, or Bitbucket Pipelines governance gate templates in `docs/`.
- **Desktop UX & Accessibility**: Keyboard navigation, dark/light contrast polish, and bilingual i18n improvements in `apps/desktop`.

For larger architectural proposals (new crates, schema format changes, or new MCP tools), open a Feature Request issue prefixed with `[RFC]` to align with maintainers before writing code.

## License

This project is licensed under the **Apache License, Version 2.0** (see [LICENSE](LICENSE) and [NOTICE](NOTICE)).

By submitting a pull request or other contribution to `dbcanon`, you agree that your contribution will be licensed under the Apache License, Version 2.0 and subject to the `NOTICE` attribution retention requirements in Section 4(d) of the license.

## Verification Checklist

```bash
cargo fmt --all -- --check
cargo test --workspace --exclude dbcanon-desktop
cargo test -p dbcanon-cli --all-features
cargo test -p dbcanon-desktop
cargo clippy --workspace --exclude dbcanon-desktop --all-targets -- -D warnings
cargo clippy -p dbcanon-cli --all-features --all-targets -- -D warnings
node tests/architecture/no-comments.test.mjs
node tests/architecture/dependency-check.mjs
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
```

For Windows non-ASCII checkouts, build via the helper scripts:

```bash
bash scripts/build-app.sh
bash scripts/package-app.sh --release
```
