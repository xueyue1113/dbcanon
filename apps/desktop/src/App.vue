<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { workbench } from "./stores/workbench";
import CanonApp from "./components/canon/CanonApp.vue";
import AiPanel from "./components/ai/AiPanel.vue";
import ConnectionDialog from "./components/connection/ConnectionDialog.vue";
import type { ConnectionSaveOutcome, ConnectionSavePayload } from "./stores/workbench";

let stopTheme: (() => void) | undefined;
const busy = computed(() => workbench.busy.value !== null);

async function saveConnection(payload: ConnectionSavePayload): Promise<ConnectionSaveOutcome> {
  return workbench.saveConnection(payload);
}

onMounted(() => {
  stopTheme = workbench.mount();
});

onUnmounted(() => {
  stopTheme?.();
});
</script>

<template>
  <CanonApp :workbench="workbench" />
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
