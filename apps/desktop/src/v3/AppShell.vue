<script setup lang="ts">
import { onBeforeUnmount, onMounted, watch } from "vue";
import TopBar from "./TopBar.vue";
import SideRail from "./SideRail.vue";
import StatusBar from "./StatusBar.vue";
import CommandPalette from "./CommandPalette.vue";
import SettingsSheet from "./SettingsSheet.vue";
import ExportSheet from "./ExportSheet.vue";
import ConnWizard from "./ConnWizard.vue";
import UpdateNotice from "./UpdateNotice.vue";
import AutoScan from "./AutoScan.vue";
import OverviewPage from "./OverviewPage.vue";
import TablePage from "./TablePage.vue";
import QueryPage from "./QueryPage.vue";
import IssuesPage from "./IssuesPage.vue";
import SemanticPage from "./SemanticPage.vue";
import LineagePage from "./LineagePage.vue";
import PatrolPage from "./PatrolPage.vue";
import {
  applyDocumentAttrs,
  applyPrefs,
  canGoBack,
  canGoForward,
  goBack,
  goForward,
  refreshConnections,
  resolvedTheme,
  state,
  loadAiConfig,
  loadOverview,
} from "./state";

function onKey(event: KeyboardEvent): void {
  const meta = event.ctrlKey || event.metaKey;
  if (event.key === "Escape") {
    if (state.cmdkOpen) state.cmdkOpen = false;
    else if (state.connOpen) state.connOpen = false;
    else if (state.exportOpen) state.exportOpen = false;
    else if (state.settingsOpen) state.settingsOpen = false;
    return;
  }
  if (meta && event.key.toLowerCase() === "k") {
    event.preventDefault();
    state.cmdkOpen = !state.cmdkOpen;
    return;
  }
  if (event.altKey && event.key === "ArrowLeft" && canGoBack.value) {
    event.preventDefault();
    goBack();
    return;
  }
  if (event.altKey && event.key === "ArrowRight" && canGoForward.value) {
    event.preventDefault();
    goForward();
  }
}

onMounted(async () => {
  applyDocumentAttrs();
  applyPrefs();
  window.addEventListener("keydown", onKey);
  await refreshConnections();
  void loadAiConfig();
  await loadOverview();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
});

watch(resolvedTheme, () => applyDocumentAttrs());
</script>

<template>
  <div class="app-shell">
    <div class="app-body">
      <SideRail />
      <div class="workspace-frame">
        <div class="workspace-sheet">
          <TopBar />
          <main class="main-scroll">
            <OverviewPage v-if="state.surface === 'overview'" />
            <TablePage v-else-if="state.surface === 'table'" />
            <QueryPage v-else-if="state.surface === 'query'" />
            <IssuesPage v-else-if="state.surface === 'issues'" />
            <SemanticPage v-else-if="state.surface === 'semantic'" />
            <LineagePage v-else-if="state.surface === 'lineage'" />
            <PatrolPage v-else />
          </main>
        </div>
      </div>
    </div>
    <StatusBar />
  </div>
  <CommandPalette v-if="state.cmdkOpen" />
  <SettingsSheet v-if="state.settingsOpen" />
  <ExportSheet v-if="state.exportOpen" />
  <ConnWizard v-if="state.connOpen" />
  <UpdateNotice />
  <AutoScan />
  <div v-if="state.toast" class="toast" role="status">
    <span>{{ state.toast }}</span>
  </div>
</template>
