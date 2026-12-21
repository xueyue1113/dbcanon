import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import "./support/ts-loader.mjs";
import { englishLeaks, hasKey, translate } from "../src/v3/i18n.ts";
import { formatStamp } from "../src/v3/time.ts";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const css = readFileSync(path.join(root, "src", "styles", "app.css"), "utf8");

function block(selector) {
  const start = css.indexOf(selector + " {");
  assert.ok(start >= 0, "missing CSS block: " + selector);
  const end = css.indexOf("}", start);
  return css.slice(start, end + 1);
}

test("sidebar no longer clips the connection dropdown menu", () => {
  const rail = block(".rail");
  assert.ok(rail.includes("overflow: visible"));
  assert.ok(rail.includes("z-index"));
  const menu = block(".conn-menu");
  assert.ok(menu.includes("z-index"));
  assert.ok(menu.includes("min-width:"));
  const sideRail = readFileSync(path.join(root, "src", "v3", "SideRail.vue"), "utf8");
  assert.ok(sideRail.includes('class="conn-menu-item conn-menu-create"'));
});

test("modal dialogs share padded bodies and right-aligned footers", () => {
  const foot = block(".modal-foot");
  assert.ok(foot.includes("justify-content: flex-end"));
  assert.ok(block(".modal-close").includes("width:"));
  const issues = readFileSync(path.join(root, "src", "v3", "IssuesPage.vue"), "utf8");
  assert.ok(issues.includes('class="modal-sheet batch-sheet"'));
  assert.ok(issues.includes('<div class="modal-body">'));
  assert.ok(issues.includes('<div class="modal-foot">'));
  assert.ok(issues.includes('class="batch-progress-track"'));
});
test("readonly query page renders a code-editor card with line numbers and result card", () => {
  const query = readFileSync(path.join(root, "src", "v3", "QueryPage.vue"), "utf8");
  assert.ok(query.includes('class="sql-editor-card"'));
  assert.ok(query.includes('class="sql-gutter"'));
  assert.ok(query.includes('class="sql-editor-input"'));
  assert.ok(query.includes('class="sql-editor-foot"'));
  assert.ok(query.includes('class="query-result-card"'));
  assert.ok(query.includes('@keydown="onEditorKeydown"'));
  const shell = readFileSync(path.join(root, "tests", "v3-shell.test.mjs"), "utf8");
  assert.ok(shell.includes("只读校验"));
});
test("readonly query page renders a code-editor card with line numbers and result card", () => {
  const query = readFileSync(path.join(root, "src", "v3", "QueryPage.vue"), "utf8");
  assert.ok(query.includes('class="sql-editor-card"'));
  assert.ok(query.includes('class="sql-gutter"'));
  assert.ok(query.includes('class="sql-editor-input"'));
  assert.ok(query.includes('class="sql-editor-foot"'));
  assert.ok(query.includes('class="query-result-card"'));
  assert.ok(query.includes('@keydown="onEditorKeydown"'));
  const shell = readFileSync(path.join(root, "tests", "v3-shell.test.mjs"), "utf8");
  assert.ok(shell.includes("只读校验"));
});

test("interface copy uses task language for statuses and workload", () => {
  assert.equal(translate("zh", "statusConflict"), "有注释待确认");
  assert.equal(translate("zh", "statusPrefill"), "有注释待确认");
  assert.equal(translate("zh", "statusNone"), "缺注释");
  assert.equal(translate("en", "statusPrefill"), "Commented, to confirm");
  const line = translate("zh", "workloadLine", 17, 41);
  assert.equal(line, "有注释待确认 17 组 · 缺注释 41 组");
  assert.equal(line.includes("一键采纳"), false);
  assert.deepEqual(englishLeaks(), []);
  for (const key of ["summaryScope", "summaryDescribed", "listSep", "workloadHintShort"]) {
    assert.ok(hasKey(key), "missing key: " + key);
  }
});

test("overview drops the five-column KPI row and repeated readonly pill", () => {
  const overview = readFileSync(path.join(root, "src", "v3", "OverviewPage.vue"), "utf8");
  assert.ok(overview.includes('class="overview-summary"'));
  assert.ok(overview.includes("<SegmentedTabs"));
  assert.equal(overview.includes("workbenchContinue"), false);
  assert.equal(overview.includes("editorial-ledger"), false);
  assert.equal(overview.includes("workbench-kicker"), false);
  assert.equal(overview.includes("emptyPaste"), false);
  assert.equal(overview.includes("table.kind.toUpperCase()"), false);
  const topBar = readFileSync(path.join(root, "src", "v3", "TopBar.vue"), "utf8");
  assert.equal(topBar.includes("readonly-pill"), false);
});

test("timestamps render as short local dates instead of raw ISO strings", () => {
  const zh = formatStamp("2026-12-11T09:31:00Z", "zh");
  assert.match(zh, /^\d{2}-\d{2} \d{2}:\d{2}$/);
  const en = formatStamp("2026-12-11T09:31:00Z", "en");
  assert.match(en, /^[A-Z][a-z]{2} \d{1,2}, \d{2}:\d{2}$/);
  assert.equal(formatStamp("", "zh"), "");
});

test("design tokens define a compact type scale and desktop radii", () => {
  for (const size of ["--fs-xs: 11px;", "--fs-sm: 12px;", "--fs-base: 13px;", "--fs-md: 14px;", "--fs-xl: 22px;"]) {
    assert.ok(css.includes(size), "missing type scale step: " + size);
  }
  for (const radius of ["--r-sm: 4px;", "--r-md: 6px;", "--r-lg: 8px;", "--r-sheet: 12px;", "--r-pill: 999px;"]) {
    assert.ok(css.includes(radius), "missing radius step: " + radius);
  }
  for (const layer of ["--z-base: 1;", "--z-sticky: 20;", "--z-pop: 40;", "--z-drawer: 60;", "--z-modal: 80;", "--z-toast: 100;"]) {
    assert.ok(css.includes(layer), "missing z-index step: " + layer);
  }
  assert.ok(css.includes("--dur-fast: 120ms;"));
  assert.ok(css.includes("--dur-panel: 160ms;"));
  assert.ok(css.includes("--ink-3: #66635B;"));
  assert.ok(css.includes("--ink-3: #949188;"));
  assert.ok(css.includes("--focus-ring:"));
  assert.equal(css.includes("backdrop-filter: blur(3px)"), false);
});