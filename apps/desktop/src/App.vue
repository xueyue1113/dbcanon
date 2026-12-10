<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { workbench } from "./stores/workbench";
import type { RegistryRow } from "./data/registry";
import type { Concept, FieldMapping, Metric, Issue } from "./types";
import AppSidebar from "./components/layout/AppSidebar.vue";
import ModeBar from "./components/layout/ModeBar.vue";
import TodayTab from "./components/workbench/TodayTab.vue";
import GovernanceTab from "./components/workbench/GovernanceTab.vue";
import ConceptsTab from "./components/registry/ConceptsTab.vue";
import MappingsTab from "./components/registry/MappingsTab.vue";
import MetricsTab from "./components/registry/MetricsTab.vue";
import IssuesTab from "./components/registry/IssuesTab.vue";
import SettingsTab from "./components/settings/SettingsTab.vue";
import ExportTab from "./components/export/ExportTab.vue";
import ConnectionDialog from "./components/connection/ConnectionDialog.vue";
import EvidenceInspector from "./components/evidence/EvidenceInspector.vue";
import QueryWorkbench from "./components/query/QueryWorkbench.vue";
import AssetsTab from "./components/assets/AssetsTab.vue";
import AiPanel from "./components/ai/AiPanel.vue";
import CanonApp from "./components/canon/CanonApp.vue";
import { connectionTarget } from "./ipc";
import type { ConnectionSaveOutcome, ConnectionSavePayload } from "./stores/workbench";
import type { ActionableIssue } from "./lib/issues";

let stopTheme: (() => void) | undefined;
const verificationNotice = ref("");

const registryView = workbench.registryView;
const viewTerm = ref("");

function rowToConcept(row: RegistryRow): Concept {
  return {
    id: row.id ?? row.key ?? "",
    name: row.name ?? "",
    kind: row.kind ?? row.kind_text ?? "",
    entity: row.entity ?? null,
    definition: row.description ?? null,
    aliases: [],
    status: row.status ?? "",
    confidence: row.confidence ?? null,
  };
}

function rowToMapping(row: RegistryRow): FieldMapping {
  return {
    field: { table: row.table ?? "", column: row.column ?? "" },
    concept_id: row.concept_id ?? null,
    status: row.status ?? "",
    confidence: row.confidence ?? null,
    evidence: row.evidence ?? [],
    draft: row.draft ? { state: row.draft.state, comment: row.draft.comment } : null,
  } as FieldMapping;
}

function rowToMetric(row: RegistryRow): Metric {
  return {
    id: row.id ?? row.key ?? "",
    name: row.name ?? "",
    definition: row.description ?? null,
    expression: row.expression ?? "",
    sources: row.sources ?? [],
    status: row.status ?? "",
    confidence: row.confidence ?? null,
  };
}

function rowToIssue(row: RegistryRow): Issue {
  return {
    id: row.id ?? row.key ?? "",
    kind: row.kind_text ?? row.kind ?? "",
    severity: row.severity ?? row.sev ?? "",
    evidence: row.evidence ?? [],
    status: row.status ?? "",
    source: null,
  };
}

function viewRows(view: "concepts" | "mappings" | "metrics" | "issues"): RegistryRow[] {
  return registryView.stateFor(view).rows;
}

const viewConcepts = computed(() => viewRows("concepts").map(rowToConcept));
const viewMappings = computed(() => viewRows("mappings").map(rowToMapping));
const viewMetrics = computed(() => viewRows("metrics").map(rowToMetric));
const viewIssues = computed(() => viewRows("issues").map(rowToIssue));

function ensureViewPage(view: "concepts" | "mappings" | "metrics" | "issues"): void {
  const state = registryView.stateFor(view);
  if (!state.rows.length && !state.loading) void registryView.loadPage(view, 0, 50);
}

watch(
  () => workbench.activeTab.value,
  (tab) => {
    if (tab === "concepts") ensureViewPage("concepts");
    else if (tab === "mappings") ensureViewPage("mappings");
    else if (tab === "metrics") ensureViewPage("metrics");
    else if (tab === "issues") ensureViewPage("issues");
  },
  { immediate: true },
);

const tabCounts = computed(() => ({
  concepts: workbench.concepts.value.length,
  mappings: workbench.mappings.value.length,
  metrics: workbench.metrics.value.length,
  issues: workbench.issues.value.length,
}));


const selectedConceptId = computed(() =>
  workbench.selection.value?.type === "concept" ? workbench.selection.value.id : null,
);
const selectedMappingKey = computed(() => {
  const selection = workbench.selection.value;
  return selection?.type === "mapping" ? `${selection.table}.${selection.column}` : null;
});
const selectedMetricId = computed(() =>
  workbench.selection.value?.type === "metric" ? workbench.selection.value.id : null,
);
const selectedIssueId = computed(() =>
  workbench.selection.value?.type === "issue" ? workbench.selection.value.id : null,
);
const showAppInspector = computed(() => !["query", "overview", "triage"].includes(workbench.activeTab.value));
const isCanon = computed(() => ["dictionary", "ask"].includes(workbench.activeTab.value));
const busy = computed(() => workbench.busy.value !== null);
const globalSearch = ref("");
const RESOLVED_STATUS = ["Confirmed", "confirmed", "resolved", "Resolved", "ignored", "Ignored", "deferred"];
const pendingCount = computed(() => {
  const unconfirmed = workbench.mappings.value.filter((item) => item.status !== "Confirmed").length;
  const open = workbench.issues.value.filter((item) => !RESOLVED_STATUS.includes(item.status)).length;
  return unconfirmed + open;
});

function checkChanges(): void {
  void workbench.runScanChanges();
}

function resolveTodayIssue(payload: { id: string; choice: string }): void {
  void workbench.resolveIssue(payload.id, payload.choice, null);
}

function deferTodayIssue(id: string): void {
  workbench.toggleDefer("issue", id);
}

function openScanHistory(): void {
  workbench.setTab("overview");
  void workbench.runScanChanges();
}
const canExport = computed(() => workbench.isLive.value && workbench.form.project_root.trim().length > 0);
const connectionName = computed(() => {
  const profile = workbench.connectionProfiles.value.find((item) => item.id === workbench.activeConnectionId.value);
  return profile?.name ?? (workbench.form.project_root.trim() || "未命名连接");
});

function openConnectionDialog(profileId?: string): void {
  verificationNotice.value = "";
  workbench.openConnectionDialog(profileId);
}

async function saveConnection(payload: ConnectionSavePayload): Promise<ConnectionSaveOutcome> {
  return workbench.saveConnection(payload);
}

function navigate(tab: string): void {
  workbench.setTab(tab as Parameters<typeof workbench.setTab>[0]);
}

function viewIssueEvidence(issueId: string): void {
  workbench.select({ type: "issue", id: issueId });
  workbench.setTab("issues");
}

function verifyIssue(item: ActionableIssue): void {
  verificationNotice.value = "";
  const session = workbench.querySession;
  const tab = session.current.value;
  if (tab) session.setTarget(tab.id, workbench.form);
  if (item.sql) {
    if (tab) session.setSql(tab.id, item.sql);
    else session.newTab({ sql: item.sql, title: item.title, target: connectionTarget(workbench.form) });
  } else if (!tab) {
    session.newTab({ title: item.title, target: connectionTarget(workbench.form) });
  }
  workbench.setTab("query");
  session.setContextMode("evidence");
  verificationNotice.value = item.sqlUnavailableReason ?? "已预填可验证 SQL，请检查后执行。";
}

onMounted(() => {
  stopTheme = workbench.mount();
});

onUnmounted(() => {
  stopTheme?.();
});
</script>

<template>
  <CanonApp v-if="isCanon" :workbench="workbench" />
  <div v-else class="app-shell wb" :class="{ 'no-inspector': !showAppInspector }">
    <AppSidebar
      :profiles="workbench.connectionProfiles.value"
      :active-profile-id="workbench.activeConnectionId.value"
      :project-label="workbench.projectLabel.value"
      :active-tab="workbench.activeTab.value"
      :pending-count="pendingCount"
      :lang="workbench.lang.value"
      :version="workbench.versionLabel.value"
      @new-connection="openConnectionDialog()"
      @edit-connection="openConnectionDialog($event)"
      @activate-connection="workbench.activateConnection($event)"
      @duplicate-connection="workbench.duplicateConnection($event)"
      @remove-connection="workbench.removeConnection($event)"
      @open-connection-settings="openConnectionDialog()"
      @run-demo="workbench.runDemo()"
      @navigate="navigate($event)"
      @scan-history="openScanHistory()"
    />

    <main class="workspace-pane">
      <ModeBar
        :active="workbench.activeTab.value"
        :counts="tabCounts"
        :lang="workbench.lang.value"
        :connection-label="connectionName"
        :search="globalSearch"
        :status="workbench.statusText.value"
        :busy="busy"
        :can-load="workbench.form.project_root.trim().length > 0"
        :ai-open="workbench.aiPanelOpen.value"
        @select-tab="workbench.setTab($event)"
        @query="workbench.setTab('query')"
        @toggle-lang="workbench.toggleLang()"
        @update:search="globalSearch = $event"
        @load="workbench.runLoad()"
        @scan="workbench.runScan()"
        @demo="workbench.runDemo()"
        @toggle-ai="workbench.toggleAiPanel()"
      />

      <div v-if="workbench.error.value" class="error-banner" role="alert">
        <span>{{ workbench.error.value }}</span>
        <button type="button" class="btn link" @click="workbench.error.value = ''">关闭</button>
      </div>

      <div v-if="workbench.projectNotice.value" class="notice-banner" role="status">
        <span>{{ workbench.projectNotice.value }}</span>
        <span class="notice-actions">
          <button
            v-if="workbench.canRecover.value"
            type="button"
            class="btn primary"
            :disabled="busy"
            @click="workbench.regenerateAssets()"
          >一键重新生成</button>
          <button type="button" class="btn link" @click="workbench.projectNotice.value = ''">关闭</button>
        </span>
      </div>


      <div class="workarea" :class="{ compact: workbench.settings.value.density === 'compact', 'wb-flush': workbench.activeTab.value === 'overview' || workbench.activeTab.value === 'triage', 'wb-fill': workbench.activeTab.value === 'triage' }">
        <GovernanceTab
          v-if="workbench.activeTab.value === 'triage'"
          :workbench="workbench"
        />
        <TodayTab
          v-else-if="workbench.activeTab.value === 'overview'"
          :registry="workbench.registry.value"
          :snapshot="workbench.snapshot.value"
          :notes="workbench.notes.value"
          :busy="workbench.busy.value === 'scan' || workbench.busy.value === 'load'"
          :has-connection="workbench.form.project_root.trim().length > 0"
          :lang="workbench.lang.value"
          :search="globalSearch"
          :changes-result="workbench.changesResult.value"
          :is-deferred="workbench.isDeferred"
          @scan="workbench.runScan()"
          @open-connection="openConnectionDialog()"
          @view-evidence="viewIssueEvidence"
          @verify-issue="verifyIssue"
          @resolve-issue="resolveTodayIssue"
          @defer-issue="deferTodayIssue"
          @check-changes="checkChanges()"
          @continue="workbench.setTab('triage')"
        />
        <AssetsTab
          v-else-if="workbench.activeTab.value === 'assets'"
          :assets="workbench.assets"
          :has-project="workbench.form.project_root.trim().length > 0"
          :lang="workbench.lang.value"
          :busy="busy"
          @open-connection="openConnectionDialog()"
          @run-demo="workbench.runDemo()"
        />
        <ConceptsTab
          v-else-if="workbench.activeTab.value === 'concepts'"
          :concepts="viewConcepts"
          :filtered="viewConcepts"
          :total-override="registryView.stateFor('concepts').matched"
          :term="viewTerm"
          :selected-id="selectedConceptId"
          :show-confidence="workbench.settings.value.showConfidence"
          :busy="workbench.busy.value === 'scan' || workbench.busy.value === 'load'"
          @update:term="viewTerm = $event; registryView.setQuery($event)"
          :load-more="() => registryView.loadMore('concept')"
          @select="workbench.select({ type: 'concept', id: $event.id })"
        />
        <MappingsTab
          v-else-if="workbench.activeTab.value === 'mappings'"
          :mappings="viewMappings"
          :filtered="viewMappings"
          :total-override="registryView.stateFor('mappings').matched"
          :term="viewTerm"
          :selected-key="selectedMappingKey"
          :show-confidence="workbench.settings.value.showConfidence"
          :busy="workbench.busy.value === 'scan' || workbench.busy.value === 'load'"
          @update:term="viewTerm = $event; registryView.setQuery($event)"
          :load-more="() => registryView.loadMore('mapping')"
          @select="workbench.select({ type: 'mapping', table: $event.field.table, column: $event.field.column })"
        />
        <MetricsTab
          v-else-if="workbench.activeTab.value === 'metrics'"
          :metrics="viewMetrics"
          :filtered="viewMetrics"
          :total-override="registryView.stateFor('metrics').matched"
          :term="viewTerm"
          :selected-id="selectedMetricId"
          :show-confidence="workbench.settings.value.showConfidence"
          :busy="workbench.busy.value === 'scan' || workbench.busy.value === 'load'"
          @update:term="viewTerm = $event; registryView.setQuery($event)"
          :load-more="() => registryView.loadMore('metric')"
          @select="workbench.select({ type: 'metric', id: $event.id })"
        />
        <IssuesTab
          v-else-if="workbench.activeTab.value === 'issues'"
          :issues="viewIssues"
          :filtered="viewIssues"
          :total-override="registryView.stateFor('issues').matched"
          :term="viewTerm"
          :selected-id="selectedIssueId"
          :busy="workbench.busy.value === 'scan' || workbench.busy.value === 'load'"
          @update:term="viewTerm = $event; registryView.setQuery($event)"
          :load-more="() => registryView.loadMore('issue')"
          @select="workbench.select({ type: 'issue', id: $event.id })"
        />
        <SettingsTab
          v-else-if="workbench.activeTab.value === 'settings'"
          :settings="workbench.settings.value"
          :profiles="workbench.connectionProfiles.value"
          :active-profile-id="workbench.activeConnectionId.value"
          :project-root="workbench.form.project_root"
          :drivers="workbench.availableDrivers.value"
          :live="workbench.isLive.value"
          @update="workbench.updateSettings($event)"
          @reset="workbench.resetSettings()"
          @open-connections="openConnectionDialog()"
          @activate-connection="workbench.activateConnection($event)"
        />
        <ExportTab
          v-else-if="workbench.activeTab.value === 'export'"
          :result="workbench.exportResult.value"
          :can-export="canExport"
          :busy="workbench.busy.value === 'export'"
          @export="workbench.runExport()"
        />
        <QueryWorkbench
          v-else-if="workbench.activeTab.value === 'query'"
          :session="workbench.querySession"
          :project-root="workbench.form.project_root"
        >
          <template #query-notice>
            <div v-if="verificationNotice" class="query-notice" role="status">{{ verificationNotice }}</div>
          </template>
          <template #evidence>
            <EvidenceInspector
              :model="workbench.inspector.value"
              :concepts="workbench.concepts.value.map((item) => ({ id: item.id, name: item.name }))"
              :draft="workbench.confirmDraft.value"
              :confirm-target="workbench.confirmTarget.value"
              :busy="busy"
              :show-confidence="workbench.settings.value.showConfidence"
              @update:draft="workbench.confirmDraft.value = $event"
              @request-confirm="workbench.beginConfirm($event.table, $event.column, $event.conceptId)"
              @confirm="workbench.runConfirm()"
              @cancel="workbench.cancelConfirm()"
            />
          </template>
        </QueryWorkbench>
      </div>
    </main>

    <EvidenceInspector
      v-if="showAppInspector"
      :model="workbench.inspector.value"
      :concepts="workbench.concepts.value.map((item) => ({ id: item.id, name: item.name }))"
      :draft="workbench.confirmDraft.value"
      :confirm-target="workbench.confirmTarget.value"
      :busy="busy"
      :show-confidence="workbench.settings.value.showConfidence"
      @update:draft="workbench.confirmDraft.value = $event"
      @request-confirm="workbench.beginConfirm($event.table, $event.column, $event.conceptId)"
      @confirm="workbench.runConfirm()"
      @cancel="workbench.cancelConfirm()"
    />
  </div>

  <AiPanel :open="workbench.aiPanelOpen.value" @close="workbench.aiPanelOpen.value = false" />

  <ConnectionDialog
    :open="workbench.connectionDialogOpen.value"
    :profiles="workbench.connectionProfiles.value"
    :active-profile-id="workbench.activeConnectionId.value"
    :editing-id="workbench.connectionEditId.value"
    :busy="busy"
    :catalog="workbench.connectionCatalog.value"
    :on-save="saveConnection"
    :on-test="workbench.testConnection"
    @close="workbench.closeConnectionDialog()"
    @activate="workbench.activateConnection($event)"
    @duplicate="workbench.duplicateConnection($event)"
    @remove="workbench.removeConnection($event)"
  />
</template>