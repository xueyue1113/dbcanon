import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

const __dirname = dirname(fileURLToPath(import.meta.url));
const srcRoot = resolve(__dirname, "../src");

const read = (rel) => readFileSync(resolve(srcRoot, rel), "utf8");

test("v0.1.22 polish wires AI Studio and Storage settings to real Tauri IPC without fake council/arena", () => {
  const aiVue = read("v3/AiWorkspacePage.vue");
  const studioApi = read("v3/api/studio.ts");
  const storageVue = read("v3/StorageMountModal.vue");
  assert.ok(studioApi.includes('invoke<AiStudioChatOutput>("ai_studio_chat"'));
  assert.ok(studioApi.includes('invoke<StudioStorageHealthPayload>("studio_storage_save"'));
  assert.ok(studioApi.includes('invoke<number>("studio_kb_sources_save"'));
  assert.ok(studioApi.includes('return "local-dir"'));
  assert.ok(studioApi.includes('return "external-rag"'));
  assert.ok(aiVue.includes("aiStudioChat("));
  assert.ok(aiVue.includes("studioKbSearch("));
  assert.ok(aiVue.includes('state.settingsSection = "ai"'));
  assert.ok(!aiVue.includes("councilEnabled"));
  assert.ok(!aiVue.includes("arenaEnabled"));
  assert.ok(!aiVue.includes("gmv_daily"));
  assert.ok(storageVue.includes("studioStorageHealth("));
  assert.ok(storageVue.includes("studioStorageSave("));
  assert.ok(storageVue.includes("studioKbSourcesSave("));
});

test("v0.1.22 polish streamlines ConnWizard, Overview prefill jump, and TablePage above-the-fold layout", () => {
  const connVue = read("v3/ConnWizard.vue");
  const ovVue = read("v3/OverviewPage.vue");
  const tableVue = read("v3/TablePage.vue");
  assert.ok(connVue.includes('invoke<string>("default_project_dir"'));
  assert.ok(ovVue.includes('jumpDictionary(\'prefill\')') || ovVue.includes('jumpDictionary("prefill")'));
  assert.ok(ovVue.includes('"prefill"'));
  const insightsIdx = ovVue.indexOf('class="ov-insights-panel"');
  const fourAxisIdx = ovVue.indexOf('class="ov-four-axis-strip"');
  assert.ok(insightsIdx > 0 && fourAxisIdx > insightsIdx, "redundant four-axis strip must live inside collapsed insights panel");
  assert.ok(tableVue.includes("const toolsBarOpen = ref(false)"));
  assert.ok(tableVue.includes("jumpNextMissing"));
  assert.ok(tableVue.includes("draftTableMissing"));
  assert.ok(!tableVue.includes("const codegenOpen = ref"));
});

test("v0.1.22 polish adds Query AI assist, real null-rate preset, honest export masking, Waiver revoke, and Patrol shadows", () => {
  const queryVue = read("v3/QueryPage.vue");
  const maskTs = read("v3/activeMask.ts");
  const issuesVue = read("v3/IssuesPage.vue");
  const patrolVue = read("v3/PatrolPage.vue");
  assert.ok(queryVue.includes("aiSqlAssist("));
  assert.ok(queryVue.includes("CASE WHEN"));
  assert.ok(queryVue.includes("exportCellText"));
  assert.ok(maskTs.includes("export function maskCellValue"));
  assert.ok(issuesVue.includes("activeWaiverRemove"));
  assert.ok(issuesVue.includes('type="date"'));
  assert.ok(issuesVue.includes("datalist"));
  assert.ok(patrolVue.includes("shadow_copies"));
  assert.ok(patrolVue.includes("openTable("));
});

test("v0.1.22 polish fixes Lineage one-click paste, repair flow, column picker, and unified Field Standards starter", () => {
  const srcPanel = read("v3/lineage/LineageSourcePanel.vue");
  const linPage = read("v3/LineagePage.vue");
  const detail = read("v3/lineage/LineageDetailDrawer.vue");
  const stdPanel = read("v3/FieldStandardsPanel.vue");
  assert.ok(srcPanel.includes("analyzePasted"));
  assert.ok(linPage.includes("saveRepairedGraph"));
  assert.ok(detail.includes("repairNeedSql"));
  assert.ok(stdPanel.includes("policyInitRules") && stdPanel.includes("initStandardsPack"));
});
