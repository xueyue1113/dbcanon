<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { useModal } from "./useModal";
import { activeConnection, go, openTable, overview, runDemo, runScan, state, t, toast } from "./state";

const MAX_TABLES = 8;

const query = ref("");
const input = ref<HTMLInputElement | null>(null);
const sheet = ref<HTMLElement | null>(null);
const activeIndex = ref(0);
const pending = ref("");
const confirmCancel = ref<HTMLButtonElement | null>(null);

const modal = useModal({
  open: computed(() => state.cmdkOpen),
  container: sheet,
  onClose: () => {
    state.cmdkOpen = false;
  },
});

interface Action {
  key: string;
  confirm?: boolean;
  run: () => void;
}

interface Row {
  id: string;
  kind: "table" | "action";
  value: string;
}

async function runScanAction(): Promise<void> {
  if (!activeConnection.value) {
    toast(t("emptyTitle"));
    return;
  }
  await runScan();
}

const actions: Action[] = [
  { key: "actionScan", run: () => void runScanAction() },
  { key: "actionExport", run: () => (state.exportOpen = true) },
  { key: "actionSettings", run: () => (state.settingsOpen = true) },
  { key: "actionDemo", confirm: true, run: () => void runDemo() },
  { key: "actionNewConn", run: () => ((state.connEditId = ""), (state.connOpen = true)) },
  { key: "actionQuery", run: () => go("query") },
];

const needle = computed(() => query.value.trim().toLowerCase());

const matchedTables = computed(() => {
  const list = overview.value?.tables ?? [];
  const value = needle.value;
  return list.filter(
    (table) => !value || `${table.name} ${table.schema} ${table.comment ?? ""}`.toLowerCase().includes(value),
  );
});

const tables = computed(() => matchedTables.value.slice(0, MAX_TABLES));

const tableHidden = computed(() => matchedTables.value.length - tables.value.length);

const filteredActions = computed(
  () => actions.filter((action) => !needle.value || t(action.key).toLowerCase().includes(needle.value)),
);

const rows = computed<Row[]>(() => {
  const list: Row[] = tables.value.map((table, index) => ({
    id: `cmdk-row-${index}`,
    kind: "table",
    value: table.name,
  }));
  filteredActions.value.forEach((action, index) => {
    list.push({ id: `cmdk-row-${tables.value.length + index}`, kind: "action", value: action.key });
  });
  return list;
});

const activeRow = computed<Row | null>(() => rows.value[activeIndex.value] ?? null);

watch(query, () => {
  activeIndex.value = 0;
  pending.value = "";
});

watch(
  () => rows.value.length,
  (total) => {
    if (activeIndex.value >= total) activeIndex.value = Math.max(0, total - 1);
  },
);

watch(activeIndex, () => {
  void nextTick(() => {
    const row = activeRow.value;
    if (!row) return;
    document.getElementById(row.id)?.scrollIntoView?.({ block: "nearest" });
  });
});

function close(): void {
  state.cmdkOpen = false;
}

function move(delta: number): void {
  const total = rows.value.length;
  if (total === 0) return;
  activeIndex.value = (activeIndex.value + delta + total) % total;
}

function pickTable(name: string): void {
  close();
  void openTable(name);
}

function pickAction(action: Action): void {
  if (action.confirm) {
    pending.value = action.key;
    void focusConfirmCancel();
    return;
  }
  close();
  action.run();
}

function runRow(row: Row): void {
  if (row.kind === "table") {
    pickTable(row.value);
    return;
  }
  const action = filteredActions.value.find((item) => item.key === row.value);
  if (action) pickAction(action);
}

async function focusConfirmCancel(): Promise<void> {
  await nextTick();
  confirmCancel.value?.focus();
}

function cancelPending(): void {
  pending.value = "";
  void nextTick(() => input.value?.focus());
}

function confirmPending(): void {
  const action = actions.find((item) => item.key === pending.value);
  pending.value = "";
  if (!action) return;
  close();
  action.run();
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === "ArrowDown") {
    event.preventDefault();
    move(1);
    return;
  }
  if (event.key === "ArrowUp") {
    event.preventDefault();
    move(-1);
    return;
  }
  if (event.key !== "Enter") return;
  event.preventDefault();
  if (pending.value) {
    confirmPending();
    return;
  }
  const row = activeRow.value;
  if (row) runRow(row);
}
</script>

<template>
  <div class="backdrop cmdk-scope" @click.self="modal.closeFromOverlay()">
    <div ref="sheet" class="modal-sheet cmdk-sheet" role="dialog" aria-modal="true" :aria-label="t('cmdkTitle')">
      <div class="cmdk-input-wrap">
        <Icon name="search" :size="14" />
        <input
          ref="input"
          v-model="query"
          class="cmdk-input"
          type="text"
          role="combobox"
          aria-autocomplete="list"
          aria-controls="cmdk-listbox"
          :aria-expanded="rows.length > 0"
          :aria-activedescendant="activeRow ? activeRow.id : undefined"
          :placeholder="t('cmdkTitle')"
          :aria-label="t('cmdkTitle')"
          @keydown="onKeydown"
        />
        <span class="kbd">Esc</span>
      </div>
      <div v-if="pending" class="cmdk-confirm">
        <span>{{ t("cmdkDemoConfirm") }}</span>
        <div class="cmdk-confirm-actions">
          <button ref="confirmCancel" class="btn btn-sm" @click="cancelPending()">{{ t("cancel") }}</button>
          <button class="btn btn-sm btn-primary" @click="confirmPending()">{{ t("cmdkConfirm") }}</button>
        </div>
      </div>
      <div id="cmdk-listbox" class="cmdk-results" role="listbox" :aria-label="t('cmdkTitle')">
        <template v-if="tables.length">
          <div class="cmdk-group-label">{{ t("cmdkTables") }}</div>
          <button
            v-for="(table, index) in tables"
            :id="`cmdk-row-${index}`"
            :key="table.name"
            class="cmdk-item"
            :class="{ active: activeIndex === index }"
            role="option"
            :aria-selected="activeIndex === index"
            @mouseenter="activeIndex = index"
            @click="pickTable(table.name)"
          >
            <span class="mono">{{ table.schema }}.{{ table.name }}</span>
            <span class="badge mono">{{ table.kind.toUpperCase() }}</span>
          </button>
          <div v-if="tableHidden > 0" class="cmdk-note">{{ t("cmdkMore", tableHidden) }}</div>
        </template>
        <template v-if="filteredActions.length">
          <div class="cmdk-group-label">{{ t("cmdkActions") }}</div>
          <button
            v-for="(action, index) in filteredActions"
            :id="`cmdk-row-${tables.length + index}`"
            :key="action.key"
            class="cmdk-item"
            :class="{ active: activeIndex === tables.length + index }"
            role="option"
            :aria-selected="activeIndex === tables.length + index"
            @mouseenter="activeIndex = tables.length + index"
            @click="pickAction(action)"
          >
            <span>{{ t(action.key) }}</span>
          </button>
        </template>
        <div v-if="!tables.length && !filteredActions.length" class="cmdk-empty">{{ t("cmdkEmpty") }}</div>
      </div>
    </div>
  </div>
</template>
