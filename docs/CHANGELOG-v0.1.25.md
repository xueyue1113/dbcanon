# dbcanon v0.1.25

Deep CSS Diet (-3,074 Lines / -76.4 KB), SideRail Row-Squishing & Hover-Overlap Fix, and Full-App Redundant Control Removal.

## Highlights

- **Fixed SideRail Table List Crushing & Hover Overlap**: Added `.tree-scroll > * { flex-shrink: 0; }` and locked `28px` row height on `.tree-item-row`, `.tree-item`, and `.domain-group-btn` so long recent/domain lists never collapse vertically or clip table names; cleanly hid `.tree-badges` on row hover/focus so quick action buttons never collide with coverage dots.
- **Massive CSS Diet & Conflict Elimination**: Audited all 16 stylesheets and removed **3,074 lines (-76.4 KB raw)** of verified dead legacy classes and **230+ duplicate selector blocks** across `base.css`, `components.css`, `shell.css`, `conn-wizard.css`, `overlay.css`, and all 9 page stylesheets — eliminating every remaining 3px colored left stripe (`semantic.css`, `query.css`, `lineage.css`, `table.css`, `settings.css`) and neon pill border clash.
- **Removed Redundant Buttons & Clutter Across All Pages**:
  - `OverviewPage`: Gated raw table-inventory checkboxes & `Select All` behind an opt-in `tableBatchMode` toggle (default `false`).
  - `SemanticPage`: Removed duplicate `Open Table` action inside row `⋯` menus and duplicate primary `Run` button in `.semantic-run-bar`.
  - `QueryPage`: Removed duplicate header `New Tab` button (kept inline `+` tab button) and made `.query-ai-bar` collapsible (`AI SQL` toggle, auto-opens on `Fix with AI`).
  - `LineagePage`: Removed duplicate `External AI Prompt` in `More ⋯` menu and duplicate `Save` button in unsaved banner.
  - `TablePage`, `PatrolPage`, `ExportSheet`, `ConnWizard`, `SettingsSheet`, `StatusBar`: Removed duplicate Codegen trigger, duplicate `<ErrorBanner>`, duplicate `Open AI Studio` button, duplicate Step-2 `Back` button, duplicate `Ctrl+K` button in `StatusBar`, and unified all legacy `.btn-teal` buttons to `.btn-primary`.
