<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import { tauriQueryBackend } from "../api/query-backend";
import { validateSql } from "../ipc";
import type { ConnectionTarget, QueryOutcome, QueryHistoryListResult, SavedSqlEntry, TruncationReason } from "../types";
import { catalogFields, type CatalogColumn } from "./api";
import { activeConnection, detail, overview, prefs, projectRoot, state, t, toast } from "./state";
import { pendingSql } from "./queryBus";
import {
  applyCompletion,
  buildSqlCatalog,
  completionCandidates,
  type SqlCatalog,
  type SqlCompletionItem,
  type SqlCompletionKind,
} from "./sqlCompletion";
import { highlightText, type SqlTokenKind } from "./sqlHighlight";

interface Tab {
  id: string;
  title: string;
  sql: string;
  outcome: QueryOutcome | null;
  running: boolean;
  executionId: string;
}

interface QueryErrorView {
  message: string;
  code: string | null;
  suggestion: string | null;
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
const error = ref<QueryErrorView | null>(null);

const active = computed(() => tabs.value.find((tab) => tab.id === activeId.value) ?? tabs.value[0]);

const validation = computed(() => validateSql(active.value?.sql ?? ""));

const errorIsLimitInSubquery = computed(() => error.value?.code === "limit_in_subquery");
const errorTitle = computed(() =>
  errorIsLimitInSubquery.value ? t("queryErrorLimitInSubqueryTitle") : t("queryErrorTitle"),
);
const errorHint = computed(() => (errorIsLimitInSubquery.value ? t("queryErrorLimitInSubqueryHint") : ""));
const errorSuggestion = computed(() => {
  const current = error.value;
  if (!current) return "";
  if (errorIsLimitInSubquery.value) return t("queryErrorLimitInSubquerySuggestion");
  return current.suggestion ?? "";
});

const editorRef = ref<HTMLTextAreaElement | null>(null);
const gutterRef = ref<HTMLDivElement | null>(null);
const highlightRef = ref<HTMLPreElement | null>(null);
const sqlLineCount = computed(() => Math.max(1, (active.value?.sql ?? "").split("\n").length));
const lineNumbers = computed(() => Array.from({ length: sqlLineCount.value }, (_, index) => index + 1));
const highlightedTokens = computed(() => highlightText(active.value?.sql ?? ""));

function tokenClass(kind: SqlTokenKind): string {
  return kind === "plain" || kind === "identifier" ? "" : `sql-tok sql-tok-${kind}`;
}

const completionOpen = ref(false);
const completionItems = ref<SqlCompletionItem[]>([]);
const completionIndex = ref(0);
const completionStart = ref(0);
const completionEnd = ref(0);
const completionPos = ref({ top: 8, left: 8 });

const loadedColumns = ref<CatalogColumn[]>([]);
let loadedColumnsRoot = "";

const sqlCatalog = computed<SqlCatalog>(() => {
  const columns = loadedColumns.value.map((column) => ({
    table: column.table,
    name: column.name,
    data_type: column.data_type,
    comment: column.confirmed_note ?? column.source_comment ?? column.meaning ?? null,
  }));
  for (const column of detail.value?.columns ?? []) {
    columns.push({
      table: column.table,
      name: column.name,
      data_type: column.data_type,
      comment: column.confirmed_note ?? column.source_comment ?? column.meaning ?? null,
    });
  }
  return buildSqlCatalog(overview.value?.tables ?? [], columns);
});

async function loadCompletionColumns(): Promise<void> {
  const root = projectRoot.value;
  if (!root || loadedColumnsRoot === root) return;
  loadedColumnsRoot = root;
  loadedColumns.value = [];
  const rows: CatalogColumn[] = [];
  try {
    for (let offset = 0; offset < 10000; offset += 500) {
      const page = await catalogFields({ project_root: root, offset, limit: 500 });
      const batch = Array.isArray(page?.rows) ? page.rows : [];
      if (!batch.length) break;
      rows.push(...batch);
      const total = page && typeof page.total === "number" ? page.total : rows.length;
      if (offset + batch.length >= total) break;
    }
    loadedColumns.value = rows;
  } catch {
    loadedColumnsRoot = "";
  }
}

function completionKindLabel(kind: SqlCompletionKind): string {
  if (kind === "table") return t("completionTable");
  if (kind === "column") return t("completionColumn");
  return t("completionKeyword");
}

function closeCompletion(): void {
  completionOpen.value = false;
  completionItems.value = [];
  completionIndex.value = 0;
}

function positionCompletion(start: number): void {
  const editor = editorRef.value;
  const sql = editor?.value ?? active.value?.sql ?? "";
  const before = sql.slice(0, Math.max(0, start));
  const lines = before.split("\n");
  const line = lines.length - 1;
  const column = lines[lines.length - 1].length;
  const size = prefs.editorSize;
  const lineHeight = size * 1.7;
  const charWidth = size * 0.62;
  const top = 12 + (line + 1) * lineHeight - (editor?.scrollTop ?? 0);
  const left = 14 + column * charWidth - (editor?.scrollLeft ?? 0);
  completionPos.value = { top: Math.max(4, top), left: Math.max(4, Math.min(left, 240)) };
}

function updateCompletion(manual = false): void {
  const editor = editorRef.value;
  if (!editor) return;
  const sql = editor.value;
  const caret = editor.selectionStart ?? sql.length;
  const result = completionCandidates({ sql, caret, catalog: sqlCatalog.value, manual });
  if (!result) {
    closeCompletion();
    return;
  }
  completionStart.value = result.start;
  completionEnd.value = result.end;
  completionItems.value = result.items;
  completionIndex.value = 0;
  completionOpen.value = true;
  positionCompletion(result.start);
}

function acceptCompletion(index: number): void {
  const item = completionItems.value[index];
  const editor = editorRef.value;
  const tab = active.value;
  if (!item || !editor || !tab) return;
  const next = applyCompletion(editor.value, completionStart.value, completionEnd.value, item.insert);
  tab.sql = next.sql;
  closeCompletion();
  void nextTick(() => {
    const target = editorRef.value;
    if (!target) return;
    target.focus();
    target.setSelectionRange(next.caret, next.caret);
  });
}

function onEditorInput(): void {
  updateCompletion(false);
}

function onEditorKeydown(event: KeyboardEvent): void {
  if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
    event.preventDefault();
    void run();
    return;
  }
  if (event.ctrlKey && event.key === " ") {
    event.preventDefault();
    updateCompletion(true);
    return;
  }
  if (completionOpen.value && completionItems.value.length) {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      completionIndex.value = (completionIndex.value + 1) % completionItems.value.length;
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      completionIndex.value =
        (completionIndex.value - 1 + completionItems.value.length) % completionItems.value.length;
      return;
    }
    if (
      (event.key === "Enter" || event.key === "Tab") &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !event.shiftKey
    ) {
      event.preventDefault();
      acceptCompletion(completionIndex.value);
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      closeCompletion();
      return;
    }
  }
  if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) closeCompletion();
}

function syncEditorScroll(): void {
  const editor = editorRef.value;
  if (!editor) return;
  if (gutterRef.value) gutterRef.value.scrollTop = editor.scrollTop;
  if (highlightRef.value) {
    highlightRef.value.scrollTop = editor.scrollTop;
    highlightRef.value.scrollLeft = editor.scrollLeft;
  }
  if (completionOpen.value) positionCompletion(completionStart.value);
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
    error.value = { message: t("emptyTitle"), code: null, suggestion: null };
    return;
  }
  tab.running = true;
  error.value = null;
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
    if (tab.outcome.status !== "succeeded" && tab.outcome.error) {
      error.value = {
        message: tab.outcome.error.message,
        code: tab.outcome.error.code ?? null,
        suggestion: tab.outcome.error.suggestion ?? null,
      };
    }
    await loadHistory();
  } catch (reason) {
    error.value = { message: String(reason), code: null, suggestion: null };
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
    error.value = { message: String(reason), code: null, suggestion: null };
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

watch(activeId, () => closeCompletion());

watch(
  () => [projectRoot.value, overview.value?.ready] as const,
  () => {
    void loadCompletionColumns();
  },
  { immediate: true },
);

onMounted(() => {
  if (pendingSql.value) {
    active.value.sql = pendingSql.value;
    pendingSql.value = null;
  }
  void loadCompletionColumns();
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
          <div class="sql-editor-stage">
            <pre ref="highlightRef" class="sql-highlight" aria-hidden="true" :style="{ fontSize: `${prefs.editorSize}px` }"><code><span v-for="(token, index) in highlightedTokens" :key="index" :class="tokenClass(token.kind)">{{ token.text }}</span></code></pre>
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
              @input="onEditorInput"
              @click="closeCompletion"
            ></textarea>
            <div
              v-if="completionOpen && completionItems.length"
              class="sql-completion-menu"
              role="listbox"
              :style="{ top: `${completionPos.top}px`, left: `${completionPos.left}px` }"
            >
              <button
                v-for="(item, index) in completionItems"
                :key="`${item.kind}-${item.insert}-${item.detail}-${index}`"
                type="button"
                class="sql-completion-item"
                :class="{ active: index === completionIndex }"
                role="option"
                :aria-selected="index === completionIndex"
                @mousedown.prevent="acceptCompletion(index)"
              >
                <span class="sql-completion-kind" :class="`kind-${item.kind}`">{{ completionKindLabel(item.kind) }}</span>
                <span class="sql-completion-label">{{ item.label }}</span>
                <span v-if="item.detail" class="sql-completion-detail">{{ item.detail }}</span>
              </button>
            </div>
          </div>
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

      <div v-if="error" class="query-error query-error-box" role="alert">
        <p class="query-error-title">{{ errorTitle }}</p>
        <p v-if="!errorIsLimitInSubquery" class="query-error-message">{{ error.message }}</p>
        <p v-if="errorHint" class="query-error-hint">{{ errorHint }}</p>
        <pre v-if="errorSuggestion" class="query-error-suggestion"><code>{{ errorSuggestion }}</code></pre>
      </div>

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
