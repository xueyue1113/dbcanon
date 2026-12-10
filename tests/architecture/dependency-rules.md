# Architecture Guardrails

Automated checks live in `tests/architecture/dependency-check.mjs` and `tests/architecture/no-comments.test.mjs`.

## Crate Dependency DAG Rules (`dependency-check.mjs`)

Run with Node.js (no external dependencies required):

```bash
node tests/architecture/dependency-check.mjs
```

The guard runs `cargo metadata --format-version 1` and `cargo metadata --format-version 1 --all-features`, inspecting normal dependencies (`dep_kinds` where `kind === null`) to enforce:

1. `dbcanon-types` must not depend on any upper `dbcanon-*` crate or database SDK (`rusqlite`, `sqlx`, `reqwest`).
2. `dbcanon-sql` must not depend on `dbcanon-core`, `dbcanon-driver`, `dbcanon-drivers`, `dbcanon-query`, `dbcanon-ai`, `dbcanon-export`, `dbcanon-cli`, `dbcanon-desktop`, or project/database storage (`rusqlite`, `sqlx`).
3. `dbcanon-driver` must not introduce any concrete database SDK (`rusqlite`, `sqlx`) or depend on `dbcanon-core`, `dbcanon-export`, `dbcanon-ai`, `dbcanon-cli`, or `dbcanon-desktop`.
4. `dbcanon-core` must not directly depend on `rusqlite`, `sqlx`, `dbcanon-drivers`, or any `dbcanon-driver-*` crate in normal dependencies (`dev-dependencies` on `dbcanon-driver-sqlite` are allowed for tests).
5. Concrete drivers (`dbcanon-driver-sqlite`, `dbcanon-driver-mysql`, `dbcanon-driver-postgres`, `dbcanon-driver-doris`, and `dbcanon-drivers`) must not depend on `dbcanon-core`, `dbcanon-export`, `dbcanon-ai`, `dbcanon-query`, `dbcanon-cli`, or `dbcanon-desktop`.
6. `dbcanon-export`, `dbcanon-ai`, and `dbcanon-query` must not depend on `dbcanon-core`, `dbcanon-cli`, or `dbcanon-desktop`.
7. Default features (`dbcanon-drivers`, `dbcanon-core`, `dbcanon-cli`, `dbcanon-desktop`) must not transitively pull in `sqlx`, `dbcanon-driver-mysql`, `dbcanon-driver-postgres`, `dbcanon-driver-doris`, `dbcanon-ai`, or `reqwest`.
8. Even under `--all-features`, exact packages `openssl` and `openssl-sys` must never appear anywhere in the dependency graph (pure-Rust `rustls` TLS only).

## Comment Policy (`no-comments.test.mjs`)

Run with Node.js:

```bash
node tests/architecture/no-comments.test.mjs
```

- SQL, TypeScript, JavaScript, Vue, CSS, SCSS, TOML, JSON, YAML (`.yml`/`.yaml`), and HTML files must contain **zero comments**.
- Rust source files (`.rs`) disallow block comments (`/* ... */`, including `/**` and `/*!`) and disallow regular `//` comments (and `////`), allowing **only** outer doc comments (`///`), inner doc comments (`//!`), and `// SAFETY:` annotations.
