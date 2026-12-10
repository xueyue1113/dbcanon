# Security Policy

## Security Boundaries of dbcanon

`dbcanon` is designed as a local-first, read-only database context tool:

- **Read-only SQL enforcement**: All ad-hoc and MCP read-only queries are validated against the `dbcanon-sql` AST whitelist (`SELECT` / `WITH` / read-only `EXPLAIN` / `SHOW` where permitted) and a blocked-function denylist before reaching any driver.
- **Zero-credential MCP default**: `dbcanon mcp <dir>` reads local static context files only and never opens database connections unless `--allow-readonly-query` is explicitly enabled.
- **Credential isolation**: Passwords are never written to `connection.json`, `manifest.json`, `registry.yaml`, `schema.json`, `llms.txt`, `traps.md`, or error messages. The desktop app encrypts saved secrets with AES-256-GCM envelope encryption backed by the OS credential store.
- **Pure-Rust TLS**: Network database drivers and model adapters use `rustls` with zero system OpenSSL dependency.

## Reporting a Vulnerability

Please **do not** disclose security vulnerabilities in public issues before a fix is available.

Report potential vulnerabilities privately via GitHub Security Advisories for this repository, including:

- Affected component or crate (`dbcanon-sql`, `dbcanon-cli`, `dbcanon-desktop`, driver, etc.)
- Reproduction steps or proof of concept (using synthetic fixtures)
- Impact assessment and suggested remediation, if known

We will acknowledge reports promptly, investigate, and coordinate a release before public disclosure.
