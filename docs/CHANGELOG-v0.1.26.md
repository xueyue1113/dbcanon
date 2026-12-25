# dbcanon v0.1.26

Out-of-the-Box Auto View/Routine Lineage, 60fps Large-Warehouse Virtualization, Table Business Note Editing & Unified Query/Patrol Workflows.

## Highlights

### 1. Out-of-the-Box Auto Lineage from Scanned Views & Routines
- **New Backend Commands (`lineage_catalog_sql_count`, `lineage_auto_from_catalog`)**: Automatically reads view and routine SQL definitions already captured in your scanned snapshot, wraps bare `SELECT` view bodies into valid `CREATE VIEW` DDL, and builds an interactive lineage graph in 1 click — zero manual `.sql` uploads required to get started.
- **Direct `table.column` Lineage Search**: Type `table.column` or a column name right in the canvas search box to jump straight to the table node, open its detail drawer, and auto-focus that column's upstream/downstream formula and blast radius.

### 2. 60fps Large-Warehouse Smoothness (600–5,000+ Tables & Large Result Sets)
- **Zero-Dependency Virtual List (`useVirtualList.ts`)**:
  - **SideRail Table Tree**: Lifted the `200`-table truncation cap to `5,000`, virtualized the flattened table tree (`28px` rows), and added `150ms` debounced search so 600+ table warehouses scroll and filter at a steady 60fps.
  - **Query Result Grid**: Virtualized result rows (`32px` rows, `minVirtualizeCount = 80`) so 500–5,000 row query outputs scroll effortlessly in WebView2.
  - **Debounced Search**: Added `150ms` debounced search on `OverviewPage` table list and `TablePage` column list.

### 3. Everyday Workflow Completions & Unified Controls
- **Table Detail (`TablePage.vue`, `table_note_save`)**: Added inline **Table Business Note** editing persisted to `.dbcanon/annotations`, plus **`← Prev / Next →` (`Alt+↑` / `Alt+↓`)** rapid column review right inside the column drawer without closing/reopening.
- **Read-Only Query (`QueryPage.vue`, `saved_sql_rename`, `saved_sql_delete`)**: Removed the duplicate bottom `.query-history-grid` (consolidated in the top `History & Saved` drawer), added inline **Rename & Delete** for saved SQL with strict path-confinement validation, added numeric-aware column sorting, and added drag-to-resize result column widths (double-click to reset).
- **Patrol (`PatrolPage.vue`)**: Merged the two separate run-comparison UIs into one unified **Compare Runs** panel showing both KPI deltas and text diff together, and tucked raw `archive_dir` filesystem paths into clean tooltips.
- **Unified shadcn Checkboxes & Switches**: Replaced all remaining raw OS checkboxes across `OverviewPage`, `PiiTriageDrawer`, `FieldStandardsPanel`, `LineagePage`, and `SemanticPage` with shadcn checkboxes or `<GovSwitch>`.
