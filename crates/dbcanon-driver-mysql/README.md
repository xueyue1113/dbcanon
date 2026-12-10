# dbcanon-driver-mysql

Read-only MySQL / MariaDB driver for `dbcanon` built on pure Rust `sqlx` (`mysql` + `tls-rustls-ring`, zero system OpenSSL).

## Public API

- `MysqlDriverFactory` (`DriverFactory` with `create_with_password`)
- `MysqlDriver` (`Driver`: `test`, `catalog`, `routines`, `profile`, `execute_readonly`, `execute_readonly_with`)
- `MysqlConnectSettings`, `MysqlSslMode`, `MYSQL_DEFAULT_PORT` (`3306`), `PASSWORD_ENV` (`DBCANON_MYSQL_PASSWORD`), `SSL_MODE_ENV` (`DBCANON_MYSQL_SSL_MODE`)
- `quote_identifier`, `qualified`, `string_literal`

## Safety & Read-Only Guarantees

- `execute_readonly_with` validates queries via `dbcanon_sql::check_readonly_sql(sql, SqlDialect::Mysql)` plus `starts_with_read_keyword`, sets `SET SESSION TRANSACTION READ ONLY`, registers `CONNECTION_ID()` + separate-connection `KILL QUERY` cancellation, and enforces `max_rows`, `max_result_bytes`, and `timeout_seconds`.
- Passwords are never logged, included in `Debug`/`describe()`, or persisted in `ConnectionConfig`.

## Testing

```bash
cargo test -p dbcanon-driver-mysql
cargo test -p dbcanon-driver-mysql -- --ignored
```
