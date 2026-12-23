## Summary

Briefly describe what this pull request changes and why it delivers concrete value to `dbcanon` users.

Closes #

## Changes

- 

## Guardrail & Quality Checklist

### 1. Local Architecture & Quality Gates
- [ ] `node tests/architecture/no-comments.test.mjs` passes (zero unnecessary comments)
- [ ] `node tests/architecture/invariants-check.mjs` passes
- [ ] `node tests/architecture/dependency-check.mjs` passes (architecture DAG)
- [ ] `cargo test --workspace --all-features` and `cargo clippy --workspace --all-targets --all-features -- -D warnings` pass (when Rust crates are touched)

### 2. Security, Safety & Licensing
- [ ] **Read-Only Safety**: No write SQL, DDL, or bypass of `dbcanon_sql::safety::check_readonly_sql`
- [ ] **Apache-2.0 & `NOTICE` Attribution**: New files and third-party notices comply with Apache-2.0 and `NOTICE`
- [ ] **No Customer Sensitive Data**: Zero real credentials, API keys, production schemas, or customer SQL included (synthetic fixtures only)

### 3. Desktop & Bilingual UI (if UI touched)
- [ ] **ZH/EN i18n Parity**: Matching Chinese and English keys added/updated in `apps/desktop` `i18n.ts`
- [ ] **Frontend Checks**: `npm --prefix apps/desktop run typecheck` and `npm --prefix apps/desktop test` pass
