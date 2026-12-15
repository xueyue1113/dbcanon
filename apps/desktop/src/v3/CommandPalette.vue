<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import Icon from "./Icon.vue";
import { go, openTable, overview, runDemo, state, t } from "./state";

const query = ref("");
const input = ref<HTMLInputElement | null>(null);

const tables = computed(() => {
  const needle = query.value.trim().toLowerCase();
  const list = overview.value?.tables ?? [];
  return list
    .filter((table) => !needle || `${table.name} ${table.schema} ${table.comment ?? ""}`.toLowerCase().includes(needle))
    .slice(0, 8);
});

interface Action {
  key: string;
  run: () => void;
}

const actions: Action[] = [
  { key: "actionScan", run: () => go("overview") },
  { key: "actionExport", run: () => (state.exportOpen = true) },
  { key: "actionSettings", run: () => (state.settingsOpen = true) },
  { key: "actionDemo", run: () => void runDemo() },
  { key: "actionNewConn", run: () => ((state.connEditId = ""), (state.connOpen = true)) },
  { key: "actionQuery", run: () => go("query") },
];

const filteredActions = computed(() => {
  const needle = query.value.trim().toLowerCase();
  return actions.filter((action) => !needle || t(action.key).toLowerCase().includes(needle));
});

function close(): void {
  state.cmdkOpen = false;
}

function pickTable(name: string): void {
  close();
  void openTable(name);
}

function pickAction(action: Action): void {
  close();
  action.run();
}

onMounted(() => input.value?.focus());
</script>

<template>
  <div class="backdrop" @click.self="close">
    <div class="modal-sheet cmdk-sheet" role="dialog" aria-modal="true" :aria-label="t('cmdkTitle')">
      <div class="cmdk-input-wrap">
        <Icon name="search" :size="14" />
        <input
          ref="input"
          v-model="query"
          class="cmdk-input"
          type="text"
          :placeholder="t('cmdkTitle')"
          :aria-label="t('cmdkTitle')"
          @keydown.esc="close"
        />
        <span class="kbd">Esc</span>
      </div>
      <div class="cmdk-results">
        <div class="section-note" style="padding: 8px 12px">{{ t("cmdkTables") }}</div>
        <button v-for="table in tables" :key="table.name" class="cmdk-item" @click="pickTable(table.name)">
          <span class="mono">{{ table.schema }}.{{ table.name }}</span>
          <span class="badge mono">{{ table.kind.toUpperCase() }}</span>
        </button>
        <div class="section-note" style="padding: 8px 12px">{{ t("cmdkActions") }}</div>
        <button v-for="action in filteredActions" :key="action.key" class="cmdk-item" @click="pickAction(action)">
          <span>{{ t(action.key) }}</span>
        </button>
        <div v-if="!tables.length && !filteredActions.length" class="section-note" style="padding: 14px">{{ t("cmdkEmpty") }}</div>
      </div>
    </div>
  </div>
</template>
