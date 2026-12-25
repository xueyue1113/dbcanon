# dbcanon v0.1.23

Apple iOS / macOS Sequoia Material & Motion Craft, Real End-to-End Backend Wiring, and Full-Workspace UX Simplification.

## Highlights

### 1. Apple iOS / macOS Sequoia Material & Fluid Motion
- **Translucent Vibrancy & Layered Surfaces**: Refined light (`#F5F5F7`) and dark (`#0B0D12`) palettes with frosted translucent SideRail & TopBar, layered squircle cards (`7px` / `10px` / `14px` / `18px`), specular hairline highlights, and grounded desktop controls (`active: scale(0.985)`, zero bouncy hover jumps).
- **Fluid Navigation & State Preservation**: Added `<KeepAlive>` with connection-scoped keys across heavy workspaces (switching tabs preserves scroll, filters, and SQL drafts; switching connections resets cleanly), Apple spring transitions (`140ms–200ms`, `prefers-reduced-motion` compliant), and an iOS-style sliding pill thumb on `SegmentedTabs`.
- **Lean Main Bundle**: Lazy-loaded `OverviewPage` and removed the duplicate `TopBar` connection dropdown (single canonical switcher in `SideRail`), dropping main JS gzip from `143.36 KB` to `~116 KB`.

### 2. Real End-to-End Backend Wiring (Zero Frontend Mocks)
- **Real AI Studio (`ai_studio_chat`)**: Connected AI Studio to the configured LLM provider with outbound privacy redaction, real catalog schema grounding, local knowledge-base search (`studio_kb_search`), real table/KB citations, and 1-click Read-Only SQL handoff. Removed hardcoded mock `Council` / `Arena` toggles and dummy `@mention` candidates.
- **Real Storage & KB Persistence (`studio_storage_save`, `studio_kb_sources_save`)**: Persisted mounts to `.dbcanon/storage.yaml` and KB sources to `.dbcanon/knowledge-sources.yaml`, wired live `studio_storage_health` checks, and clearly labeled remote CLI/YAML mounts.
- **Real AI SQL Assist (`ai_sql_assist`)**: Added inline AI SQL generation and 1-click "Fix with AI" directly inside `QueryPage`.
- **Zero-Friction Connection Workspace (`default_project_dir`)**: Automatically provisions a default local governance workspace directory for new connections in `ConnWizard`.
- **Complete Waiver Lifecycle (`active_waiver_remove`)**: Added native date picker, rule/target autocomplete, and 1-click waiver revocation in `IssuesPage`.

### 3. Progressive Disclosure & Everyday Usability Across All Workspaces
- **Export Sheet**: Top-level 3-card Quick Scenarios (`Team Documentation`, `AI Knowledge Base`, `Governance Weekly Report`) with collapsible Advanced / Standards / MCP-CLI panels and a direct jump to full AI Studio.
- **Semantic Audit**: Compact `Quick Value Audit` default card (advanced scope/sampling/tuning collapsed until needed), 1-click link to Glossary & Standards, and clean per-row `Confirm / Ignore + ⋯` menus.
- **Table Detail**: Collapsed secondary modeling bars so the Columns table sits above the fold, unified 5-language Entity Codegen, and added inline `Next Missing` + `AI Draft Missing` documentation actions.
- **Query Workbench**: Fixed `presetNullRate` to generate real per-column `CASE WHEN col IS NULL` SQL, enforced honest masking across CSV/Markdown/JSON exports and inspectors, moved low-frequency result tools into `⋯ Tools`, and added a quick `History & Saved` drawer in the editor header.
- **Lineage Workbench**: One-click `Analyze Pasted SQL`, unified mutually-exclusive canvas inspector (`Path | Bookmarks | Topology | Taint | External AI Prompt`), top-positioned Column Lineage picker, and saved-graph AI repair recovery.
- **Issues, Patrol & Standards**: Checked-item batch confirm in `IssuesPage`, clickable shadow-copy tables and saved-connection selector for multi-env drift in `PatrolPage`, and 1-click unified Standards + Policy starter in `FieldStandardsPanel`.
- **Browser Visual QA Polish**: Merged duplicate accent color rows in General settings, fixed `<select>` vertical text alignment, aligned `API Key` row in AI settings, localized AI Studio execution plan steps & fixed 3-column responsive layout, and left-aligned the connection-string paste bar.
