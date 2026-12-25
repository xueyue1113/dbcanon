# DBCanon UI/UX Long Loop Progress

- **Current Loop**: Loop 4 Completed (Ready for Local GUI / Toolchain Loop 5)
- **Baseline**: `v0116-base` (`2d357cd`) / `v0115-base` (`7b1ce23`)
- **Active Branch State**: Clean incremental diff on `v0116-base` (exported as `dbcanon-v0.1.16-systemic-opt.patch` and combined `dbcanon-v0.1.16-polish-complete.patch`)

## Completed Loops
- **Loop 1 (Full Scan)**: Scanned all 8 workspaces, shell/overlays, public components, and all 15 CSS files.
- **Loop 2 (Design System & Core P0/P1 Fixes)**: Fixed UX-01 through UX-15 and UX-17 (undefined CSS vars, global `.section-note` leak, dark-mode legacy hex leaks, `state.error` surfacing, `OverviewPage` error/reset, `TablePage` lineage gate, `IssuesPage` `confirmBusy`, `PiiTriageDrawer` `useModal`, `SemanticPage`互斥分支, `LineagePage` reset/race/busy, `PatrolPage` counts/race/busy, `QueryPage` scope reset/`MAX_TABS`, `ExportSheet` reset/refreshSeq, overlay fixes).
- **Loop 3 (Repo-wide Consistency Sweep)**: Fixed UX-16 & UX-18 (`copyText()` 46 sites → 0, sync `URL.revokeObjectURL()` → 0, unguarded `localStorage.setItem()` → 0, legacy Apple-Blue/Linear-Purple CSS literals → 0, `.filter-pill` 5-state styles, `IssuesPage` keyboard group headers, `PatrolPage` `planError`).
- **Loop 4 (Uninspected Panels & Deep Audit)**: Fixed UX-19 (`SettingsConnections` `copyFailed` bug + error toast tone, `FieldStandardsPanel` error toast tone, `base.css` `.dc-btn--danger` token, `overlay.css` `.drawer-sheet` radius/border, `PatrolPage` `openDetail` error toast). Verified zero remaining unguarded `JSON.parse`, zero missing `type="button"` inside `<form>`, zero unmatched `window.addEventListener`, zero empty `@click`, and confirmed `QueryPage` `cellPopover` already registers `registerDismissable`.

## In Progress / Remaining
- **Loop 5 (Local Environment Required)**: UX-21 — run `pnpm typecheck && pnpm build`, `cargo test`, and real browser/Tauri GUI walkthrough across light/dark themes and responsive widths.
- **Deferred P3**: UX-20 — consolidate historical `.btn`/`.btn-primary`/`.modal-sheet` CSS blocks once visual screenshot regression is available.

## Blockers
- Sandbox lacks `cargo`, `apps/desktop/node_modules`, and a desktop GUI / headless browser with the running Tauri app. All visual/runtime assertions are explicitly recorded as **unverified** in `VERIFIED.md`.
