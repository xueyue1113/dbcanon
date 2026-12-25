# DBCanon UI/UX Verified Checks

Only checks actually executed and passed in this environment are listed under **Verified**. Runtime GUI, Tauri build, and browser checks are explicitly listed under **Unverified**.

## Verified (Automated Static, Architecture & Compile Checks)
- **No-Comments Guardrail** (`node tests/architecture/no-comments.test.mjs`): Passed — 409 code files checked, 0 comments found.
- **Core Invariants & i18n Parity** (`node tests/architecture/invariants-check.mjs`): Passed — 5 drivers, CSP, zero-OpenSSL, legacy naming, 100% ZH/EN parity, 0 raw `"PII"` in ZH UI.
- **Frontend Invariants** (`node tests/architecture/frontend-invariants.test.mjs`): Passed — 15 CSS files (`4/6 !important`), 145 Tauri commands, 9 i18n files.
- **CSS Guardrails** (`node scripts/check-css-guardrails.mjs`): Passed — 15 files, `4/4 !important`, 0 comments, 0 pure-black literals outside `tokens.css`.
- **Syntax/Parse Compilation** (`/opt/react-compiler/node_modules/.bin/esbuild`): Passed — all 48 modified files (10 CSS, 9 TS, 29 Vue SFC `<script>` blocks) parsed with 0 errors.
- **Zero-Remaining Static Scans**:
  - Bare `await copyText()` outside `clipboard.ts`: **0**
  - Legacy `#5e6ad2` / `#007aff` / `#0f1011` / `#0b0c0d` / old semantic `rgba(...)` outside `tokens.css`: **0**
  - Synchronous `URL.revokeObjectURL()` outside `clipboard.ts`: **0**
- **Clean-Clone Bidirectional Patch Apply**:
  - `dbcanon-v0.1.16-systemic-opt.patch` against `v0116-base`: `--check`, `apply`, `--reverse --check`, `--reverse` all passed.
  - `dbcanon-v0.1.16-polish-complete.patch` against `v0115-base`: `--check`, `apply`, `--reverse --check`, `--reverse` all passed.

## Unverified (Blocked by Sandbox Environment)
- `pnpm typecheck` / `pnpm build` (missing `apps/desktop/node_modules`)
- `cargo test` / Tauri desktop binary build (missing `cargo`)
- Real browser / Tauri GUI interactions across all 8 workspaces (mouse, keyboard, tabs, dialogs, search, filters, dropdowns, data details)
- Visual verification of Light Theme, Dark Theme, and responsive window resizing via screenshots
