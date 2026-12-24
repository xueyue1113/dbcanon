<script lang="ts">
import { ref } from "vue";
import type { QueryOutcome } from "../types";

interface QueryErrorView {
  message: string;
  code: string | null;
  suggestion: string | null;
}

interface Tab {
  id: string;
  title: string;
  sql: string;
  baseline: string;
  outcome: QueryOutcome | null;
  running: boolean;
  executionId: string;
  error: QueryErrorView | null;
}

interface QueryTabsSnapshot {
  tabs: Tab[];
  activeId: string;
  counter: number;
}

const DEFAULT_SQL = "select 1";
const MAX_TABS = 6;
const TAB_STORAGE_KEY = "dbcanon.v3.queryTabs";

let tabCounter = 1;

function createTab(sql = DEFAULT_SQL): Tab {
  const seq = tabCounter++;
  return {
    id: `tab-${seq}`,
    title: `query-${seq}`,
    sql,
    baseline: sql,
    outcome: null,
    running: false,
    executionId: "",
    error: null,
  };
}

function isDirtyTab(tab: Tab): boolean {
  return tab.sql !== tab.baseline;
}

function tabStorage(): Storage | null {
  try {
    if (typeof sessionStorage !== "undefined") return sessionStorage;
    return typeof window === "undefined" ? null : window.sessionStorage;
  } catch {
    return null;
  }
}

function loadTabsSnapshot(): QueryTabsSnapshot {
  const empty: QueryTabsSnapshot = { tabs: [], activeId: "", counter: tabCounter };
  const storage = tabStorage();
  if (!storage) return empty;
  try {
    const raw = storage.getItem(TAB_STORAGE_KEY);
    if (!raw) return empty;
    const parsed = JSON.parse(raw) as Partial<QueryTabsSnapshot> | null;
    if (!parsed || !Array.isArray(parsed.tabs)) return empty;
    const restored: Tab[] = [];
    for (const item of parsed.tabs as Partial<Tab>[]) {
      if (!item || typeof item.id !== "string" || typeof item.sql !== "string") continue;
      restored.push({
        id: item.id,
        title: typeof item.title === "string" && item.title ? item.title : item.id,
        sql: item.sql,
        baseline: typeof item.baseline === "string" ? item.baseline : item.sql,
        outcome: null,
        running: false,
        executionId: "",
        error: null,
      });
    }
    if (!restored.length) return empty;
    const restoredTabs = restored.slice(0, MAX_TABS);
    let maxSeq = 0;
    for (const tab of restoredTabs) {
      const match = /^tab-(\d+)$/.exec(tab.id);
      if (match) maxSeq = Math.max(maxSeq, Number(match[1]));
    }
    const storedCounter = Number(parsed.counter);
    tabCounter = Math.max(maxSeq + 1, Number.isFinite(storedCounter) ? storedCounter : 1);
    const activeTab = restoredTabs.find((tab) => tab.id === parsed.activeId);
    return {
      tabs: restoredTabs,
      activeId: activeTab ? activeTab.id : restoredTabs[0].id,
      counter: tabCounter,
    };
  } catch {
    return empty;
  }
}

function saveTabsSnapshot(snapshot: QueryTabsSnapshot): void {
  const storage = tabStorage();
  if (!storage) return;
  try {
    storage.setItem(
      TAB_STORAGE_KEY,
      JSON.stringify({
        activeId: snapshot.activeId,
        counter: snapshot.counter,
        tabs: snapshot.tabs.map((tab) => ({
          id: tab.id,
          title: tab.title,
          sql: tab.sql,
          baseline: tab.baseline,
        })),
      }),
    );
  } catch (error) {
    console.warn("query tabs snapshot persist failed", error);
  }
}

const tabStore: QueryTabsSnapshot = loadTabsSnapshot();

const tabs = ref<Tab[]>(tabStore.tabs);
const activeId = ref(tabStore.activeId);
if (!tabs.value.length) {
  const first = createTab();
  tabs.value = [first];
  activeId.value = first.id;
}
tabStore.tabs = tabs.value;
tabStore.activeId = activeId.value;
</script>

<script setup lang="ts">
import { computed, nextTick, onMounted, watch } from "vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import { copyText } from "./clipboard";
import { tauriQueryBackend } from "../api/query-backend";
import { validateSql } from "../ipc";
import type { ConnectionTarget, QueryHistoryListResult, SavedSqlEntry, TruncationReason } from "../types";
import { catalogFields, type CatalogColumn } from "./api";
import {
  activeConnection,
  detail,
  openLineageForTable,
  openTable,
  overview,
  prefs,
  projectRoot,
  state,
  t,
  toast,
} from "./state";
import { formatStamp } from "./time";
import { pendingQueryIntent, pendingSql, type QueryIntent } from "./queryBus";
import {
  applyCompletion,
  buildSqlCatalog,
  completionCandidates,
  extractAliases,
  getWordContext,
  type SqlCatalog,
  type SqlCompletionItem,
  type SqlCompletionKind,
} from "./sqlCompletion";
import { highlightText, type SqlTokenKind } from "./sqlHighlight";
import type { CatalogTable } from "./api";

const limit = ref(prefs.defaultLimit);
const timeout = ref(prefs.defaultTimeout);
const history = ref<QueryHistoryListResult | null>(null);
const saved = ref<SavedSqlEntry[]>([]);
const closePending = ref<Tab | null>(null);

let persistTimer: ReturnType<typeof setTimeout> | null = null;

function persistTabs(): void {
  tabStore.tabs = tabs.value;
  tabStore.activeId = activeId.value;
  saveTabsSnapshot({ tabs: tabs.value, activeId: activeId.value, counter: tabCounter });
}

function persistTabsSoon(): void {
  if (persistTimer !== null) clearTimeout(persistTimer);
  persistTimer = setTimeout(() => {
    persistTimer = null;
    persistTabs();
  }, 250);
}

watch(tabs, () => persistTabsSoon(), { deep: true });

const active = computed(() => tabs.value.find((tab) => tab.id === activeId.value) ?? tabs.value[0]);
const error = computed(() => active.value?.error ?? null);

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
const caretPos = ref(0);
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

function shortTableName(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot === -1 ? name : name.slice(dot + 1);
}

function inferLayerTag(table: CatalogTable): string {
  if (table.kind === "view") return "VIEW";
  const lower = shortTableName(table.name).toLowerCase();
  const match = /^(ods|dim|dwd|dws|ads|stg|tmp|bak)_/.exec(lower);
  if (match) return match[1].toUpperCase();
  if (table.domain) return table.domain;
  if (table.prefix) return table.prefix.toUpperCase();
  return "";
}

function isSensitiveColumn(column: CatalogColumn): boolean {
  if (column.pii_state === "confirmed" || column.pii_state === "suspected") return true;
  const level = (column.security_level ?? "").toLowerCase();
  return level === "l3" || level === "l4" || level === "restricted" || level === "confidential" || level === "sensitive";
}

function columnMeaning(column: CatalogColumn): string {
  return (column.confirmed_note || column.source_comment || column.meaning || "").trim();
}

const tableIndex = computed(() => {
  const byFull = new Map<string, CatalogTable>();
  const byShort = new Map<string, CatalogTable>();
  for (const table of overview.value?.tables ?? []) {
    byFull.set(table.name.toLowerCase(), table);
    const shortKey = shortTableName(table.name).toLowerCase();
    if (!byShort.has(shortKey)) byShort.set(shortKey, table);
  }
  return { byFull, byShort };
});

const allCatalogColumns = computed<CatalogColumn[]>(() => {
  const map = new Map<string, CatalogColumn>();
  for (const column of loadedColumns.value) {
    map.set(`${column.table.toLowerCase()}.${column.name.toLowerCase()}`, column);
  }
  for (const column of detail.value?.columns ?? []) {
    map.set(`${column.table.toLowerCase()}.${column.name.toLowerCase()}`, column);
  }
  return Array.from(map.values());
});

const sqlCodeText = computed(() =>
  highlightedTokens.value
    .filter((token) => token.kind !== "comment" && token.kind !== "string")
    .map((token) => token.text)
    .join(""),
);

const sqlHasSelectStar = computed(() =>
  /\bselect\s+(?:distinct\s+)?(?:[a-z0-9_$.]+\.)?\*(?!\w)/i.test(sqlCodeText.value),
);

const referencedTables = computed<CatalogTable[]>(() => {
  const aliases = extractAliases(sqlCodeText.value);
  const found: CatalogTable[] = [];
  const seen = new Set<string>();
  const { byFull, byShort } = tableIndex.value;
  for (const target of aliases.values()) {
    const table = byFull.get(target) ?? byShort.get(target);
    if (!table || seen.has(table.name.toLowerCase())) continue;
    seen.add(table.name.toLowerCase());
    found.push(table);
  }
  return found;
});

const semanticContext = computed(() => {
  const sql = active.value?.sql ?? "";
  const { byFull, byShort } = tableIndex.value;
  const wordCtx = getWordContext(sql, caretPos.value);
  const fullWord = wordCtx.word
    ? wordCtx.word + sql.slice(caretPos.value, wordCtx.end)
    : "";
  const lowerWord = fullWord.toLowerCase();
  const aliases = extractAliases(sqlCodeText.value);
  const qualifierLower = wordCtx.qualifier?.toLowerCase() ?? "";
  const resolvedQualifierTable = qualifierLower
    ? byFull.get(aliases.get(qualifierLower) ?? qualifierLower) ??
      byShort.get(aliases.get(qualifierLower) ?? qualifierLower) ??
      null
    : null;

  let activeTable: CatalogTable | null = null;
  let activeColumn: CatalogColumn | null = null;

  if (resolvedQualifierTable) {
    activeTable = resolvedQualifierTable;
    if (lowerWord) {
      activeColumn =
        allCatalogColumns.value.find(
          (col) =>
            shortTableName(col.table).toLowerCase() === shortTableName(resolvedQualifierTable.name).toLowerCase() &&
            col.name.toLowerCase() === lowerWord,
        ) ?? null;
    }
  } else if (lowerWord) {
    activeTable = byFull.get(lowerWord) ?? byShort.get(lowerWord) ?? null;
  }

  if (!activeTable && lowerWord) {
    for (const refTable of referencedTables.value) {
      const refShort = shortTableName(refTable.name).toLowerCase();
      const hit = allCatalogColumns.value.find(
        (col) => shortTableName(col.table).toLowerCase() === refShort && col.name.toLowerCase() === lowerWord,
      );
      if (hit) {
        activeTable = refTable;
        activeColumn = hit;
        break;
      }
    }
  }

  if (!activeTable && referencedTables.value.length) {
    activeTable = referencedTables.value[0];
  }

  if (!activeTable && state.table) {
    const selected = state.table.toLowerCase();
    activeTable = byFull.get(selected) ?? byShort.get(shortTableName(selected)) ?? null;
  }

  if (activeTable && !activeColumn && lowerWord && lowerWord !== shortTableName(activeTable.name).toLowerCase()) {
    const targetShort = shortTableName(activeTable.name).toLowerCase();
    activeColumn =
      allCatalogColumns.value.find(
        (col) => shortTableName(col.table).toLowerCase() === targetShort && col.name.toLowerCase() === lowerWord,
      ) ?? null;
  }

  const refShorts = new Set(referencedTables.value.map((item) => shortTableName(item.name).toLowerCase()));
  const sensitiveNames: string[] = [];
  if (refShorts.size > 0) {
    const identTokens = new Set(
      highlightedTokens.value
        .filter((token) => token.kind === "identifier" || token.kind === "plain")
        .map((token) => token.text.toLowerCase()),
    );
    const seenCols = new Set<string>();
    for (const col of allCatalogColumns.value) {
      const colShort = shortTableName(col.table).toLowerCase();
      if (!refShorts.has(colShort) || !isSensitiveColumn(col)) continue;
      const key = col.name.toLowerCase();
      if (seenCols.has(key)) continue;
      if (sqlHasSelectStar.value || identTokens.has(key)) {
        seenCols.add(key);
        sensitiveNames.push(col.name);
      }
    }
  }

  const showSelectStarHint = sqlHasSelectStar.value && referencedTables.value.length > 0;
  const layerTag = activeTable ? inferLayerTag(activeTable) : "";
  const sensitiveSummary = sensitiveNames.slice(0, 3).join(", ");
  const hasContent = Boolean(activeTable || showSelectStarHint || sensitiveSummary);
  return {
    hasContent,
    table: activeTable,
    layerTag,
    column: activeColumn,
    columnComment: activeColumn ? columnMeaning(activeColumn) : "",
    columnSensitive: activeColumn ? isSensitiveColumn(activeColumn) : false,
    showSelectStarHint,
    sensitiveSummary,
  };
});

function syncCaret(): void {
  const editor = editorRef.value;
  if (!editor) return;
  caretPos.value = editor.selectionStart ?? 0;
}

function onEditorClick(): void {
  syncCaret();
  closeCompletion();
}

function onEditorKeyup(): void {
  syncCaret();
}

function acceptCompletion(index: number): void {
  const item = completionItems.value[index];
  const editor = editorRef.value;
  const tab = active.value;
  if (!item || !editor || !tab) return;
  const next = applyCompletion(editor.value, completionStart.value, completionEnd.value, item.insert);
  tab.sql = next.sql;
  caretPos.value = next.caret;
  closeCompletion();
  void nextTick(() => {
    const target = editorRef.value;
    if (!target) return;
    target.focus();
    target.setSelectionRange(next.caret, next.caret);
  });
}

function onEditorInput(): void {
  syncCaret();
  updateCompletion(false);
}

function toggleLineComment(): void {
  const editor = editorRef.value;
  const text = active.value.sql;
  if (!editor) return;
  const start = editor.selectionStart ?? 0;
  const end = editor.selectionEnd ?? start;
  const lineStart = text.lastIndexOf("\n", Math.max(0, start - 1)) + 1;
  const lineEndIdx = text.indexOf("\n", end);
  const lineEnd = lineEndIdx === -1 ? text.length : lineEndIdx;
  const block = text.slice(lineStart, lineEnd);
  const lines = block.split("\n");
  const allCommented = lines.every((line) => line.trim() === "" || line.trimStart().startsWith("--"));
  const nextBlock = lines
    .map((line) => {
      if (line.trim() === "") return line;
      return allCommented ? line.replace(/^(\s*)--\s?/, "$1") : `-- ${line}`;
    })
    .join("\n");
  active.value.sql = text.slice(0, lineStart) + nextBlock + text.slice(lineEnd);
  void nextTick(() => {
    editor.selectionStart = lineStart;
    editor.selectionEnd = lineStart + nextBlock.length;
  });
}

const sensitiveTablesInSql = computed<string[]>(() => {
  const sql = active.value.sql.toLowerCase();
  if (!sql.trim()) return [];
  const tables = overview.value?.tables ?? [];
  const hits: string[] = [];
  for (const tbl of tables) {
    const isSensitive =
      tbl.security_level === "L3" ||
      tbl.security_level === "L4" ||
      (tbl.pii_confirmed_count ?? 0) > 0 ||
      (tbl.pii_suspected_count ?? 0) > 0;
    if (!isSensitive) continue;
    const name = tbl.name.toLowerCase();
    if (name.length >= 2 && sql.includes(name)) {
      hits.push(tbl.security_level ? `${tbl.name} (${tbl.security_level})` : tbl.name);
      if (hits.length >= 4) break;
    }
  }
  return hits;
});

function applyQueryIntent(intent: QueryIntent): void {
  const current = active.value;
  const isBlank = !current.sql.trim() || (!isDirtyTab(current) && current.sql.trim() === DEFAULT_SQL.trim());
  if (isBlank && intent.mode !== "new-tab") {
    current.sql = intent.sql;
    if (intent.title) current.title = intent.title;
  } else if (isBlank) {
    current.sql = intent.sql;
    if (intent.title) current.title = intent.title;
  } else {
    const tab = createTab(intent.sql);
    if (intent.title) tab.title = intent.title;
    tabs.value.push(tab);
    activeId.value = tab.id;
  }
  pendingSql.value = null;
  pendingQueryIntent.value = null;
  void nextTick(() => editorRef.value?.focus());
}

function onEditorKeydown(event: KeyboardEvent): void {
  if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
    event.preventDefault();
    void run();
    return;
  }
  if ((event.ctrlKey || event.metaKey) && event.key === "/") {
    event.preventDefault();
    toggleLineComment();
    return;
  }
  if ((event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === "t") {
    event.preventDefault();
    const tab = createTab();
    tabs.value.push(tab);
    activeId.value = tab.id;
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
    tab.error = { message: t("emptyTitle"), code: null, suggestion: null };
    return;
  }
  const sql = tab.sql;
  tab.running = true;
  tab.error = null;
  tab.executionId = `exec-${Date.now()}`;
  try {
    tab.outcome = await tauriQueryBackend.execute({
      execution_id: tab.executionId,
      target: target(),
      sql,
      limits: { max_rows: limit.value, timeout_seconds: timeout.value, max_result_bytes: 1048576 },
      source: "adhoc",
      project_root: projectRoot.value || null,
      sql_file: null,
    });
    tab.baseline = sql;
    if (tab.outcome.status !== "succeeded" && tab.outcome.error) {
      tab.error = {
        message: tab.outcome.error.message,
        code: tab.outcome.error.code ?? null,
        suggestion: tab.outcome.error.suggestion ?? null,
      };
    }
    await loadHistory();
  } catch (reason) {
    tab.error = { message: String(reason), code: null, suggestion: null };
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
  const sql = tab.sql;
  try {
    await tauriQueryBackend.savedSave(root, target(), sql, false, null);
    tab.baseline = sql;
    await loadSaved();
    toast(t("savedToast"));
  } catch (reason) {
    tab.error = { message: String(reason), code: null, suggestion: null };
  }
}

async function openSaved(path: string): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const entry = await tauriQueryBackend.savedOpen(root, path);
  addTab(entry.title, entry.sql);
}

function addTab(title = "", sql = DEFAULT_SQL): void {
  if (tabs.value.length >= MAX_TABS) return;
  const tab = createTab(sql);
  tab.title = title || tab.title;
  tabs.value.push(tab);
  activeId.value = tab.id;
  persistTabs();
}

function selectTab(id: string): void {
  if (activeId.value === id) return;
  activeId.value = id;
  persistTabs();
}

function closeTab(id: string): void {
  if (tabs.value.length <= 1) return;
  const tab = tabs.value.find((item) => item.id === id);
  if (!tab) return;
  if (isDirtyTab(tab)) {
    closePending.value = tab;
    return;
  }
  removeTab(id);
}

function confirmCloseTab(): void {
  const pending = closePending.value;
  closePending.value = null;
  if (pending) removeTab(pending.id);
}

function removeTab(id: string): void {
  if (tabs.value.length <= 1) return;
  tabs.value = tabs.value.filter((tab) => tab.id !== id);
  if (activeId.value === id) activeId.value = tabs.value[0].id;
  if (closePending.value?.id === id) closePending.value = null;
  persistTabs();
}

function resultView() {
  return active.value?.outcome?.result ?? null;
}

function isNullCell(value: unknown): boolean {
  if (value === null || value === undefined) return true;
  if (typeof value === "object") return (value as { kind?: string }).kind === "null";
  return false;
}

function rawCell(value: unknown): string {
  if (isNullCell(value)) return "";
  if (typeof value === "object") {
    const tagged = value as { kind?: string; value?: unknown };
    if (tagged.kind) return String(tagged.value ?? "");
  }
  return String(value);
}

function displayCell(value: unknown): string {
  return isNullCell(value) ? t("queryCellNull") : rawCell(value);
}

function mdCell(text: string): string {
  return text.replace(/\|/g, "\\|").replace(/\r?\n/g, "<br>");
}

function markdown(): string {
  const result = resultView();
  if (!result) return "";
  const head = `| ${result.columns.map((column) => mdCell(column.name)).join(" | ")} |`;
  const sep = `| ${result.columns.map(() => "---").join(" | ")} |`;
  const body = result.rows.map((row) => `| ${row.map((value) => mdCell(rawCell(value))).join(" | ")} |`);
  return [head, sep, ...body].join("\n");
}

async function copyMarkdown(): Promise<void> {
  await copyText(markdown());
  toast(t("toastCopied"));
}

function csvCell(text: string): string {
  return `"${text.replace(/"/g, '""')}"`;
}

function downloadCsv(): void {
  const result = resultView();
  if (!result) return;
  const lines = [result.columns.map((column) => csvCell(column.name)).join(",")];
  for (const row of result.rows) {
    lines.push(row.map((value) => csvCell(rawCell(value))).join(","));
  }
  const blob = new Blob([`\ufeff${lines.join("\n")}`], { type: "text/csv" });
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

watch(pendingQueryIntent, (intent) => {
  if (intent) applyQueryIntent(intent);
});

watch(pendingSql, (value) => {
  if (value && !pendingQueryIntent.value) {
    applyQueryIntent({ sql: value, mode: "new-tab" });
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
  if (pendingQueryIntent.value) {
    applyQueryIntent(pendingQueryIntent.value);
  } else if (pendingSql.value) {
    applyQueryIntent({ sql: pendingSql.value, mode: "new-tab" });
  }
  void loadCompletionColumns();
  void loadHistory();
  void loadSaved();
});
</script>

<template>
  <div class="canvas-container fluid-wide query-page">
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
        <div class="tabs-line query-tabs" role="tablist" :aria-label="t('queryTabsLabel')">
          <div
            v-for="tab in tabs"
            :key="tab.id"
            class="tab-line"
            :class="{ active: tab.id === activeId }"
            @click="selectTab(tab.id)"
          >
            <div
              role="tab"
              tabindex="0"
              :aria-selected="tab.id === activeId"
              @keydown.enter.prevent="selectTab(tab.id)"
              @keydown.space.prevent="selectTab(tab.id)"
            >
              <span class="mono">{{ tab.title }}</span>
            </div>
            <button
              v-if="tabs.length > 1"
              type="button"
              class="query-tab-close"
              :aria-label="t('closeTab')"
              @click.stop="closeTab(tab.id)"
            >
              ×
            </button>
          </div>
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
          class="query-preset-chip"
          :title="t(preset.key)"
          @click="active.sql = preset.sql"
        >
          {{ t(preset.key) }}
        </button>
      </div>

      <div class="sql-editor-card" :class="{ invalid: !validation.ok }">
        <div class="sql-editor-head">
          <div class="sql-editor-meta">
            <span class="sql-editor-readonly dc-badge">{{ t("queryReadonlyBadge") }}</span>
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
        <div v-if="sensitiveTablesInSql.length" class="query-gov-strip" role="status">
          <Icon name="alert" :size="13" />
          <span>{{ t("queryGovPrecheck", sensitiveTablesInSql.join(", ")) }}</span>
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
              @keyup="onEditorKeyup"
              @input="onEditorInput"
              @click="onEditorClick"
              @select="syncCaret"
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

      <div
        v-if="semanticContext.hasContent"
        class="query-semantic-bar"
        role="region"
        :aria-label="t('querySemanticBarLabel')"
      >
        <div v-if="semanticContext.table" class="query-semantic-main">
          <span class="query-semantic-table mono">{{ semanticContext.table.name }}</span>
          <span v-if="semanticContext.layerTag" class="query-semantic-layer">{{ semanticContext.layerTag }}</span>
          <span
            class="query-semantic-comment"
            :title="semanticContext.table.comment || t('querySemanticNoComment')"
          >
            {{ semanticContext.table.comment || t("querySemanticNoComment") }}
          </span>
          <span class="query-semantic-count tabular">
            {{ t("querySemanticFieldCount", semanticContext.table.column_count) }}
          </span>
          <template v-if="semanticContext.column">
            <span class="query-semantic-sep" aria-hidden="true"></span>
            <span class="query-semantic-col mono">{{ semanticContext.column.name }}</span>
            <span v-if="semanticContext.column.data_type" class="query-semantic-type mono">
              {{ semanticContext.column.data_type }}
            </span>
            <span v-if="semanticContext.columnComment" class="query-semantic-col-note" :title="semanticContext.columnComment">
              {{ semanticContext.columnComment }}
            </span>
            <span v-if="semanticContext.columnSensitive" class="query-semantic-pill query-semantic-pill-warn">
              {{ t("querySemanticSensitiveBadge") }}
            </span>
          </template>
        </div>
        <div class="query-semantic-hints">
          <span v-if="semanticContext.sensitiveSummary" class="query-semantic-pill query-semantic-pill-warn">
            <Icon name="alert" :size="11" />
            <span>{{ t("querySemanticSensitiveHint", semanticContext.sensitiveSummary) }}</span>
          </span>
          <span v-if="semanticContext.showSelectStarHint" class="query-semantic-pill query-semantic-pill-info">
            <span>{{ t("querySemanticSelectStar") }}</span>
          </span>
        </div>
        <div v-if="semanticContext.table" class="query-semantic-actions">
          <button
            type="button"
            class="query-semantic-link"
            @click="openTable(semanticContext.table.name)"
          >
            <Icon name="table" :size="12" />
            <span>{{ t("querySemanticViewTable") }}</span>
          </button>
          <button
            type="button"
            class="query-semantic-link"
            @click="openLineageForTable(semanticContext.table.name)"
          >
            <Icon name="arrowRight" :size="12" />
            <span>{{ t("querySemanticViewLineage") }}</span>
          </button>
        </div>
      </div>

      <div v-if="error" class="query-error query-error-box" role="alert">
        <ErrorBanner
          :title="errorTitle"
          :summary="errorHint || error.message"
          :detail="!errorIsLimitInSubquery && errorHint ? error.message : undefined"
        />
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
                <td
                  v-for="(value, cellIndex) in row"
                  :key="cellIndex"
                  class="mono tabular"
                  :class="{ 'cell-null': isNullCell(value) }"
                >
                  {{ displayCell(value) }}
                </td>
              </tr>
            </tbody>
          </table>
          <div v-else class="query-result-empty">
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
            <span class="mono query-history-time">{{ formatStamp(entry.executed_at, state.lang) }}</span>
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
            <span class="section-note query-saved-time">{{ formatStamp(entry.updated_at, state.lang) }}</span>
          </button>
        </div>
      </div>
    </div>
    <div v-if="closePending" class="backdrop" @click.self="closePending = null">
      <div
        class="modal-sheet"
        role="alertdialog"
        aria-modal="true"
        :aria-label="t('queryCloseConfirmTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("queryCloseConfirmTitle") }}</div>
          <button
            type="button"
            class="btn btn-sm modal-close"
            :aria-label="t('cancel')"
            @click="closePending = null"
          >
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p>{{ t("queryCloseConfirmBody", closePending.title) }}</p>
          <p class="section-note">{{ t("queryCloseConfirmHint") }}</p>
        </div>
        <div class="modal-foot">
          <button type="button" class="btn" @click="closePending = null">{{ t("cancel") }}</button>
          <button type="button" class="btn btn-danger" @click="confirmCloseTab()">
            {{ t("queryCloseConfirmRun") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
