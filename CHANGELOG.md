# Changelog

All notable changes to **dbcanon** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.1.17] - 2026-12-25

### Added
- **In-App Changelog Viewer**: Browse offline release history directly under Settings -> Updates with collapsible version cards, raw Markdown viewer (`VimViewer`), one-click copy, and GitHub Releases link.
- **CLI & MCP Setup Guide**: Added ready-to-copy CLI commands (Scan, Patrol, Report, MCP), 3-step MCP integration guide, and one-click copy buttons for executable path, config path, and launch command in Settings -> CLI / MCP.

### Fixed
- **Layout, Overflow & Resizing**: Restored Issues split-pane resizing, added pointer-capture and cursor cleanup in `resize.ts`, clamped dynamic splitter max widths on narrow viewports, fixed `minmax(0, 1fr)` grids across pages, and stopped hiding semantic/lineage side panels on medium viewports.
- **Export & Preview Styling**: Added missing `.export-tier-*` group styles, prevented badge/pill/file-size/VimViewer status bar wrapping in CJK locales, localized ExportSheet AI readiness bar labels, and added table column wrapping rules for Field Standards, Policy Checks, and Table Compare.
- **Lineage, Query & Table UX**: Fixed CJK display-width truncation in Lineage SVG/canvas, Query completion popup positioning, and Table ER cards; fixed Lineage pager binding, Spacebar pan button guard, minimap sync after wheel zoom, `Ctrl/Cmd+F` modal guard, SQL escaped-quote highlighting, and `CSS.escape` in Table drawer navigation.
- **Settings, Modals & Concurrency**: Fixed `<KeepAlive>` dirty-state tracking and discard confirmation in Settings and Connection Wizard (including missing discard i18n keys), added stale-request sequence guards across Overview, Patrol, Field Standards, AI Requests, PII Triage, and CLI/MCP loading, and fixed VimViewer search cursor reset and `Esc` handling.
- **Patch Seam Fixes**: Fixed `tryCopyText` import in `CommandPalette.vue`, reactive `fieldErrors` reset in `ConnWizard.vue`, `tabToolStates.clear()` in `QueryPage.vue`, and restored `split.clientWidth > 0` fallback guards in `IssuesPage.vue` and `SemanticPage.vue`.

## [0.1.16] - 2026-12-24

### Changed
- **MCP 3-Step Guide & CLI Cheat Sheet**: Added initial 3-step MCP integration guide and copyable CLI commands in `SettingsConnections.vue` with bilingual copy.
- **Workbench UI Polish**: Refined layout and interaction details across `ConnWizard.vue`, `SettingsSheet.vue`, `SettingsAi.vue`, `SettingsNotify.vue`, Lineage, Query, SQL highlighting, resize handling, and `VimViewer.vue`.

## [0.1.15] - 2026-12-23

### Added
- **Git-Native Split Governance**: Added `dbcanon policy split` / `merge` CLI subcommands and Desktop UI workflow for conflict-free multi-file table governance.
- **Multi-Environment Federation Diff**: Added `diff_environments` (20th MCP tool) and collapsible Dev / Staging / Prod diff panel in Patrol with Markdown summary copy.
- **Industry Rulepack Presets**: Added `dw`, `finance`, `ecommerce`, and `pii` rulepack templates with `dbcanon policy init-rules` and one-click desktop generation.

### Changed
- **Frontend Code Splitting**: Enabled Vite `manualChunks` and async page loading, reducing the main JS bundle from `1,195.63 kB` to `404.36 kB` (`-66.2%`).
- **Packaging Parity**: Aligned `scripts/package-app.sh` with `clickhouse` driver support matching GitHub Actions releases.

## [0.1.14] - 2026-12-20

### Added
- **Native ClickHouse Read-Only Driver (`dbcanon-driver-clickhouse`)**: Pure-Rust HTTP `JSONCompact` transport with 3-layer read-only protection and `KILL QUERY` cancellation.
- **Multi-Database Wire-Protocol Support**: Unified presets and 13-scheme URL/IPv6 parsing covering MariaDB, TiDB, OceanBase, PolarDB, StarRocks, Amazon Redshift, CockroachDB, Greenplum, KingbaseES, openGauss, and ClickHouse.
- **L1-L4 Security Classification, Data Owner & PII Confirmation Workflow**: Atomic `governance.yaml` storage, three-state sensitive field review linked to AI export masking, and schema drift auditing.
- **Open Data Standards & CI Interoperability**: `dbcanon contract` exporter (ODCS v3.0.2 & dbt v2 `schema.yml`), `dbcanon gate` (SARIF 2.1.0, Markdown scorecard, GitHub annotations), `dbcanon policy`, and `dbcanon doctor`.
- **AI-Native MCP Governance Tools**: Added `lint_sql_governance`, `find_join_path`, and enriched `describe_table` with classification, owner, and masking policies.
