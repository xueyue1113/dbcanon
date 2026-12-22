# dbcanon-driver-clickhouse

Read-only ClickHouse driver for `dbcanon` powered by ClickHouse's native HTTP `JSONCompact` interface (ports `8123` HTTP / `8443` HTTPS).

## Safety & Read-Only Guarantees

- **AST SQL Guard**: Every query passes `dbcanon_sql::check_readonly_sql(sql, SqlDialect::ClickHouse)` + `starts_with_read_keyword`, and rejects `INTO OUTFILE` or explicit trailing `FORMAT` overrides.
- **Engine-Enforced `readonly=1`**: Every HTTP call sets `readonly=1` and `cancel_http_readonly_queries_on_client_close=1` on the ClickHouse server.
- **Credentials & Redaction**: Authentication uses `X-ClickHouse-User` / `X-ClickHouse-Key` headers (never URL query parameters) and redacts password material from all error messages and `Debug` output.
- **Query Guardrails**: Enforces `max_rows`, `max_result_bytes`, `timeout_seconds`, and cooperative cancellation via `query_id` + `KILL QUERY`.
