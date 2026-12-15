# Architecture

`dbcanon` uses a strict unidirectional crate DAG enforced by `node tests/architecture/dependency-check.mjs` and `tests/architecture/dependency-rules.md`.

## Crate Dependency Graph

```text
dbcanon-desktop ─┐
                 ├──> dbcanon-core ───> dbcanon-driver ───> dbcanon-types
dbcanon-cli ─────┘         │                  ▲
                           ├──> dbcanon-sql ──┘
                           ├──> dbcanon-ai ───> dbcanon-types
                           └──> dbcanon-export ─> dbcanon-types

dbcanon-query ───> dbcanon-driver + dbcanon-sql + dbcanon-types

dbcanon-drivers ─> dbcanon-driver-sqlite   ─┐
               ├──> dbcanon-driver-mysql    ├──> dbcanon-driver + dbcanon-sql + dbcanon-types
               ├──> dbcanon-driver-postgres │
               └──> dbcanon-driver-doris   ─┘

dbcanon-patrol ──> dbcanon-core + dbcanon-export ──> dbcanon-types
dbcanon-notify ──> dbcanon-types
dbcanon-desktop ──> dbcanon-patrol + dbcanon-notify
dbcanon-cli ──────> dbcanon-patrol + dbcanon-notify
```

## Crate Responsibilities

| Crate | Responsibility | Allowed Dependencies |
| --- | --- | --- |
| `dbcanon-types` | Stable DTOs, `DbCanonError`, `DriverKind`, `ExportLang`, `AgentTarget`, `SchemaDocument` | Zero internal crates or DB SDKs |
| `dbcanon-sql` | SQL dialect mapping, metric extraction, read-only AST whitelist (`safety.rs`) | `dbcanon-types`, `sqlparser`, `serde` |
| `dbcanon-driver` | `Driver` & `DriverFactory` traits, `QueryLimits`, `QueryCancelHandle` | `dbcanon-types`, `async-trait` (zero DB SDKs) |
| `dbcanon-driver-sqlite` | SQLite metadata, aggregate profiling, read-only execution | `dbcanon-driver`, `dbcanon-sql`, `dbcanon-types`, `rusqlite` |
| `dbcanon-driver-mysql` | MySQL metadata, aggregate profiling, read-only execution (`sqlx` + `rustls`) | `dbcanon-driver`, `dbcanon-sql`, `dbcanon-types`, `sqlx` |
| `dbcanon-driver-postgres` | PostgreSQL metadata, aggregate profiling, read-only execution (`sqlx` + `rustls`) | `dbcanon-driver`, `dbcanon-sql`, `dbcanon-types`, `sqlx` |
| `dbcanon-driver-doris` | Apache Doris metadata, aggregate profiling, read-only execution (`sqlx` + `rustls`) | `dbcanon-driver`, `dbcanon-sql`, `dbcanon-types`, `sqlx` |
| `dbcanon-drivers` | Feature-gated driver catalog (`default = []`) | `dbcanon-driver`, optional `dbcanon-driver-*` |
| `dbcanon-query` | Read-only query execution, cancellation, history, and saved SQL | `dbcanon-driver`, `dbcanon-sql`, `dbcanon-types` |
| `dbcanon-ai` | Optional OpenAI-compatible adapter (`reqwest` + `rustls`) | `dbcanon-types`, `reqwest` |
| `dbcanon-export` | Context & report serialization (`llms.txt`, `traps.md`, `schema.json`, `registry.yaml`, Markdown, CSV, HTML) | `dbcanon-types`, `serde*` |
| `dbcanon-core` | Scan orchestration, concept/metric/issue pipelines, snapshot diffing, canon preservation | `dbcanon-driver`, `dbcanon-sql`, `dbcanon-types`, `dbcanon-export`, optional `dbcanon-ai` |
| `dbcanon-cli` | `dbcanon` binary (`scan`, `report`, `diff`, `assets`, `mcp`, `confirm`, `patrol`, `gate`, etc.) | `dbcanon-core`, `dbcanon-drivers`, `dbcanon-export`, `dbcanon-sql`, `dbcanon-patrol`, `dbcanon-notify`, `dbcanon-types` |
| `dbcanon-desktop` | Tauri 2 desktop shell, `ConnectionStore` (`rusqlite`), envelope-encrypted secret store | `dbcanon-core`, `dbcanon-drivers`, `dbcanon-export`, `dbcanon-patrol`, `dbcanon-notify`, `tauri`, `rusqlite` |
| `dbcanon-patrol` | Patrol archives (`snapshot.json`/`diff.md`/`issues.md`), diff, retention & pin protection, optional git commits | `dbcanon-core`, `dbcanon-export`, `dbcanon-types` |
| `dbcanon-notify` | Local SMTP and webhook notification channels for patrol results | `dbcanon-types` |

## Feature Isolation & Pure-Rust TLS

- `dbcanon-drivers` defaults to `[]`; `dbcanon-cli` and `dbcanon-desktop` default to `["sqlite"]`.
- Default workspace builds do not pull in `sqlx`, `dbcanon-driver-mysql`, `dbcanon-driver-postgres`, `dbcanon-driver-doris`, `dbcanon-ai`, or `reqwest`.
- Enabling `--all-features` uses `sqlx` with `tls-rustls-ring` and `reqwest` with `rustls`; `openssl` and `openssl-sys` are forbidden across the entire graph.
