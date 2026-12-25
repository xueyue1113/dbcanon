# dbcanon v0.1.27

Modular Vue Component Decomposition, Zero Rust Compiler Warnings & Non-Blocking macOS Release Pipeline.

## Highlights

### 1. Safe Decomposition of 4 Monolithic Workspaces (-1,884 Lines Extracted into 9 Focused Components)
- **`TablePage.vue` (`-1,101` lines)**: Extracted `table/TableDiagramModals.vue` (DDL preview, schema compare & migration DDL, ER diagram), `table/TableLineageSection.vue` (ego lineage & downstream impact), and `table/TableProbeCard.vue` (quality probe plan & report).
- **`QueryPage.vue` (`-386` lines)**: Extracted `query/QueryVisualBuilder.vue` (visual SQL builder) and `query/QueryInspectDrawer.vue` (row inspector drawer & cell popover).
- **`IssuesPage.vue` (`-199` lines)**: Extracted `issues/IssuesRemediationView.vue` (remediation & resolved ledgers) and `issues/IssuesClusterView.vue` (similar missing-comment clusters).
- **`SemanticPage.vue` (`-198` lines)**: Extracted `semantic/SemanticTuningPanel.vue` (presets & advanced tuning) and `semantic/SemanticExportBar.vue` (drift summary & result export bar).

### 2. Zero Rust Compiler Warnings Across All 21 Crates
- Removed unused `dbcanon-types` dependencies from `crates/dbcanon-kb/Cargo.toml` and `crates/dbcanon-storage/Cargo.toml`, and moved `tokio` in `dbcanon-storage` to `[dev-dependencies]`.
- Added `#[cfg_attr(not(feature = "ai"), allow(dead_code))]` on `AiStudioHistoryMsg` in `crates/dbcanon-desktop/src/ai.rs` so default (non-`ai`) desktop builds compile with zero warnings.

### 3. Non-Blocking macOS Release Pipeline
- Split macOS CLI (`aarch64-apple-darwin`, `x86_64-apple-darwin`) and macOS Desktop (`app,dmg`) into a dedicated `.github/workflows/release-macos.yml` workflow that appends macOS assets to the existing tag Release.
- Kept `.github/workflows/release.yml` strictly on `ubuntu-latest` and `windows-latest` so hosted macOS runner queue cancellations never mark the main Release workflow red.
