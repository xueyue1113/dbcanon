# Adding a New Database Driver

Follow these steps to add a new read-only database driver while respecting the `dbcanon` dependency DAG and security invariants.

## 1. Crate Placement & Dependencies

Create `crates/dbcanon-driver-<name>`:

- Allowed internal dependencies: `dbcanon-driver`, `dbcanon-sql`, `dbcanon-types`.
- Forbidden dependencies: `dbcanon-core`, `dbcanon-export`, `dbcanon-cli`, `dbcanon-desktop`, and any `openssl` / `openssl-sys` crate (use `rustls` for TLS).
- Add the crate to root `Cargo.toml` workspace members and `[workspace.dependencies]`.
- Wire an optional feature `<name> = ["dep:dbcanon-driver-<name>"]` into `crates/dbcanon-drivers/Cargo.toml` (keeping `default = []`), `crates/dbcanon-cli/Cargo.toml`, and `crates/dbcanon-desktop/Cargo.toml`.

## 2. Types & Dialects

1. Add the variant to `DriverKind` in `crates/dbcanon-types/src/lib.rs` (`ALL`, `as_str`, `parse`, `default_port`). Do **not** add any `password` field to `ConnectionConfig` or `ConnectionTarget`.
2. Map `DriverKind::<Name>` in `SqlDialect::for_driver` (`crates/dbcanon-sql/src/dialect.rs`) and `FixDialect::for_driver` (`crates/dbcanon-export/src/fixes.rs`).

## 3. Implement `Driver` & `DriverFactory`

Implement `dbcanon_driver::Driver` and `dbcanon_driver::DriverFactory` (including `create_with_password`):

- `test()`: Lightweight read-only connectivity check returning `ConnectionStatus`.
- `catalog()`: Deterministic extraction of tables, views, table/column comments, types, nullability, primary keys, and single-column unique keys.
- `routines()`: Read-only extraction of view definitions and routines where supported.
- `profile(request)`: Aggregate-only statistics (`COUNT`, `COUNT(DISTINCT)`, `MIN`/`MAX` cast safely); never return raw business rows in `masked_common_values`.
- `execute_readonly_with(sql, limits, context)`:
  - Validate with `dbcanon_sql::check_readonly_sql` + `starts_with_read_keyword`.
  - Enforce session read-only mode, `max_rows`, `max_result_bytes`, `timeout_seconds`, and cooperative cancellation via `context`.
  - Redact passwords from all `Debug` implementations and error messages.

## 4. Register & Verify

- Register the factory in `crates/dbcanon-drivers/src/lib.rs`, `crates/dbcanon-cli/src/connection_args.rs`, `crates/dbcanon-desktop/src/{connections.rs,lib.rs}`, and `apps/desktop/src/lib/connections.ts`.
- Add unit/contract tests (marking live DB tests `#[ignore]`) and run:

```bash
node tests/architecture/no-comments.test.mjs
node tests/architecture/dependency-check.mjs
cargo test --workspace --exclude dbcanon-desktop
cargo test -p dbcanon-cli --all-features
```
