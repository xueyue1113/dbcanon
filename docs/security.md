# Security Model

`dbcanon` enforces read-only database governance and credential isolation at construction boundaries.

## 1. Read-Only AST Whitelist (`dbcanon-sql`)

All ad-hoc queries and MCP `query_readonly` executions pass `dbcanon_sql::safety::check_readonly_sql` before any driver sees the SQL:

- **Single statement only**: Multi-statement batches are rejected.
- **Read-only statement whitelist**: Only `SELECT`, `WITH` (non-recursive / safe read-only queries), and read-only `EXPLAIN` / `SHOW` forms are permitted. `INSERT`, `UPDATE`, `DELETE`, `CREATE`, `ALTER`, `DROP`, `TRUNCATE`, `MERGE`, `GRANT`, `REVOKE`, `PRAGMA`, `CALL`, `EXEC`, `ATTACH`, `COPY`, and `SELECT ... INTO` are rejected.
- **Dangerous function denylist**: `check_function_name` blocks side-effect, sleep, file-system, large-object, and backend-control functions including `readfile`, `writefile`, `load_extension`, `edit`, `shell`, `system`, `sys_exec`, `pg_read_file`, `pg_read_binary_file`, `pg_write_file`, `pg_ls_dir`, `pg_stat_file`, `lo_import`, `lo_export`, `lo_create`, `lo_unlink`, `copyfrom`, `copyto`, `dblink`, `dblink_exec`, `load_file`, `pg_sleep`, `sleep`, `benchmark`, `pg_terminate_backend`, and `pg_cancel_backend`.
- **Session-level read-only & cancellation**: Drivers open read-only transactions (`BEGIN READ ONLY` in PostgreSQL, `SET SESSION TRANSACTION READ ONLY` in MySQL, SQLite read-only mode) and register backend PID / connection ID cancel hooks.
- **Plain-text advice**: `fixes.md` emits non-executable governance recommendations only.

## 2. Zero-Credential MCP Default

- `dbcanon mcp <dir>` defaults to reading local context files with zero database sockets or credentials.
- Passwords are never written to `connection.json`, `manifest.json`, `registry.yaml`, `schema.json`, `llms.txt`, `traps.md`, logs, `Debug` output, or parse errors (URL `userinfo` is masked prior to error formatting).

## 3. Desktop Secret Store & Tauri CSP

- **Desktop envelope encryption** (`crates/dbcanon-desktop/src/secrets.rs`): Passwords are encrypted with AES-256-GCM (`dbcanonenv1`) using a master key stored in the OS credential manager (`dbcanon.app.secret-store.v1`, with read-only fallback for legacy `govenv1` / `gov.app.secret-store.v1`).
- **Environment variables**: `DBCANON_*` variables are primary with fallback to `GOV_*`.
- **Content Security Policy**: `crates/dbcanon-desktop/tauri.conf.json` enforces an explicit non-null CSP (`default-src 'self'; script-src 'self'; ...`).

## 4. Pure-Rust TLS

Network drivers (`dbcanon-driver-postgres`, `dbcanon-driver-mysql`, `dbcanon-driver-doris`) and `dbcanon-ai` use `rustls` (`tls-rustls-ring` / `rustls`) with zero `openssl` or `openssl-sys` dependency, verified automatically by `tests/architecture/dependency-check.mjs`.
