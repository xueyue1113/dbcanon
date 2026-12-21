<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**The human-confirmed database dictionary your AI coding agent can trust.**

Connect read-only to existing databases, scan structure and semantic issues, confirm field meanings by hand, and publish Git-native context for Cursor, Claude Code, Codex, Windsurf, and Antigravity, plus a zero-credential MCP server.

Open Source · Local-First · Read-Only by Construction · Zero-Credential MCP Default

~5.6 MB installer (Windows x64) · ~0.7 s cold start · 16,000-field dictionary page in ~58 ms

[English](README.md) · [简体中文](README.zh-CN.md)

</div>

---

## Screenshots

![dbcanon desktop — Data Assets overview](docs/assets/workbench-overview-en.png)

![dbcanon desktop — Issue List](docs/assets/workbench-issues-en.png)

There is no hosted demo to go stale: the single-file offline data dictionary is built by the app or by one CLI command (`dbcanon report`) from your own database or from the bundled fixture below, and opens straight from disk with no server or network.

## Why dbcanon

AI coding assistants are good at writing SQL once they know what your tables actually mean—and dangerous when they guess from ambiguous column names, unlabelled backup tables, or conflicting metric definitions across legacy queries.

`dbcanon` extracts **metadata and aggregate profiles only** (never business rows), detects semantic issues and naming collisions, preserves human-confirmed definitions across rescans, and exports Git-friendly Markdown, `llms.txt`, `traps.md`, `schema.json`, and `registry.yaml` alongside a **zero-credential read-only MCP server**.

- **Read-only by construction**: Only top-level `SELECT` and non-recursive `WITH` queries pass the `dbcanon-sql` AST whitelist before reaching any driver; `EXPLAIN`, `SHOW`, `WITH RECURSIVE`, `SELECT ... INTO`, row locks, regex operators, `LIMIT`/`FETCH` inside subqueries and write SQL are rejected. `fixes.md` contains plain-text guidance only.
- **Zero-credential MCP by default**: `dbcanon mcp <dir>` reads your local Git-tracked context artifacts with **no database connection or credentials**. Optionally pass `--allow-readonly-query` to expose `query_readonly` behind the AST whitelist and hard row/byte/timeout limits.
- **Pure-Rust TLS, zero OpenSSL**: PostgreSQL, MySQL, and Apache Doris drivers use `sqlx` with `tls-rustls-ring`—no system `openssl` or `openssl-sys` dependency.
- **Human confirmations survive rescans**: Confirmed concepts, field mappings, confirmed metrics, and resolved issues are preserved when running `dbcanon scan --diff` or `dbcanon diff`.
- **Five desktop workspaces**: data assets overview, read-only query, issue list, semantics check, and patrol with archives; turning on AI and the lineage switch in Settings adds the optional **Data Lineage** workspace (it infers table- and column-level lineage from the SQL, stored-procedure or ETL script files you supply — results are AI inferences and need human review). Manual field notes are keyed by (table, column) in `annotations.yaml` and survive rescans; exports, AI, notifications, external-agent setup and updates live in Settings.
- **Export matrix**: one click produces a single-file offline `dictionary.html`, `remediation.md` (with copy-ready `COMMENT ON` / `ALTER TABLE ... COMMENT` drafts), `field-inventory.csv`, plus `llms.txt`, `traps.md`, `schema.json`, `AGENTS.md`, `CLAUDE.md` and Cursor rules for AI tools. The dictionary opens with the counts of tables and columns that have no comment, each clickable as a filter, plus per-table deep links (`#table`), keyword highlighting (`Ctrl+K` / `Esc`), relation graphs, downstream references, a one-click gap-list CSV for source owners, and print styles, all offline.
- **Governance gate & ledger**: `dbcanon gate <project>` enforces column comment coverage, missing-comment counts, conflicts, open issues and snapshot freshness, reading thresholds from `gate.json` or flags; a non-zero exit lets CI block a delivery. The overview page shows the verdict, the real scan time and plots coverage across patrol archives as a governance progress trend.
- **Patrol and archives**: diff against the previous archive, prune by retention with pin protection, optionally `git commit`, notify by email or webhook under a trigger policy (credentials in the keyring). Runs automatically on schedule while the app is open, with a tray entry point, and exports OS schedules for Windows, macOS and Linux to cover the closed-app case.
- **Optional built-in AI (`ai` feature)**: draft missing comments per table or for the whole project in batches; drafts stay `AI draft, pending` until a human accepts them one by one, by table or for the whole project in a single registry write. Model calls carry table-structure metadata only (enforced by `assert_metadata_payload`), and API keys live in the OS keyring.
- **External agent setup**: detects the local `dbcanon` CLI and writes `mcpServers` config for Claude Code, Cursor, Codex, Windsurf and Antigravity; `--allow-readonly-query` stays off by default.

## How it compares

| Tool | Read-only safety | Confirmation & freshness | AI artifacts (llms.txt, MCP) | Install size |
| --- | --- | --- | --- | --- |
| **dbcanon** | AST whitelist: top-level `SELECT` / non-recursive `WITH` only; rejects `EXPLAIN`, `SHOW`, writes, row locks, subquery `LIMIT`; read-only sessions | Human confirmations in `registry.yaml` / `annotations.yaml` survive rescans; patrol archives and `gate` track coverage and staleness | Built in: `llms.txt`, `traps.md`, `schema.json`, zero-credential MCP server | ~5.6 MB Windows installer; ~15 MB single CLI binary |
| dbdocs | Hosted docs generated from DBML; never connects to your database | Docs change only when you edit DBML; no rescans or per-field confirmation ledger | None built in | Hosted web app; nothing to install locally |
| SchemaSpy | Java CLI that reads schema metadata over JDBC; no ad-hoc query surface, so no SQL whitelist | Regenerates static HTML on every run; no human-confirmed dictionary carried across runs | None built in | Requires a Java runtime plus the SchemaSpy JAR |
| DataHub | Metadata platform: connectors read metadata; the platform itself is a writable catalog service, not a query gateway | Metadata is edited and owned inside the platform; freshness depends on ingestion schedules, not Git | MCP server available for the deployed platform; no `llms.txt` / `traps.md` bundle | Multi-service deployment (search index, message bus, etc.) |
| DBX | General-purpose database manager; SQL runs with the connection account's permissions; its MCP server has read-only and write modes | No per-field confirmation ledger that survives rescans | Separate MCP server (`npx @dbx-app/mcp-server`); no `llms.txt` / `traps.md` / `schema.json` bundle | ~25 MB desktop app |

## Supported Databases

| Driver | Cargo Feature | Default Port | TLS | Status |
| --- | --- | --- | --- | --- |
| SQLite | `sqlite` (default) | — | Local file | Built-in |
| PostgreSQL | `postgres` | `5432` | `sqlx` + `rustls` | Supported |
| MySQL | `mysql` | `3306` | `sqlx` + `rustls` | Supported |
| Apache Doris | `doris` | `9030` | `sqlx` + `rustls` | Supported |

## Quick Start

### Option A — Install prebuilt binaries (recommended)

No Rust toolchain needed. [GitHub Releases](https://github.com/xueyue1113/dbcanon/releases) currently ships the Windows x64 desktop installer, together with `SHA256SUMS.txt`, `latest.json` (used by in-app updates) and the updater signature:

| Platform | Desktop app |
| --- | --- |
| Windows x64 | `dbcanon_<version>_x64-setup.exe` |

The macOS and Linux desktop apps and the CLI are not published as prebuilt binaries yet; build them from source as described in [Build from Source & Development](#build-from-source--development). The Release workflow already carries the build matrix for the desktop apps and CLI on every platform and produces them from a tag push once the updater signing secrets are configured (see Updates).

Verify downloads with `sha256sum -c SHA256SUMS.txt`.

### Option B — 30-second demo with the bundled fixture

A small synthetic legacy database ships in the repository as `fixtures/messy-demo/schema.sql` and `seed.sql` (the generated `demo.db` is not committed). Build it, point the CLI (built from source as described in [Build from Source & Development](#build-from-source--development), or via `cargo run -p dbcanon-cli --`) at it, and render the offline dictionary; nothing connects to a real server:

```bash
python -c "import sqlite3,pathlib; d=pathlib.Path('fixtures/messy-demo'); c=sqlite3.connect(d/'demo.db'); c.executescript((d/'schema.sql').read_text(encoding='utf-8')); c.executescript((d/'seed.sql').read_text(encoding='utf-8')); c.commit()"

dbcanon scan \
  --url sqlite://fixtures/messy-demo/demo.db \
  --project-dir ./my-db-canon \
  --sql-dir fixtures/messy-demo/queries \
  --lang en \
  --for claude,cursor,agents

dbcanon report ./my-db-canon --lang en
```

`scan` writes the registry, `llms.txt`, `traps.md`, `schema.json` and the agent rule files; `report` adds the delivery bundle under `report/` including `report/dict.html`, the interactive single-file offline dictionary. Then run the zero-credential MCP server over those artifacts:

```bash
dbcanon mcp ./my-db-canon
```

By default it exposes five local read-only context tools: `list_tables`, `describe_table`, `search_semantics`, `get_traps`, and `get_metrics` (see [docs/mcp.md](docs/mcp.md) for Cursor, Claude Code and Codex snippets). Optional extras:

```bash
dbcanon gate ./my-db-canon --min-column-coverage 60   # CI gate, non-zero exit on failure
dbcanon scan --url sqlite://app.db --project-dir ./my-db-canon --diff
dbcanon diff ./my-db-canon
```

For the desktop app, the full five-minute walkthrough from a connection to a published dictionary is in [docs/quickstart.md](docs/quickstart.md). For network databases supply passwords via environment variables (`DBCANON_POSTGRES_PASSWORD`, `DBCANON_MYSQL_PASSWORD`, `DBCANON_DORIS_PASSWORD`) or the OS keyring — never commit credentials or pass them into project files.

### Option C — Build from source

See [Build from Source & Development](#build-from-source--development) below.

## Generated Artifacts

| Artifact | Purpose |
| --- | --- |
| `llms.txt` | Compact database overview, table index, confirmed concepts, and trap entrypoints |
| `traps.md` | Metric conflicts, semantic issues, cross-table same-name fields, and temporary/backup tables to avoid |
| `schema.json` | Validated machine-readable schema and semantic contract (`schema_version: "v0.01"`) |
| `registry.yaml` | Human-confirmed canon, concepts, field mappings, metrics, and issue statuses |
| `report/dict.html` (CLI `report`) / `report/dictionary.html` (desktop export) | Single-file offline data dictionary with comment-gap counters, filters, deep links, relation graph and gap-list CSV |
| `knowledge/tables/*.md` | Per-table Markdown documentation for Git review and AI retrieval (`knowledge/` is published by the desktop app or `assets generate`) |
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

`[profile.release]` uses `opt-level="s"` + `lto="thin"` + `codegen-units=16` + `panic="unwind"` + `strip="symbols"`: roughly 15 MB for the binary and 5.6 MB for the current NSIS installer. Do not revert to `lto=true` + `codegen-units=1` + `panic="abort"`: it builds slowly, and on this toolchain those builds died in the Windows resource step.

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

The desktop app checks for updates and installs signed updates in place from Settings → Updates. Installed builds embed the update endpoint `https://xueyue.zckj.store/dl/dbcanon/latest.json`, written by `scripts/package-app.sh` at package time and overridable with `DBCANON_UPDATE_ENDPOINT` or `GOV_UPDATE_ENDPOINT`; the endpoint in `crates/dbcanon-desktop/tauri.conf.json`, `https://github.com/xueyue1113/dbcanon/releases/latest/download/latest.json`, is used by the Release workflow and plain `tauri build` builds. Both endpoints serve the same `latest.json`, which points at the same signed installer.

When publishing, `scripts/publish-release.sh` uploads the installer, its `.sig`, `latest.json` and `SHA256SUMS.txt` to the project update server and syncs them to the GitHub Release; `scripts/check-release-assets.mjs` verifies before upload that the manifest version, signature and checksums match the files in the output directory. On a tag push the Release workflow runs preflight (version coherence and updater signing secret), builds the desktop apps and CLI, and publishes the release. Signing requires the repository secrets `TAURI_SIGNING_PRIVATE_KEY` (the updater private key content) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (when the key has a password); without them preflight fails immediately and no partial release is created. Repository files contain no server credentials.

## Documentation

- [Quickstart: connect to publish in 5 minutes](docs/quickstart.md)
- [Team workflow: share definitions in Git and enforce the gate in CI](docs/team-git-ci.md)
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
