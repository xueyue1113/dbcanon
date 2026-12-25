import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

const __dirname = dirname(fileURLToPath(import.meta.url));
const srcRoot = resolve(__dirname, "../src");

const read = (rel) => readFileSync(resolve(srcRoot, rel), "utf8");

test("v0.1.26 virtualizes large SideRail tree (5000 cap) and QueryPage result rows at 60fps", () => {
  const virt = read("v3/composables/useVirtualList.ts");
  const rail = read("v3/SideRail.vue");
  const query = read("v3/QueryPage.vue");
  assert.ok(virt.includes("export function useVirtualList"));
  assert.ok(rail.includes("useVirtualList("));
  assert.ok(rail.includes("MAX_ITEMS = 5000"));
  assert.ok(query.includes("useVirtualList("));
  assert.ok(query.includes("query-col-resize-handle"));
  assert.ok(query.includes("savedSqlRename"));
  assert.ok(query.includes("savedSqlDelete"));
  assert.ok(!query.includes('class="query-history-grid"'));
});

test("v0.1.26 wires auto view/routine lineage extraction and table.column search", () => {
  const api = read("v3/api/lineage.ts");
  const wb = read("v3/lineage/useLineageWorkbench.ts");
  const page = read("v3/LineagePage.vue");
  const srcPanel = read("v3/lineage/LineageSourcePanel.vue");
  assert.ok(api.includes('"lineage_catalog_sql_count"'));
  assert.ok(api.includes('"lineage_auto_from_catalog"'));
  assert.ok(wb.includes("runAutoCatalogLineage"));
  assert.ok(page.includes("lineageAutoExtractBtn"));
  assert.ok(page.includes("columnSearchMatches"));
  assert.ok(page.includes("<GovSwitch"));
  assert.ok(!page.includes('class="lineage-info-checkbox"'));
  assert.ok(srcPanel.includes("autoExtractCatalog"));
});

test("v0.1.26 adds TablePage table-note editing, Prev/Next column review, and unifies PatrolPage compare", () => {
  const catApi = read("v3/api/catalog.ts");
  const tableVue = read("v3/TablePage.vue");
  const patrolVue = read("v3/PatrolPage.vue");
  assert.ok(catApi.includes('"table_note_save"'));
  assert.ok(tableVue.includes("tableNoteSave("));
  assert.ok(tableVue.includes("drawerPrevCol"));
  assert.ok(tableVue.includes("drawerNextCol"));
  assert.ok(tableVue.includes("ArrowUp") && tableVue.includes("ArrowDown"));
  assert.ok(!patrolVue.includes("compareRunsOpen"));
});

test("v0.1.26 replaces remaining raw OS checkboxes with shadcn checkboxes or GovSwitch", () => {
  const ov = read("v3/OverviewPage.vue");
  const pii = read("v3/PiiTriageDrawer.vue");
  const fsPanel = read("v3/FieldStandardsPanel.vue");
  const sem = read("v3/SemanticPage.vue");
  assert.ok(ov.includes("triage-item-check"));
  assert.ok(pii.includes("triage-item-check"));
  assert.ok(fsPanel.includes("<GovSwitch"));
  assert.ok(sem.includes("triage-item-check"));
});
