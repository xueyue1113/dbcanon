<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**A Git-native semantic context layer for AI coding tools and databases.**

Connect read-only to existing databases → extract schemas, semantic issues, and human-confirmed field meanings → publish token-efficient context for Cursor, Claude Code, Codex, Windsurf, and Antigravity.

Open Source · Local-First · Read-Only by Construction · Zero-Credential MCP Default

[English](README.md) · [简体中文](README.zh-CN.md)

<br />

[![Live Demo](https://img.shields.io/badge/Live%20Demo-Open%20the%20offline%20dictionary-2f81f7?style=for-the-badge)](https://xueyue1113.github.io/dbcanon/)

</div>

---

## Visual Demo

Try it immediately without installing anything: **[Live Demo — interactive offline dictionary](https://xueyue1113.github.io/dbcanon/)** (generated from `fixtures/messy-demo` on every push).

> The two captures below are maintained by the project; until they are added, the placeholders mark where they belong.
>
> - `[Screenshot placeholder: docs/assets/workbench-overview.png — desktop asset overview with governance gate and coverage ledger]`
> - `[Screenshot placeholder: docs/assets/dictionary-html.png — single-file offline dictionary.html with comment filters, relation graph and gap-list export]`

## Why dbcanon

AI coding assistants are good at writing SQL once they know what your tables actually mean—and dangerous when they guess from ambiguous column names, unlabelled backup tables, or conflicting metric definitions across legacy queries.

`dbcanon` extracts **metadata and aggregate profiles only** (never business rows), detects semantic issues and naming collisions, preserves human-confirmed definitions across rescans, and exports Git-friendly Markdown, `llms.txt`, `traps.md`, `schema.json`, and `registry.yaml` alongside a **zero-credential read-only MCP server**.

- **Read-only by construction**: Only top-level `SELECT` and non-recursive `WITH` queries pass the `dbcanon-sql` AST whitelist before reaching any driver; `EXPLAIN`, `SHOW`, `WITH RECURSIVE`, `SELECT ... INTO`, row locks, regex operators and write SQL are rejected. `fixes.md` contains plain-text guidance only.
- **Zero-credential MCP by default**: `dbcanon mcp <dir>` reads your local Git-tracked context artifacts with **no database connection or credentials**. Optionally pass `--allow-readonly-query` to expose `query_readonly` behind the AST whitelist and hard row/byte/timeout limits.
- **Pure-Rust TLS, zero OpenSSL**: PostgreSQL, MySQL, and Apache Doris drivers use `sqlx` with `tls-rustls-ring`—no system `openssl` or `openssl-sys` dependency.
- **Human confirmations survive rescans**: Confirmed concepts, field mappings, confirmed metrics, and resolved issues are preserved when running `dbcanon scan --diff` or `dbcanon diff`.
- **Four desktop workspaces**: asset overview, read-only query, issue list, and patrol with archives. Manual field notes are keyed by (table, column) in `annotations.yaml` and survive rescans; exports, AI, notifications and external-agent setup live in Settings.
- **Export matrix**: one click produces a single-file offline `dictionary.html`, `remediation.md` (with copy-ready `COMMENT ON` / `ALTER TABLE ... COMMENT` drafts), `field-inventory.csv`, plus `llms.txt`, `traps.md`, `schema.json`, `AGENTS.md`, `CLAUDE.md` and Cursor rules for AI tools. The dictionary opens with the counts of tables and columns that have no comment, each clickable as a filter, plus per-table deep links (`#table`), keyword highlighting (`Ctrl+K` / `Esc`), relation graphs, downstream references, a one-click gap-list CSV for source owners, and print styles, all offline.
- **Governance gate & ledger**: `dbcanon gate <project>` enforces column comment coverage, missing-comment counts, conflicts, open issues and snapshot freshness, reading thresholds from `gate.json` or flags; a non-zero exit lets CI block a delivery. The overview page shows the verdict, the real scan time and plots coverage across patrol archives as a governance progress trend.
- **Patrol and archives**: diff against the previous archive, prune by retention with pin protection, optionally `git commit`, notify by email or webhook under a trigger policy (credentials in the keyring). Runs automatically on schedule while the app is open, with a tray entry point, and exports OS schedules for Windows, macOS and Linux to cover the closed-app case.
- **Optional built-in AI (`ai` feature)**: draft missing comments per table or for the whole project in batches; drafts stay `AI draft, pending` until a human accepts them one by one, by table or for the whole project in a single registry write. Model calls carry table-structure metadata only (enforced by `assert_metadata_payload`), and API keys live in the OS keyring.
- **External agent setup**: detects the local `dbcanon` CLI and writes `mcpServers` config for Claude Code, Cursor, Codex, Windsurf and Antigravity; `--allow-readonly-query` stays off by default.

## Supported Databases

| Driver | Cargo Feature | Default Port | TLS | Status |
| --- | --- | --- | --- | --- |
| SQLite | `sqlite` (default) | — | Local file | Built-in |
| PostgreSQL | `postgres` | `5432` | `sqlx` + `rustls` | Supported |
| MySQL | `mysql` | `3306` | `sqlx` + `rustls` | Supported |
| Apache Doris | `doris` | `9030` | `sqlx` + `rustls` | Supported |

## Quick Start

### Option A — Install prebuilt binaries (recommended)

No Rust toolchain needed. Artifacts are built on Windows, macOS and Linux by the [Release workflow](.github/workflows/release.yml) and attached to [GitHub Releases](https://github.com/xueyue1113/dbcanon/releases):

| Platform | Desktop app | CLI |
| --- | --- | --- |
| Windows x64 | `dbcanon_<version>_x64-setup.exe` | `dbcanon-x86_64-pc-windows-msvc.zip` |
| macOS (arm64 / x64) | `dbcanon_<version>_*.dmg` | `dbcanon-aarch64-apple-darwin.tar.gz`, `dbcanon-x86_64-apple-darwin.tar.gz` |
| Linux x86_64 | `dbcanon_<version>_amd64.AppImage` / `.deb` | `dbcanon-x86_64-unknown-linux-gnu.tar.gz` |

Install the desktop app, or extract the CLI archive and put `dbcanon` on your `PATH`. The same release page carries `SHA256SUMS.txt`, `latest.json` (used by in-app updates) and the updater signatures.

```bash
dbcanon --help
```

### Option B — 30-second demo with the bundled fixture

A small synthetic legacy database ships in the repository. Point a prebuilt CLI at it; nothing connects to a real server:

```bash
dbcanon scan \
  --url sqlite://fixtures/messy-demo/demo.db \
  --project-dir ./my-db-canon \
  --lang en \
  --for claude,cursor,agents
```

This writes the registry, `llms.txt`, `traps.md`, `schema.json`, agent rule files and the interactive `dictionary.html` / report bundle. Then run the zero-credential MCP server over those artifacts:

```bash
dbcanon mcp ./my-db-canon
```

By default it exposes five local read-only context tools: `list_tables`, `describe_table`, `search_semantics`, `get_traps`, and `get_metrics` (see [docs/mcp.md](docs/mcp.md) for Cursor, Claude Code and Codex snippets). Optional extras:

```bash
dbcanon gate ./my-db-canon --min-column-coverage 60   # CI gate, non-zero exit on failure
dbcanon scan --url sqlite://app.db --project-dir ./my-db-canon --diff
dbcanon diff ./my-db-canon
```

For network databases supply passwords via environment variables (`DBCANON_POSTGRES_PASSWORD`, `DBCANON_MYSQL_PASSWORD`, `DBCANON_DORIS_PASSWORD`) or the OS keyring — never commit credentials or pass them into project files.

### Option C — Build from source

See [Build from Source & Development](#build-from-source--development) below.

## Generated Artifacts

| Artifact | Purpose |
| --- | --- |
| `llms.txt` | Compact database overview, table index, confirmed concepts, and trap entrypoints |
| `traps.md` | Metric conflicts, semantic issues, cross-table same-name fields, and temporary/backup tables to avoid |
| `schema.json` | Validated machine-readable schema and semantic contract (`schema_version: "v0.01"`) |
| `registry.yaml` | Human-confirmed canon, concepts, field mappings, metrics, and issue statuses |
| `dictionary.html` | Single-file offline data dictionary with comment-gap counters, filters, deep links, relation graph and gap-list CSV |
| `knowledge/tables/*.md` | Per-table Markdown documentation for Git review and AI retrieval |
| `.cursor/rules/db-context.mdc`, `CLAUDE.md`, `AGENTS.md`, `mcp.example.json` | Tool-specific integration files when `--for` is specified |

## Build from Source & Development

Requirements: Rust stable with Cargo; Node.js 22 and npm for the desktop frontend.

```bash
git clone https://github.com/xueyue1113/dbcanon
cd dbcanon

cargo run -p dbcanon-cli -- --help
cargo run -p dbcanon-cli -- scan \
  --url sqlite://fixtures/messy-demo/demo.db \
  --project-dir ./my-db-canon \
  --for claude,cursor,agents
```

Build the full-driver CLI with all database support:

```bash
cargo run -p dbcanon-cli --all-features -- assets generate \
  --url "postgres://readonly_user@localhost:5432/analytics" \
  --out ./my-db-canon \
  --lang en \
  --for claude,cursor,agents
```

### Desktop Workbench

```bash
npm --prefix apps/desktop ci
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
cargo test -p dbcanon-desktop

bash scripts/build-app.sh               # release build: target/release/dbcanon-desktop.exe
bash scripts/build-app.sh --debug       # debug build for development
bash scripts/package-app.sh --release   # release build plus installer in dist-release/
```

On Windows, GNU windres cannot handle non-ASCII paths: the `-I` argument is mangled to ANSI and cpp fails with `Bad file descriptor`. The scripts map the target directory to a per-checkout junction under `%LOCALAPPDATA%\dbcanon\target\dbcanon-target-<hash>` (override the base with `DBCANON_TARGET_LINK_BASE`, or the full path with `DBCANON_TARGET_LINK`), pointing at `target/`, so the resource compiler only sees ASCII paths and the checkout may live anywhere.

`[profile.release]` uses `opt-level="s"` + `lto="thin"` + `codegen-units=16` + `panic="unwind"` + `strip="symbols"`: roughly 15 MB for the binary and 5.5 MB for the current NSIS installer. Do not revert to `lto=true` + `codegen-units=1` + `panic="abort"`: it builds slowly, and on this toolchain those builds died in the Windows resource step.

### Verification

```bash
cargo test --workspace --exclude dbcanon-desktop
cargo test -p dbcanon-cli --all-features
cargo clippy --workspace --exclude dbcanon-desktop --all-targets -- -D warnings
node tests/architecture/no-comments.test.mjs
node tests/architecture/dependency-check.mjs
npm --prefix apps/desktop test
```

## Updates

GitHub Releases are the canonical update source. Release builds embed the updater endpoint `https://github.com/xueyue1113/dbcanon/releases/latest/download/latest.json`; the desktop app checks it from Settings → Updates and installs a signed update in place. Maintainers can point a local build at a mirror by setting `DBCANON_UPDATE_ENDPOINT` (or `GOV_UPDATE_ENDPOINT`) before running `scripts/package-app.sh`; repository files contain no server credentials.

## Documentation

- [Architecture & Crate DAG](docs/architecture.md)
- [MCP Server & AI Tool Integration](docs/mcp.md)
- [Patrol, Archives and Notifications](docs/patrol.md)
- [Governance Gate](docs/gate.md)
- [Security Model & Read-Only Guarantees](docs/security.md)
- [Adding a New Database Driver](docs/adding-a-driver.md)
- [Contributing Guide](CONTRIBUTING.md)
- [Security Policy](SECURITY.md)
- [Third-Party Notices](THIRD-PARTY-NOTICES.md)

## Author

薛岳 (Xue Yue) — xueyue88888888@gmail.com

## License

[MIT](LICENSE)
