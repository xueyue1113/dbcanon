import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

const __dirname = dirname(fileURLToPath(import.meta.url));
const srcRoot = resolve(__dirname, "../src");

const read = (rel) => readFileSync(resolve(srcRoot, rel), "utf8");

test("v0.1.24 collapsed SideRail hides all tree controls and expanded tree clips horizontal overflow", () => {
  const shellCss = read("styles/shell.css");
  assert.ok(shellCss.includes(".app-body.rail-collapsed .tree-search-wrap"));
  assert.ok(shellCss.includes(".app-body.rail-collapsed .tree-layer-pills"));
  assert.ok(shellCss.includes(".app-body.rail-collapsed .tree-scroll"));
  assert.ok(shellCss.includes(".app-body.rail-collapsed .tree-section"));
  assert.ok(shellCss.includes(".app-body.rail-collapsed .tree-empty"));
  assert.match(shellCss, /\.tree-scroll\s*\{[^}]*overflow-x:\s*hidden;/);
});

test("v0.1.24 IssuesPage removes useless select-all bar, hides default checkboxes, and uses clean shadcn active row", () => {
  const issuesVue = read("v3/IssuesPage.vue");
  const issuesCss = read("styles/pages/issues.css");
  assert.ok(!issuesVue.includes("triage-batch-head"));
  assert.ok(!issuesVue.includes("selectAllVisibleGroups"));
  assert.ok(issuesVue.includes("const batchSelectMode = ref(false)"));
  assert.ok(issuesVue.includes('v-if="batchSelectMode"'));
  assert.ok(!issuesCss.includes("inset 3px 0 0 var(--dc-danger)"));
  assert.ok(!issuesCss.includes("inset 3px 0 0 var(--dc-accent)"));
  assert.ok(!issuesCss.includes("border-left: 3px solid var(--dc-danger)"));
});

test("v0.1.24 OverviewPage removes stacked vertical margins between summary, posture, and layer modules", () => {
  const overviewCss = read("styles/pages/overview.css");
  assert.match(overviewCss, /\.ov-posture-card\s*\{[^}]*margin:\s*0;/);
  assert.ok(!/\.ov-posture-card\s*\{[^}]*margin-top:\s*14px/.test(overviewCss));
  assert.match(overviewCss, /\.ov-page\s*\{[^}]*gap:\s*var\(--dc-s3\);/);
});

test("v0.1.24 toolbar consolidates settings, theme toggle, and shortcuts solely in bottom-left SideRail footer", () => {
  const topBar = read("v3/TopBar.vue");
  const sideRail = read("v3/SideRail.vue");
  const statusBar = read("v3/StatusBar.vue");
  assert.ok(!topBar.includes("shortcutsOpen"));
  assert.ok(!topBar.includes("toggleTheme"));
  assert.ok(!topBar.includes("settingsOpen"));
  assert.ok(sideRail.includes("settingsOpen = true"));
  assert.ok(sideRail.includes("toggleTheme()"));
  assert.ok(sideRail.includes("shortcutsOpen = true"));
  assert.ok(!statusBar.includes("shortcutsOpen"));
});

test("v0.1.24 AI Studio stays lightweight with collapsible sessions and context panels defaulted closed", () => {
  const aiVue = read("v3/AiWorkspacePage.vue");
  assert.ok(aiVue.includes("const sessionsOpen = ref(false)"));
  assert.ok(aiVue.includes("const contextOpen = ref(false)"));
});

test("v0.1.25 fixes SideRail tree row squishing/overlap and eliminates remaining redundant page controls", () => {
  const shellCss = read("styles/shell.css");
  const ovVue = read("v3/OverviewPage.vue");
  const queryVue = read("v3/QueryPage.vue");
  const statusBar = read("v3/StatusBar.vue");
  const semVue = read("v3/SemanticPage.vue");
  assert.match(shellCss, /\.tree-scroll\s*>\s*\*\s*\{[^}]*flex-shrink:\s*0;/);
  assert.match(shellCss, /\.tree-item-row:hover\s+\.tree-badges/);
  assert.ok(ovVue.includes("const tableBatchMode = ref(false)"));
  assert.ok(queryVue.includes("const aiBarOpen = ref(false)"));
  assert.ok(!statusBar.includes("cmdkOpen"));
  assert.ok(!semVue.includes("semanticRowMenuVerifySchema"));
});
