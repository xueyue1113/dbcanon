# MCP Server & AI Tool Integration

`dbcanon mcp <dir>` runs a stdio JSON-RPC 2.0 Model Context Protocol (MCP) server over generated database context artifacts.

## Zero-Credential Default Mode

By default, `dbcanon mcp <dir>` opens **no database connections** and requires **no database credentials**. It reads only local Git-tracked artifacts from `<dir>` (supporting `assets generate` directories, `scan --project-dir` directories, and `knowledge/` directories):

- `registry.yaml` / `registry.json`
- `schema.json`
- `snapshot.json`
- `tables/*.md`, `knowledge/tables/*.md` or `知识库/tables/*.md`
- `traps.md`, `llms.txt`, `gaps.json` (optional enrichment)

```bash
dbcanon mcp ./my-db-canon
```

### Exposed Read-Only Context Tools

| Tool | Arguments | Description |
| --- | --- | --- |
| `list_tables` | `pattern?`, `kind?`, `include_temporary?` | List tables/views and metadata summaries |
| `describe_table` | `table` | Return table schema, keys, column comments, and confirmed semantics |
| `search_semantics` | `query`, `limit?` | Search concepts, columns, comments, and metrics |
| `get_traps` | `kind?`, `severity?`, `include_resolved?` | Inspect metric conflicts, semantic traps, and temporary tables to avoid |
| `get_metrics` | `name?`, `status?` | Query metric definitions and SQL expressions |

No write tools are registered or callable.

## Optional Live Read-Only Query Mode

Pass `--allow-readonly-query` together with a connection target (`--url` / `--driver` or `<dir>/connection.json` plus driver password environment variable) to also expose `query_readonly`:

```bash
DBCANON_POSTGRES_PASSWORD=... dbcanon mcp ./my-db-canon \
  --allow-readonly-query \
  --url "postgres://readonly@localhost:5432/analytics"
```

- Every `query_readonly` statement passes `dbcanon_sql::safety::check_readonly_sql` AST whitelist validation before reaching the driver.
- Execution enforces hard bounds (`max_rows <= 1000`, `timeout_seconds <= 30`, `max_result_bytes <= 2 MiB`).
- When `--allow-readonly-query` is omitted, `query_readonly` is not listed in `tools/list` and `tools/call` rejects it.

## Client Configuration (`--for claude,cursor,agents`)

Generate tool-specific rules and MCP configuration examples directly:

```bash
dbcanon assets generate \
  --url sqlite://fixtures/messy-demo/demo.db \
  --out ./my-db-canon \
  --for claude,cursor,agents
```

Example `.mcp.json` / Cursor `mcp.json` entry:

```json
{
  "mcpServers": {
    "dbcanon": {
      "command": "dbcanon",
      "args": ["mcp", "./my-db-canon"]
    }
  }
}
```
