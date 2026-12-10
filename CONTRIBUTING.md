# Contributing to dbcanon

Thank you for your interest in contributing to `dbcanon`.

## Prerequisites

- Rust stable toolchain (`rustfmt`, `clippy`)
- Node.js 20+ and npm (for architecture checks and `apps/desktop`)

## Architecture & Source Rules

Before opening a pull request, make sure your changes respect the repository guardrails:

1. **Unidirectional Crate DAG**: Run `node tests/architecture/dependency-check.mjs`.
   - `dbcanon-types` has zero internal or database SDK dependencies.
   - `dbcanon-sql` depends only on `dbcanon-types`, `sqlparser`, and `serde`.
   - `dbcanon-driver` defines driver traits without database SDK dependencies.
   - `dbcanon-core` must not directly depend on `rusqlite`, `sqlx`, or driver crates (except dev-dependencies).
   - Default features must not pull in `sqlx`, `mysql`, `postgres`, `doris`, or `dbcanon-ai` / `reqwest`.
   - No `openssl` or `openssl-sys` anywhere in the dependency graph.
2. **Comment Policy**: Run `node tests/architecture/no-comments.test.mjs`.
   - Zero comments in SQL, TypeScript, JavaScript, Vue, CSS, TOML, JSON, YAML, and HTML files (including `.github/workflows/*.yml`).
   - In Rust source files, only `///` doc comments, `//!` inner doc comments, and `// SAFETY:` comments are permitted. Block comments (`/* ... */`) are disallowed.
3. **Read-Only Safety**:
   - Never execute or emit write SQL (`INSERT`, `UPDATE`, `DELETE`, DDL, `PRAGMA`, `COPY`, etc.).
   - All ad-hoc and MCP query execution must pass `dbcanon_sql::safety::check_readonly_sql`.
   - Never persist or log database passwords or model API keys.
4. **Synthetic Fixtures Only**:
   - Use only synthetic data such as `fixtures/messy-demo/` in tests and documentation. Never commit real schemas, snapshots, connection files, or customer data.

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

Build the desktop app through the scripts, which route the target directory through an ASCII junction so GNU windres can compile the Windows resource on non-ASCII checkouts:

```bash
bash scripts/build-app.sh
bash scripts/package-app.sh --release
```
