<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import { tauriQueryBackend } from "../api/query-backend";
import { validateSql } from "../ipc";
import type { ConnectionTarget, QueryOutcome, QueryHistoryListResult, SavedSqlEntry, TruncationReason } from "../types";
import { activeConnection, prefs, projectRoot, state, t, toast } from "./state";
import { pendingSql } from "./queryBus";

interface Tab {
  id: string;
  title: string;
  sql: string;
  outcome: QueryOutcome | null;
  running: boolean;
  executionId: string;
}

let counter = 1;

function newTab(sql = "select 1"): Tab {
  return { id: `tab-${counter++}`, title: `query-${counter}`, sql, outcome: null, running: false, executionId: "" };
}

const tabs = ref<Tab[]>([newTab()]);
const activeId = ref(tabs.value[0].id);
const limit = ref(prefs.defaultLimit);
const timeout = ref(prefs.defaultTimeout);
const history = ref<QueryHistoryListResult | null>(null);
const saved = ref<SavedSqlEntry[]>([]);
const error = ref("");

const active = computed(() => tabs.value.find((tab) => tab.id === activeId.value) ?? tabs.value[0]);

const validation = computed(() => validateSql(active.value?.sql ?? ""));

const presets = computed(() => {
  const table = state.table || "orders";
  return [
    { key: "presetTableStat", sql: `select * from ${table} limit 50` },
    { key: "presetNullRate", sql: `select count(*) as total from ${table}` },
    { key: "presetRecentRows", sql: `select * from ${table} order by 1 desc limit 50` },
  ];
});

function target(): ConnectionTarget {
  const connection = activeConnection.value;
  if (!connection) return { db_type: "sqlite", connection_name: "", connection_id: null, database: null, sqlite_path: null, host: null, port: null, username: null };
  return {
    db_type: connection.type_key,
    connection_name: connection.name,
    connection_id: connection.id,
    database: connection.database ?? null,
    sqlite_path: connection.sqlite_path ?? null,
    host: connection.host ?? null,
    port: connection.port ?? null,
    username: connection.username ?? null,
  };
}

async function run(): Promise<void> {
  const tab = active.value;
  if (!tab || !validation.value.ok || tab.running) return;
  if (!activeConnection.value) {
    error.value = t("emptyTitle");
    return;
  }
  tab.running = true;
  error.value = "";
  tab.executionId = `exec-${Date.now()}`;
  try {
    tab.outcome = await tauriQueryBackend.execute({
      execution_id: tab.executionId,
      target: target(),
      sql: tab.sql,
      limits: { max_rows: limit.value, timeout_seconds: timeout.value, max_result_bytes: 1048576 },
      source: "adhoc",
      project_root: projectRoot.value || null,
      sql_file: null,
    });
    if (tab.outcome.status !== "succeeded" && tab.outcome.error) error.value = tab.outcome.error.message;
    await loadHistory();
  } catch (reason) {
    error.value = String(reason);
  } finally {
    tab.running = false;
  }
}

async function cancel(): Promise<void> {
  const tab = active.value;
  if (!tab || !tab.executionId) return;
  await tauriQueryBackend.cancel(tab.executionId);
}

async function loadHistory(): Promise<void> {
  try {
    const result = await tauriQueryBackend.history(30);
    history.value = result && Array.isArray(result.entries) ? result : null;
  } catch {
    history.value = null;
  }
}

async function loadSaved(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    const list = await tauriQueryBackend.savedList(root);
    saved.value = Array.isArray(list) ? list : [];
  } catch {
    saved.value = [];
  }
}

async function saveSql(): Promise<void> {
  const root = projectRoot.value;
  const tab = active.value;
  if (!root || !tab) return;
  try {
    await tauriQueryBackend.savedSave(root, target(), tab.sql, false, null);
    await loadSaved();
    toast(t("savedToast"));
  } catch (reason) {
    error.value = String(reason);
  }
}

async function openSaved(path: string): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const entry = await tauriQueryBackend.savedOpen(root, path);
  addTab(entry.title, entry.sql);
}

function addTab(title = "", sql = "select 1"): void {
  if (tabs.value.length >= 6) return;
  const tab = newTab(sql);
  tab.title = title || tab.title;
  tabs.value.push(tab);
  activeId.value = tab.id;
}

function closeTab(id: string): void {
  if (tabs.value.length === 1) return;
  tabs.value = tabs.value.filter((tab) => tab.id !== id);
  if (activeId.value === id) activeId.value = tabs.value[0].id;
}

function resultView() {
  return active.value?.outcome?.result ?? null;
}

function cell(value: unknown): string {
  if (value === null || value === undefined) return "—";
  if (typeof value === "object") {
    const tagged = value as { kind?: string; value?: unknown };
    if (tagged.kind === "null") return "—";
    if (tagged.kind) return String(tagged.value);
  }
  return String(value);
}

function markdown(): string {
  const result = resultView();
  if (!result) return "";
  const head = `| ${result.columns.map((column) => column.name).join(" | ")} |`;
  const sep = `| ${result.columns.map(() => "---").join(" | ")} |`;
  const body = result.rows.map((row) => `| ${row.map((value) => cell(value)).join(" | ")} |`);
  return [head, sep, ...body].join("\n");
}

async function copyMarkdown(): Promise<void> {
  await copyText(markdown());
  toast(t("toastCopied"));
}

function downloadCsv(): void {
  const result = resultView();
  if (!result) return;
  const lines = [result.columns.map((column) => column.name).join(",")];
  for (const row of result.rows) {
    lines.push(row.map((value) => `"${cell(value).replace(/"/g, '""')}"`).join(","));
  }
  const blob = new Blob([lines.join("\n")], { type: "text/csv" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = "query-result.csv";
  link.click();
  URL.revokeObjectURL(url);
}

function truncationLabel(reason: TruncationReason | null | undefined): string {
  if (!reason) return "";
  return typeof reason === "string" ? reason : JSON.stringify(reason);
}

watch(pendingSql, (value) => {
  if (value) {
    active.value.sql = value;
    pendingSql.value = null;
  }
});

onMounted(() => {
  if (pendingSql.value) {
    active.value.sql = pendingSql.value;
    pendingSql.value = null;
  }
  void loadHistory();
  void loadSaved();
});
</script>

<template>
  <div class="canvas-container fluid-wide">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("queryTitle") }}</h1>
        <p class="page-subtitle">{{ t("queryDesc") }}</p>
      </div>
      <div class="title-actions">
        <button class="btn btn-sm" @click="addTab()">{{ t("newTab") }}</button>
      </div>
    </div>

    <div class="query-workspace">
      <div class="query-toolbar">
        <div class="seg-tabs" style="padding: 2px; flex-wrap: wrap; max-width: 60%">
          <button
            v-for="tab in tabs"
            :key="tab.id"
            class="seg-tab"
            :class="{ active: tab.id === activeId }"
            style="padding: 4px 9px; font-size: 11.5px"
            @click="activeId = tab.id"
          >
            <span class="mono">{{ tab.title }}</span>
            <span v-if="tabs.length > 1" style="margin-left: 6px" @click.stop="closeTab(tab.id)">×</span>
          </button>
        </div>
        <div style="display: flex; align-items: center; gap: 8px">
          <label class="section-note">{{ t("rowLimit") }} <input v-model.number="limit" class="input" type="number" style="width: 72px" /></label>
          <label class="section-note">{{ t("timeoutSeconds") }} <input v-model.number="timeout" class="input" type="number" style="width: 64px" /></label>
          <button class="btn btn-sm" :disabled="!validation.ok || active.running" @click="run()">
            <Icon name="play" :size="13" />
            <span>{{ t("runQuery") }}</span>
          </button>
          <button v-if="active.running" class="btn btn-sm" @click="cancel()">{{ t("cancelQuery") }}</button>
        </div>
      </div>

      <div style="display: flex; gap: 6px; flex-wrap: wrap; margin-bottom: 8px">
        <span class="section-note">{{ t("presets") }}:</span>
        <button v-for="preset in presets" :key="preset.key" class="btn btn-sm" @click="active.sql = preset.sql">{{ t(preset.key) }}</button>
        <button class="btn btn-sm" @click="saveSql()">{{ t("saveSql") }}</button>
      </div>

      <textarea v-model="active.sql" class="textarea editor" :style="{ fontSize: `${prefs.editorSize}px` }" spellcheck="false"></textarea>

      <div style="display: flex; align-items: center; gap: 8px; margin: 8px 0; flex-wrap: wrap">
        <span class="status-mark" :class="validation.ok ? 'confirmed' : 'issue'">
          <Icon :name="validation.ok ? 'check' : 'alert'" :size="11" />
          <span>{{ validation.ok ? t("readonlyOk") : t("readonlyFail") }}</span>
        </span>
        <span v-if="!validation.ok" class="section-note">{{ validation.reason }}</span>
        <button v-if="resultView()" class="btn btn-sm" @click="copyMarkdown()">{{ t("copyMarkdown") }}</button>
        <button v-if="resultView()" class="btn btn-sm" @click="downloadCsv()">{{ t("exportCsv") }}</button>
        <span v-if="active.outcome" class="mono tabular" style="font-size: 11.5px; color: var(--ink-3)">
          {{ t("resultRows", (active.outcome.result?.rows ?? []).length) }} · {{ active.outcome.audit.elapsed_ms }} ms
          <template v-if="active.outcome.audit.truncation"> · {{ t("resultTruncated") }} {{ truncationLabel(active.outcome.audit.truncation) }}</template>
        </span>
      </div>

      <p v-if="error" class="section-note" style="color: var(--issue)">{{ error }}</p>

      <div class="table-wrap" style="max-height: calc(100vh - 520px); min-height: 200px; overflow: auto">
        <table v-if="resultView()" class="precision-table">
          <thead>
            <tr>
              <th v-for="column in resultView()?.columns ?? []" :key="column.name">
                <span class="mono">{{ column.name }}</span>
                <span class="section-note"> {{ column.data_type }}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(row, index) in resultView()?.rows ?? []" :key="index">
              <td v-for="(value, cellIndex) in row" :key="cellIndex" class="mono tabular" style="font-size: 12px">{{ cell(value) }}</td>
            </tr>
          </tbody>
        </table>
        <p v-else class="section-note" style="padding: 16px">{{ t("resultEmpty") }}</p>
      </div>

      <div class="export-split" style="grid-template-columns: 1fr 1fr; margin-top: 14px">
        <div class="well" style="padding: 10px">
          <div class="section-head"><h2 class="section-title">{{ t("historyTitle") }}</h2></div>
          <div v-if="!(history?.entries ?? []).length" class="section-note">{{ t("historyEmpty") }}</div>
          <button
            v-for="entry in history?.entries ?? []"
            :key="entry.id"
            class="export-file-btn"
            style="width: 100%; text-align: left"
            @click="active.sql = entry.sql"
          >
            <span class="mono" style="font-size: 11.5px">{{ entry.executed_at }}</span>
            <span style="margin-left: 8px">{{ entry.success ? "✓" : "✕" }}</span>
            <span class="mono" style="margin-left: 8px; font-size: 11.5px">{{ entry.sql.slice(0, 60) }}</span>
          </button>
        </div>
        <div class="well" style="padding: 10px">
          <div class="section-head"><h2 class="section-title">{{ t("savedTitle") }}</h2></div>
          <div v-if="!saved.length" class="section-note">{{ t("savedEmpty") }}</div>
          <button v-for="entry in saved" :key="entry.path" class="export-file-btn" style="width: 100%; text-align: left" @click="openSaved(entry.path)">
            <span class="mono" style="font-size: 11.5px">{{ entry.title }}</span>
            <span class="section-note" style="margin-left: 8px">{{ entry.updated_at }}</span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
