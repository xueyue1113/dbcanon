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

const editorRef = ref<HTMLTextAreaElement | null>(null);
const gutterRef = ref<HTMLDivElement | null>(null);
const sqlLineCount = computed(() => Math.max(1, (active.value?.sql ?? "").split("\n").length));
const lineNumbers = computed(() => Array.from({ length: sqlLineCount.value }, (_, index) => index + 1));

function syncEditorScroll(): void {
  if (gutterRef.value && editorRef.value) gutterRef.value.scrollTop = editorRef.value.scrollTop;
}

function onEditorKeydown(event: KeyboardEvent): void {
  if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
    event.preventDefault();
    void run();
  }
}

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
        <div class="seg-tabs query-tabs">
          <button
            v-for="tab in tabs"
            :key="tab.id"
            type="button"
            class="seg-tab"
            :class="{ active: tab.id === activeId }"
            @click="activeId = tab.id"
          >
            <span class="mono">{{ tab.title }}</span>
            <button
              v-if="tabs.length > 1"
              type="button"
              class="query-tab-close"
              :aria-label="t('closeTab')"
              @click.stop="closeTab(tab.id)"
            >
              ×
            </button>
          </button>
        </div>
        <div class="query-limits">
          <label class="query-limit-field">
            <span>{{ t("rowLimit") }}</span>
            <input v-model.number="limit" class="input" type="number" min="1" max="5000" :aria-label="t('rowLimit')" />
          </label>
          <label class="query-limit-field">
            <span>{{ t("timeoutSeconds") }}</span>
            <input v-model.number="timeout" class="input" type="number" min="1" max="300" :aria-label="t('timeoutSeconds')" />
          </label>
        </div>
      </div>

      <div class="query-preset-row">
        <span class="query-preset-label">{{ t("presets") }}</span>
        <button
          v-for="preset in presets"
          :key="preset.key"
          type="button"
          class="btn btn-sm query-preset-chip"
          :title="t(preset.key)"
          @click="active.sql = preset.sql"
        >
          {{ t(preset.key) }}
        </button>
      </div>

      <div class="sql-editor-card" :class="{ invalid: !validation.ok }">
        <div class="sql-editor-head">
          <div class="sql-editor-meta">
            <span class="sql-editor-badge">SQL</span>
            <span class="sql-editor-readonly">{{ t("queryReadonlyBadge") }}</span>
            <span class="sql-editor-dot"></span>
            <span class="sql-editor-lines">{{ t("queryLineCount", sqlLineCount) }}</span>
          </div>
          <div class="sql-editor-actions">
            <button type="button" class="btn btn-sm btn-quiet" :disabled="active.running" @click="saveSql()">
              {{ t("saveSql") }}
            </button>
            <button v-if="active.running" type="button" class="btn btn-sm" @click="cancel()">
              {{ t("cancelQuery") }}
            </button>
            <button
              type="button"
              class="btn btn-sm btn-teal"
              :disabled="!validation.ok || active.running"
              @click="run()"
            >
              <Icon name="play" :size="12" />
              <span>{{ t("runQuery") }}</span>
            </button>
          </div>
        </div>
        <div class="sql-editor-body">
          <div ref="gutterRef" class="sql-gutter" aria-hidden="true">
            <span v-for="line in lineNumbers" :key="line" class="sql-gutter-line">{{ line }}</span>
          </div>
          <textarea
            ref="editorRef"
            v-model="active.sql"
            class="sql-editor-input"
            :style="{ fontSize: `${prefs.editorSize}px` }"
            spellcheck="false"
            wrap="off"
            :placeholder="t('queryEditorPlaceholder')"
            :aria-label="t('queryTitle')"
            @scroll="syncEditorScroll"
            @keydown="onEditorKeydown"
          ></textarea>
        </div>
        <div class="sql-editor-foot">
          <div class="sql-editor-status">
            <span class="status-mark" :class="validation.ok ? 'confirmed' : 'issue'">
              <Icon :name="validation.ok ? 'check' : 'alert'" :size="11" />
              <span>{{ validation.ok ? t("readonlyOk") : t("readonlyFail") }}</span>
            </span>
            <span v-if="!validation.ok" class="sql-editor-error">{{ validation.reason }}</span>
          </div>
          <span class="sql-editor-shortcut">{{ t("queryRunHint") }}</span>
        </div>
      </div>

      <p v-if="error" class="query-error">{{ error }}</p>

      <div class="query-result-card">
        <div class="query-result-head">
          <div class="query-result-title">
            <strong>{{ t("queryResultTitle") }}</strong>
            <span v-if="active.outcome" class="mono tabular query-result-meta">
              {{ t("resultRows", (active.outcome.result?.rows ?? []).length) }} · {{ active.outcome.audit.elapsed_ms }} ms
              <template v-if="active.outcome.audit.truncation"> · {{ t("resultTruncated") }} {{ truncationLabel(active.outcome.audit.truncation) }}</template>
            </span>
          </div>
          <div class="query-result-actions">
            <button v-if="resultView()" type="button" class="btn btn-sm" @click="copyMarkdown()">{{ t("copyMarkdown") }}</button>
            <button v-if="resultView()" type="button" class="btn btn-sm" @click="downloadCsv()">{{ t("exportCsv") }}</button>
          </div>
        </div>
        <div class="table-wrap query-result-table">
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
          <div v-else class="query-result-empty">
            <Icon name="terminal" :size="22" />
            <span>{{ t("resultEmpty") }}</span>
          </div>
        </div>
      </div>

      <div class="query-history-grid">
        <div class="well query-side-card">
          <div class="query-side-head">
            <h2 class="section-title">{{ t("historyTitle") }}</h2>
          </div>
          <div v-if="!(history?.entries ?? []).length" class="section-note">{{ t("historyEmpty") }}</div>
          <button
            v-for="entry in history?.entries ?? []"
            :key="entry.id"
            type="button"
            class="export-file-btn query-history-row"
            @click="active.sql = entry.sql"
          >
            <span class="mono query-history-time">{{ entry.executed_at }}</span>
            <span class="query-history-mark" :class="entry.success ? 'ok' : 'fail'">{{ entry.success ? "✓" : "✕" }}</span>
            <span class="mono query-history-sql">{{ entry.sql.slice(0, 60) }}</span>
          </button>
        </div>
        <div class="well query-side-card">
          <div class="query-side-head">
            <h2 class="section-title">{{ t("savedTitle") }}</h2>
          </div>
          <div v-if="!saved.length" class="section-note">{{ t("savedEmpty") }}</div>
          <button
            v-for="entry in saved"
            :key="entry.path"
            type="button"
            class="export-file-btn query-history-row"
            @click="openSaved(entry.path)"
          >
            <span class="mono query-saved-title">{{ entry.title }}</span>
            <span class="section-note query-saved-time">{{ entry.updated_at }}</span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
