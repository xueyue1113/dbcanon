<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { workbench } from "./stores/workbench";
import { filterConcepts, filterIssues, filterMappings, filterMetrics } from "./lib/filter";
import AppToolbar from "./components/layout/AppToolbar.vue";
import AppSidebar from "./components/layout/AppSidebar.vue";
import ModeBar from "./components/layout/ModeBar.vue";
import OverviewTab from "./components/registry/OverviewTab.vue";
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
import SemanticWorkbench from "./components/registry/SemanticWorkbench.vue";
import { connectionTarget } from "./ipc";
import type { ConnectionSaveOutcome, ConnectionSavePayload } from "./stores/workbench";
import type { ActionableIssue } from "./lib/issues";

let stopTheme: (() => void) | undefined;
const verificationNotice = ref("");

const filteredConcepts = computed(() => filterConcepts(workbench.concepts.value, workbench.conceptFilter.value));
const filteredMappings = computed(() => filterMappings(workbench.mappings.value, workbench.mappingFilter.value));
const filteredMetrics = computed(() => filterMetrics(workbench.metrics.value, workbench.metricFilter.value));
const filteredIssues = computed(() => filterIssues(workbench.issues.value, workbench.issueFilter.value));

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
const showAppInspector = computed(() => workbench.activeTab.value !== "query");
const busy = computed(() => workbench.busy.value !== null);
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
  <div class="app-shell" :class="{ 'no-inspector': !showAppInspector }">
    <AppSidebar
      :profiles="workbench.connectionProfiles.value"
      :active-profile-id="workbench.activeConnectionId.value"
      :project-label="workbench.projectLabel.value"
      :query-active="workbench.activeTab.value === 'query'"
      :lang="workbench.lang.value"
      @new-connection="openConnectionDialog()"
      @edit-connection="openConnectionDialog($event)"
      @activate-connection="workbench.activateConnection($event)"
      @duplicate-connection="workbench.duplicateConnection($event)"
      @remove-connection="workbench.removeConnection($event)"
      @open-connection-settings="openConnectionDialog()"
      @run-demo="workbench.runDemo()"
      @query="workbench.setTab('query')"
    />

    <main class="workspace-pane">
      <ModeBar
        :active="workbench.activeTab.value"
        :counts="tabCounts"
        :lang="workbench.lang.value"
        @select-mode="workbench.setMode($event)"
        @select-tab="workbench.setTab($event)"
        @toggle-lang="workbench.toggleLang()"
      />
      <AppToolbar
        :title="workbench.t('toolbar.title')"
        :subtitle="connectionName"
        :status="workbench.statusText.value"
        :busy="busy"
        :can-load="workbench.form.project_root.trim().length > 0"
        :ai-open="workbench.aiPanelOpen.value"
        :lang="workbench.lang.value"
        @load="workbench.runLoad()"
        @scan="workbench.runScan()"
        @demo="workbench.runDemo()"
        @toggle-ai="workbench.toggleAiPanel()"
      />

      <div v-if="workbench.error.value" class="error-banner" role="alert">
        <span>{{ workbench.error.value }}</span>
        <button type="button" class="btn link" @click="workbench.error.value = ''">关闭</button>
      </div>


      <div class="workarea" :class="{ compact: workbench.settings.value.density === 'compact' }">
        <SemanticWorkbench
          v-if="workbench.activeTab.value === 'triage'"
          :workbench="workbench"
        />
        <OverviewTab
          v-else-if="workbench.activeTab.value === 'overview'"
          :registry="workbench.registry.value"
          :snapshot="workbench.snapshot.value"
          :notes="workbench.notes.value"
          :busy="workbench.busy.value === 'scan' || workbench.busy.value === 'load'"
          :has-connection="workbench.form.project_root.trim().length > 0"
          @scan="workbench.runScan()"
          @open-connection="openConnectionDialog()"
          @view-evidence="viewIssueEvidence"
          @verify-issue="verifyIssue"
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
          :concepts="workbench.concepts.value"
          :filtered="filteredConcepts"
          :term="workbench.conceptFilter.value"
          :selected-id="selectedConceptId"
          :show-confidence="workbench.settings.value.showConfidence"
          :busy="workbench.busy.value === 'scan' || workbench.busy.value === 'load'"
          @update:term="workbench.conceptFilter.value = $event"
          @select="workbench.select({ type: 'concept', id: $event.id })"
        />
        <MappingsTab
          v-else-if="workbench.activeTab.value === 'mappings'"
          :mappings="workbench.mappings.value"
          :filtered="filteredMappings"
          :term="workbench.mappingFilter.value"
          :selected-key="selectedMappingKey"
          :show-confidence="workbench.settings.value.showConfidence"
          :busy="workbench.busy.value === 'scan' || workbench.busy.value === 'load'"
          @update:term="workbench.mappingFilter.value = $event"
          @select="workbench.select({ type: 'mapping', table: $event.field.table, column: $event.field.column })"
        />
        <MetricsTab
          v-else-if="workbench.activeTab.value === 'metrics'"
          :metrics="workbench.metrics.value"
          :filtered="filteredMetrics"
          :term="workbench.metricFilter.value"
          :selected-id="selectedMetricId"
          :show-confidence="workbench.settings.value.showConfidence"
          :busy="workbench.busy.value === 'scan' || workbench.busy.value === 'load'"
          @update:term="workbench.metricFilter.value = $event"
          @select="workbench.select({ type: 'metric', id: $event.id })"
        />
        <IssuesTab
          v-else-if="workbench.activeTab.value === 'issues'"
          :issues="workbench.issues.value"
          :filtered="filteredIssues"
          :term="workbench.issueFilter.value"
          :selected-id="selectedIssueId"
          :busy="workbench.busy.value === 'scan' || workbench.busy.value === 'load'"
          @update:term="workbench.issueFilter.value = $event"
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
  </div>
</template>