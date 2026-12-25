# DBCanon UI/UX Findings Log

## Loop 1–2 Findings
- `settings.css` contained legacy Apple-Blue/Linear-Purple dark-mode literals (`#5e6ad2`, `#0f1011`, `#0b0c0d`, `rgba(0,122,255,...)`) and an unscoped `.section-note` rule leaking into all other workspaces.
- `tokens.css` was missing `--triage-left-w` and `--semantic-left-w` referenced by `issues.css` and `semantic.css`.
- `components.css` duplicated scrollbar rules with raw `rgba(120,125,138,...)` and used low-contrast dark-mode semantic colors (`#1b6e3f`, `#b3261e`, `#1f6feb`).
- `state.ts` set `state.error` without any UI outlet on connection/inventory/scan/demo failures.
- `OverviewPage.vue` lacked an `overviewError` rendering branch (blank screen on error) and filtered-empty state.
- `PatrolPage.vue` used inconsistent numerator/denominator units for downstream impact filtering and wrote drawer errors to the page-level banner.

## Loop 3 Findings
- Static repo-wide scan uncovered 46 remaining bare `await copyText()` calls across 14 components (plus a duplicate wrapper in `CommandPalette.vue`), 6 remaining `URL.revokeObjectURL()` calls (3 synchronous), 8 unguarded `localStorage.setItem()` calls, and 7 legacy `#007aff`/`#5e6ad2` CSS fallbacks.
- `IssuesPage.vue` `.triage-group-head` was a clickable `<div>` lacking keyboard role/tabindex/Enter/Space handling.
- `.filter-pill` lacked `:active:not(:disabled)` and `:disabled` styling, and hover applied while disabled.

## Loop 4 Findings
- `base.css` `.dc-btn--danger` used hardcoded `color: #fff;` instead of `var(--dc-text-inverse)`.
- `overlay.css` `.drawer-sheet` used `--dc-r-lg` and `--dc-line-strong` while `.modal-sheet` used `--dc-r-xl` and `--dc-line`.
- `SettingsConnections.vue` assigned `t("exportCopy")` (button label) as an error message when clipboard copy failed, and used neutral `toast()` for error catches alongside `FieldStandardsPanel.vue`.
- Deep modal/listener/form check confirmed: `TablePage.vue:432` `JSON.parse` is inside `try/catch`; `QueryPage.vue` `cellPopover` already registers `registerDismissable`; `SettingsAi.vue:504` `alertdialog` is an inline banner; zero `<button>` inside `<form>` lacks `type="button"`; zero unmatched `window.addEventListener` calls exist.
