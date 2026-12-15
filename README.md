<div align="center">

# dbcanon

**A Git-native semantic context layer for AI coding tools and databases.**

Connect read-only to existing databases → extract schemas, semantic issues, and human-confirmed field meanings → publish token-efficient context for Cursor, Claude Code, Codex, Windsurf, and Antigravity.

Open Source · Local-First · Read-Only by Construction · Zero-Credential MCP Default

[English](README.md) · [简体中文](README.zh-CN.md)

</div>

---

## Why dbcanon

AI coding assistants are good at writing SQL once they know what your tables actually mean—and dangerous when they guess from ambiguous column names, unlabelled backup tables, or conflicting metric definitions across legacy queries.

`dbcanon` extracts **metadata and aggregate profiles only** (never business rows), detects semantic issues and naming collisions, preserves human-confirmed definitions across rescans, and exports Git-friendly Markdown, `llms.txt`, `traps.md`, `schema.json`, and `registry.yaml` alongside a **zero-credential read-only MCP server**.

- **Read-only by construction**: Write SQL (`INSERT`, `UPDATE`, `DELETE`, `DDL`, `GRANT`, `PRAGMA`, `COPY`, etc.) is rejected by the `dbcanon-sql` AST whitelist before reaching any driver. `fixes.md` contains plain-text guidance only.
- **Zero-credential MCP by default**: `dbcanon mcp <dir>` reads your local Git-tracked context artifacts with **no database connection or credentials**. Optionally pass `--allow-readonly-query` to expose `query_readonly` behind the AST whitelist and hard row/byte/timeout limits.
- **Pure-Rust TLS, zero OpenSSL**: PostgreSQL, MySQL, and Apache Doris drivers use `sqlx` with `tls-rustls-ring`—no system `openssl` or `openssl-sys` dependency.
- **Human confirmations survive rescans**: Confirmed concepts, field mappings, confirmed metrics, and resolved issues are preserved when running `dbcanon scan --diff` or `dbcanon diff`.
- **Four desktop workspaces**: asset overview, read-only query, issue list, and patrol with archives. Manual field notes are keyed by (table, column) in `annotations.yaml` and survive rescans; exports, AI, notifications and external-agent setup live in Settings.
- **Export matrix**: one click produces a single-file offline `dictionary.html`, `remediation.md` (with copy-ready `COMMENT ON` / `ALTER TABLE ... COMMENT` drafts), `field-inventory.csv`, plus `llms.txt`, `traps.md`, `schema.json`, `AGENTS.md`, `CLAUDE.md` and Cursor rules for AI tools. The dictionary opens with the counts of tables and columns that have no comment, each clickable as a filter, plus per-table deep links (`#table`), keyword highlighting (`Ctrl+K` / `Esc`), relation graphs, downstream references, a one-click gap-list CSV for source owners, and print styles, all offline.
- **Optional built-in AI (`ai` feature)**: draft missing comments in batches; every draft stays `AI draft, pending` until a human accepts it, one by one or by table / whole project in a single registry write. Model calls carry table-structure metadata only (enforced by `assert_metadata_payload`), and API keys live in the OS keyring.
- **Governance gate**: `dbcanon gate <project>` enforces column comment coverage, conflicts, open issues and snapshot freshness, reading thresholds from `gate.json` or flags; non-zero exit lets CI block a delivery. The overview page shows the verdict and plots coverage across patrol archives as a governance progress trend.
- **Patrol and archives**: diff against the previous archive, prune by retention with pin protection, optionally `git commit`, notify by email or webhook under a trigger policy (credentials in the keyring). Runs automatically on schedule while the app is open, with a tray entry point, and exports OS schedules for Windows, macOS and Linux to cover the closed-app case.
- **External agent setup**: detects the local `dbcanon` CLI and writes `mcpServers` config for Claude Code, Cursor, Codex, Windsurf and Antigravity; `--allow-readonly-query` stays off by default.

## Supported Databases

| Driver | Cargo Feature | Default Port | TLS | Status |
| --- | --- | --- | --- | --- |
| SQLite | `sqlite` (default) | — | Local file | Built-in |
| PostgreSQL | `postgres` | `5432` | `sqlx` + `rustls` | Supported |
| MySQL | `mysql` | `3306` | `sqlx` + `rustls` | Supported |
| Apache Doris | `doris` | `9030` | `sqlx` + `rustls` | Supported |

## Quick Start

Requires Rust stable and Cargo. Building the desktop workbench additionally requires Node.js and npm.

```bash
git clone https://github.com/xueyue88888888-arch/dbcanon
cd dbcanon

cargo run -p dbcanon-cli -- --help
```

### 1. Scan a database and generate AI context

```bash
cargo run -p dbcanon-cli -- scan \
  --url sqlite://fixtures/messy-demo/demo.db \
  --project-dir ./my-db-canon \
  --for claude,cursor,agents
```

Or generate a full context bundle with all supported drivers compiled:

```bash
cargo run -p dbcanon-cli --all-features -- assets generate \
  --url "postgres://readonly_user@localhost:5432/analytics" \
  --out ./my-db-canon \
  --lang en \
  --for claude,cursor,agents
```

Supply passwords via environment variables (`DBCANON_POSTGRES_PASSWORD`, `DBCANON_MYSQL_PASSWORD`, `DBCANON_DORIS_PASSWORD`) or prompt/OS keyring—never commit credentials or pass them into project files.

### 2. Run the zero-credential MCP server

```bash
dbcanon mcp ./my-db-canon
```

By default, `dbcanon mcp <dir>` opens no database sockets and exposes five read-only context tools:
`list_tables`, `describe_table`, `search_semantics`, `get_traps`, and `get_metrics`.

See [docs/mcp.md](docs/mcp.md) for Cursor, Claude Code, and Codex configuration snippets.

### 3. Track schema drift without losing human canon

```bash
dbcanon scan --url sqlite://app.db --project-dir ./my-db-canon --diff
dbcanon diff ./my-db-canon
```

## Generated Artifacts

| Artifact | Purpose |
| --- | --- |
| `llms.txt` | Compact database overview, table index, confirmed concepts, and trap entrypoints |
| `traps.md` | Metric conflicts, semantic issues, cross-table same-name fields, and temporary/backup tables to avoid |
| `schema.json` | Validated machine-readable schema and semantic contract (`schema_version: "v0.01"`) |
| `registry.yaml` | Human-confirmed canon, concepts, field mappings, metrics, and issue statuses |
| `knowledge/tables/*.md` | Per-table Markdown documentation for Git review and AI retrieval |
| `.cursor/rules/db-context.mdc`, `CLAUDE.md`, `AGENTS.md`, `mcp.example.json` | Tool-specific integration files when `--for` is specified |

## Desktop Workbench

Run the Tauri 2 + Vue 3 desktop workbench locally:

```bash
npm --prefix apps/desktop ci
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
cargo test -p dbcanon-desktop
```

Build and package a release:

```bash
bash scripts/build-app.sh               # release build: target/release/dbcanon-desktop.exe
bash scripts/build-app.sh --debug       # debug build for development
bash scripts/package-app.sh --release   # release build plus NSIS installer in dist-release/
```

On Windows, GNU windres cannot handle non-ASCII paths: the `-I` argument is mangled to ANSI and cpp fails with `Bad file descriptor`. The scripts map the target directory to a per-checkout junction under `%LOCALAPPDATA%\dbcanon\target\dbcanon-target-<hash>` (override the base with `DBCANON_TARGET_LINK_BASE`, or the full path with `DBCANON_TARGET_LINK`), pointing at `target/`, so the resource compiler only sees ASCII paths and the checkout may live anywhere.

`[profile.release]` uses `opt-level="s"` + `lto="thin"` + `codegen-units=16` + `panic="unwind"` + `strip="symbols"`: roughly 15 MB for the binary and 4.5 MB for the NSIS installer. Do not revert to `lto=true` + `codegen-units=1` + `panic="abort"`: it builds slowly, and on this toolchain those builds died in the Windows resource step.

## Releasing an update

The desktop app ships with the Tauri updater plugin. On launch (and every few hours while running) it checks
`https://xueyue.zckj.store/dl/dbcanon/latest.json` and, when a newer version exists, shows the version and release notes with
**立即更新 / 稍后 (Update now / Later)**. Updating downloads the installer, verifies its signature, installs silently, and restarts
the app — the local database in `%APPDATA%\dbcanon` is kept.

Updates are distributed from the project's own server (`https://xueyue.zckj.store/dl/dbcanon/`), served by static host as static
files; GitHub hosts the source code only. Publish a new version:

1. Bump `version` in `crates/dbcanon-desktop/tauri.conf.json`.
2. Build the signed installer and update manifest:
   ```bash
   bash scripts/package-app.sh --release
   ```
   This writes `dist-release/`: `dbcanon_<version>_x64-setup.exe`, its `.exe.sig`, and `latest.json` (the manifest the updater reads).
3. Push the artifacts to the server over the VPN tunnel:
   ```bash
   bash scripts/publish-release.sh
   ```
   It copies the installer, its signature and `latest.json` to `/srv/updates/app/` on `root@10.0.0.1` (key `~/.ssh/deploy_key`)
   and then verifies the public URL serves the new version. The static host route `/dl/dbcanon/*` maps that directory; `latest.json` is
   sent with `no-cache`, installers with a one-year immutable cache.

Update-package format: on Windows the Tauri v2 NSIS updater accepts the signed `-setup.exe` directly — it writes it to a temp file
and runs it with `/UPDATE`; a `.nsis.zip` wrapper is not required. The updater verifies the installer against the public key in
`tauri.conf.json` before running it, so a tampered download is rejected before anything is installed.

## Development & Verification

```bash
cargo test --workspace --exclude dbcanon-desktop
cargo test -p dbcanon-cli --all-features
cargo clippy --workspace --exclude dbcanon-desktop --all-targets -- -D warnings
node tests/architecture/no-comments.test.mjs
node tests/architecture/dependency-check.mjs
```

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
