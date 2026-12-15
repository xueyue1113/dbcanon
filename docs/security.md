# Security Model

`dbcanon` enforces read-only database governance and credential isolation at construction boundaries.

## 1. Read-Only AST Whitelist (`dbcanon-sql`)

All ad-hoc queries and MCP `query_readonly` executions pass `dbcanon_sql::safety::check_readonly_sql` before any driver sees the SQL:

- **Single statement only**: Multi-statement batches are rejected.
- **Read-only statement whitelist**: Only top-level `Statement::Query` is accepted, i.e. read-only `SELECT` (including set operations) and non-recursive `WITH` / CTE queries. The whitelist is intentionally narrower than "read-only statements in general"; the following are rejected at the AST layer:
  - `INSERT`, `UPDATE`, `DELETE`, `CREATE`, `ALTER`, `DROP`, `TRUNCATE`, `MERGE`, `GRANT`, `REVOKE`, `PRAGMA`, `CALL`, `EXEC`, `ATTACH`, `COPY`: write or administrative statements.
  - `EXPLAIN` and `SHOW`: not part of the whitelist (unit tests assert `EXPLAIN SELECT ...` is rejected), because plan/metadata output is a different surface from data queries and dialect-specific `EXPLAIN` variants can execute or leak internals.
  - `WITH RECURSIVE`: rejected to prevent unbounded recursion from exhausting CPU/memory (DoS) on a read-only connection.
  - `SELECT ... INTO`: would persist query output.
  - Row-locking clauses (`FOR UPDATE` / `FOR SHARE` and any `locks`), `LIMIT` / `FETCH` inside subqueries and CTE bodies, `VALUES` at top level, regex operators (`~`, `~*`, `!~`, `!~*`, including their `ANY` / `ALL` forms), and unknown expression/table constructs.
- **Recursive expression validation**: every sub-expression of supported nodes is validated, including the left operand of `expr IN (subquery)`, both sides of `= ANY (...)` / `= ALL (...)`, both sides of `AT TIME ZONE`, query `SETTINGS` values, table `WITH (...)` hints, `TOP` expressions, `LATERAL VIEW` and `CONNECT BY` expressions, window frames, `ORDER BY` / `LIMIT` / `FETCH` expressions and function arguments.
- **No query without the whitelist**: `check_readonly_sql` runs before any driver executes ad-hoc SQL or MCP `query_readonly`; single statement only.
- **Dangerous function denylist**: `check_function_name` blocks side-effect, sleep, file-system, large-object, and backend-control functions including `readfile`, `writefile`, `load_extension`, `edit`, `shell`, `system`, `sys_exec`, `pg_read_file`, `pg_read_binary_file`, `pg_write_file`, `pg_ls_dir`, `pg_stat_file`, `lo_import`, `lo_export`, `lo_create`, `lo_unlink`, `copyfrom`, `copyto`, `dblink`, `dblink_exec`, `load_file`, `pg_sleep`, `sleep`, `benchmark`, `pg_terminate_backend`, and `pg_cancel_backend`.
- **Session-level read-only & cancellation**: Drivers open read-only transactions (`BEGIN READ ONLY` in PostgreSQL, `SET SESSION TRANSACTION READ ONLY` in MySQL, SQLite read-only mode) and register backend PID / connection ID cancel hooks.
- **Plain-text advice**: `fixes.md` emits non-executable governance recommendations only.

### Why `LIMIT` / `FETCH` is rejected inside subqueries

`check_readonly_sql` rejects `LIMIT` and `FETCH` on any query that is not the outermost one — derived tables, `IN (SELECT ...)` subqueries and CTE bodies included. Row limits stay a single, predictable surface on the outer query, and the drivers' `max_rows` / byte / timeout limits are what bound the result. Subquery limit syntax also differs per dialect (SQL Server uses `TOP`, Oracle uses `FETCH`, MySQL accepts `LIMIT` only in some subquery positions), so allowing it would behave differently per driver.

How to rewrite a query that needs a nested cap:

- Move `LIMIT` / `FETCH` to the outermost query.
- When a per-subquery cap is genuinely needed, rank inside the subquery with a window function and filter outside it, e.g. `SELECT * FROM (SELECT t.*, ROW_NUMBER() OVER (PARTITION BY k ORDER BY ts DESC) AS rn FROM t) x WHERE rn <= 5`. Window functions are validated and allowed. Keep a top-level `LIMIT` as well if you want a hard cap on the returned rows.

Rejections keep their human-readable `message` and can carry structured `code` + `suggestion` fields (`UnsafeQueryReason`, forwarded by `QueryError` over the desktop IPC and omitted from JSON when empty so existing payloads stay compatible). A nested `LIMIT` / `FETCH` returns `code = "limit_in_subquery"` together with the rewrite suggestion above; the desktop query page maps that code to a localized explanation and shows the suggested SQL separately instead of only printing the raw English error.

## 2. Zero-Credential MCP Default

- `dbcanon mcp <dir>` defaults to reading local context files with zero database sockets or credentials.
- Passwords are never written to `connection.json`, `manifest.json`, `registry.yaml`, `schema.json`, `llms.txt`, `traps.md`, logs, `Debug` output, or parse errors (URL `userinfo` is masked prior to error formatting).

## 3. Desktop Secret Store & Tauri CSP

- **Desktop envelope encryption** (`crates/dbcanon-desktop/src/secrets.rs`): Passwords are encrypted with AES-256-GCM (`dbcanonenv1`) using a master key stored in the OS credential manager (`dbcanon.app.secret-store.v1`, with read-only fallback for legacy `govenv1` / `gov.app.secret-store.v1`).
- **Environment variables**: `DBCANON_*` variables are primary with fallback to `GOV_*`.
- **Content Security Policy**: `crates/dbcanon-desktop/tauri.conf.json` enforces an explicit non-null CSP (`default-src 'self'; script-src 'self'; ...`).

## 4. Pure-Rust TLS

Network drivers (`dbcanon-driver-postgres`, `dbcanon-driver-mysql`, `dbcanon-driver-doris`) and `dbcanon-ai` use `rustls` (`tls-rustls-ring` / `rustls`) with zero `openssl` or `openssl-sys` dependency, verified automatically by `tests/architecture/dependency-check.mjs`.
