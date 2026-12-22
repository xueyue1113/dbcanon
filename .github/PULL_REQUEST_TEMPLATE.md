## Summary

Briefly describe what this pull request changes and why it delivers concrete value to `dbcanon` users.

Closes #

## Changes

- 

## Guardrail & Quality Checklist

- [ ] **Read-Only Safety**: No write SQL, DDL, or bypass of `dbcanon_sql::safety::check_readonly_sql`
- [ ] **Low Memory & Zero Bloat**: No unnecessary dependencies, no `openssl` / `openssl-sys`, no redundant allocations
- [ ] **Architecture DAG**: `node tests/architecture/dependency-check.mjs` passes
- [ ] **Zero-Comment Policy**: `node tests/architecture/no-comments.test.mjs` passes
- [ ] **Tests & Lint**: `cargo test --workspace --all-features` and `cargo clippy --all-targets -- -D warnings` pass
- [ ] **Desktop & i18n** (if UI touched): `npm --prefix apps/desktop run typecheck`, `npm --prefix apps/desktop test`, and ZH/EN `i18n.ts` parity verified
- [ ] **Synthetic Fixtures Only**: Zero real credentials, schemas, or customer data included
