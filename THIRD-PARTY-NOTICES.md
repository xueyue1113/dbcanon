# Third-Party Notices

This repository is licensed under the MIT License (see [LICENSE](LICENSE)). The sections below document architectural references and dependency license boundaries.

## DBX

- Project: [t8y2/dbx](https://github.com/t8y2/dbx)
- License: Apache License 2.0 (see `LICENSE` and `NOTICE` in the DBX repository)

`dbcanon` references the public design patterns of DBX without copying its source files:

- Layering principles: a single core (`dbcanon-core`), isolated drivers (`dbcanon-driver*`), and unidirectional dependencies.
- Connection catalog field descriptors (form generation by driver type, default ports, password-saving flag, read-only defaults).
- Credential storage pattern: database passwords encrypted with AES-256-GCM envelope encryption, with the master key stored in the OS credential store (Windows Credential Manager / macOS Keychain / Linux Secret Service) and plaintext held only briefly in memory.

The `dbcanon` credential and connection implementations (`crates/dbcanon-desktop/src/secrets.rs`, `crates/dbcanon-desktop/src/connections.rs`) were authored independently from those design concepts and contain no DBX source code. If DBX source files are ever copied or adapted in the future, Apache-2.0 Section 4 attribution, modification notices, and license/NOTICE propagation rules apply. `dbcanon` does not use DBX's PL/SQL debugging components.

## Rust & Frontend Dependencies

Dependency licenses are declared by their respective Cargo crates and npm packages (primarily MIT or MIT OR Apache-2.0). When redistributing compiled binaries, review transitive dependency licenses (for example via `cargo deny check licenses`).

Database network drivers (`dbcanon-driver-mysql`, `dbcanon-driver-postgres`, `dbcanon-driver-doris`) and the AI adapter (`dbcanon-ai`) use pure-Rust `rustls` TLS (`tls-rustls-ring` / `rustls`) with zero `openssl` or `openssl-sys` dependency.

## Synthetic Fixtures Only

This repository contains no customer data, real schemas, column comments, snapshots, connection profiles, or credentials. `fixtures/messy-demo/` consists solely of synthetic data.
