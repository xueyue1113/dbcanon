# dbcanon-driver-postgres

Read-only PostgreSQL driver for `dbcanon` built on pure Rust `sqlx` (`postgres` + `tls-rustls-ring`, zero system OpenSSL).

## Public API

- `PostgresDriverFactory` (`DriverFactory` with `create_with_password`)
- `PostgresDriver` (`Driver`: `test`, `catalog`, `routines`, `profile`, `execute_readonly`, `execute_readonly_with`)
- `PostgresConnectSettings`, `PostgresSslMode`, `POSTGRES_DEFAULT_PORT` (`5432`), `PASSWORD_ENV` (`DBCANON_POSTGRES_PASSWORD`), `SSL_MODE_ENV` (`DBCANON_POSTGRES_SSL_MODE`)
- `quote_identifier`, `qualified`, `split_schema_table`, `string_literal`

## Safety & Read-Only Guarantees

- `execute_readonly_with` validates queries via `dbcanon_sql::check_readonly_sql(sql, SqlDialect::PostgreSql)` plus `starts_with_read_keyword`, executes inside `BEGIN READ ONLY` (rolled back and closed on finish/cancel), registers `pg_backend_pid()` + separate-connection `pg_cancel_backend($1)` cancellation, and enforces `max_rows`, `max_result_bytes`, and `timeout_seconds`.
- `catalog()` reads `pg_catalog` user schemas (`public` tables keep `relname`, non-`public` tables use `schema.relname`), table/column comments via `obj_description`/`col_description`, and PK / single-column unique indexes via `pg_index`.
- Passwords are never logged, included in `Debug`/`describe()`, or persisted in `ConnectionConfig`.

## Testing

```bash
cargo test -p dbcanon-driver-postgres
cargo test -p dbcanon-driver-postgres -- --ignored
```
