import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const desktopRoot = path.resolve(here, "..");
const repoRoot = path.resolve(desktopRoot, "..", "..");

function readRepo(rel) {
  return fs.readFileSync(path.join(repoRoot, rel), "utf8");
}

test("v0.1.29 core lineage strips csv:: prefixes and retargets schedule suffixes to catalog", () => {
  const builder = readRepo("crates/dbcanon-core/src/lineage/builder.rs");
  const parseSql = readRepo("crates/dbcanon-core/src/lineage/parse_sql.rs");
  const scale = readRepo("crates/dbcanon-core/src/lineage/scale.rs");
  assert.match(builder, /pub fn extract_container_task_name/);
  assert.match(parseSql, /container_task/);
  assert.match(scale, /retarget_nodes_to_catalog/);
});

test("v0.1.29 desktop lineage AI removes hidden lineage_enabled gate and expands CSV inputs", () => {
  const aiRepair = readRepo("crates/dbcanon-desktop/src/lineage/ai_repair.rs");
  const analyze = readRepo("crates/dbcanon-desktop/src/lineage/analyze.rs");
  assert.match(aiRepair, /ensure_ai_configured/);
  assert.match(aiRepair, /expand_input_files/);
  assert.match(aiRepair, /select_ai_files/);
  assert.doesNotMatch(aiRepair, /if !stored\.lineage_enabled/);
  assert.match(analyze, /verify_graph_against_catalog/);
  assert.match(analyze, /use_ai:\s*input\.use_ai/);
});

test("v0.1.29 AI Studio supports Enter send, 120s deadline, bilingual grounding, and cross-page wiring", () => {
  const aiRs = readRepo("crates/dbcanon-desktop/src/ai.rs");
  const studio = readRepo("apps/desktop/src/v3/AiWorkspacePage.vue");
  const table = readRepo("apps/desktop/src/v3/TablePage.vue");
  const lineage = readRepo("apps/desktop/src/v3/LineagePage.vue");
  const issues = readRepo("apps/desktop/src/v3/IssuesPage.vue");
  const query = readRepo("apps/desktop/src/v3/QueryPage.vue");
  assert.match(aiRs, /STUDIO_CHAT_DEADLINE_SECS:\s*u64\s*=\s*120/);
  assert.match(aiRs, /build_lineage_workspace_context/);
  assert.match(aiRs, /build_governance_issues_context/);
  assert.match(studio, /onComposerKeydown/);
  assert.match(studio, /loadAiConfig/);
  assert.doesNotMatch(studio, /btn-teal/);
  assert.match(table, /askAiWithContext/);
  assert.match(lineage, /askAiWithContext/);
  assert.match(issues, /askAiWithContext/);
  assert.match(query, /askAiWithContext/);
});

test("v0.1.29 Settings provides beginner CLI install guide and 6 Agent MCP examples including WorkBuddy and Antigravity", () => {
  const agentRs = readRepo("crates/dbcanon-desktop/src/agent.rs");
  const settingsConn = readRepo("apps/desktop/src/v3/settings/SettingsConnections.vue");
  assert.match(agentRs, /WorkBuddy/);
  assert.match(agentRs, /workbuddy/);
  assert.match(agentRs, /antigravity/);
  assert.match(settingsConn, /WorkBuddy/);
  assert.match(settingsConn, /Codex/);
  assert.match(settingsConn, /Claude/);
  assert.match(settingsConn, /Antigravity/);
  assert.match(settingsConn, /dbcanon-x86_64-pc-windows-msvc\.zip/);
  assert.doesNotMatch(settingsConn, /btn-teal/);
});

test("v0.1.30 AI-first lineage normalization cleans custom formats and returns structured tasks", () => {
  const aiLineage = readRepo("crates/dbcanon-ai/src/lineage.rs");
  const desktopAiRepair = readRepo("crates/dbcanon-desktop/src/lineage/ai_repair.rs");
  const desktopAnalyze = readRepo("crates/dbcanon-desktop/src/lineage/analyze.rs");
  const sourcePanel = readRepo("apps/desktop/src/v3/lineage/LineageSourcePanel.vue");
  const lineagePage = readRepo("apps/desktop/src/v3/LineagePage.vue");
  assert.match(aiLineage, /pub async fn normalize_lineage_with_ai/);
  assert.match(aiLineage, /LINEAGE_NORMALIZE_PROMPT_VERSION/);
  assert.match(desktopAiRepair, /analyze_ai_first/);
  assert.match(desktopAiRepair, /build_graph_from_normalized_tasks/);
  assert.match(desktopAnalyze, /input\.use_ai && input\.ai_first/);
  assert.match(sourcePanel, /customFormatHint/);
  assert.match(lineagePage, /normalizedTasks/);
  assert.match(lineagePage, /copyNormalizedJson/);
});

test("v0.1.31 lineage batch progress events and project-saved cleaning rules are wired end-to-end", () => {
  const libRs = readRepo("crates/dbcanon-desktop/src/lib.rs");
  const modRs = readRepo("crates/dbcanon-desktop/src/lineage/mod.rs");
  const storeRs = readRepo("crates/dbcanon-desktop/src/lineage/store.rs");
  const workbench = readRepo("apps/desktop/src/v3/lineage/useLineageWorkbench.ts");
  const sourcePanel = readRepo("apps/desktop/src/v3/lineage/LineageSourcePanel.vue");
  const lineagePage = readRepo("apps/desktop/src/v3/LineagePage.vue");
  assert.match(libRs, /lineage_cleaning_rules_get/);
  assert.match(libRs, /lineage_cleaning_rules_save/);
  assert.match(modRs, /lineage:progress/);
  assert.match(storeRs, /lineage-cleaning-rules\.json/);
  assert.match(workbench, /lineage:progress/);
  assert.match(workbench, /lineageCleaningRulesGet/);
  assert.match(workbench, /lineageCleaningRulesSave/);
  assert.match(sourcePanel, /savedCleaningRules/);
  assert.match(sourcePanel, /analyzeProgress/);
  assert.match(lineagePage, /analyzeProgress/);
});

test("v0.1.32 bundles CLI sidecar and supports lockstep MCP auto-upgrade + 1-click PATH registration", () => {
  const agentRs = readRepo("crates/dbcanon-desktop/src/agent.rs");
  const libRs = readRepo("crates/dbcanon-desktop/src/lib.rs");
  const sidecarConf = readRepo("crates/dbcanon-desktop/tauri.sidecar.conf.json");
  const stageScript = readRepo("scripts/stage-cli-sidecar.mjs");
  const packageSh = readRepo("scripts/package-app.sh");
  const releaseYml = readRepo(".github/workflows/release.yml");
  const releaseMacYml = readRepo(".github/workflows/release-macos.yml");
  const settingsConn = readRepo("apps/desktop/src/v3/settings/SettingsConnections.vue");
  assert.match(agentRs, /bundled_cli_path/);
  assert.match(agentRs, /sync_bundled_cli_if_needed/);
  assert.match(agentRs, /agent_install_cli_path/);
  assert.match(agentRs, /cli_source/);
  assert.match(agentRs, /cli_in_path/);
  assert.match(libRs, /agent_install_cli_path/);
  assert.match(libRs, /sync_bundled_cli_if_needed/);
  assert.match(sidecarConf, /externalBin/);
  assert.match(sidecarConf, /binaries\/dbcanon/);
  assert.match(stageScript, /dbcanon-cli/);
  assert.match(packageSh, /stage-cli-sidecar\.mjs/);
  assert.match(releaseYml, /stage-cli-sidecar\.mjs/);
  assert.match(releaseMacYml, /crates\/dbcanon-desktop\/binaries\/dbcanon-/);
  assert.match(releaseMacYml, /tauri\.sidecar\.conf\.json/);
  assert.match(settingsConn, /agentInstallCliPath/);
  assert.match(settingsConn, /isBundledCli/);
  assert.match(settingsConn, /随版本自动升级/);
});

test("v0.1.33 supercharges MCP/CLI desktop asset access and wires cross-page reactivity & decluttered UI", () => {
  const mcpContext = readRepo("crates/dbcanon-cli/src/mcp/context.rs");
  const mcpProtocol = readRepo("crates/dbcanon-cli/src/mcp/protocol.rs");
  const mcpAssets = readRepo("crates/dbcanon-cli/src/mcp/asset_tools.rs");
  const mcpResources = readRepo("crates/dbcanon-cli/src/mcp/resources.rs");
  const semanticPage = readRepo("apps/desktop/src/v3/SemanticPage.vue");
  const overviewPage = readRepo("apps/desktop/src/v3/OverviewPage.vue");
  const issuesPage = readRepo("apps/desktop/src/v3/IssuesPage.vue");
  const stateTs = readRepo("apps/desktop/src/v3/state.ts");
  assert.match(mcpContext, /refresh_if_changed/);
  assert.match(mcpContext, /table_notes/);
  assert.match(mcpProtocol, /resources\/list/);
  assert.match(mcpProtocol, /prompts\/list/);
  assert.match(mcpAssets, /get_project_assets/);
  assert.match(mcpAssets, /assemble_task_context/);
  assert.match(mcpAssets, /list_saved_sql/);
  assert.match(mcpAssets, /get_patrol_history/);
  assert.match(mcpAssets, /get_semantic_audit/);
  assert.match(mcpAssets, /list_governance_waivers/);
  assert.match(mcpAssets, /get_masking_view_sql/);
  assert.match(mcpResources, /dbcanon:\/\/project\/assets/);
  assert.match(semanticPage, /askAiAboutSemantic/);
  assert.match(overviewPage, /routeGateCheck/);
  assert.match(issuesPage, /syncExcludedTables\.value\.size/);
  assert.match(stateTs, /export function bumpAiRequests/);
});
