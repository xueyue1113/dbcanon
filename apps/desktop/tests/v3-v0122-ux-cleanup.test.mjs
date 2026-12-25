import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

const __dirname = dirname(fileURLToPath(import.meta.url));
const srcRoot = resolve(__dirname, "../src");

const read = (rel) => readFileSync(resolve(srcRoot, rel), "utf8");

test("v0.1.22 overview collapses secondary insight cards by default and tightens module spacing", () => {
  const vue = read("v3/OverviewPage.vue");
  const css = read("styles/pages/overview.css");
  assert.match(vue, /const insightsOpen = ref\(false\);/);
  const summaryIdx = vue.indexOf('<section class="overview-summary">');
  const insightsIdx = vue.indexOf('class="ov-insights-panel"');
  const scorecardIdx = vue.indexOf('class="ov-scorecard"');
  assert.ok(summaryIdx > 0 && insightsIdx > summaryIdx, "secondary insights panel must render below overview-summary");
  assert.ok(scorecardIdx > insightsIdx, "scorecard must live inside collapsed ov-insights-panel");
  assert.match(css, /\.ov-page\s*\{[^}]*gap:\s*var\(--dc-s3\);/);
});

test("v0.1.22 issues toolbar stretches full width and moves shortcut strip into toggleable guide", () => {
  const vue = read("v3/IssuesPage.vue");
  const css = read("styles/pages/issues.css");
  assert.match(css, /\.issues-page \.triage-toolbar\s*\{[^}]*align-items:\s*stretch;/);
  assert.ok(vue.includes('class="triage-progress-inline"'));
  const guideIdx = vue.indexOf('<div v-if="facetGuideOpen" class="facet-guide">');
  const shortcutIdx = vue.indexOf('<div class="triage-shortcut-strip">');
  assert.ok(guideIdx > 0 && shortcutIdx > guideIdx, "shortcut strip must live inside facetGuideOpen");
});

test("v0.1.22 lineage card and global section-note prevent text overflow", () => {
  const lineageCss = read("styles/pages/lineage.css");
  const compCss = read("styles/components.css");
  const lineageI18n = read("v3/i18n/lineage.ts");
  assert.match(lineageCss, /\.lineage-card\s*\{[^}]*overflow:\s*hidden;/);
  assert.match(lineageCss, /\.lineage-card-head\s*>\s*div\s*\{[^}]*min-width:\s*0;/);
  assert.match(lineageCss, /\.lineage-card-head p\s*\{[^}]*overflow-wrap:\s*anywhere;/);
  assert.match(compCss, /\.section-note\s*\{[^}]*overflow-wrap:\s*anywhere;/);
  assert.ok(!lineageI18n.includes(".sql、.hql、.ddl、.dml"), "avoid unbroken dot-extension list that overflows narrow cards");
});

test("v0.1.22 AI workspace supports session archive, restore, delete, rename, and localized user role", () => {
  const api = read("v3/api/studio.ts");
  const vue = read("v3/AiWorkspacePage.vue");
  assert.ok(api.includes("export function archiveStudioSession"));
  assert.ok(api.includes("export function deleteStudioSession"));
  assert.ok(api.includes("export function renameStudioSession"));
  assert.ok(api.includes("export function clearStudioSessionMessages"));
  assert.ok(vue.includes("toggleArchiveSession"));
  assert.ok(vue.includes("requestDeleteSession"));
  assert.ok(vue.includes("startRenameSession"));
  assert.ok(vue.includes("clearActiveMessages"));
  assert.ok(!vue.includes('? "User" :'), "must not hardcode English User label in chat stream");
});

test("v0.1.22 storage modal uses plain localized labels, GovSwitch, and collapsed advanced security", () => {
  const vue = read("v3/StorageMountModal.vue");
  const i18n = read("v3/i18n/studio.ts");
  assert.ok(vue.includes("<GovSwitch"));
  assert.ok(!vue.includes('type="checkbox"'), "must use GovSwitch instead of raw checkboxes");
  assert.ok(vue.includes('<details class="storage-advanced">'));
  assert.ok(vue.includes("mountKindLabel(kind)"));
  assert.ok(vue.includes("kbKindLabel(kind)"));
  assert.ok(vue.includes('id === "mnt-local-default"'));
  const enStart = i18n.indexOf("export const EN_STUDIO");
  const enBlock = i18n.slice(enStart);
  assert.ok(!/[\u4e00-\u9fff]/.test(enBlock), "EN_STUDIO must contain zero CJK characters");
});

test("v0.1.22 UI craft uses grounded desktop buttons, AI starter prompts, and GovSwitch in config panels", () => {
  const compCss = read("styles/components.css");
  const aiVue = read("v3/AiWorkspacePage.vue");
  const exportVue = read("v3/ExportSheet.vue");
  const aiReqVue = read("v3/AiRequestsPanel.vue");
  assert.ok(!compCss.includes(".btn:hover:not(:disabled) {\n  transform: translateY(-1px)"), "desktop buttons must stay grounded on hover");
  assert.ok(aiVue.includes("studio-starter-grid") && aiVue.includes("studioComposerHint"));
  assert.ok(exportVue.includes("GovSwitch") && !exportVue.includes('studioBlocks.schema" type="checkbox"'));
  assert.ok(aiReqVue.includes("GovSwitch") && !aiReqVue.includes('applyNote" type="checkbox"'));
});

test("v0.1.22 full-workspace regression guards: zero bouncy hover jumps, compact rhythm, and GovSwitch in lineage modals", () => {
  const styleFiles = [
    "styles/components.css",
    "styles/conn-wizard.css",
    "styles/pages/semantic.css",
    "styles/pages/overview.css",
    "styles/pages/issues.css",
    "styles/pages/table.css",
    "styles/pages/query.css",
    "styles/pages/patrol.css",
    "styles/pages/settings.css",
    "styles/pages/lineage.css",
    "styles/pages/ai-studio.css",
  ];
  for (const rel of styleFiles) {
    const css = read(rel);
    assert.ok(!/transform:\s*translateY\(-[12]px\)/.test(css), `${rel} must not use bouncy translateY hover jumps`);
  }
  const shellCss = read("styles/shell.css");
  const tableCss = read("styles/pages/table.css");
  const queryCss = read("styles/pages/query.css");
  const lineageModals = read("v3/lineage/LineageModals.vue");
  assert.ok(shellCss.includes("padding: 14px 20px 24px;"));
  assert.match(tableCss, /\.table-page\s*\{[^}]*gap:\s*var\(--dc-s3\);/);
  assert.match(queryCss, /\.query-page\s*\{[^}]*gap:\s*var\(--dc-s3\);/);
  assert.ok(lineageModals.includes("GovSwitch") && !lineageModals.includes('type="checkbox"'));
});
