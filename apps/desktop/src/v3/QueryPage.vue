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
let loadedTabScope = "default";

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
    if (typeof localStorage !== "undefined") return localStorage;
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}

function scopedTabKey(scope: string): string {
  const safe = (scope || "default").trim() || "default";
  return `${TAB_STORAGE_KEY}.${safe}`;
}

function loadTabsSnapshot(scope = "default"): QueryTabsSnapshot {
  const empty: QueryTabsSnapshot = { tabs: [], activeId: "", counter: tabCounter };
  const storage = tabStorage();
  if (!storage) return empty;
  try {
    const raw = storage.getItem(scopedTabKey(scope)) ?? (scope === "default" ? storage.getItem(TAB_STORAGE_KEY) : null);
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

function saveTabsSnapshot(snapshot: QueryTabsSnapshot, scope = "default"): void {
  const storage = tabStorage();
  if (!storage) return;
  try {
    storage.setItem(
      scopedTabKey(scope),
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

const tabStore: QueryTabsSnapshot = loadTabsSnapshot("default");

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
import { computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, onMounted, watch } from "vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import { downloadBlob, tryCopyText } from "./clipboard";
import { tauriQueryBackend } from "../api/query-backend";
import { savedSqlDelete, savedSqlRename } from "../api";
import { validateSql } from "../ipc";
import type { ConnectionTarget, QueryHistoryListResult, SavedSqlEntry, TruncationReason } from "../types";
import { catalogFields, tableDetail, type CatalogColumn } from "./api";
import { aiSqlAssist, parseAiError, type AiSqlAssistView } from "./api/ai";
import { maskCellValue, maskDisplayCellValue } from "./activeMask";
import {
  activeConnection,
  detail,
  openLineageForTable,
  openTable,
  overview,
  prefs,
  projectRoot,
  state,
  showToast,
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
import { registerDismissable, useModal } from "./useModal";
import { useVirtualList } from "./composables/useVirtualList";
import type { CatalogTable } from "./api";

const limit = ref(prefs.defaultLimit);
const timeout = ref(prefs.defaultTimeout);
const history = ref<QueryHistoryListResult | null>(null);
const saved = ref<SavedSqlEntry[]>([]);
const renamingSavedPath = ref<string | null>(null);
const renamingSavedName = ref("");
const savedActionBusy = ref(false);
const confirmDeleteSavedPath = ref<string | null>(null);
const colWidths = ref<Record<number, number>>({});
let resizingCol: { index: number; startX: number; startWidth: number } | null = null;
const closePending = ref<Tab | null>(null);
const closePendingEl = ref<HTMLElement | null>(null);
const closePendingOpen = computed(() => closePending.value !== null);
const closePendingModal = useModal({
  open: closePendingOpen,
  container: closePendingEl,
  onClose: () => {
    closePending.value = null;
  },
});

const editingTabId = ref("");
const editingTabTitle = ref("");
const tabScopeKey = computed(() => activeConnection.value?.id || "default");

let persistTimer: ReturnType<typeof setTimeout> | null = null;

function persistTabs(): void {
  tabStore.tabs = tabs.value;
  tabStore.activeId = activeId.value;
  saveTabsSnapshot({ tabs: tabs.value, activeId: activeId.value, counter: tabCounter }, tabScopeKey.value);
}

function persistTabsSoon(): void {
  if (persistTimer !== null) clearTimeout(persistTimer);
  persistTimer = setTimeout(() => {
    persistTimer = null;
    persistTabs();
  }, 250);
}

watch(tabs, () => persistTabsSoon(), { deep: true });

function syncTabScope(scope: string): void {
  if (scope === loadedTabScope) return;
  loadedTabScope = scope;
  const restored = loadTabsSnapshot(scope);
  if (restored.tabs.length) {
    tabs.value = restored.tabs;
    activeId.value = restored.activeId;
  } else {
    const first = createTab();
    tabs.value = [first];
    activeId.value = first.id;
  }
  editingTabId.value = "";
  editingTabTitle.value = "";
  sqlParamValues.value = {};
  tabToolStates.clear();
  builderOpen.value = false;
  builderTable.value = "";
  builderColumns.value = [];
  builderFilters.value = [];
  cellPopover.value = null;
}

watch(tabScopeKey, (scope) => {
  syncTabScope(scope);
  void loadHistory();
  void loadSaved();
});

function startTabRename(tab: Tab): void {
  editingTabId.value = tab.id;
  editingTabTitle.value = tab.title;
  void nextTick(() => {
    const input = document.querySelector<HTMLInputElement>(".query-tab-rename-input");
    input?.focus();
    input?.select();
  });
}

function commitTabRename(tab: Tab): void {
  if (editingTabId.value !== tab.id) return;
  const next = editingTabTitle.value.trim();
  if (next) tab.title = next.slice(0, 48);
  editingTabId.value = "";
  editingTabTitle.value = "";
  persistTabs();
}

function cancelTabRename(): void {
  editingTabId.value = "";
  editingTabTitle.value = "";
}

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

function clipVisual(text: string, maxCols: number): string {
  if (visualCols(text) <= maxCols) return text;
  let cols = 0;
  let out = "";
  for (const ch of text) {
    const w = ch.charCodeAt(0) > 0x7f ? 2 : 1;
    if (cols + w > maxCols - 1) return `${out}…`;
    out += ch;
    cols += w;
  }
  return text;
}

function visualCols(text: string): number {
  let w = 0;
  for (const ch of text) {
    w += (ch.codePointAt(0) ?? 0) > 0x2e7f ? 2 : 1;
  }
  return w;
}

function positionCompletion(start: number): void {
  const editor = editorRef.value;
  const sql = editor?.value ?? active.value?.sql ?? "";
  const before = sql.slice(0, Math.max(0, start));
  const lines = before.split("\n");
  const line = lines.length - 1;
  const column = visualCols(lines[lines.length - 1]);
  const size = prefs.editorSize;
  const lineHeight = size * 1.7;
  const charWidth = size * 0.62;
  const top = 12 + (line + 1) * lineHeight - (editor?.scrollTop ?? 0);
  const left = 14 + column * charWidth - (editor?.scrollLeft ?? 0);
  const maxLeft = editor ? Math.max(120, editor.clientWidth - 260) : 480;
  completionPos.value = { top: Math.max(4, top), left: Math.max(4, Math.min(left, maxLeft)) };
}

const fetchedCompletionTables = new Set<string>();

async function ensureTableColumnsForCompletion(qualifier: string): Promise<void> {
  const root = projectRoot.value;
  if (!root || !qualifier) return;
  const aliases = extractAliases(sqlCodeText.value);
  const lower = qualifier.toLowerCase();
  const target = aliases.get(lower) ?? shortTableName(lower);
  const { byFull, byShort } = tableIndex.value;
  const tbl = byFull.get(target) ?? byShort.get(target);
  if (!tbl) return;
  const key = `${root}:${tbl.name.toLowerCase()}`;
  if (fetchedCompletionTables.has(key)) return;
  const hasCols = loadedColumns.value.some(
    (col) => shortTableName(col.table).toLowerCase() === shortTableName(tbl.name).toLowerCase(),
  );
  if (hasCols) {
    fetchedCompletionTables.add(key);
    return;
  }
  fetchedCompletionTables.add(key);
  try {
    const res = await tableDetail(root, tbl.name, false);
    if (Array.isArray(res?.columns) && res.columns.length) {
      loadedColumns.value = [...loadedColumns.value, ...res.columns];
      if (completionOpen.value || editorRef.value) {
        updateCompletion(false);
      }
    }
  } catch {
    fetchedCompletionTables.delete(key);
  }
}

function updateCompletion(manual = false): void {
  const editor = editorRef.value;
  if (!editor) return;
  const sql = editor.value;
  const caret = editor.selectionStart ?? sql.length;
  const wordCtx = getWordContext(sql, caret);
  if (wordCtx.qualifier) {
    void ensureTableColumnsForCompletion(wordCtx.qualifier);
  }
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

const SQL_CLAUSE_KEYWORDS = [
  "LEFT OUTER JOIN",
  "RIGHT OUTER JOIN",
  "FULL OUTER JOIN",
  "LEFT JOIN",
  "RIGHT JOIN",
  "INNER JOIN",
  "FULL JOIN",
  "CROSS JOIN",
  "UNION ALL",
  "GROUP BY",
  "ORDER BY",
  "SELECT",
  "FROM",
  "WHERE",
  "JOIN",
  "HAVING",
  "LIMIT",
  "UNION",
  "OFFSET",
  "WITH",
];

function formatSqlSimple(sql: string): string {
  const src = sql.trim();
  if (!src) return sql;
  let out = "";
  let i = 0;
  let depth = 0;
  const len = src.length;
  const isWordChar = (ch: string) => /[A-Za-z0-9_]/.test(ch);

  while (i < len) {
    const ch = src[i];
    const next = src[i + 1] ?? "";
    if (ch === "'" || ch === '"' || ch === "`") {
      const quote = ch;
      out += ch;
      i += 1;
      while (i < len) {
        const c = src[i];
        out += c;
        i += 1;
        if (c === "\\" && quote === "'" && i < len) {
          out += src[i];
          i += 1;
        } else if (c === quote) {
          if (src[i] === quote) {
            out += src[i];
            i += 1;
          } else {
            break;
          }
        }
      }
      continue;
    }
    if (ch === "-" && next === "-") {
      while (i < len && src[i] !== "\n") {
        out += src[i];
        i += 1;
      }
      if (i < len && src[i] === "\n") {
        out += "\n";
        i += 1;
      }
      continue;
    }
    if (ch === "/" && next === "*") {
      out += "/*";
      i += 2;
      while (i < len && !(src[i] === "*" && src[i + 1] === "/")) {
        out += src[i];
        i += 1;
      }
      if (i < len) {
        out += "*/";
        i += 2;
      }
      continue;
    }
    if (ch === "(") {
      depth += 1;
      out += ch;
      i += 1;
      continue;
    }
    if (ch === ")") {
      depth = Math.max(0, depth - 1);
      out += ch;
      i += 1;
      continue;
    }
    if (depth === 0) {
      if (/[ \t\r\n]/.test(ch)) {
        while (i < len && /[ \t\r\n]/.test(src[i])) i += 1;
        if (out.length && !out.endsWith("\n") && !out.endsWith(" ")) out += " ";
        continue;
      }
      const prevChar = i > 0 ? src[i - 1] : "";
      if (!isWordChar(prevChar)) {
        const sliceUpper = src.slice(i, i + 20).toUpperCase();
        let matched = "";
        for (const kw of SQL_CLAUSE_KEYWORDS) {
          if (sliceUpper.startsWith(kw)) {
            const afterChar = src[i + kw.length] ?? "";
            if (!isWordChar(afterChar)) {
              matched = kw;
              break;
            }
          }
        }
        if (matched) {
          const trimmedOut = out.replace(/[ \t]+$/, "");
          out = trimmedOut.length ? `${trimmedOut}\n${matched}` : matched;
          i += matched.length;
          continue;
        }
      }
    }
    out += ch;
    i += 1;
  }
  return out
    .split("\n")
    .map((line) => line.replace(/[ \t]+$/, ""))
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

function formatActiveSql(): void {
  if (!active.value?.sql.trim() || active.value.running) return;
  const formatted = formatSqlSimple(active.value.sql);
  if (formatted !== active.value.sql) {
    active.value.sql = formatted;
    toast(t("queryFormattedToast"));
  }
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
  if (isBlank || tabs.value.length >= MAX_TABS) {
    current.sql = intent.sql;
    if (intent.title) current.title = intent.title;
  } else {
    const tab = createTab(intent.sql);
    if (intent.title) tab.title = intent.title;
    tabs.value.push(tab);
    activeId.value = tab.id;
  }
  persistTabs();
  pendingSql.value = null;
  pendingQueryIntent.value = null;
  void nextTick(() => editorRef.value?.focus());
}

function loadSqlSafely(sql: string, title?: string): void {
  applyQueryIntent({ sql, title, mode: "replace-empty" });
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
  if (event.shiftKey && event.altKey && event.key.toLowerCase() === "f") {
    event.preventDefault();
    formatActiveSql();
    return;
  }
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "t" && !event.altKey) {
    event.preventDefault();
    addTab();
    return;
  }
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "w" && !event.altKey) {
    if (tabs.value.length > 1) {
      event.preventDefault();
      closeTab(activeId.value);
    }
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
  const table = state.table || overview.value?.tables?.[0]?.name || "orders";
  const lowerTable = table.toLowerCase();
  const shortTable = lowerTable.split(".").pop() ?? lowerTable;
  const matchTable = (col: { table: string }) => {
    const colTable = col.table.toLowerCase();
    return colTable === lowerTable || (colTable.split(".").pop() ?? colTable) === shortTable;
  };
  const loadedMatches = loadedColumns.value.filter(matchTable);
  const cols = (loadedMatches.length ? loadedMatches : (detail.value?.columns ?? []).filter(matchTable)).slice(0, 6);
  const nullRateSql = cols.length
    ? `SELECT COUNT(*) AS total_rows, ${cols.map((col) => `SUM(CASE WHEN ${col.name} IS NULL THEN 1 ELSE 0 END) AS ${col.name.replace(/[^A-Za-z0-9_]/g, "_")}_nulls`).join(", ")} FROM ${table}`
    : `SELECT COUNT(*) AS total_rows FROM ${table}`;
  return [
    { key: "presetTableStat", sql: `select * from ${table} limit 50` },
    { key: "presetNullRate", sql: nullRateSql },
    { key: "presetRecentRows", sql: `select * from ${table} order by 1 desc limit 50` },
  ];
});

const aiBarOpen = ref(false);
const aiPrompt = ref("");
const aiBusy = ref(false);
const aiResult = ref<AiSqlAssistView | null>(null);
const aiError = ref("");

async function runAiSqlAssist(mode: "generate" | "fix"): Promise<void> {
  const tab = active.value;
  if (!tab || aiBusy.value) return;
  const promptText = aiPrompt.value.trim();
  const errText = mode === "fix" ? (error.value?.message ?? "") : "";
  if (mode === "generate" && !promptText) return;
  if (mode === "fix") aiBarOpen.value = true;
  aiBusy.value = true;
  aiError.value = "";
  try {
    const res = await aiSqlAssist({
      project_root: projectRoot.value,
      prompt: promptText || (mode === "fix" ? qText("修复当前 SQL 错误", "Fix the current SQL error") : ""),
      current_sql: tab.sql ?? "",
      error_message: errText,
      dialect: activeConnection.value?.type_key ?? "",
      focus_table: state.table || referencedTables.value[0]?.name || overview.value?.tables?.[0]?.name || "",
    });
    if (res.sql && res.sql.trim()) {
      tab.sql = res.sql.trim();
      caretPos.value = tab.sql.length;
    }
    aiResult.value = res;
  } catch (reason) {
    const parsed = parseAiError(reason);
    const code = parsed?.code ?? "";
    if (code === "not_configured" || code === "unauthorized" || code === "feature_disabled") {
      aiError.value = t("queryAiNotConfigured");
      showToast(t("queryAiNotConfigured"), {
        tone: "warn",
        action: {
          label: t("queryAiOpenSettings"),
          onClick: () => {
            state.settingsSection = "ai";
            state.settingsOpen = true;
          },
        },
      });
    } else {
      aiError.value = parsed?.message || String(reason);
    }
  } finally {
    aiBusy.value = false;
  }
}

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

const sqlParamValues = ref<Record<string, string>>({});

function detectSqlParams(sql: string): string[] {
  const found: string[] = [];
  const seen = new Set<string>();
  const add = (name: string) => {
    const key = name.trim();
    if (!key || seen.has(key)) return;
    seen.add(key);
    found.push(key);
  };
  let i = 0;
  const len = sql.length;
  while (i < len) {
    const ch = sql[i];
    const next = sql[i + 1] ?? "";
    if (ch === "'" || ch === '"' || ch === "`") {
      const quote = ch;
      i += 1;
      while (i < len) {
        const c = sql[i];
        i += 1;
        if (c === "\\" && quote === "'" && i < len) {
          i += 1;
        } else if (c === quote) {
          if (sql[i] === quote) i += 1;
          else break;
        }
      }
      continue;
    }
    if (ch === "-" && next === "-") {
      while (i < len && sql[i] !== "\n") i += 1;
      continue;
    }
    if (ch === "/" && next === "*") {
      i += 2;
      while (i < len && !(sql[i] === "*" && sql[i + 1] === "/")) i += 1;
      i += 2;
      continue;
    }
    if (ch === "{" && next === "{") {
      const end = sql.indexOf("}}", i + 2);
      if (end !== -1) {
        const inner = sql.slice(i + 2, end).trim();
        if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(inner)) add(inner);
        i = end + 2;
        continue;
      }
    }
    if (ch === ":" && next !== ":" && (i === 0 || sql[i - 1] !== ":")) {
      const match = /^:([A-Za-z_][A-Za-z0-9_]*)/.exec(sql.slice(i));
      if (match) {
        add(match[1]);
        i += match[0].length;
        continue;
      }
    }
    i += 1;
  }
  return found;
}

function substituteSqlParams(sql: string, values: Record<string, string>): string {
  let out = "";
  let i = 0;
  const len = sql.length;
  while (i < len) {
    const ch = sql[i];
    const next = sql[i + 1] ?? "";
    if (ch === "'" || ch === '"' || ch === "`") {
      const quote = ch;
      out += ch;
      i += 1;
      while (i < len) {
        const c = sql[i];
        out += c;
        i += 1;
        if (c === "\\" && quote === "'" && i < len) {
          out += sql[i];
          i += 1;
        } else if (c === quote) {
          if (sql[i] === quote) {
            out += sql[i];
            i += 1;
          } else {
            break;
          }
        }
      }
      continue;
    }
    if (ch === "-" && next === "-") {
      while (i < len && sql[i] !== "\n") {
        out += sql[i];
        i += 1;
      }
      continue;
    }
    if (ch === "/" && next === "*") {
      out += "/*";
      i += 2;
      while (i < len && !(sql[i] === "*" && sql[i + 1] === "/")) {
        out += sql[i];
        i += 1;
      }
      if (i < len) {
        out += "*/";
        i += 2;
      }
      continue;
    }
    if (ch === "{" && next === "{") {
      const end = sql.indexOf("}}", i + 2);
      if (end !== -1) {
        const inner = sql.slice(i + 2, end).trim();
        if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(inner) && values[inner] !== undefined && values[inner] !== "") {
          out += values[inner];
          i = end + 2;
          continue;
        }
      }
    }
    if (ch === ":" && next !== ":" && (i === 0 || sql[i - 1] !== ":")) {
      const match = /^:([A-Za-z_][A-Za-z0-9_]*)/.exec(sql.slice(i));
      if (match && values[match[1]] !== undefined && values[match[1]] !== "") {
        out += values[match[1]];
        i += match[0].length;
        continue;
      }
    }
    out += ch;
    i += 1;
  }
  return out;
}

const detectedParams = computed(() => detectSqlParams(active.value?.sql ?? ""));
const boundParamsCount = computed(
  () => detectedParams.value.filter((name) => (sqlParamValues.value[name] ?? "").trim() !== "").length,
);

async function run(): Promise<void> {
  const tab = active.value;
  if (!tab || !validation.value.ok || tab.running) return;
  if (!activeConnection.value) {
    tab.error = { message: t("emptyTitle"), code: null, suggestion: null };
    return;
  }
  const rawSql = tab.sql;
  const sql = detectedParams.value.length ? substituteSqlParams(rawSql, sqlParamValues.value) : rawSql;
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
    tab.baseline = rawSql;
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

function startRenameSaved(entry: SavedSqlEntry): void {
  confirmDeleteSavedPath.value = null;
  renamingSavedPath.value = entry.path;
  renamingSavedName.value = entry.title.replace(/\.sql$/i, "");
}

function cancelRenameSaved(): void {
  renamingSavedPath.value = null;
  renamingSavedName.value = "";
}

async function submitRenameSaved(entry: SavedSqlEntry): Promise<void> {
  const root = projectRoot.value;
  const nextName = renamingSavedName.value.trim();
  if (!root || !nextName || savedActionBusy.value) return;
  savedActionBusy.value = true;
  try {
    await savedSqlRename(root, entry.path, nextName);
    cancelRenameSaved();
    await loadSaved();
    toast(t("querySavedRenamed"));
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  } finally {
    savedActionBusy.value = false;
  }
}

async function handleDeleteSaved(entry: SavedSqlEntry): Promise<void> {
  const root = projectRoot.value;
  if (!root || savedActionBusy.value) return;
  if (confirmDeleteSavedPath.value !== entry.path) {
    renamingSavedPath.value = null;
    confirmDeleteSavedPath.value = entry.path;
    return;
  }
  savedActionBusy.value = true;
  try {
    await savedSqlDelete(root, entry.path);
    confirmDeleteSavedPath.value = null;
    await loadSaved();
    toast(t("querySavedDeleted"));
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  } finally {
    savedActionBusy.value = false;
  }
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
  tabToolStates.delete(id);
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

const privacyDemoMask = ref(false);

const sensitiveMaskColumns = computed<Set<string>>(() => {
  const set = new Set<string>();
  for (const col of [...loadedColumns.value, ...(detail.value?.columns ?? [])]) {
    if (!isSensitiveColumn(col)) continue;
    const lower = col.name.trim().toLowerCase();
    if (!lower) continue;
    set.add(lower);
    set.add(lower.split(".").pop() ?? lower);
  }
  return set;
});

watch(privacyDemoMask, () => {
  cellPopover.value = null;
});

function displayCell(value: unknown, colName?: string): string {
  if (isNullCell(value)) return t("queryCellNull");
  const raw = rawCell(value);
  if (!privacyDemoMask.value) return raw;
  return colName ? maskCellValue(raw, colName, sensitiveMaskColumns.value) : maskDisplayCellValue(raw);
}

function exportCellText(value: unknown, colName: string): string {
  if (isNullCell(value)) return "";
  const raw = rawCell(value);
  return privacyDemoMask.value ? maskCellValue(raw, colName, sensitiveMaskColumns.value) : raw;
}

function mdCell(text: string): string {
  return text.replace(/\|/g, "\\|").replace(/\r?\n/g, "<br>");
}

function visibleExportColumns(): { index: number; name: string }[] {
  const result = resultView();
  if (!result) return [];
  return visibleColumnIndices.value
    .filter((index) => index >= 0 && index < result.columns.length)
    .map((index) => ({ index, name: result.columns[index].name }));
}

function markdown(): string {
  const cols = visibleExportColumns();
  if (!cols.length) return "";
  const head = `| ${cols.map((column) => mdCell(column.name)).join(" | ")} |`;
  const sep = `| ${cols.map(() => "---").join(" | ")} |`;
  const body = displayResultRows.value.map(
    ({ row }) => `| ${cols.map((column) => mdCell(exportCellText(row[column.index], column.name))).join(" | ")} |`,
  );
  return [head, sep, ...body].join("\n");
}

async function copyMarkdown(): Promise<void> {
  if (!(await tryCopyText(markdown()))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

function csvCell(text: string): string {
  return `"${text.replace(/"/g, '""')}"`;
}

function buildCsvText(): string {
  const cols = visibleExportColumns();
  if (!cols.length) return "";
  const lines = [cols.map((column) => csvCell(column.name)).join(",")];
  for (const { row } of displayResultRows.value) {
    lines.push(cols.map((column) => csvCell(exportCellText(row[column.index], column.name))).join(","));
  }
  return lines.join("\n");
}

async function copyCsv(): Promise<void> {
  const text = buildCsvText();
  if (!text) return;
  if (!(await tryCopyText(text))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

function typedCellValue(value: unknown): unknown {
  if (isNullCell(value)) return null;
  if (typeof value === "object" && value !== null) {
    const tagged = value as { kind?: string; value?: unknown };
    if (tagged.kind === "integer" || tagged.kind === "float" || tagged.kind === "number") {
      const num = Number(tagged.value);
      return Number.isFinite(num) ? num : String(tagged.value ?? "");
    }
    if (tagged.kind === "boolean" || tagged.kind === "bool") {
      return Boolean(tagged.value);
    }
    if (tagged.kind) return tagged.value ?? "";
  }
  return value;
}

function uniqueColumnKeys(columns: { name: string }[]): string[] {
  const seen = new Map<string, number>();
  return columns.map((column) => {
    const base = column.name || "col";
    const count = seen.get(base) ?? 0;
    seen.set(base, count + 1);
    return count === 0 ? base : `${base}_${count + 1}`;
  });
}

function buildRowObject(row: unknown[], columns: { name: string }[]): Record<string, unknown> {
  const keys = uniqueColumnKeys(columns);
  const record: Record<string, unknown> = {};
  for (let i = 0; i < keys.length; i++) {
    const val = row[i];
    if (privacyDemoMask.value && !isNullCell(val)) {
      record[keys[i]] = maskCellValue(rawCell(val), columns[i]?.name, sensitiveMaskColumns.value);
    } else {
      record[keys[i]] = typedCellValue(val);
    }
  }
  return record;
}

async function copyJson(): Promise<void> {
  const cols = visibleExportColumns();
  if (!cols.length) return;
  const colDefs = cols.map((column) => ({ name: column.name }));
  const payload = displayResultRows.value.map(({ row }) =>
    buildRowObject(
      cols.map((column) => row[column.index]),
      colDefs,
    ),
  );
  if (!(await tryCopyText(JSON.stringify(payload, null, 2)))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

function downloadCsv(): void {
  const text = buildCsvText();
  if (!text) return;
  downloadBlob(new Blob([`\ufeff${text}`], { type: "text/csv" }), "query-result.csv");
}

function sqlLiteralForCell(value: unknown, dataType?: string | null): string {
  if (isNullCell(value)) return "NULL";
  const typed = typedCellValue(value);
  if (typeof typed === "number" && Number.isFinite(typed)) return String(typed);
  if (typeof typed === "boolean") return typed ? "TRUE" : "FALSE";
  const text = rawCell(value);
  const isNumType = Boolean(dataType && /int|num|dec|float|double|real|bigint/i.test(dataType));
  if (isNumType && text.trim() !== "" && Number.isFinite(Number(text))) return text.trim();
  return `'${text.replace(/'/g, "''")}'`;
}

async function copyWhereIn(): Promise<void> {
  const result = resultView();
  if (!result || !result.columns.length || !result.rows.length) return;
  const colIdx =
    profileCol.value !== null && result.columns[profileCol.value]
      ? profileCol.value
      : sortCol.value !== null && result.columns[sortCol.value]
        ? sortCol.value
        : 0;
  const col = result.columns[colIdx];
  const seen = new Set<string>();
  const literals: string[] = [];
  for (const { row } of displayResultRows.value) {
    const cell = row[colIdx];
    if (isNullCell(cell)) continue;
    const key = rawCell(cell);
    if (seen.has(key)) continue;
    seen.add(key);
    literals.push(sqlLiteralForCell(cell, col.data_type));
    if (literals.length >= 200) break;
  }
  if (!literals.length) return;
  if (!(await tryCopyText(`WHERE ${col.name} IN (${literals.join(", ")})`))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("queryWhereInCopied", col.name, literals.length));
}

async function copyInsertSql(): Promise<void> {
  const result = resultView();
  if (!result || !result.columns.length || !result.rows.length) return;
  const tableName = referencedTables.value[0]?.name ?? "target_table";
  const colsList = result.columns.map((column) => column.name).join(", ");
  const rows = displayResultRows.value.slice(0, 200);
  const lines = rows.map(({ row }) => {
    const vals = result.columns.map((column, i) => sqlLiteralForCell(row[i], column.data_type)).join(", ");
    return `INSERT INTO ${tableName} (${colsList}) VALUES (${vals});`;
  });
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("queryInsertCopied", lines.length));
}

const hiddenCols = ref<Set<number>>(new Set());
const pinnedCols = ref<number[]>([]);
const colPickerOpen = ref(false);
const colPickerRef = ref<HTMLElement | null>(null);

const visibleColumnIndices = computed<number[]>(() => {
  const result = resultView();
  if (!result) return [];
  const pinnedSet = new Set(pinnedCols.value);
  const pinnedOrder = pinnedCols.value.filter((idx) => idx >= 0 && idx < result.columns.length && !hiddenCols.value.has(idx));
  const rest: number[] = [];
  for (let i = 0; i < result.columns.length; i += 1) {
    if (!pinnedSet.has(i) && !hiddenCols.value.has(i)) rest.push(i);
  }
  return [...pinnedOrder, ...rest];
});

function isColHidden(colIndex: number): boolean {
  return hiddenCols.value.has(colIndex);
}

function toggleColumnVisibility(colIndex: number): void {
  const next = new Set(hiddenCols.value);
  if (next.has(colIndex)) next.delete(colIndex);
  else {
    const total = resultView()?.columns.length ?? 0;
    if (total - next.size <= 1) return;
    next.add(colIndex);
    pinnedCols.value = pinnedCols.value.filter((idx) => idx !== colIndex);
  }
  hiddenCols.value = next;
}

function showAllColumns(): void {
  hiddenCols.value = new Set();
}

function isColPinned(colIndex: number): boolean {
  return pinnedCols.value.includes(colIndex);
}

function togglePinCol(colIndex: number): void {
  if (pinnedCols.value.includes(colIndex)) {
    pinnedCols.value = pinnedCols.value.filter((idx) => idx !== colIndex);
  } else {
    pinnedCols.value = [...pinnedCols.value, colIndex];
  }
}

function pinnedLeftPx(colIndex: number): string | undefined {
  const pos = pinnedCols.value.indexOf(colIndex);
  if (pos === -1) return undefined;
  let offset = 0;
  for (let i = 0; i < pos; i += 1) {
    const prev = pinnedCols.value[i];
    offset += colWidths.value[prev] ?? 160;
  }
  return `${offset}px`;
}

function thStyle(colIndex: number): Record<string, string> | undefined {
  const style: Record<string, string> = {};
  if (isColPinned(colIndex)) {
    const left = pinnedLeftPx(colIndex);
    if (left) style.left = left;
  }
  const w = colWidths.value[colIndex];
  if (w) {
    style.width = `${w}px`;
    style.minWidth = `${w}px`;
    style.maxWidth = `${w}px`;
  }
  return Object.keys(style).length ? style : undefined;
}

function onColResizeMove(event: MouseEvent): void {
  if (!resizingCol) return;
  const next = Math.max(64, Math.min(960, Math.round(resizingCol.startWidth + (event.clientX - resizingCol.startX))));
  colWidths.value = { ...colWidths.value, [resizingCol.index]: next };
}

function onColResizeEnd(): void {
  resizingCol = null;
  window.removeEventListener("mousemove", onColResizeMove);
  window.removeEventListener("mouseup", onColResizeEnd);
}

function startColResize(colIndex: number, event: MouseEvent): void {
  const th = (event.currentTarget as HTMLElement | null)?.closest("th");
  const measured = th ? th.getBoundingClientRect().width : 160;
  resizingCol = {
    index: colIndex,
    startX: event.clientX,
    startWidth: colWidths.value[colIndex] ?? Math.max(64, Math.round(measured)),
  };
  window.addEventListener("mousemove", onColResizeMove);
  window.addEventListener("mouseup", onColResizeEnd);
}

function resetColWidth(colIndex: number): void {
  if (!(colIndex in colWidths.value)) return;
  const next = { ...colWidths.value };
  delete next[colIndex];
  colWidths.value = next;
}

interface QuerySnapshot {
  columns: string[];
  rows: string[][];
}

const snapshot = ref<QuerySnapshot | null>(null);
const compareSnapshot = ref(false);

const snapshotCompatible = computed(() => {
  const snap = snapshot.value;
  const result = resultView();
  if (!snap || !result) return false;
  if (snap.columns.length !== result.columns.length) return false;
  return snap.columns.every((name, idx) => name === result.columns[idx].name);
});

const snapshotDiff = computed(() => {
  const snap = snapshot.value;
  const result = resultView();
  const changedCells = new Set<string>();
  const addedRows = new Set<number>();
  let added = 0;
  let changed = 0;
  let removed = 0;
  if (!compareSnapshot.value || !snap || !result || !snapshotCompatible.value) {
    return { active: false, added, changed, removed, changedCells, addedRows };
  }
  const curRows = result.rows;
  const maxLen = Math.max(snap.rows.length, curRows.length);
  for (let r = 0; r < maxLen; r += 1) {
    if (r >= snap.rows.length) {
      added += 1;
      addedRows.add(r);
      continue;
    }
    if (r >= curRows.length) {
      removed += 1;
      continue;
    }
    let rowChanged = false;
    for (let c = 0; c < result.columns.length; c += 1) {
      const oldVal = snap.rows[r][c] ?? "";
      const newVal = isNullCell(curRows[r][c]) ? "__NULL__" : rawCell(curRows[r][c]);
      if (oldVal !== newVal) {
        changedCells.add(`${r}:${c}`);
        rowChanged = true;
      }
    }
    if (rowChanged) changed += 1;
  }
  return { active: true, added, changed, removed, changedCells, addedRows };
});

function pinSnapshot(): void {
  const result = resultView();
  if (!result) return;
  snapshot.value = {
    columns: result.columns.map((c) => c.name),
    rows: result.rows.map((row) => row.map((cell) => (isNullCell(cell) ? "__NULL__" : rawCell(cell)))),
  };
  compareSnapshot.value = false;
  toast(t("querySnapshotPinned"));
}

function clearSnapshot(): void {
  snapshot.value = null;
  compareSnapshot.value = false;
}

function toggleCompareSnapshot(): void {
  if (!snapshot.value || !snapshotCompatible.value) {
    toast(t("querySnapshotMismatch"));
    return;
  }
  compareSnapshot.value = !compareSnapshot.value;
}

function onColPickerDocClick(event: MouseEvent): void {
  if (!colPickerOpen.value) return;
  const target = event.target as Node | null;
  if (colPickerRef.value && target && !colPickerRef.value.contains(target)) {
    colPickerOpen.value = false;
  }
}

const resultQuery = ref("");
const sortCol = ref<number | null>(null);
const sortDir = ref<"asc" | "desc" | null>(null);
const profileCol = ref<number | null>(null);
const historyQuery = ref("");
const historyStatusFilter = ref<"all" | "ok" | "fail">("all");

function toggleSort(colIndex: number): void {
  if (sortCol.value !== colIndex) {
    sortCol.value = colIndex;
    sortDir.value = "asc";
  } else if (sortDir.value === "asc") {
    sortDir.value = "desc";
  } else {
    sortCol.value = null;
    sortDir.value = null;
  }
}

function toggleColumnProfile(colIndex: number): void {
  profileCol.value = profileCol.value === colIndex ? null : colIndex;
}

const displayResultRows = computed(() => {
  const result = resultView();
  if (!result) return [] as { row: unknown[]; origIndex: number }[];
  const needle = resultQuery.value.trim().toLowerCase();
  const indexed = result.rows
    .map((row, origIndex) => ({ row, origIndex }))
    .filter(({ row }) => {
      if (!needle) return true;
      return row.some((cell) => rawCell(cell).toLowerCase().includes(needle));
    });
  const colIdx = sortCol.value;
  const dir = sortDir.value;
  if (colIdx === null || !dir) return indexed;
  const colMeta = result.columns[colIdx];
  const isNumType = Boolean(colMeta?.data_type && /int|num|dec|float|double|real|bigint/i.test(colMeta.data_type));
  const factor = dir === "asc" ? 1 : -1;
  return indexed.slice().sort((a, b) => {
    const av = a.row[colIdx];
    const bv = b.row[colIdx];
    const aNull = isNullCell(av);
    const bNull = isNullCell(bv);
    if (aNull && bNull) return 0;
    if (aNull) return 1;
    if (bNull) return -1;
    const at = typedCellValue(av);
    const bt = typedCellValue(bv);
    if (typeof at === "number" && typeof bt === "number") {
      return (at - bt) * factor;
    }
    const as = rawCell(av).trim();
    const bs = rawCell(bv).trim();
    if (as !== "" && bs !== "") {
      const an = Number(as);
      const bn = Number(bs);
      if (Number.isFinite(an) && Number.isFinite(bn)) return (an - bn) * factor;
    }
    if (isNumType) {
      const an = Number(as);
      const bn = Number(bs);
      if (Number.isFinite(an) && Number.isFinite(bn)) return (an - bn) * factor;
    }
    return rawCell(av).localeCompare(rawCell(bv), undefined, { numeric: true, sensitivity: "base" }) * factor;
  });
});

const {
  containerRef: resultScrollRef,
  visibleItems: virtualResultItems,
  topPad: resultTopPad,
  bottomPad: resultBottomPad,
  onScroll: onResultScroll,
} = useVirtualList(displayResultRows, { itemHeight: 32, overscan: 16, minVirtualizeCount: 80 });

const activeColumnProfile = computed(() => {
  const result = resultView();
  const idx = profileCol.value;
  if (!result || idx === null || !result.columns[idx]) return null;
  const rows = displayResultRows.value;
  const total = rows.length;
  let nonNullCount = 0;
  const distinct = new Set<string>();
  const nums: number[] = [];
  let allNumeric = true;
  for (const { row } of rows) {
    const cell = row[idx];
    if (isNullCell(cell)) continue;
    nonNullCount += 1;
    const text = rawCell(cell);
    distinct.add(text);
    const typed = typedCellValue(cell);
    const n = typeof typed === "number" ? typed : text.trim() !== "" ? Number(text) : NaN;
    if (Number.isFinite(n)) nums.push(n);
    else allNumeric = false;
  }
  const nonNullPct = total ? ((nonNullCount / total) * 100).toFixed(1) : "0.0";
  const hasRange = allNumeric && nums.length > 0;
  let minVal = "";
  let maxVal = "";
  if (hasRange) {
    let mn = nums[0];
    let mx = nums[0];
    for (const v of nums) {
      if (v < mn) mn = v;
      if (v > mx) mx = v;
    }
    minVal = String(mn);
    maxVal = String(mx);
  }
  return {
    name: result.columns[idx].name,
    dataType: result.columns[idx].data_type,
    total,
    nonNullCount,
    nonNullPct,
    distinctCount: distinct.size,
    hasRange,
    minVal,
    maxVal,
  };
});

const filteredHistory = computed(() => {
  const list = history.value?.entries ?? [];
  const needle = historyQuery.value.trim().toLowerCase();
  return list.filter((entry) => {
    if (historyStatusFilter.value === "ok" && !entry.success) return false;
    if (historyStatusFilter.value === "fail" && entry.success) return false;
    if (!needle) return true;
    return entry.sql.toLowerCase().includes(needle);
  });
});

const inspectedRowIndex = ref<number | null>(null);
const inspectorEl = ref<HTMLElement | null>(null);
const inspectorOpen = computed(() => inspectedRowIndex.value !== null);
const inspectorModal = useModal({
  open: inspectorOpen,
  container: inspectorEl,
  onClose: () => {
    closeRowInspector();
  },
});
const inspectorFilter = ref("");

const inspectedRowFields = computed(() => {
  const result = resultView();
  const idx = inspectedRowIndex.value;
  if (!result || idx === null || idx < 0 || idx >= result.rows.length) return [];
  const row = result.rows[idx];
  const needle = inspectorFilter.value.trim().toLowerCase();
  return result.columns
    .map((column, colIndex) => {
      const raw = row[colIndex];
      const isNull = isNullCell(raw);
      const masked = isNull ? "" : exportCellText(raw, column.name);
      const text = isNull ? t("queryCellNull") : masked;
      return {
        key: `${colIndex}-${column.name}`,
        name: column.name,
        dataType: column.data_type,
        isNull,
        text,
        copyValue: masked,
      };
    })
    .filter((item) => !needle || item.name.toLowerCase().includes(needle) || item.text.toLowerCase().includes(needle));
});

const inspectedRowCount = computed(() => resultView()?.rows.length ?? 0);

function openRowInspector(index: number): void {
  const sel = typeof window !== "undefined" ? window.getSelection()?.toString() : "";
  if (sel && sel.trim().length > 0) return;
  inspectedRowIndex.value = index;
}

function closeRowInspector(): void {
  inspectedRowIndex.value = null;
  inspectorFilter.value = "";
}

function stepRowInspector(delta: -1 | 1): void {
  const idx = inspectedRowIndex.value;
  const total = inspectedRowCount.value;
  if (idx === null || total === 0) return;
  const next = idx + delta;
  if (next < 0 || next >= total) return;
  inspectedRowIndex.value = next;
}

async function copyInspectedField(value: string): Promise<void> {
  if (!(await tryCopyText(value))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

async function copyInspectedRowJson(): Promise<void> {
  const result = resultView();
  const idx = inspectedRowIndex.value;
  if (!result || idx === null || !result.rows[idx]) return;
  const obj = buildRowObject(result.rows[idx], result.columns);
  if (!(await tryCopyText(JSON.stringify(obj, null, 2)))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

function onInspectorKey(event: KeyboardEvent): void {
  if (inspectedRowIndex.value === null || !inspectorModal.isTop()) return;
  const target = event.target as HTMLElement | null;
  const tag = target?.tagName?.toLowerCase() ?? "";
  if (tag === "input" || tag === "textarea" || tag === "select") return;
  if (event.altKey && event.key === "ArrowUp") {
    event.preventDefault();
    stepRowInspector(-1);
  } else if (event.altKey && event.key === "ArrowDown") {
    event.preventDefault();
    stepRowInspector(1);
  }
}

interface LocalSqlSnippet {
  id: string;
  title: string;
  sql: string;
  updatedAt: number;
}

const SNIPPET_STORAGE_KEY = "dbcanon.v3.querySnippets";
const MAX_LOCAL_SNIPPETS = 30;

function readLocalSnippets(): LocalSqlSnippet[] {
  try {
    const raw = localStorage.getItem(SNIPPET_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((item) => item && typeof item.title === "string" && typeof item.sql === "string")
      .slice(0, MAX_LOCAL_SNIPPETS);
  } catch {
    return [];
  }
}

const localSnippets = ref<LocalSqlSnippet[]>(readLocalSnippets());
const snippetFormOpen = ref(false);
const snippetTitleInput = ref("");

function persistLocalSnippets(): void {
  try {
    localStorage.setItem(SNIPPET_STORAGE_KEY, JSON.stringify(localSnippets.value.slice(0, MAX_LOCAL_SNIPPETS)));
  } catch {
    undefined;
  }
}

function openSnippetForm(): void {
  snippetFormOpen.value = !snippetFormOpen.value;
  if (snippetFormOpen.value) {
    const firstLine = active.value.sql.trim().split(/\r?\n/)[0] ?? "";
    snippetTitleInput.value = firstLine.slice(0, 32);
  }
}

function saveLocalSnippet(): void {
  const sql = active.value.sql.trim();
  if (!sql) return;
  const title = snippetTitleInput.value.trim() || sql.split(/\r?\n/)[0].slice(0, 32) || "SQL";
  const now = Date.now();
  const next = localSnippets.value.filter((item) => item.sql.trim() !== sql);
  next.unshift({ id: `snip-${now}`, title, sql, updatedAt: now });
  localSnippets.value = next.slice(0, MAX_LOCAL_SNIPPETS);
  persistLocalSnippets();
  snippetFormOpen.value = false;
  snippetTitleInput.value = "";
  toast(t("querySnippetSavedToast"));
}

function removeLocalSnippet(id: string): void {
  localSnippets.value = localSnippets.value.filter((item) => item.id !== id);
  persistLocalSnippets();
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

const qText = (zh: string, en: string): string => (state.lang === "zh" ? zh : en);

interface SqlLintItem {
  id: string;
  tone: "warn" | "info";
  message: string;
  fixable?: boolean;
}

const sqlLintWarnings = computed<SqlLintItem[]>(() => {
  const code = sqlCodeText.value.trim();
  if (!code) return [];
  const items: SqlLintItem[] = [];
  const isSelect = /^\s*(?:with\b[\s\S]+?\bselect\b|select\b)/i.test(code);
  const hasLimit = /\b(?:limit\s+\d+|fetch\s+first\s+\d+\s+rows?\s+only|select\s+top\s+\d+)\b/i.test(code);
  if (isSelect && sqlHasSelectStar.value && !hasLimit) {
    items.push({
      id: "select_star_no_limit",
      tone: "warn",
      message: qText("SELECT * 未包含 LIMIT，可能返回大量数据", "SELECT * without LIMIT may scan too many rows"),
      fixable: true,
    });
  } else if (isSelect && !hasLimit) {
    items.push({
      id: "missing_limit",
      tone: "info",
      message: qText("SELECT 语句未包含 LIMIT", "SELECT query has no LIMIT clause"),
      fixable: true,
    });
  }
  if (/\bcross\s+join\b/i.test(code)) {
    items.push({
      id: "cross_join",
      tone: "warn",
      message: qText("检测到 CROSS JOIN，请确认是否会产生笛卡尔积", "CROSS JOIN detected; check for Cartesian product"),
    });
  } else if (/\bfrom\s+[a-z0-9_$.`"\[\]]+(?:\s+(?:as\s+)?[a-z0-9_]+)?\s*,\s*[a-z0-9_$.`"\[\]]+/i.test(code)) {
    items.push({
      id: "comma_join",
      tone: "warn",
      message: qText("检测到逗号隐式连接，建议使用显式 JOIN", "Comma join detected; prefer explicit JOIN"),
    });
  }
  const unbound = detectedParams.value.filter((name) => !(sqlParamValues.value[name] ?? "").trim());
  if (unbound.length) {
    items.push({
      id: "unbound_params",
      tone: "warn",
      message: qText(`存在未绑定参数: ${unbound.join(", ")}`, `Unbound parameters: ${unbound.join(", ")}`),
    });
  }
  return items;
});

function appendLimit100(): void {
  const tab = active.value;
  if (!tab) return;
  const trimmed = tab.sql.trimEnd();
  const hasSemi = trimmed.endsWith(";");
  const body = hasSemi ? trimmed.slice(0, -1).trimEnd() : trimmed;
  tab.sql = `${body}\nLIMIT 100${hasSemi ? ";" : ""}`;
  toast(qText("已追加 LIMIT 100", "Appended LIMIT 100"));
}

type ResultViewMode = "table" | "chart" | "pivot";
type ChartType = "bar" | "line" | "hbar" | "donut";

const resultViewMode = ref<ResultViewMode>("table");
const chartType = ref<ChartType>("bar");
const chartLabelCol = ref(0);
const chartValueCol = ref(0);
const chartTopN = ref<10 | 20 | 50>(20);
const chartHoverIdx = ref<number | null>(null);
const chartSvgRef = ref<SVGSVGElement | null>(null);

const chartColumns = computed(() => {
  const result = resultView();
  if (!result) return [] as { index: number; name: string; dataType: string; isNumeric: boolean }[];
  const sample = result.rows.slice(0, 20);
  return result.columns.map((col, index) => {
    const typeMatch = /int|num|dec|float|double|real|bigint/i.test(col.data_type || "");
    let numericHits = 0;
    let nonNullHits = 0;
    for (const row of sample) {
      const cell = row[index];
      if (isNullCell(cell)) continue;
      nonNullHits += 1;
      const typed = typedCellValue(cell);
      const num = typeof typed === "number" ? typed : rawCell(cell).trim() !== "" ? Number(rawCell(cell)) : NaN;
      if (Number.isFinite(num)) numericHits += 1;
    }
    const inferredNumeric = nonNullHits > 0 && numericHits === nonNullHits;
    return { index, name: col.name, dataType: col.data_type, isNumeric: typeMatch || inferredNumeric };
  });
});

function autoSelectChartCols(): void {
  const cols = chartColumns.value;
  if (!cols.length) {
    chartLabelCol.value = 0;
    chartValueCol.value = 0;
    return;
  }
  const numCol = cols.find((col) => col.isNumeric);
  chartValueCol.value = numCol ? numCol.index : cols[Math.min(1, cols.length - 1)].index;
  const lblCol = cols.find((col) => col.index !== chartValueCol.value && !col.isNumeric) ?? cols.find((col) => col.index !== chartValueCol.value);
  chartLabelCol.value = lblCol ? lblCol.index : 0;
  chartHoverIdx.value = null;
}

function formatChartTick(value: number): string {
  if (!Number.isFinite(value)) return "0";
  const abs = Math.abs(value);
  if (abs >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`;
  if (abs >= 1_000) return `${(value / 1_000).toFixed(1)}k`;
  if (Number.isInteger(value)) return String(value);
  return value.toFixed(2);
}

const CHART_W = 720;
const CHART_H = 260;
const CHART_PAD = { top: 20, right: 20, bottom: 52, left: 60 };

const chartSeries = computed(() => {
  const result = resultView();
  if (!result || !result.columns.length) return null;
  const lIdx = Math.min(chartLabelCol.value, result.columns.length - 1);
  const vIdx = Math.min(chartValueCol.value, result.columns.length - 1);
  const items: { label: string; value: number; displayVal: string }[] = [];
  for (const { row } of displayResultRows.value) {
    if (items.length >= chartTopN.value) break;
    const rawV = row[vIdx];
    if (isNullCell(rawV)) continue;
    const typed = typedCellValue(rawV);
    const num = typeof typed === "number" ? typed : Number(rawCell(rawV));
    if (!Number.isFinite(num)) continue;
    const label = isNullCell(row[lIdx]) ? "NULL" : rawCell(row[lIdx]) || "—";
    items.push({ label, value: num, displayVal: rawCell(rawV) });
  }
  if (!items.length) return null;
  let minVal = items[0].value;
  let maxVal = items[0].value;
  let total = 0;
  for (const item of items) {
    if (item.value < minVal) minVal = item.value;
    if (item.value > maxVal) maxVal = item.value;
    total += item.value;
  }
  const yMin = chartType.value === "bar" ? Math.min(0, minVal) : minVal;
  const yMax = maxVal === yMin ? yMin + 1 : maxVal;
  const plotW = CHART_W - CHART_PAD.left - CHART_PAD.right;
  const plotH = CHART_H - CHART_PAD.top - CHART_PAD.bottom;
  const yOf = (v: number) => CHART_PAD.top + plotH - ((v - yMin) / (yMax - yMin)) * plotH;
  const zeroY = yOf(Math.max(yMin, Math.min(yMax, 0)));
  const stepX = plotW / Math.max(1, items.length);
  const barW = Math.max(4, Math.min(40, stepX * 0.68));
  const bars = items.map((item, idx) => {
    const cx = CHART_PAD.left + stepX * idx + stepX / 2;
    const y = yOf(item.value);
    const topY = Math.min(y, zeroY);
    const height = Math.max(2, Math.abs(zeroY - y));
    return {
      idx,
      label: item.label,
      shortLabel: clipVisual(item.label, 12),
      value: item.value,
      displayVal: item.displayVal,
      cx,
      x: cx - barW / 2,
      y: topY,
      valY: y,
      width: barW,
      height,
    };
  });
  const linePoints = bars.map((b) => `${b.cx.toFixed(1)},${b.valY.toFixed(1)}`).join(" ");
  const areaPoints =
    bars.length > 0
      ? `${bars[0].cx.toFixed(1)},${zeroY.toFixed(1)} ${linePoints} ${bars[bars.length - 1].cx.toFixed(1)},${zeroY.toFixed(1)}`
      : "";
  const ticks = [0, 0.25, 0.5, 0.75, 1].map((ratio) => {
    const val = yMin + (yMax - yMin) * ratio;
    return { val, label: formatChartTick(val), y: yOf(val) };
  });
  return {
    labelName: result.columns[lIdx]?.name ?? "",
    valueName: result.columns[vIdx]?.name ?? "",
    items,
    bars,
    linePoints,
    areaPoints,
    ticks,
    zeroY,
    minVal,
    maxVal,
    total,
    avg: total / items.length,
    showXLabelEvery: Math.max(1, Math.ceil(bars.length / 10)),
  };
});

async function copyChartSummary(): Promise<void> {
  const s = chartSeries.value;
  if (!s) return;
  const lines = [
    `### ${s.valueName} by ${s.labelName} (${chartType.value.toUpperCase()}, Top ${s.items.length})`,
    `- Total: ${formatChartTick(s.total)} | Avg: ${formatChartTick(s.avg)} | Min: ${formatChartTick(s.minVal)} | Max: ${formatChartTick(s.maxVal)}`,
    "",
    `| ${s.labelName} | ${s.valueName} |`,
    "| --- | --- |",
    ...s.items.map((item) => `| ${mdCell(item.label)} | ${item.displayVal} |`),
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(qText("已复制图表摘要 (Markdown)", "Copied chart summary (Markdown)"));
}

const CHART_PALETTE = [
  "#3b82f6",
  "#14b8a6",
  "#f59e0b",
  "#8b5cf6",
  "#ec4899",
  "#10b981",
  "#6366f1",
  "#f97316",
  "#06b6d4",
  "#84cc16",
];

const HBAR_W = 720;
const HBAR_ROW_H = 26;
const HBAR_PAD = { top: 14, right: 68, bottom: 14, left: 156 };

const hbarSeries = computed(() => {
  const s = chartSeries.value;
  if (!s) return null;
  const maxAbs = Math.max(1e-9, ...s.items.map((item) => Math.max(0, item.value)));
  const plotW = HBAR_W - HBAR_PAD.left - HBAR_PAD.right;
  const height = Math.max(160, HBAR_PAD.top + HBAR_PAD.bottom + s.items.length * HBAR_ROW_H);
  const rows = s.items.map((item, idx) => {
    const y = HBAR_PAD.top + idx * HBAR_ROW_H;
    const width = Math.max(2, (Math.max(0, item.value) / maxAbs) * plotW);
    return {
      idx,
      label: item.label,
      shortLabel: clipVisual(item.label, 20),
      value: item.value,
      displayVal: item.displayVal,
      x: HBAR_PAD.left,
      y: y + 4,
      cy: y + HBAR_ROW_H / 2 + 4,
      width,
      height: HBAR_ROW_H - 8,
    };
  });
  return { height, rows };
});

function donutArcPath(cx: number, cy: number, rOuter: number, rInner: number, startAngle: number, endAngle: number): string {
  const span = Math.min(Math.PI * 2 - 0.0001, Math.max(0.0001, endAngle - startAngle));
  const eAngle = startAngle + span;
  const large = span > Math.PI ? 1 : 0;
  const x1 = cx + rOuter * Math.cos(startAngle);
  const y1 = cy + rOuter * Math.sin(startAngle);
  const x2 = cx + rOuter * Math.cos(eAngle);
  const y2 = cy + rOuter * Math.sin(eAngle);
  const x3 = cx + rInner * Math.cos(eAngle);
  const y3 = cy + rInner * Math.sin(eAngle);
  const x4 = cx + rInner * Math.cos(startAngle);
  const y4 = cy + rInner * Math.sin(startAngle);
  return `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${rOuter} ${rOuter} 0 ${large} 1 ${x2.toFixed(2)} ${y2.toFixed(2)} L ${x3.toFixed(2)} ${y3.toFixed(2)} A ${rInner} ${rInner} 0 ${large} 0 ${x4.toFixed(2)} ${y4.toFixed(2)} Z`;
}

const donutSeries = computed(() => {
  const s = chartSeries.value;
  if (!s) return null;
  const positive = s.items.map((item, idx) => ({ ...item, idx, v: Math.max(0, item.value) })).filter((item) => item.v > 0);
  const sum = positive.reduce((acc, item) => acc + item.v, 0);
  if (!positive.length || sum <= 0) return null;
  let angle = -Math.PI / 2;
  const slices = positive.map((item, si) => {
    const share = item.v / sum;
    const sweep = share * Math.PI * 2;
    const d = donutArcPath(130, 130, 108, 64, angle, angle + sweep);
    angle += sweep;
    return {
      idx: item.idx,
      label: item.label,
      value: item.value,
      displayVal: item.displayVal,
      pct: (share * 100).toFixed(1),
      color: CHART_PALETTE[si % CHART_PALETTE.length],
      path: d,
    };
  });
  return { total: sum, slices };
});

function downloadChartSvg(): void {
  const el = chartSvgRef.value;
  if (!el) return;
  const serializer = new XMLSerializer();
  let source = serializer.serializeToString(el);
  if (!source.includes("xmlns=")) {
    source = source.replace("<svg", '<svg xmlns="http://www.w3.org/2000/svg"');
  }
  downloadBlob(new Blob([source], { type: "image/svg+xml;charset=utf-8" }), "query-chart.svg");
  toast(qText("已下载图表 SVG", "Downloaded chart SVG"));
}

type PivotAgg = "COUNT" | "SUM" | "AVG" | "MIN" | "MAX";
const pivotRowCol = ref(0);
const pivotColCol = ref(-1);
const pivotValCol = ref(0);
const pivotAgg = ref<PivotAgg>("SUM");

function autoSelectPivotCols(): void {
  const cols = chartColumns.value;
  if (!cols.length) {
    pivotRowCol.value = 0;
    pivotColCol.value = -1;
    pivotValCol.value = 0;
    return;
  }
  const numCol = cols.find((c) => c.isNumeric);
  pivotValCol.value = numCol ? numCol.index : cols[0].index;
  pivotAgg.value = numCol ? "SUM" : "COUNT";
  const nonNumCols = cols.filter((c) => c.index !== pivotValCol.value && !c.isNumeric);
  pivotRowCol.value = nonNumCols[0]?.index ?? cols.find((c) => c.index !== pivotValCol.value)?.index ?? 0;
  pivotColCol.value = nonNumCols[1]?.index ?? -1;
}

function aggValue(values: number[], agg: PivotAgg, rawCount: number): number {
  if (agg === "COUNT") return rawCount;
  if (!values.length) return 0;
  if (agg === "SUM") return values.reduce((a, b) => a + b, 0);
  if (agg === "AVG") return values.reduce((a, b) => a + b, 0) / values.length;
  if (agg === "MIN") return Math.min(...values);
  return Math.max(...values);
}

function formatPivotNum(value: number): string {
  if (!Number.isFinite(value)) return "0";
  if (Number.isInteger(value)) return value.toLocaleString("en-US");
  return value.toLocaleString("en-US", { maximumFractionDigits: 2 });
}

const pivotMatrix = computed(() => {
  const result = resultView();
  if (!result || !result.columns.length || !displayResultRows.value.length) return null;
  const rIdx = Math.min(Math.max(0, pivotRowCol.value), result.columns.length - 1);
  const cIdx = pivotColCol.value >= 0 && pivotColCol.value < result.columns.length ? pivotColCol.value : -1;
  const vIdx = Math.min(Math.max(0, pivotValCol.value), result.columns.length - 1);
  const agg = pivotAgg.value;
  const rowKeys: string[] = [];
  const rowSet = new Set<string>();
  const colKeys: string[] = [];
  const colSet = new Set<string>();
  const cellVals = new Map<string, number[]>();
  const cellCounts = new Map<string, number>();
  const rowAllVals = new Map<string, number[]>();
  const rowAllCounts = new Map<string, number>();
  const colAllVals = new Map<string, number[]>();
  const colAllCounts = new Map<string, number>();
  const grandVals: number[] = [];
  let grandCount = 0;

  const singleColLabel = `${agg}(${result.columns[vIdx]?.name ?? ""})`;
  if (cIdx === -1) {
    colKeys.push(singleColLabel);
    colSet.add(singleColLabel);
  }

  for (const { row } of displayResultRows.value) {
    const rKey = isNullCell(row[rIdx]) ? "NULL" : rawCell(row[rIdx]) || "—";
    const cKey = cIdx === -1 ? singleColLabel : isNullCell(row[cIdx]) ? "NULL" : rawCell(row[cIdx]) || "—";
    if (!rowSet.has(rKey)) {
      rowSet.add(rKey);
      rowKeys.push(rKey);
    }
    if (!colSet.has(cKey)) {
      if (colKeys.length < 40) {
        colSet.add(cKey);
        colKeys.push(cKey);
      } else {
        continue;
      }
    }
    const rawV = row[vIdx];
    const typed = isNullCell(rawV) ? null : typedCellValue(rawV);
    const num = typed === null ? NaN : typeof typed === "number" ? typed : Number(rawCell(rawV));
    const hasNum = Number.isFinite(num);
    const k = `${rKey}\u0000${cKey}`;
    cellCounts.set(k, (cellCounts.get(k) ?? 0) + 1);
    rowAllCounts.set(rKey, (rowAllCounts.get(rKey) ?? 0) + 1);
    colAllCounts.set(cKey, (colAllCounts.get(cKey) ?? 0) + 1);
    grandCount += 1;
    if (hasNum) {
      let arr = cellVals.get(k);
      if (!arr) {
        arr = [];
        cellVals.set(k, arr);
      }
      arr.push(num);
      let rArr = rowAllVals.get(rKey);
      if (!rArr) {
        rArr = [];
        rowAllVals.set(rKey, rArr);
      }
      rArr.push(num);
      let cArr = colAllVals.get(cKey);
      if (!cArr) {
        cArr = [];
        colAllVals.set(cKey, cArr);
      }
      cArr.push(num);
      grandVals.push(num);
    }
  }

  let maxAbsVal = 0;
  const rows = rowKeys.map((rKey) => {
    const cells = colKeys.map((cKey) => {
      const k = `${rKey}\u0000${cKey}`;
      const count = cellCounts.get(k) ?? 0;
      const val = count ? aggValue(cellVals.get(k) ?? [], agg, count) : 0;
      if (count && Math.abs(val) > maxAbsVal) maxAbsVal = Math.abs(val);
      return { colKey: cKey, count, value: val, display: count ? formatPivotNum(val) : "—" };
    });
    const rTotalCount = rowAllCounts.get(rKey) ?? 0;
    const rTotalVal = aggValue(rowAllVals.get(rKey) ?? [], agg, rTotalCount);
    return { rowKey: rKey, cells, total: rTotalVal, totalDisplay: formatPivotNum(rTotalVal) };
  });

  const colTotals = colKeys.map((cKey) => {
    const cCount = colAllCounts.get(cKey) ?? 0;
    const val = aggValue(colAllVals.get(cKey) ?? [], agg, cCount);
    return { colKey: cKey, value: val, display: formatPivotNum(val) };
  });
  const grandTotal = aggValue(grandVals, agg, grandCount);
  const cappedRows = rows.slice(0, 200);
  return {
    rowDimName: result.columns[rIdx]?.name ?? "",
    colDimName: cIdx === -1 ? "" : result.columns[cIdx]?.name ?? "",
    colKeys,
    rows: cappedRows,
    totalRowsCount: rows.length,
    colTotals,
    grandTotalDisplay: formatPivotNum(grandTotal),
    maxAbsVal: maxAbsVal || 1,
    hasMultiCols: cIdx !== -1,
  };
});

function pivotCellStyle(value: number, count: number, maxAbs: number): Record<string, string> | undefined {
  if (!count || maxAbs <= 0 || value === 0) return undefined;
  const ratio = Math.min(1, Math.abs(value) / maxAbs);
  const pct = Math.round(6 + ratio * 24);
  return { background: `color-mix(in srgb, var(--dc-accent) ${pct}%, transparent)` };
}

async function copyPivotMarkdown(): Promise<void> {
  const m = pivotMatrix.value;
  if (!m) return;
  const headers = [m.rowDimName, ...m.colKeys, ...(m.hasMultiCols ? [qText("行合计", "Total")] : [])];
  const sep = headers.map(() => "---");
  const lines = [
    `| ${headers.map(mdCell).join(" | ")} |`,
    `| ${sep.join(" | ")} |`,
    ...m.rows.map((r) => {
      const vals = [r.rowKey, ...r.cells.map((c) => c.display), ...(m.hasMultiCols ? [r.totalDisplay] : [])];
      return `| ${vals.map(mdCell).join(" | ")} |`;
    }),
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(qText("已复制透视表 (Markdown)", "Copied pivot table (Markdown)"));
}

async function copyPivotCsv(): Promise<void> {
  const m = pivotMatrix.value;
  if (!m) return;
  const csvEsc = (v: string) => `"${v.replace(/"/g, '""')}"`;
  const headers = [m.rowDimName, ...m.colKeys, ...(m.hasMultiCols ? ["Total"] : [])];
  const lines = [
    headers.map(csvEsc).join(","),
    ...m.rows.map((r) => {
      const vals = [r.rowKey, ...r.cells.map((c) => (c.count ? String(c.value) : "")), ...(m.hasMultiCols ? [String(r.total)] : [])];
      return vals.map(csvEsc).join(",");
    }),
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(qText("已复制透视表 (CSV)", "Copied pivot table (CSV)"));
}

type BuilderAgg = "NONE" | "COUNT" | "SUM" | "AVG" | "MIN" | "MAX";
type BuilderFilterOp = "=" | "!=" | ">" | ">=" | "<" | "<=" | "LIKE" | "IS NULL" | "IS NOT NULL";
const BUILDER_AGGS: BuilderAgg[] = ["NONE", "COUNT", "SUM", "AVG", "MIN", "MAX"];
const BUILDER_OPS: BuilderFilterOp[] = ["=", "!=", ">", ">=", "<", "<=", "LIKE", "IS NULL", "IS NOT NULL"];

const builderOpen = ref(false);
const builderTable = ref("");
const builderLoadingCols = ref(false);
const builderColumns = ref<{ name: string; dataType: string; selected: boolean; agg: BuilderAgg }[]>([]);
const builderFilters = ref<{ id: number; col: string; op: BuilderFilterOp; val: string }[]>([]);
const builderOrderCol = ref("");
const builderOrderDir = ref<"ASC" | "DESC">("ASC");
const builderLimit = ref<50 | 100 | 500 | 1000>(100);
let builderFilterSeq = 1;

function builderQuoteIdent(name: string): string {
  const key = (activeConnection.value?.type_key ?? "").toLowerCase();
  if (key.includes("mysql") || key.includes("doris")) return `\`${name.replace(/`/g, "``")}\``;
  if (key.includes("sqlserver") || key.includes("mssql")) return `[${name.replace(/]/g, "]]")}]`;
  return `"${name.replace(/"/g, '""')}"`;
}

function builderIsSqlServer(): boolean {
  const key = (activeConnection.value?.type_key ?? "").toLowerCase();
  return key.includes("sqlserver") || key.includes("mssql");
}

function toggleBuilderOpen(): void {
  builderOpen.value = !builderOpen.value;
  if (builderOpen.value && !builderTable.value) {
    const tables = overview.value?.tables ?? [];
    if (tables.length) {
      builderTable.value = tables[0].name;
      void loadBuilderColumns(tables[0].name);
    }
  }
}

async function loadBuilderColumns(tableName: string): Promise<void> {
  builderFilters.value = [];
  builderOrderCol.value = "";
  if (!tableName) {
    builderColumns.value = [];
    return;
  }
  const short = shortTableName(tableName).toLowerCase();
  let cols = loadedColumns.value.filter(
    (c) => c.table.toLowerCase() === tableName.toLowerCase() || shortTableName(c.table).toLowerCase() === short,
  );
  if (!cols.length && projectRoot.value) {
    builderLoadingCols.value = true;
    try {
      const res = await tableDetail(projectRoot.value, tableName, false);
      if (Array.isArray(res?.columns) && res.columns.length) {
        loadedColumns.value = [...loadedColumns.value, ...res.columns];
        cols = res.columns;
      }
    } finally {
      builderLoadingCols.value = false;
    }
  }
  builderColumns.value = cols.map((c, idx) => ({
    name: c.name,
    dataType: c.data_type || "",
    selected: idx < 8,
    agg: "NONE" as BuilderAgg,
  }));
}

function addBuilderFilter(): void {
  const firstCol = builderColumns.value[0]?.name ?? "";
  builderFilters.value.push({ id: builderFilterSeq++, col: firstCol, op: "=", val: "" });
}

function removeBuilderFilter(id: number): void {
  builderFilters.value = builderFilters.value.filter((item) => item.id !== id);
}

function formatBuilderValue(op: BuilderFilterOp, raw: string): string {
  const trimmed = raw.trim();
  if (op !== "LIKE" && /^-?\d+(\.\d+)?$/.test(trimmed)) return trimmed;
  return `'${trimmed.replace(/'/g, "''")}'`;
}

const builderGeneratedSql = computed(() => {
  if (!builderTable.value) return "";
  const isMssql = builderIsSqlServer();
  const tblRef = builderTable.value.includes(".")
    ? builderTable.value
        .split(".")
        .map((part) => builderQuoteIdent(part))
        .join(".")
    : builderQuoteIdent(builderTable.value);
  const picked = builderColumns.value.filter((c) => c.selected);
  const hasAgg = picked.some((c) => c.agg !== "NONE");
  const selectParts = picked.length
    ? picked.map((c) => {
        const q = builderQuoteIdent(c.name);
        if (c.agg === "NONE") return q;
        return `${c.agg}(${q}) AS ${builderQuoteIdent(`${c.agg.toLowerCase()}_${c.name}`)}`;
      })
    : ["*"];
  const groupParts = hasAgg ? picked.filter((c) => c.agg === "NONE").map((c) => builderQuoteIdent(c.name)) : [];
  const whereParts: string[] = [];
  for (const f of builderFilters.value) {
    if (!f.col) continue;
    const q = builderQuoteIdent(f.col);
    if (f.op === "IS NULL" || f.op === "IS NOT NULL") {
      whereParts.push(`${q} ${f.op}`);
    } else if (f.val.trim() !== "") {
      whereParts.push(`${q} ${f.op} ${formatBuilderValue(f.op, f.val)}`);
    }
  }
  const head = isMssql ? `SELECT TOP ${builderLimit.value} ${selectParts.join(", ")}` : `SELECT ${selectParts.join(", ")}`;
  const lines = [head, `FROM ${tblRef}`];
  if (whereParts.length) lines.push(`WHERE ${whereParts.join("\n  AND ")}`);
  if (groupParts.length) lines.push(`GROUP BY ${groupParts.join(", ")}`);
  if (builderOrderCol.value) lines.push(`ORDER BY ${builderQuoteIdent(builderOrderCol.value)} ${builderOrderDir.value}`);
  if (!isMssql) lines.push(`LIMIT ${builderLimit.value}`);
  return `${lines.join("\n")};`;
});

function applyBuilderSql(runAfter: boolean): void {
  const sql = builderGeneratedSql.value;
  if (!sql) return;
  active.value.sql = sql;
  toast(qText("已应用可视化构建 SQL", "Applied visual builder SQL"));
  if (runAfter) void run();
}

interface CellPopoverState {
  rowIndex: number;
  colIndex: number;
  colName: string;
  dataType: string;
  isNull: boolean;
  raw: string;
  prettyJson: string;
  valueKind: string;
  whereClause: string;
  x: number;
  y: number;
}

const cellPopover = ref<CellPopoverState | null>(null);
const cellPopoverRef = ref<HTMLElement | null>(null);

function detectCellJson(raw: string): string {
  const trimmed = raw.trim();
  if (!((trimmed.startsWith("{") && trimmed.endsWith("}")) || (trimmed.startsWith("[") && trimmed.endsWith("]")))) {
    return "";
  }
  try {
    const parsed = JSON.parse(trimmed);
    if (parsed !== null && typeof parsed === "object") {
      return JSON.stringify(parsed, null, 2);
    }
  } catch {
    return "";
  }
  return "";
}

function openCellPopover(event: MouseEvent, rowIndex: number, colIndex: number): void {
  const result = resultView();
  if (!result || !result.columns[colIndex] || !result.rows[rowIndex]) return;
  const col = result.columns[colIndex];
  const cell = result.rows[rowIndex][colIndex];
  const isNull = isNullCell(cell);
  const raw = isNull ? "" : exportCellText(cell, col.name);
  const rawPretty = isNull ? "" : detectCellJson(rawCell(cell));
  const prettyJson = isNull || !rawPretty ? "" : privacyDemoMask.value ? maskCellValue(rawPretty, col.name, sensitiveMaskColumns.value) : rawPretty;
  const typed = typedCellValue(cell);
  const valueKind = isNull
    ? "NULL"
    : prettyJson
      ? "JSON"
      : typeof typed === "number" || (/int|num|dec|float|double|real|bigint/i.test(col.data_type || "") && rawCell(cell).trim() !== "" && Number.isFinite(Number(rawCell(cell))))
        ? "NUMBER"
        : typeof typed === "boolean"
          ? "BOOL"
          : "TEXT";
  const whereClause = isNull
    ? `WHERE ${col.name} IS NULL`
    : privacyDemoMask.value
      ? ""
      : `WHERE ${col.name} = ${sqlLiteralForCell(cell, col.data_type)}`;
  const maxW = typeof window !== "undefined" ? window.innerWidth : 1200;
  const maxH = typeof window !== "undefined" ? window.innerHeight : 800;
  const x = Math.max(12, Math.min(event.clientX + 10, maxW - 380));
  const y = Math.max(12, Math.min(event.clientY + 10, maxH - 320));
  cellPopover.value = {
    rowIndex,
    colIndex,
    colName: col.name,
    dataType: col.data_type,
    isNull,
    raw,
    prettyJson,
    valueKind,
    whereClause,
    x,
    y,
  };
}

function closeCellPopover(): void {
  cellPopover.value = null;
}

async function copyCellPopoverValue(): Promise<void> {
  if (!cellPopover.value) return;
  if (!(await tryCopyText(cellPopover.value.prettyJson || cellPopover.value.raw))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

async function copyCellPopoverWhere(): Promise<void> {
  if (!cellPopover.value) return;
  if (privacyDemoMask.value && !cellPopover.value.isNull) {
    showToast(t("queryPrivacyCopyBlocked"), { tone: "warn" });
    return;
  }
  if (!cellPopover.value.whereClause) return;
  if (!(await tryCopyText(cellPopover.value.whereClause))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(qText("已复制 WHERE 条件", "Copied WHERE clause"));
}

function onCellPopoverDocClick(event: MouseEvent): void {
  if (!cellPopover.value) return;
  const target = event.target as Node | null;
  if (cellPopoverRef.value && target && !cellPopoverRef.value.contains(target)) {
    cellPopover.value = null;
  }
}

registerDismissable({
  active: () => cellPopover.value !== null,
  priority: 50,
  onDismiss: () => {
    cellPopover.value = null;
  },
});
interface TabToolState {
  resultViewMode: ResultViewMode;
  resultQuery: string;
  sortCol: number | null;
  sortDir: "asc" | "desc" | null;
  profileCol: number | null;
  hiddenCols: Set<number>;
  pinnedCols: number[];
}

const tabToolStates = new Map<string, TabToolState>();
const exportMenuOpen = ref(false);
const exportMenuRef = ref<HTMLElement | null>(null);
const resultToolsOpen = ref(false);
const resultToolsRef = ref<HTMLElement | null>(null);
const quickLibraryOpen = ref(false);
const quickLibraryTab = ref<"saved" | "history">("saved");
const quickLibraryCount = computed(
  () => saved.value.length + localSnippets.value.length + (history.value?.entries?.length ?? 0),
);

function onExportMenuDocClick(event: MouseEvent): void {
  if (!exportMenuOpen.value) return;
  const target = event.target as Node | null;
  if (exportMenuRef.value && target && !exportMenuRef.value.contains(target)) {
    exportMenuOpen.value = false;
  }
}

function onResultToolsDocClick(event: MouseEvent): void {
  if (!resultToolsOpen.value) return;
  const target = event.target as Node | null;
  if (resultToolsRef.value && target && !resultToolsRef.value.contains(target)) {
    resultToolsOpen.value = false;
  }
}

registerDismissable({
  active: () => colPickerOpen.value,
  priority: 45,
  onDismiss: () => {
    colPickerOpen.value = false;
  },
});

registerDismissable({
  active: () => resultToolsOpen.value,
  priority: 45,
  onDismiss: () => {
    resultToolsOpen.value = false;
  },
});

registerDismissable({
  active: () => exportMenuOpen.value,
  priority: 45,
  onDismiss: () => {
    exportMenuOpen.value = false;
  },
});

registerDismissable({
  active: () => quickLibraryOpen.value,
  priority: 40,
  onDismiss: () => {
    quickLibraryOpen.value = false;
  },
});

function resetResultTools(): void {
  resultQuery.value = "";
  sortCol.value = null;
  sortDir.value = null;
  profileCol.value = null;
  hiddenCols.value = new Set();
  pinnedCols.value = [];
  colPickerOpen.value = false;
  resultToolsOpen.value = false;
  exportMenuOpen.value = false;
  cellPopover.value = null;
  chartHoverIdx.value = null;
  autoSelectChartCols();
}

function saveTabToolState(tabId: string): void {
  tabToolStates.set(tabId, {
    resultViewMode: resultViewMode.value,
    resultQuery: resultQuery.value,
    sortCol: sortCol.value,
    sortDir: sortDir.value,
    profileCol: profileCol.value,
    hiddenCols: new Set(hiddenCols.value),
    pinnedCols: [...pinnedCols.value],
  });
}

function restoreTabToolState(tabId: string): void {
  const savedState = tabToolStates.get(tabId);
  if (!savedState) {
    resetResultTools();
    resultViewMode.value = "table";
    return;
  }
  resultViewMode.value = savedState.resultViewMode;
  resultQuery.value = savedState.resultQuery;
  sortCol.value = savedState.sortCol;
  sortDir.value = savedState.sortDir;
  profileCol.value = savedState.profileCol;
  hiddenCols.value = new Set(savedState.hiddenCols);
  pinnedCols.value = [...savedState.pinnedCols];
  colPickerOpen.value = false;
  resultToolsOpen.value = false;
  exportMenuOpen.value = false;
  cellPopover.value = null;
  chartHoverIdx.value = null;
  autoSelectChartCols();
}

watch(activeId, (nextId, prevId) => {
  if (prevId) saveTabToolState(prevId);
  closeCompletion();
  closeRowInspector();
  restoreTabToolState(nextId);
});
watch(
  () => active.value?.outcome,
  () => {
    tabToolStates.delete(activeId.value);
    closeRowInspector();
    resetResultTools();
  },
);

watch(
  () => [projectRoot.value, overview.value?.ready] as const,
  () => {
    void loadCompletionColumns();
  },
  { immediate: true },
);

function onSnippetsChanged(): void {
  localSnippets.value = readLocalSnippets();
}

onBeforeUnmount(() => {
  if (persistTimer !== null) {
    clearTimeout(persistTimer);
    persistTimer = null;
    persistTabs();
  }
  window.removeEventListener("dbcanon:snippets-changed", onSnippetsChanged);
  unbindInspectorKey();
  window.removeEventListener("click", onColPickerDocClick);
  window.removeEventListener("click", onResultToolsDocClick);
  window.removeEventListener("click", onExportMenuDocClick);
  window.removeEventListener("click", onCellPopoverDocClick);
  onColResizeEnd();
});

let inspectorKeyBound = false;

function bindInspectorKey(): void {
  if (inspectorKeyBound) return;
  window.addEventListener("keydown", onInspectorKey);
  inspectorKeyBound = true;
}

function unbindInspectorKey(): void {
  if (!inspectorKeyBound) return;
  window.removeEventListener("keydown", onInspectorKey);
  inspectorKeyBound = false;
}

onActivated(() => {
  bindInspectorKey();
});

onDeactivated(() => {
  unbindInspectorKey();
});

onMounted(() => {
  syncTabScope(tabScopeKey.value);
  window.addEventListener("dbcanon:snippets-changed", onSnippetsChanged);
  bindInspectorKey();
  window.addEventListener("click", onColPickerDocClick);
  window.addEventListener("click", onResultToolsDocClick);
  window.addEventListener("click", onExportMenuDocClick);
  window.addEventListener("click", onCellPopoverDocClick);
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
    </div>

    <div class="query-workspace">
      <div class="query-toolbar">
        <div class="tabs-line query-tabs" role="tablist" :aria-label="t('queryTabsLabel')">
          <div
            v-for="tab in tabs"
            :key="tab.id"
            class="tab-line"
            :class="{ active: tab.id === activeId }"
            :title="t('queryTabRenameHint')"
            @click="selectTab(tab.id)"
            @dblclick.stop="startTabRename(tab)"
          >
            <input
              v-if="editingTabId === tab.id"
              v-model="editingTabTitle"
              type="text"
              class="input query-tab-rename-input mono"
              maxlength="48"
              @click.stop
              @keydown.enter.prevent="commitTabRename(tab)"
              @keydown.esc.prevent="cancelTabRename()"
              @blur="commitTabRename(tab)"
            />
            <div
              v-else
              role="tab"
              tabindex="0"
              :aria-selected="tab.id === activeId"
              @keydown.enter.prevent="selectTab(tab.id)"
              @keydown.space.prevent="selectTab(tab.id)"
            >
              <span class="mono">{{ tab.title }}<span v-if="isDirtyTab(tab)" aria-hidden="true"> •</span></span>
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
          <button
            type="button"
            class="query-tab-add-btn"
            :title="t('queryTabAdd')"
            :aria-label="t('queryTabAdd')"
            :disabled="tabs.length >= MAX_TABS"
            @click="addTab()"
          >
            <Icon name="plus" :size="12" />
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
          class="query-preset-chip"
          :title="t(preset.key)"
          @click="loadSqlSafely(preset.sql, t(preset.key))"
        >
          {{ t(preset.key) }}
        </button>
        <button
          v-for="snip in localSnippets.slice(0, 6)"
          :key="snip.id"
          type="button"
          class="query-preset-chip query-snippet-chip"
          :title="snip.sql"
          @click="loadSqlSafely(snip.sql, snip.title)"
        >
          <Icon name="sparkle" :size="11" />
          <span>{{ snip.title }}</span>
        </button>
        <button
          type="button"
          class="query-preset-chip query-snippet-add"
          :aria-expanded="snippetFormOpen"
          @click="openSnippetForm()"
        >
          <Icon name="plus" :size="11" />
          <span>{{ t("querySnippetAdd") }}</span>
        </button>
      </div>
      <div v-if="snippetFormOpen" class="query-snippet-bar">
        <input
          v-model="snippetTitleInput"
          type="text"
          class="input query-snippet-input"
          :placeholder="t('querySnippetTitlePlaceholder')"
          @keydown.enter.prevent="saveLocalSnippet()"
          @keydown.esc.prevent="snippetFormOpen = false"
        />
        <button type="button" class="btn btn-sm btn-primary" :disabled="!active.sql.trim()" @click="saveLocalSnippet()">
          {{ t("querySnippetSave") }}
        </button>
        <button type="button" class="btn btn-sm btn-ghost" @click="snippetFormOpen = false">
          {{ t("close") }}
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
            <button
              type="button"
              class="btn btn-sm"
              :class="quickLibraryOpen ? 'btn-primary' : 'btn-quiet'"
              :aria-expanded="quickLibraryOpen"
              @click="quickLibraryOpen = !quickLibraryOpen"
            >
              <Icon name="list" :size="12" />
              <span>{{ t("queryQuickLibrary") }}</span>
              <span v-if="quickLibraryCount" class="mono tabular">{{ quickLibraryCount }}</span>
            </button>
            <button
              type="button"
              class="btn btn-sm"
              :class="builderOpen ? 'btn-primary' : 'btn-quiet'"
              :aria-expanded="builderOpen"
              @click="toggleBuilderOpen()"
            >
              <Icon name="grid" :size="12" />
              <span>{{ qText("可视化构建", "Visual Builder") }}</span>
            </button>
            <button
              type="button"
              class="btn btn-sm btn-quiet"
              :disabled="active.running || !active.sql.trim()"
              :title="t('queryFormatSqlTitle')"
              @click="formatActiveSql()"
            >
              <Icon name="layers" :size="12" />
              <span>{{ t("queryFormatSql") }}</span>
            </button>
            <button type="button" class="btn btn-sm btn-quiet" :disabled="active.running" @click="saveSql()">
              {{ t("saveSql") }}
            </button>
            <button
              type="button"
              class="btn btn-sm"
              :class="aiBarOpen ? 'btn-primary' : 'btn-quiet'"
              :aria-expanded="aiBarOpen"
              @click="aiBarOpen = !aiBarOpen"
            >
              <Icon name="sparkles" :size="12" />
              <span>AI SQL</span>
            </button>
            <button v-if="active.running" type="button" class="btn btn-sm" @click="cancel()">
              {{ t("cancelQuery") }}
            </button>
            <button
              type="button"
              class="btn btn-sm btn-primary"
              :disabled="!validation.ok || active.running"
              @click="run()"
            >
              <Icon name="play" :size="12" />
              <span>{{ t("runQuery") }}</span>
            </button>
          </div>
        </div>
        <div
          v-if="quickLibraryOpen"
          class="well"
          style="display:flex;flex-direction:column;gap:8px;padding:8px 12px;border-radius:0;border-left:0;border-right:0;border-top:0;"
        >
          <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
            <div class="seg-tabs sm" role="tablist">
              <button
                type="button"
                class="seg-tab"
                :class="{ active: quickLibraryTab === 'saved' }"
                :aria-selected="quickLibraryTab === 'saved'"
                role="tab"
                @click="quickLibraryTab = 'saved'"
              >
                {{ t("queryQuickSavedTab") }} ({{ saved.length + localSnippets.length }})
              </button>
              <button
                type="button"
                class="seg-tab"
                :class="{ active: quickLibraryTab === 'history' }"
                :aria-selected="quickLibraryTab === 'history'"
                role="tab"
                @click="quickLibraryTab = 'history'"
              >
                {{ t("queryQuickHistoryTab") }} ({{ (history?.entries ?? []).length }})
              </button>
            </div>
            <button type="button" class="btn btn-sm btn-ghost" :aria-label="t('close')" @click="quickLibraryOpen = false">
              <Icon name="close" :size="12" />
            </button>
          </div>
          <div style="display:flex;flex-direction:column;gap:4px;max-height:200px;overflow-y:auto;">
            <template v-if="quickLibraryTab === 'saved'">
              <div v-if="!saved.length && !localSnippets.length" class="section-note">{{ t("savedEmpty") }}</div>
              <div
                v-for="entry in saved"
                :key="`ql-s-${entry.path}`"
                class="ql-saved-row"
              >
                <form
                  v-if="renamingSavedPath === entry.path"
                  class="ql-saved-rename-form"
                  @submit.prevent="submitRenameSaved(entry)"
                >
                  <input
                    v-model="renamingSavedName"
                    type="text"
                    class="input ql-saved-rename-input"
                    :placeholder="t('querySavedRenamePlaceholder')"
                    :aria-label="t('querySavedRename')"
                    :disabled="savedActionBusy"
                    @keydown.esc.prevent="cancelRenameSaved()"
                  />
                  <button type="submit" class="btn btn-sm btn-ghost" :title="t('save')" :aria-label="t('save')" :disabled="savedActionBusy || !renamingSavedName.trim()">
                    <Icon name="check" :size="12" />
                  </button>
                  <button type="button" class="btn btn-sm btn-ghost" :title="t('cancel')" :aria-label="t('cancel')" :disabled="savedActionBusy" @click="cancelRenameSaved()">
                    <Icon name="close" :size="12" />
                  </button>
                </form>
                <template v-else>
                  <button
                    type="button"
                    class="export-file-btn query-history-row ql-saved-load"
                    @click="openSaved(entry.path); quickLibraryOpen = false"
                  >
                    <span class="mono query-saved-title">{{ entry.title }}</span>
                    <span class="section-note query-saved-time">{{ formatStamp(entry.updated_at, state.lang) }}</span>
                  </button>
                  <div class="ql-saved-actions">
                    <button
                      type="button"
                      class="btn btn-sm btn-ghost"
                      :title="t('querySavedRename')"
                      :aria-label="`${t('querySavedRename')} ${entry.title}`"
                      :disabled="savedActionBusy"
                      @click.stop="startRenameSaved(entry)"
                    >
                      <Icon name="pencil" :size="11" />
                    </button>
                    <button
                      type="button"
                      class="btn btn-sm btn-ghost"
                      :class="{ 'is-confirm': confirmDeleteSavedPath === entry.path }"
                      :title="confirmDeleteSavedPath === entry.path ? t('querySavedDeleteConfirm') : t('querySavedDelete')"
                      :aria-label="`${t('querySavedDelete')} ${entry.title}`"
                      :disabled="savedActionBusy"
                      @click.stop="handleDeleteSaved(entry)"
                    >
                      <Icon v-if="confirmDeleteSavedPath !== entry.path" name="trash" :size="11" />
                      <span v-else>{{ t("querySavedDeleteConfirm") }}</span>
                    </button>
                  </div>
                </template>
              </div>
              <div
                v-for="snip in localSnippets"
                :key="`ql-n-${snip.id}`"
                class="ql-saved-row"
              >
                <button
                  type="button"
                  class="export-file-btn query-history-row ql-saved-load"
                  :title="snip.sql"
                  @click="loadSqlSafely(snip.sql, snip.title); quickLibraryOpen = false"
                >
                  <span class="mono query-saved-title">{{ snip.title }}</span>
                  <span class="mono query-history-sql">{{ snip.sql.slice(0, 60) }}</span>
                </button>
                <div class="ql-saved-actions">
                  <button
                    type="button"
                    class="btn btn-sm btn-ghost"
                    :title="t('querySnippetDelete')"
                    :aria-label="`${t('querySnippetDelete')} ${snip.title}`"
                    @click.stop="removeLocalSnippet(snip.id)"
                  >
                    <Icon name="trash" :size="11" />
                  </button>
                </div>
              </div>
            </template>
            <template v-else>
              <div v-if="(history?.entries ?? []).length" class="query-history-controls">
                <input
                  v-model="historyQuery"
                  type="text"
                  class="input query-history-search"
                  :placeholder="t('historySearchPlaceholder')"
                  :aria-label="t('historySearchPlaceholder')"
                />
                <div class="query-history-filters">
                  <button type="button" class="query-history-pill" :class="{ active: historyStatusFilter === 'all' }" @click="historyStatusFilter = 'all'">{{ t("historyFilterAll") }}</button>
                  <button type="button" class="query-history-pill" :class="{ active: historyStatusFilter === 'ok' }" @click="historyStatusFilter = 'ok'">{{ t("historyFilterOk") }}</button>
                  <button type="button" class="query-history-pill" :class="{ active: historyStatusFilter === 'fail' }" @click="historyStatusFilter = 'fail'">{{ t("historyFilterFail") }}</button>
                </div>
              </div>
              <div v-if="!(history?.entries ?? []).length" class="section-note">{{ t("historyEmpty") }}</div>
              <div v-else-if="!filteredHistory.length" class="section-note">{{ t("historyNoMatch") }}</div>
              <button
                v-for="entry in filteredHistory"
                :key="`ql-h-${entry.id}`"
                type="button"
                class="export-file-btn query-history-row"
                @click="loadSqlSafely(entry.sql); quickLibraryOpen = false"
              >
                <span class="mono query-history-time">{{ formatStamp(entry.executed_at, state.lang) }}</span>
                <span class="query-history-mark" :class="entry.success ? 'ok' : 'fail'">{{ entry.success ? "✓" : "✕" }}</span>
                <span class="mono query-history-sql">{{ entry.sql.slice(0, 72) }}</span>
              </button>
            </template>
          </div>
        </div>
        <div v-if="aiBarOpen" class="query-ai-bar" style="display:flex;flex-direction:column;gap:6px;padding:8px 12px;border-bottom:1px solid var(--dc-border);">
          <div style="display:flex;align-items:center;gap:8px;">
            <Icon name="sparkles" :size="13" />
            <input
              v-model="aiPrompt"
              type="text"
              class="input"
              style="flex:1 1 auto;min-width:0;"
              :placeholder="t('queryAiPlaceholder')"
              :aria-label="t('queryAiPlaceholder')"
              :disabled="aiBusy"
              @keydown.enter.prevent="runAiSqlAssist('generate')"
            />
            <button
              type="button"
              class="btn btn-sm btn-primary"
              :disabled="aiBusy || !aiPrompt.trim()"
              @click="runAiSqlAssist('generate')"
            >
              {{ aiBusy ? t("queryAiWorking") : t("queryAiGenerate") }}
            </button>
          </div>
          <div v-if="aiResult || aiError" style="display:flex;align-items:center;gap:8px;justify-content:space-between;">
            <span v-if="aiError" class="section-note" style="color:var(--dc-danger,#c0392b);margin:0;">{{ aiError }}</span>
            <div v-else-if="aiResult" style="display:flex;align-items:center;gap:8px;min-width:0;flex-wrap:wrap;">
              <span class="section-note" style="margin:0;">{{ aiResult.explanation }}</span>
              <span class="dc-badge mono">{{ aiResult.model || aiResult.provider }}</span>
            </div>
            <button type="button" class="btn btn-sm btn-ghost" :aria-label="t('close')" @click="aiResult = null; aiError = ''">
              <Icon name="close" :size="11" />
            </button>
          </div>
        </div>
        <div v-if="builderOpen" class="query-builder-panel" role="region" :aria-label="qText('可视化 SQL 构建器', 'Visual SQL Builder')">
          <div class="query-builder-head">
            <div class="query-builder-title">
              <Icon name="grid" :size="13" />
              <span>{{ qText("可视化 SQL 构建器", "Visual SQL Builder") }}</span>
            </div>
            <button type="button" class="btn btn-sm btn-ghost" :aria-label="t('close')" @click="builderOpen = false">
              <Icon name="close" :size="12" />
            </button>
          </div>
          <div class="query-builder-row">
            <label class="query-builder-field">
              <span>{{ qText("数据表", "Table") }}</span>
              <select v-model="builderTable" class="input query-builder-select mono" @change="loadBuilderColumns(builderTable)">
                <option value="" disabled>{{ qText("请选择数据表", "Select a table") }}</option>
                <option v-for="tbl in overview?.tables ?? []" :key="`qb-t-${tbl.name}`" :value="tbl.name">
                  {{ tbl.name }}
                </option>
              </select>
            </label>
            <label class="query-builder-field">
              <span>{{ qText("排序列", "Order by") }}</span>
              <select v-model="builderOrderCol" class="input query-builder-select mono">
                <option value="">{{ qText("无", "None") }}</option>
                <option v-for="col in builderColumns" :key="`qb-o-${col.name}`" :value="col.name">{{ col.name }}</option>
              </select>
            </label>
            <select v-if="builderOrderCol" v-model="builderOrderDir" class="input query-builder-select mono">
              <option value="ASC">ASC</option>
              <option value="DESC">DESC</option>
            </select>
            <label class="query-builder-field">
              <span>LIMIT</span>
              <select v-model.number="builderLimit" class="input query-builder-select mono tabular">
                <option :value="50">50</option>
                <option :value="100">100</option>
                <option :value="500">500</option>
                <option :value="1000">1000</option>
              </select>
            </label>
          </div>
          <div class="query-builder-section-label">{{ qText("字段与聚合（选择聚合后自动生成 GROUP BY）", "Columns & Aggregations (auto GROUP BY when aggregated)") }}</div>
          <div v-if="builderLoadingCols" class="section-note">{{ qText("正在加载字段...", "Loading columns...") }}</div>
          <div v-else-if="builderColumns.length" class="query-builder-cols">
            <div v-for="col in builderColumns" :key="`qb-c-${col.name}`" class="query-builder-col-item">
              <label class="query-builder-col-check">
                <input v-model="col.selected" type="checkbox" />
                <span class="mono query-builder-col-name" :title="`${col.name} (${col.dataType})`">{{ col.name }}</span>
              </label>
              <select v-if="col.selected" v-model="col.agg" class="input query-builder-agg-select mono">
                <option v-for="agg in BUILDER_AGGS" :key="`qb-a-${agg}`" :value="agg">{{ agg }}</option>
              </select>
            </div>
          </div>
          <div v-else class="section-note">{{ qText("当前表暂无已扫描字段，仍可生成 SELECT * 查询。", "No cached columns for this table; defaults to SELECT *.") }}</div>
          <div class="query-builder-filters">
            <div class="query-builder-row">
              <span class="query-builder-section-label">WHERE</span>
              <button type="button" class="btn btn-sm" @click="addBuilderFilter()">
                <Icon name="plus" :size="11" />
                <span>{{ qText("添加条件", "Add filter") }}</span>
              </button>
            </div>
            <div v-for="flt in builderFilters" :key="flt.id" class="query-builder-filter-row">
              <select v-model="flt.col" class="input query-builder-select mono">
                <option v-for="col in builderColumns" :key="`qb-fc-${col.name}`" :value="col.name">{{ col.name }}</option>
              </select>
              <select v-model="flt.op" class="input query-builder-select mono">
                <option v-for="op in BUILDER_OPS" :key="`qb-op-${op}`" :value="op">{{ op }}</option>
              </select>
              <input
                v-if="flt.op !== 'IS NULL' && flt.op !== 'IS NOT NULL'"
                v-model="flt.val"
                type="text"
                class="input query-builder-filter-val mono"
                :placeholder="qText('筛选值', 'Filter value')"
              />
              <button type="button" class="btn btn-sm btn-ghost" :aria-label="qText('删除条件', 'Remove filter')" @click="removeBuilderFilter(flt.id)">
                <Icon name="trash" :size="11" />
              </button>
            </div>
          </div>
          <pre v-if="builderGeneratedSql" class="query-builder-preview mono"><code>{{ builderGeneratedSql }}</code></pre>
          <div class="query-builder-foot">
            <button type="button" class="btn btn-sm" :disabled="!builderGeneratedSql" @click="applyBuilderSql(false)">
              <Icon name="check" :size="11" />
              <span>{{ qText("应用到编辑器", "Apply to Editor") }}</span>
            </button>
            <button type="button" class="btn btn-sm btn-primary" :disabled="!builderGeneratedSql || active.running" @click="applyBuilderSql(true)">
              <Icon name="play" :size="11" />
              <span>{{ qText("应用并执行", "Apply & Run") }}</span>
            </button>
          </div>
        </div>
        <div v-if="sensitiveTablesInSql.length" class="query-gov-strip" role="status">
          <Icon name="alert" :size="13" />
          <span>{{ t("queryGovPrecheck", sensitiveTablesInSql.join(", ")) }}</span>
        </div>
        <div v-if="sqlLintWarnings.length" class="query-lint-strip" role="status">
          <span
            v-for="item in sqlLintWarnings"
            :key="item.id"
            class="query-lint-pill"
            :class="`is-${item.tone}`"
          >
            <Icon :name="item.tone === 'warn' ? 'alert' : 'info'" :size="11" />
            <span>{{ item.message }}</span>
            <button
              v-if="item.fixable"
              type="button"
              class="query-lint-fix-btn"
              @click="appendLimit100()"
            >
              {{ qText("追加 LIMIT 100", "Append LIMIT 100") }}
            </button>
          </span>
        </div>
        <div v-if="detectedParams.length" class="query-params-bar" role="region" :aria-label="t('queryParamsLabel')">
          <span class="query-params-label">{{ t("queryParamsLabel") }}</span>
          <label v-for="param in detectedParams" :key="param" class="query-param-chip">
            <span class="mono query-param-name">{{ param }}</span>
            <input
              v-model="sqlParamValues[param]"
              type="text"
              class="input query-param-input mono"
              :placeholder="t('queryParamsEmptyValue')"
              :aria-label="param"
            />
          </label>
          <span v-if="boundParamsCount > 0" class="query-params-badge tabular">
            {{ t("queryParamsBound", boundParamsCount) }}
          </span>
          <span class="section-note query-params-hint">{{ t("queryParamsHint") }}</span>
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
        <div style="display:flex;align-items:center;gap:8px;">
          <button
            type="button"
            class="btn btn-sm btn-primary"
            :disabled="aiBusy"
            @click="runAiSqlAssist('fix')"
          >
            <Icon name="sparkles" :size="12" />
            <span>{{ aiBusy ? t("queryAiWorking") : t("queryAiFixBtn") }}</span>
          </button>
        </div>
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
            <div v-if="resultView() && (resultView()?.rows ?? []).length" class="query-view-switch" role="tablist">
              <button
                type="button"
                class="btn btn-sm"
                :class="{ 'btn-primary': resultViewMode === 'table' }"
                :aria-selected="resultViewMode === 'table'"
                role="tab"
                @click="resultViewMode = 'table'"
              >
                <Icon name="table" :size="11" />
                <span>{{ qText("表格", "Table") }}</span>
              </button>
              <button
                type="button"
                class="btn btn-sm"
                :class="{ 'btn-primary': resultViewMode === 'chart' }"
                :aria-selected="resultViewMode === 'chart'"
                role="tab"
                @click="resultViewMode = 'chart'; autoSelectChartCols()"
              >
                <Icon name="barChart" :size="11" />
                <span>{{ qText("图表", "Chart") }}</span>
              </button>
              <button
                type="button"
                class="btn btn-sm"
                :class="{ 'btn-primary': resultViewMode === 'pivot' }"
                :aria-selected="resultViewMode === 'pivot'"
                role="tab"
                @click="resultViewMode = 'pivot'; autoSelectPivotCols()"
              >
                <Icon name="grid" :size="11" />
                <span>{{ qText("透视表", "Pivot") }}</span>
              </button>
            </div>
            <input
              v-if="resultView() && (resultView()?.rows ?? []).length"
              v-model="resultQuery"
              type="text"
              class="input query-result-search"
              :placeholder="t('queryResultSearchPlaceholder')"
              :aria-label="t('queryResultSearchPlaceholder')"
            />
            <span v-if="resultQuery.trim() && resultView()" class="section-note mono tabular query-result-count">
              {{ t("queryResultFilteredCount", displayResultRows.length, (resultView()?.rows ?? []).length) }}
            </span>
            <span v-if="resultView() && (resultView()?.rows ?? []).length && !resultQuery.trim()" class="section-note query-result-hint">{{ t("queryRowInspectorHint") }}</span>
            <span v-if="snapshotDiff.active" class="query-snapshot-delta mono tabular">
              {{ t("querySnapshotSummary", snapshotDiff.added, snapshotDiff.changed, snapshotDiff.removed) }}
            </span>
            <button
              v-if="resultView()"
              type="button"
              class="btn btn-sm"
              :class="{ 'btn-primary': privacyDemoMask }"
              :title="t('queryPrivacyDemoActive')"
              @click="privacyDemoMask = !privacyDemoMask"
            >
              <span>{{ t("queryPrivacyDemo") }}</span>
            </button>
            <div v-if="resultView()" ref="resultToolsRef" class="query-col-picker-wrap">
              <button
                type="button"
                class="btn btn-sm"
                :aria-expanded="resultToolsOpen || colPickerOpen"
                @click.stop="resultToolsOpen = !resultToolsOpen; colPickerOpen = false; exportMenuOpen = false"
              >
                <span>⋯ {{ t("queryResultTools") }}</span>
              </button>
              <div v-if="resultToolsOpen" class="query-col-picker-pop row-more-menu" role="menu">
                <button
                  type="button"
                  class="row-more-item"
                  role="menuitem"
                  @click.stop="resultToolsOpen = false; colPickerOpen = true"
                >
                  <Icon name="filter" :size="12" />
                  <span>{{ t("queryColumnsBtn") }}</span>
                  <span v-if="hiddenCols.size" class="mono tabular">({{ visibleColumnIndices.length }}/{{ (resultView()?.columns ?? []).length }})</span>
                </button>
                <button
                  type="button"
                  class="row-more-item"
                  role="menuitem"
                  @click="resultToolsOpen = false; pinSnapshot()"
                >
                  <Icon name="lock" :size="12" />
                  <span>{{ snapshot ? t("querySnapshotPinned") : t("querySnapshotPin") }}</span>
                </button>
                <button
                  v-if="snapshot"
                  type="button"
                  class="row-more-item"
                  role="menuitem"
                  @click="resultToolsOpen = false; toggleCompareSnapshot()"
                >
                  <Icon name="layers" :size="12" />
                  <span>{{ t("querySnapshotCompare") }}</span>
                </button>
                <button
                  v-if="snapshot"
                  type="button"
                  class="row-more-item danger"
                  role="menuitem"
                  @click="resultToolsOpen = false; clearSnapshot()"
                >
                  <Icon name="close" :size="12" />
                  <span>{{ t("querySnapshotClear") }}</span>
                </button>
              </div>
              <div v-if="colPickerOpen" ref="colPickerRef" class="query-col-picker-pop" role="menu">
                <div class="query-col-picker-head">
                  <span>{{ t("queryColumnsTitle") }}</span>
                  <button type="button" class="btn btn-sm btn-ghost" @click="showAllColumns()">{{ t("queryColumnsShowAll") }}</button>
                </div>
                <label
                  v-for="(column, colIndex) in resultView()?.columns ?? []"
                  :key="`cp-${colIndex}-${column.name}`"
                  class="query-col-picker-item"
                >
                  <input
                    type="checkbox"
                    :checked="!isColHidden(colIndex)"
                    @change="toggleColumnVisibility(colIndex)"
                  />
                  <span class="mono">{{ column.name }}</span>
                </label>
              </div>
            </div>
            <div v-if="resultView()" ref="exportMenuRef" class="query-col-picker-wrap">
              <button
                type="button"
                class="btn btn-sm"
                :aria-expanded="exportMenuOpen"
                @click.stop="exportMenuOpen = !exportMenuOpen; resultToolsOpen = false; colPickerOpen = false"
              >
                <Icon name="export" :size="11" />
                <span>{{ t("export") }}</span>
                <Icon name="chevronDown" :size="11" />
              </button>
              <div v-if="exportMenuOpen" class="query-col-picker-pop" role="menu">
                <button type="button" class="query-col-picker-item" role="menuitem" @click="exportMenuOpen = false; downloadCsv()">{{ t("exportCsv") }}</button>
                <button type="button" class="query-col-picker-item" role="menuitem" @click="exportMenuOpen = false; copyCsv()">{{ t("queryCopyCsv") }}</button>
                <button type="button" class="query-col-picker-item" role="menuitem" @click="exportMenuOpen = false; copyJson()">{{ t("queryCopyJson") }}</button>
                <button type="button" class="query-col-picker-item" role="menuitem" @click="exportMenuOpen = false; copyMarkdown()">{{ t("copyMarkdown") }}</button>
                <button
                  v-if="displayResultRows.length"
                  type="button"
                  class="query-col-picker-item"
                  role="menuitem"
                  :title="t('queryCopyWhereInTitle')"
                  @click="exportMenuOpen = false; copyWhereIn()"
                >{{ t("queryCopyWhereIn") }}</button>
                <button
                  v-if="displayResultRows.length"
                  type="button"
                  class="query-col-picker-item"
                  role="menuitem"
                  :title="t('queryCopyInsertTitle')"
                  @click="exportMenuOpen = false; copyInsertSql()"
                >{{ t("queryCopyInsert") }}</button>
              </div>
            </div>
          </div>
        </div>
        <div v-if="activeColumnProfile" class="query-col-profile-bar">
          <strong class="mono">{{ activeColumnProfile.name }}</strong>
          <span class="section-note mono">{{ activeColumnProfile.dataType }}</span>
          <span class="query-col-profile-pill tabular">{{ t("queryProfileNonNull", activeColumnProfile.nonNullPct, activeColumnProfile.nonNullCount, activeColumnProfile.total) }}</span>
          <span class="query-col-profile-pill tabular">{{ t("queryProfileDistinct", activeColumnProfile.distinctCount) }}</span>
          <span v-if="activeColumnProfile.hasRange" class="query-col-profile-pill mono tabular">{{ t("queryProfileMin", activeColumnProfile.minVal) }}</span>
          <span v-if="activeColumnProfile.hasRange" class="query-col-profile-pill mono tabular">{{ t("queryProfileMax", activeColumnProfile.maxVal) }}</span>
          <button type="button" class="btn btn-sm btn-ghost query-profile-close" :aria-label="t('close')" @click="profileCol = null">
            <Icon name="close" :size="11" />
          </button>
        </div>
        <div v-if="resultViewMode === 'chart' && resultView()" class="query-chart-panel">
          <div class="query-chart-controls">
            <label class="query-chart-field">
              <span>{{ qText("维度", "Label") }}</span>
              <select v-model.number="chartLabelCol" class="input query-chart-select mono">
                <option v-for="col in chartColumns" :key="`cl-${col.index}`" :value="col.index">{{ col.name }}</option>
              </select>
            </label>
            <label class="query-chart-field">
              <span>{{ qText("指标", "Metric") }}</span>
              <select v-model.number="chartValueCol" class="input query-chart-select mono">
                <option v-for="col in chartColumns" :key="`cv-${col.index}`" :value="col.index">
                  {{ col.name }}{{ col.isNumeric ? "" : " ?" }}
                </option>
              </select>
            </label>
            <div class="query-chart-toggle" role="group">
              <button
                type="button"
                class="btn btn-sm"
                :class="{ 'btn-primary': chartType === 'bar' }"
                @click="chartType = 'bar'"
              >
                {{ qText("柱状图", "Bar") }}
              </button>
              <button
                type="button"
                class="btn btn-sm"
                :class="{ 'btn-primary': chartType === 'hbar' }"
                @click="chartType = 'hbar'"
              >
                {{ qText("横向条形", "H-Bar") }}
              </button>
              <button
                type="button"
                class="btn btn-sm"
                :class="{ 'btn-primary': chartType === 'line' }"
                @click="chartType = 'line'"
              >
                {{ qText("折线图", "Line") }}
              </button>
              <button
                type="button"
                class="btn btn-sm"
                :class="{ 'btn-primary': chartType === 'donut' }"
                @click="chartType = 'donut'"
              >
                {{ qText("环形图", "Donut") }}
              </button>
            </div>
            <label class="query-chart-field">
              <span>{{ t("chartTopNLabel") }}</span>
              <select v-model.number="chartTopN" class="input query-chart-select query-chart-topn tabular">
                <option :value="10">10</option>
                <option :value="20">20</option>
                <option :value="50">50</option>
              </select>
            </label>
            <button
              type="button"
              class="btn btn-sm query-chart-copy"
              :disabled="!chartSeries"
              @click="copyChartSummary()"
            >
              <Icon name="copy" :size="11" />
              <span>{{ qText("复制摘要", "Copy Summary") }}</span>
            </button>
            <button
              type="button"
              class="btn btn-sm"
              :disabled="!chartSeries"
              @click="downloadChartSvg()"
            >
              <Icon name="download" :size="11" />
              <span>{{ qText("下载 SVG", "Download .svg") }}</span>
            </button>
          </div>
          <div v-if="chartSeries" class="query-chart-readout mono tabular">
            <template v-if="chartHoverIdx !== null && chartSeries.bars[chartHoverIdx]">
              <strong>{{ chartSeries.bars[chartHoverIdx].label }}</strong>
              <span class="query-chart-readout-val">{{ chartSeries.bars[chartHoverIdx].displayVal }}</span>
              <span class="section-note">
                ({{
                  chartType === "donut" && donutSeries
                    ? (donutSeries.slices.find((slice) => slice.idx === chartHoverIdx)?.pct ?? "0.0")
                    : chartSeries.total !== 0
                      ? ((chartSeries.bars[chartHoverIdx].value / chartSeries.total) * 100).toFixed(1)
                      : "0.0"
                }}%)
              </span>
            </template>
            <template v-else>
              <span class="section-note">{{ qText("悬停查看精确数值", "Hover to inspect value") }}</span>
              <span class="section-note">· {{ qText("合计", "Total") }} {{ formatChartTick(chartSeries.total) }}</span>
              <span class="section-note">· {{ qText("最大", "Max") }} {{ formatChartTick(chartSeries.maxVal) }}</span>
              <span class="section-note">· {{ qText("最小", "Min") }} {{ formatChartTick(chartSeries.minVal) }}</span>
            </template>
          </div>
          <div v-if="chartSeries && chartType === 'hbar' && hbarSeries" class="query-chart-canvas">
            <svg
              ref="chartSvgRef"
              class="query-chart-svg"
              :viewBox="`0 0 ${HBAR_W} ${hbarSeries.height}`"
              role="img"
              :aria-label="`${chartSeries.valueName} by ${chartSeries.labelName}`"
              @mouseleave="chartHoverIdx = null"
            >
              <g
                v-for="row in hbarSeries.rows"
                :key="`hb-${row.idx}`"
                class="query-chart-bar-group"
                :class="{ 'is-hover': chartHoverIdx === row.idx }"
                @mouseenter="chartHoverIdx = row.idx"
              >
                <text
                  :x="HBAR_PAD.left - 10"
                  :y="row.cy"
                  text-anchor="end"
                  class="query-chart-hbar-label"
                >
                  {{ row.shortLabel }}
                </text>
                <rect
                  :x="row.x"
                  :y="row.y"
                  :width="row.width"
                  :height="row.height"
                  rx="3"
                  class="query-chart-bar"
                />
                <text
                  :x="row.x + row.width + 6"
                  :y="row.cy"
                  class="query-chart-val-text"
                >
                  {{ formatChartTick(row.value) }}
                </text>
              </g>
            </svg>
          </div>
          <div v-else-if="chartSeries && chartType === 'donut'" class="query-chart-canvas">
            <div v-if="donutSeries" class="query-chart-donut-wrap">
              <svg
                ref="chartSvgRef"
                class="query-chart-donut-svg"
                viewBox="0 0 260 260"
                role="img"
                :aria-label="`${chartSeries.valueName} by ${chartSeries.labelName}`"
                @mouseleave="chartHoverIdx = null"
              >
                <path
                  v-for="slice in donutSeries.slices"
                  :key="`dn-${slice.idx}`"
                  :d="slice.path"
                  :fill="slice.color"
                  class="query-chart-donut-slice"
                  :class="{ 'is-dim': chartHoverIdx !== null && chartHoverIdx !== slice.idx }"
                  @mouseenter="chartHoverIdx = slice.idx"
                />
                <text x="130" y="122" text-anchor="middle" class="query-chart-donut-center-label">
                  {{ qText("合计", "Total") }}
                </text>
                <text x="130" y="144" text-anchor="middle" class="query-chart-donut-center-val">
                  {{ formatChartTick(donutSeries.total) }}
                </text>
              </svg>
              <div class="query-chart-legend">
                <div
                  v-for="slice in donutSeries.slices"
                  :key="`lg-${slice.idx}`"
                  class="query-chart-legend-item"
                  :class="{ 'is-hover': chartHoverIdx === slice.idx }"
                  @mouseenter="chartHoverIdx = slice.idx"
                  @mouseleave="chartHoverIdx = null"
                >
                  <span class="query-chart-legend-dot" :style="{ background: slice.color }"></span>
                  <span class="query-chart-legend-name mono" :title="slice.label">{{ slice.label }}</span>
                  <span class="query-chart-legend-val mono tabular">{{ formatChartTick(slice.value) }} ({{ slice.pct }}%)</span>
                </div>
              </div>
            </div>
            <div v-else class="query-chart-empty section-note">
              {{ qText("环形图需要正数指标值。", "Donut chart requires positive numeric metric values.") }}
            </div>
          </div>
          <div v-else-if="chartSeries" class="query-chart-canvas">
            <svg
              ref="chartSvgRef"
              class="query-chart-svg"
              :viewBox="`0 0 ${CHART_W} ${CHART_H}`"
              role="img"
              :aria-label="`${chartSeries.valueName} by ${chartSeries.labelName}`"
              @mouseleave="chartHoverIdx = null"
            >
              <g v-for="(tick, ti) in chartSeries.ticks" :key="`tk-${ti}`">
                <line
                  :x1="CHART_PAD.left"
                  :x2="CHART_W - CHART_PAD.right"
                  :y1="tick.y"
                  :y2="tick.y"
                  class="query-chart-grid"
                />
                <text
                  :x="CHART_PAD.left - 8"
                  :y="tick.y + 4"
                  text-anchor="end"
                  class="query-chart-axis-text"
                >
                  {{ tick.label }}
                </text>
              </g>
              <line
                :x1="CHART_PAD.left"
                :x2="CHART_W - CHART_PAD.right"
                :y1="chartSeries.zeroY"
                :y2="chartSeries.zeroY"
                class="query-chart-baseline"
              />
              <template v-if="chartType === 'bar'">
                <g
                  v-for="bar in chartSeries.bars"
                  :key="`b-${bar.idx}`"
                  class="query-chart-bar-group"
                  :class="{ 'is-hover': chartHoverIdx === bar.idx }"
                  @mouseenter="chartHoverIdx = bar.idx"
                >
                  <rect
                    :x="bar.x"
                    :y="bar.y"
                    :width="bar.width"
                    :height="bar.height"
                    rx="3"
                    class="query-chart-bar"
                  />
                  <text
                    v-if="chartSeries.bars.length <= 15 || chartHoverIdx === bar.idx"
                    :x="bar.cx"
                    :y="Math.max(12, bar.y - 4)"
                    text-anchor="middle"
                    class="query-chart-val-text"
                  >
                    {{ formatChartTick(bar.value) }}
                  </text>
                </g>
              </template>
              <template v-else>
                <polygon :points="chartSeries.areaPoints" class="query-chart-area" />
                <polyline :points="chartSeries.linePoints" class="query-chart-line" />
                <circle
                  v-for="bar in chartSeries.bars"
                  :key="`pt-${bar.idx}`"
                  :cx="bar.cx"
                  :cy="bar.valY"
                  :r="chartHoverIdx === bar.idx ? 5.5 : 3.5"
                  class="query-chart-dot"
                  :class="{ 'is-hover': chartHoverIdx === bar.idx }"
                  @mouseenter="chartHoverIdx = bar.idx"
                />
              </template>
              <g v-for="bar in chartSeries.bars" :key="`xl-${bar.idx}`">
                <text
                  v-if="bar.idx % chartSeries.showXLabelEvery === 0"
                  :x="bar.cx"
                  :y="CHART_H - CHART_PAD.bottom + 18"
                  text-anchor="middle"
                  class="query-chart-axis-text"
                >
                  {{ bar.shortLabel }}
                </text>
              </g>
            </svg>
          </div>
          <div v-else class="query-chart-empty section-note">
            {{ qText("所选指标列无有效数值数据，请切换为数值列。", "No numeric values in selected metric column. Pick a numeric column.") }}
          </div>
        </div>
        <div v-else-if="resultViewMode === 'pivot' && resultView()" class="query-pivot-panel">
          <div class="query-pivot-controls">
            <label class="query-chart-field">
              <span>{{ qText("行维度", "Row dim") }}</span>
              <select v-model.number="pivotRowCol" class="input query-chart-select mono">
                <option v-for="col in chartColumns" :key="`pr-${col.index}`" :value="col.index">{{ col.name }}</option>
              </select>
            </label>
            <label class="query-chart-field">
              <span>{{ qText("列维度", "Col dim") }}</span>
              <select v-model.number="pivotColCol" class="input query-chart-select mono">
                <option :value="-1">{{ qText("（无）", "(None)") }}</option>
                <option v-for="col in chartColumns" :key="`pc-${col.index}`" :value="col.index">{{ col.name }}</option>
              </select>
            </label>
            <label class="query-chart-field">
              <span>{{ qText("指标", "Metric") }}</span>
              <select v-model.number="pivotValCol" class="input query-chart-select mono">
                <option v-for="col in chartColumns" :key="`pv-${col.index}`" :value="col.index">
                  {{ col.name }}{{ col.isNumeric ? "" : " ?" }}
                </option>
              </select>
            </label>
            <label class="query-chart-field">
              <span>{{ qText("聚合", "Agg") }}</span>
              <select v-model="pivotAgg" class="input query-chart-select mono">
                <option value="COUNT">COUNT</option>
                <option value="SUM">SUM</option>
                <option value="AVG">AVG</option>
                <option value="MIN">MIN</option>
                <option value="MAX">MAX</option>
              </select>
            </label>
            <div class="query-pivot-actions">
              <button type="button" class="btn btn-sm" :disabled="!pivotMatrix" @click="copyPivotMarkdown()">
                <Icon name="copy" :size="11" />
                <span>{{ qText("复制 Markdown", "Copy Markdown") }}</span>
              </button>
              <button type="button" class="btn btn-sm" :disabled="!pivotMatrix" @click="copyPivotCsv()">
                <Icon name="copy" :size="11" />
                <span>{{ qText("复制 CSV", "Copy CSV") }}</span>
              </button>
            </div>
          </div>
          <div v-if="pivotMatrix" class="table-wrap query-pivot-wrap">
            <table class="precision-table query-pivot-table">
              <thead>
                <tr>
                  <th class="mono">{{ pivotMatrix.rowDimName }}</th>
                  <th v-for="cKey in pivotMatrix.colKeys" :key="`ph-${cKey}`" class="mono">{{ cKey }}</th>
                  <th v-if="pivotMatrix.hasMultiCols" class="is-pivot-total">{{ qText("行合计", "Row Total") }}</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="r in pivotMatrix.rows" :key="`p-r-${r.rowKey}`">
                  <td class="mono query-pivot-row-key">{{ r.rowKey }}</td>
                  <td
                    v-for="cell in r.cells"
                    :key="`p-c-${r.rowKey}-${cell.colKey}`"
                    class="mono tabular query-pivot-cell"
                    :style="pivotCellStyle(cell.value, cell.count, pivotMatrix.maxAbsVal)"
                  >
                    {{ cell.display }}
                  </td>
                  <td v-if="pivotMatrix.hasMultiCols" class="mono tabular query-pivot-cell is-pivot-total">
                    {{ r.totalDisplay }}
                  </td>
                </tr>
              </tbody>
              <tfoot>
                <tr>
                  <td>{{ qText("列合计", "Col Total") }}</td>
                  <td v-for="ct in pivotMatrix.colTotals" :key="`pt-${ct.colKey}`" class="mono tabular query-pivot-cell is-pivot-total">
                    {{ ct.display }}
                  </td>
                  <td v-if="pivotMatrix.hasMultiCols" class="mono tabular query-pivot-cell is-pivot-total">
                    {{ pivotMatrix.grandTotalDisplay }}
                  </td>
                </tr>
              </tfoot>
            </table>
          </div>
          <div v-else class="query-chart-empty section-note">
            {{ qText("暂无可透视的结果数据。", "No rows available to pivot.") }}
          </div>
        </div>
        <div v-else ref="resultScrollRef" class="table-wrap query-result-table" @scroll="onResultScroll">
          <table v-if="resultView()" class="precision-table">
            <thead>
              <tr>
                <th
                  v-for="colIndex in visibleColumnIndices"
                  :key="`${colIndex}-${resultView()?.columns[colIndex]?.name}`"
                  class="query-sort-th"
                  :class="{ 'is-col-pinned': isColPinned(colIndex) }"
                  :style="thStyle(colIndex)"
                >
                  <div class="query-th-inner">
                    <button type="button" class="query-sort-btn" @click="toggleSort(colIndex)">
                      <span class="mono">{{ resultView()?.columns[colIndex]?.name }}</span>
                      <span class="section-note"> {{ resultView()?.columns[colIndex]?.data_type }}</span>
                      <Icon v-if="sortCol === colIndex && sortDir === 'asc'" name="chevronUp" :size="11" />
                      <Icon v-else-if="sortCol === colIndex && sortDir === 'desc'" name="chevronDown" :size="11" />
                    </button>
                    <button
                      type="button"
                      class="query-col-pin-btn"
                      :class="{ active: isColPinned(colIndex) }"
                      :title="isColPinned(colIndex) ? t('queryUnpinCol') : t('queryPinCol')"
                      :aria-label="isColPinned(colIndex) ? t('queryUnpinCol') : t('queryPinCol')"
                      @click.stop="togglePinCol(colIndex)"
                    >
                      <Icon name="lock" :size="10" />
                    </button>
                    <button
                      type="button"
                      class="query-col-profile-btn"
                      :class="{ active: profileCol === colIndex }"
                      :title="t('queryProfileBtnTitle')"
                      :aria-label="`${t('queryProfileBtnTitle')} ${resultView()?.columns[colIndex]?.name}`"
                      @click.stop="toggleColumnProfile(colIndex)"
                    >
                      <Icon name="barChart" :size="11" />
                    </button>
                  </div>
                  <span
                    class="query-col-resize-handle"
                    @mousedown.stop.prevent="startColResize(colIndex, $event)"
                    @dblclick.stop="resetColWidth(colIndex)"
                    @click.stop
                  />
                </th>
              </tr>
            </thead>
            <tbody>
              <tr v-if="resultTopPad > 0" aria-hidden="true">
                <td :colspan="visibleColumnIndices.length || 1" :style="{ height: `${resultTopPad}px`, padding: 0, border: 0 }"></td>
              </tr>
              <tr
                v-for="vRow in virtualResultItems"
                :key="vRow.item.origIndex"
                class="clickable-row"
                :class="{
                  'is-selected': inspectedRowIndex === vRow.item.origIndex,
                  'is-diff-added': snapshotDiff.active && snapshotDiff.addedRows.has(vRow.item.origIndex),
                }"
                @click="openRowInspector(vRow.item.origIndex)"
              >
                <td
                  v-for="cellIndex in visibleColumnIndices"
                  :key="cellIndex"
                  class="mono tabular query-cell-td"
                  :class="{
                    'cell-null': isNullCell(vRow.item.row[cellIndex]),
                    'is-col-pinned': isColPinned(cellIndex),
                    'is-diff-changed': snapshotDiff.active && snapshotDiff.changedCells.has(`${vRow.item.origIndex}:${cellIndex}`),
                  }"
                  :style="thStyle(cellIndex)"
                  @dblclick.stop="openCellPopover($event, vRow.item.origIndex, cellIndex)"
                >
                  <span class="query-cell-inner">
                    <span class="query-cell-text">{{ displayCell(vRow.item.row[cellIndex], resultView()?.columns[cellIndex]?.name) }}</span>
                    <button
                      type="button"
                      class="query-cell-inspect-btn"
                      :title="qText('查看单元格 / JSON 格式化', 'Inspect cell / JSON')"
                      :aria-label="qText('查看单元格', 'Inspect cell')"
                      @click.stop="openCellPopover($event, vRow.item.origIndex, cellIndex)"
                    >
                      <Icon name="view" :size="10" />
                    </button>
                  </span>
                </td>
              </tr>
              <tr v-if="resultBottomPad > 0" aria-hidden="true">
                <td :colspan="visibleColumnIndices.length || 1" :style="{ height: `${resultBottomPad}px`, padding: 0, border: 0 }"></td>
              </tr>
              <tr v-if="!displayResultRows.length && (resultView()?.rows ?? []).length">
                <td :colspan="visibleColumnIndices.length || 1" class="query-result-nomatch">
                  {{ t("queryResultNoMatch") }}
                </td>
              </tr>
            </tbody>
          </table>
          <div v-else class="query-result-empty">
            <span>{{ t("resultEmpty") }}</span>
          </div>
        </div>
      </div>
    </div>
    <div v-if="inspectedRowIndex !== null" class="backdrop query-inspector-backdrop" @click.self="inspectorModal.closeFromOverlay()">
      <aside ref="inspectorEl" class="query-inspector-drawer" role="dialog" aria-modal="true" :aria-label="t('queryRowInspectorTitle', inspectedRowIndex + 1, inspectedRowCount)">
        <div class="query-inspector-head">
          <div class="query-inspector-title tabular">
            {{ t("queryRowInspectorTitle", inspectedRowIndex + 1, inspectedRowCount) }}
          </div>
          <div class="query-inspector-actions">
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              :disabled="inspectedRowIndex <= 0"
              :aria-label="t('drawerPrevCol')"
              @click="stepRowInspector(-1)"
            >
              <Icon name="chevronUp" :size="14" />
            </button>
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              :disabled="inspectedRowIndex >= inspectedRowCount - 1"
              :aria-label="t('drawerNextCol')"
              @click="stepRowInspector(1)"
            >
              <Icon name="chevronDown" :size="14" />
            </button>
            <button type="button" class="btn btn-sm" @click="copyInspectedRowJson()">
              <Icon name="copy" :size="12" />
              <span>{{ t("queryRowInspectorCopyRow") }}</span>
            </button>
            <button type="button" class="btn btn-sm btn-ghost" :aria-label="t('close')" @click="closeRowInspector()">
              <Icon name="close" :size="14" />
            </button>
          </div>
        </div>
        <div class="query-inspector-filter">
          <input
            v-model="inspectorFilter"
            type="text"
            class="input"
            :placeholder="t('queryRowInspectorFilter')"
            :aria-label="t('queryRowInspectorFilter')"
          />
        </div>
        <div class="query-inspector-body">
          <div v-if="!inspectedRowFields.length" class="section-note">{{ t("queryRowInspectorEmpty") }}</div>
          <div v-for="field in inspectedRowFields" :key="field.key" class="query-inspector-field">
            <div class="query-inspector-field-head">
              <span class="mono query-inspector-col">{{ field.name }}</span>
              <span class="section-note mono">{{ field.dataType }}</span>
              <button
                type="button"
                class="btn btn-sm btn-ghost query-inspector-copy"
                :title="t('queryRowInspectorCopyCell')"
                :aria-label="`${t('queryRowInspectorCopyCell')} ${field.name}`"
                @click="copyInspectedField(field.copyValue)"
              >
                <Icon name="copy" :size="12" />
              </button>
            </div>
            <pre class="mono query-inspector-val" :class="{ 'cell-null': field.isNull }">{{ field.text }}</pre>
          </div>
        </div>
      </aside>
    </div>

    <div v-if="closePending" class="backdrop" @click.self="closePendingModal.closeFromOverlay()">
      <div
        ref="closePendingEl"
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
    <div
      v-if="cellPopover"
      ref="cellPopoverRef"
      class="query-cell-popover"
      role="dialog"
      :aria-label="cellPopover.colName"
      :style="{ left: `${cellPopover.x}px`, top: `${cellPopover.y}px` }"
      @click.stop
    >
      <div class="query-cell-pop-head">
        <div class="query-cell-pop-title">
          <strong class="mono">{{ cellPopover.colName }}</strong>
          <span class="query-cell-pop-badge">{{ cellPopover.valueKind }}</span>
          <span class="section-note tabular">{{ cellPopover.raw.length }} {{ qText("字符", "chars") }}</span>
        </div>
        <button type="button" class="btn btn-sm btn-ghost" :aria-label="t('close')" @click="closeCellPopover()">
          <Icon name="close" :size="12" />
        </button>
      </div>
      <div class="query-cell-pop-body">
        <pre v-if="cellPopover.isNull" class="mono query-cell-pop-pre cell-null">NULL</pre>
        <pre v-else-if="cellPopover.prettyJson" class="mono query-cell-pop-pre">{{ cellPopover.prettyJson }}</pre>
        <pre v-else class="mono query-cell-pop-pre">{{ cellPopover.raw }}</pre>
      </div>
      <div class="query-cell-pop-foot">
        <button type="button" class="btn btn-sm" @click="copyCellPopoverValue()">
          <Icon name="copy" :size="11" />
          <span>{{ qText("复制值", "Copy Value") }}</span>
        </button>
        <button type="button" class="btn btn-sm btn-primary" @click="copyCellPopoverWhere()">
          <Icon name="copy" :size="11" />
          <span>{{ qText("复制 WHERE", "Copy WHERE") }}</span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.query-col-resize-handle {
  position: absolute;
  top: 0;
  right: 0;
  width: 5px;
  height: 100%;
  cursor: col-resize;
  user-select: none;
}
.query-col-resize-handle:hover {
  background: var(--dc-accent-line);
}
.ql-saved-row {
  display: flex;
  align-items: center;
  gap: 4px;
}
.ql-saved-load {
  flex: 1 1 auto;
  min-width: 0;
}
.ql-saved-actions {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
}
.ql-saved-actions .is-confirm {
  color: var(--dc-danger);
}
.ql-saved-rename-form {
  display: flex;
  align-items: center;
  gap: 4px;
  width: 100%;
}
.ql-saved-rename-input {
  flex: 1 1 auto;
  min-width: 0;
  height: 26px;
}
</style>
