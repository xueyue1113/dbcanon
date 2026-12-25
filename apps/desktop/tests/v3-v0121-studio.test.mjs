import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const root = path.join(repoRoot, "apps/desktop/src/v3");

function readRel(rel) {
  return fs.readFileSync(path.join(root, rel), "utf8");
}

test("aiBus exports askAiWithContext and routes to ai surface", () => {
  const src = readRel("aiBus.ts");
  assert.match(src, /export function askAiWithContext\(/);
  assert.match(src, /export function consumePendingAiContext\(/);
  assert.match(src, /go\("ai"\)/);
});

test("studio api defines 5 personas, 6 slash commands, mention prefixes, and privacy redactor", () => {
  const src = readRel("api/studio.ts");
  for (const persona of ["architect", "analyst", "dpo", "dba", "reviewer"]) {
    assert.match(src, new RegExp(`id: "${persona}"`));
  }
  for (const cmd of [
    "/explain-table",
    "/trace-metric",
    "/draft-sql",
    "/audit-security",
    "/review-ddl",
    "/diagnose-diff",
  ]) {
    assert.ok(src.includes(`"${cmd}"`), `missing slash command ${cmd}`);
  }
  for (const prefix of ["table", "metric", "glossary", "domain", "lineage", "kb", "patrol", "snippet"]) {
    assert.ok(src.includes(`"${prefix}"`), `missing mention prefix ${prefix}`);
  }
  assert.match(src, /export function sanitizeOutboundText\(/);
  assert.match(src, /export function forkStudioSession\(/);
  assert.match(src, /export function exportSessionMarkdown\(/);
  assert.match(src, /export function buildCouncilPlan\(/);
  assert.match(src, /export function runArenaCompare\(/);
  assert.match(src, /invoke</);
  assert.match(src, /studio_tool_count/);
  assert.match(src, /studio_kb_search/);
});

test("studio sanitizeOutboundText logic redacts emails, phones, ids, and secrets", () => {
  const src = readRel("api/studio.ts");
  assert.ok(src.includes("[REDACTED_EMAIL]"));
  assert.ok(src.includes("[REDACTED_PHONE]"));
  assert.ok(src.includes("[REDACTED_ID]"));
  assert.ok(src.includes("[REDACTED_SECRET]"));
  assert.ok(src.includes("[REDACTED_CARD]"));
});

test("AI Studio is wired into state, AppShell, SideRail, TopBar, SettingsSheet, and i18n", () => {
  const stateSrc = readRel("state.ts");
  const appShellSrc = readRel("AppShell.vue");
  const sideRailSrc = readRel("SideRail.vue");
  const topBarSrc = readRel("TopBar.vue");
  const settingsSrc = readRel("SettingsSheet.vue");
  const i18nIndexSrc = readRel("i18n/index.ts");
  const studioPageSrc = readRel("AiWorkspacePage.vue");
  const storageModalSrc = readRel("StorageMountModal.vue");

  assert.match(stateSrc, /"ai"/);
  assert.match(appShellSrc, /AiWorkspacePage/);
  assert.match(appShellSrc, /state\.surface === 'ai'/);
  assert.match(appShellSrc, /event\.key === "9"/);
  assert.match(sideRailSrc, /go\('ai'\)/);
  assert.match(topBarSrc, /state\.surface === "ai"/);
  assert.match(settingsSrc, /StorageMountModal/);
  assert.match(settingsSrc, /"storage"/);
  assert.match(i18nIndexSrc, /ZH_STUDIO/);
  assert.match(i18nIndexSrc, /EN_STUDIO/);
  assert.ok(studioPageSrc.includes("studio-page"));
  assert.ok(storageModalSrc.includes("storage-panel"));
});

test("size budget manifest and script exist with valid JSON thresholds", () => {
  const budget = JSON.parse(fs.readFileSync(path.join(repoRoot, "size-budget.json"), "utf8"));
  assert.equal(typeof budget.jsMainChunkGzipKb, "number");
  assert.equal(typeof budget.cssTotalGzipKb, "number");
  assert.ok(fs.existsSync(path.join(repoRoot, "scripts/check-size-budget.mjs")));
});
