<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { tryCopyText } from "./clipboard";
import { useModal } from "./useModal";
import { useQueryPreset } from "./queryBus";
import { tauriQueryBackend } from "../api/query-backend";
import type { SavedSqlEntry } from "../types";
import { catalogFields, catalogFtsSearch, type CatalogColumn, type CatalogIndexHitView } from "./api";
import {
  activeConnection,
  activeConnectionId,
  connections,
  detail,
  go,
  lineageEnabled,
  openLineageForTable,
  openTable,
  applyDocumentAttrs,
  overview,
  persistPreferences,
  projectRoot,
  recentTables,
  resolvedTheme,
  runDemo,
  runScan,
  selectConnection,
  setLang,
  setTheme,
  state,
  t,
  toast,
  toggleRailCollapsed,
  showToast,
} from "./state";

const MAX_TABLES = 8;
const MAX_COLUMNS = 8;
const MAX_SAVED_SQL = 6;
const MAX_RECENT_COMMANDS = 5;
const RECENT_COMMANDS_KEY = "dbcanon.v3.recentCommands";

function fuzzyScore(text: string, needleText: string): number {
  const q = needleText.trim().toLowerCase();
  if (!q) return 1;
  const haystack = text.toLowerCase();
  if (!haystack) return 0;
  const idx = haystack.indexOf(q);
  if (idx === 0) return 120 + Math.max(0, 40 - haystack.length);
  if (idx > 0) {
    const prev = haystack[idx - 1];
    const boundary = prev === "_" || prev === "." || prev === "-" || prev === "/" || prev === " ";
    return boundary ? 95 : 75;
  }
  let qi = 0;
  let score = 0;
  let consecutive = 0;
  let first = -1;
  for (let i = 0; i < haystack.length; i += 1) {
    if (haystack[i] === q[qi]) {
      if (first < 0) first = i;
      score += 10 + consecutive * 6;
      const prev = i > 0 ? haystack[i - 1] : "";
      if (i === 0 || prev === "_" || prev === "." || prev === "-" || prev === "/" || prev === " ") {
        score += 8;
      }
      consecutive += 1;
      qi += 1;
      if (qi === q.length) break;
    } else {
      consecutive = 0;
    }
  }
  if (qi < q.length) return 0;
  return Math.max(1, score - Math.min(20, Math.max(0, first)));
}

function bestFuzzyScore(fields: Array<string | null | undefined>, needleText: string): number {
  if (!needleText) return 1;
  let best = 0;
  for (const field of fields) {
    if (!field) continue;
    const score = fuzzyScore(field, needleText);
    if (score > best) best = score;
  }
  return best;
}

function readRecentCommands(): string[] {
  try {
    const raw = localStorage.getItem(RECENT_COMMANDS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed)
      ? parsed.filter((id): id is string => typeof id === "string" && id.length > 0).slice(0, MAX_RECENT_COMMANDS)
      : [];
  } catch {
    return [];
  }
}

const recentCommandIds = ref<string[]>(readRecentCommands());
const pinnedVersion = ref(0);
const savedQueries = ref<SavedSqlEntry[]>([]);
const remoteColumns = ref<CatalogColumn[]>([]);
const ftsHits = ref<CatalogIndexHitView[]>([]);
const ftsElapsedMs = ref<number | null>(null);
const ftsIndexed = ref(false);
let fieldSearchTimer: number | null = null;
let fieldSearchSeq = 0;

function onPinnedRefresh(): void {
  pinnedVersion.value += 1;
}

async function loadSavedQueries(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    savedQueries.value = [];
    return;
  }
  try {
    const list = await tauriQueryBackend.savedList(root);
    savedQueries.value = Array.isArray(list) ? list : [];
  } catch {
    savedQueries.value = [];
  }
}

onMounted(() => {
  window.addEventListener("dbcanon:pinned-changed", onPinnedRefresh);
  window.addEventListener("storage", onPinnedRefresh);
  void loadSavedQueries();
});

onBeforeUnmount(() => {
  window.removeEventListener("dbcanon:pinned-changed", onPinnedRefresh);
  window.removeEventListener("storage", onPinnedRefresh);
  if (fieldSearchTimer !== null) {
    window.clearTimeout(fieldSearchTimer);
    fieldSearchTimer = null;
  }
});

function recordRecentCommand(id: string): void {
  if (
    !id ||
    id.startsWith("tbl-") ||
    id.startsWith("col-") ||
    id.startsWith("sql-") ||
    id.startsWith("pinned-") ||
    id.startsWith("recent-")
  ) {
    return;
  }
  const normalized = id.startsWith("rc-") ? id.slice(3) : id;
  const next = [normalized, ...recentCommandIds.value.filter((item) => item !== normalized)].slice(0, MAX_RECENT_COMMANDS);
  recentCommandIds.value = next;
  try {
    localStorage.setItem(RECENT_COMMANDS_KEY, JSON.stringify(next));
  } catch {
    return;
  }
}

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

interface PaletteItem {
  id: string;
  key: string;
  label: string;
  detail?: string;
  keywords?: string;
  badge?: string;
  mono?: boolean;
  confirm?: boolean;
  run: () => void;
}

interface PaletteGroup {
  id: string;
  label: string;
  meta?: string;
  items: PaletteItem[];
  overflow?: number;
}

async function runScanAction(): Promise<void> {
  if (!activeConnection.value) {
    toast(t("emptyTitle"));
    return;
  }
  await runScan();
}

async function copyText(text: string): Promise<void> {
  if (await tryCopyText(text)) toast(t("toastCopied"));
  else showToast(t("copyFailed"), { tone: "error" });
}

const rawQuery = computed(() => query.value.trim());

const modeFilter = computed<"all" | "actions" | "tables" | "connections">(() => {
  if (rawQuery.value.startsWith(">")) return "actions";
  if (rawQuery.value.startsWith("#")) return "tables";
  if (rawQuery.value.startsWith("@")) return "connections";
  return "all";
});

const needle = computed(() => {
  const val = rawQuery.value;
  if (val.startsWith(">") || val.startsWith("#") || val.startsWith("@")) {
    return val.slice(1).trim().toLowerCase();
  }
  return val.toLowerCase();
});

function setModePrefix(prefix: "" | ">" | "@" | "#"): void {
  const stripped = rawQuery.value.replace(/^[>@#]\s*/, "");
  query.value = prefix ? `${prefix} ${stripped}` : stripped;
  activeIndex.value = 0;
  void nextTick(() => input.value?.focus());
}

const contextItems = computed<PaletteItem[]>(() => {
  if (modeFilter.value === "tables" || modeFilter.value === "connections") return [];
  const tableName = state.surface === "table" ? state.table : "";
  if (!tableName) return [];
  const items: PaletteItem[] = [
    {
      id: "ctx-query",
      key: "cmdkCtxQuery",
      label: t("cmdkCtxQuery"),
      badge: tableName,
      run: () => {
        useQueryPreset(`SELECT * FROM ${tableName} LIMIT 100;`, tableName);
        go("query");
      },
    },
    ...(lineageEnabled.value
      ? [
          {
            id: "ctx-lineage",
            key: "cmdkCtxLineage",
            label: t("cmdkCtxLineage"),
            badge: tableName,
            run: () => openLineageForTable(tableName),
          },
        ]
      : []),
    {
      id: "ctx-copy-sql",
      key: "cmdkCtxCopySql",
      label: t("cmdkCtxCopySql"),
      run: () => copyText(`SELECT * FROM ${tableName} LIMIT 100;`),
    },
    {
      id: "ctx-copy-name",
      key: "cmdkCtxCopyName",
      label: t("cmdkCtxCopyName"),
      run: () => copyText(tableName),
    },
  ];
  return items.filter((item) => !needle.value || `${item.label} ${tableName}`.toLowerCase().includes(needle.value));
});

const pinnedTableItems = computed<PaletteItem[]>(() => {
  void pinnedVersion.value;
  if (modeFilter.value !== "all" || needle.value.length > 0) return [];
  let names: string[] = [];
  try {
    const raw = localStorage.getItem("dbcanon.v3.pinnedTables");
    if (raw) {
      const parsed = JSON.parse(raw) as Record<string, string[]>;
      const scope = activeConnection.value?.id || "default";
      names = Array.isArray(parsed?.[scope]) ? parsed[scope] : [];
    }
  } catch {
    names = [];
  }
  if (!names.length) return [];
  const catalogByName = new Map((overview.value?.tables ?? []).map((table) => [table.name, table]));
  const items: PaletteItem[] = [];
  for (const name of names.slice(0, 6)) {
    const found = catalogByName.get(name);
    if (!found) continue;
    items.push({
      id: `pinned-${found.name}`,
      key: found.name,
      label: `${found.schema}.${found.name}`,
      badge: found.kind.toUpperCase(),
      mono: true,
      run: () => void openTable(found.name),
    });
  }
  return items;
});

const pinnedTableNameSet = computed(() => new Set(pinnedTableItems.value.map((item) => item.key)));

const recentTableItems = computed<PaletteItem[]>(() => {
  if (modeFilter.value !== "all" || needle.value.length > 0) return [];
  const catalogByName = new Map((overview.value?.tables ?? []).map((table) => [table.name, table]));
  const pinned = pinnedTableNameSet.value;
  const items: PaletteItem[] = [];
  for (const name of recentTables.value.slice(0, 6)) {
    if (pinned.has(name)) continue;
    const found = catalogByName.get(name);
    if (!found) continue;
    items.push({
      id: `recent-${found.name}`,
      key: found.name,
      label: `${found.schema}.${found.name}`,
      badge: found.kind.toUpperCase(),
      mono: true,
      run: () => void openTable(found.name),
    });
  }
  return items;
});

const highlightedTableNameSet = computed(() => {
  const s = new Set<string>(pinnedTableNameSet.value);
  for (const item of recentTableItems.value) s.add(item.key);
  return s;
});

const matchedTables = computed(() => {
  if (modeFilter.value === "actions" || modeFilter.value === "connections") return [];
  const list = overview.value?.tables ?? [];
  const value = needle.value;
  const exclude = highlightedTableNameSet.value;
  const scored: Array<{ table: (typeof list)[number]; score: number }> = [];
  for (const table of list) {
    if (!value && exclude.has(table.name)) continue;
    const score = value
      ? bestFuzzyScore([table.name, `${table.schema}.${table.name}`, table.comment ?? ""], value)
      : 1;
    if (score > 0) scored.push({ table, score });
  }
  if (value) {
    scored.sort((a, b) => b.score - a.score || a.table.name.localeCompare(b.table.name));
  }
  return scored.map((entry) => entry.table);
});

const localTableItems = computed<PaletteItem[]>(() =>
  matchedTables.value.slice(0, MAX_TABLES).map((table) => ({
    id: `tbl-${table.name}`,
    key: table.name,
    label: `${table.schema}.${table.name}`,
    detail: table.comment ?? undefined,
    badge: table.kind.toUpperCase(),
    mono: true,
    run: () => void openTable(table.name),
  })),
);

const ftsTableExtras = computed<PaletteItem[]>(() => {
  if (needle.value.length < 2 || !ftsIndexed.value) return [];
  const seen = new Set(localTableItems.value.map((item) => item.key));
  const out: PaletteItem[] = [];
  for (const hit of ftsHits.value) {
    if (hit.entity_type !== "table" || !hit.table_name || seen.has(hit.table_name)) continue;
    seen.add(hit.table_name);
    out.push({
      id: `tbl-fts-${hit.table_name}`,
      key: hit.table_name,
      label: hit.table_name,
      detail: hit.note || hit.comment || undefined,
      badge: "FTS5",
      mono: true,
      run: () => void openTable(hit.table_name),
    });
  }
  return out;
});

const tableItems = computed<PaletteItem[]>(() => [...localTableItems.value, ...ftsTableExtras.value]);

const tableHidden = computed(() => Math.max(0, matchedTables.value.length - localTableItems.value.length));

watch(
  [needle, modeFilter, projectRoot],
  ([q, mode, root]) => {
    if (fieldSearchTimer !== null) {
      window.clearTimeout(fieldSearchTimer);
      fieldSearchTimer = null;
    }
    if (!root || (mode !== "all" && mode !== "tables") || q.length < 2) {
      fieldSearchSeq += 1;
      remoteColumns.value = [];
      ftsHits.value = [];
      ftsElapsedMs.value = null;
      ftsIndexed.value = false;
      return;
    }
    const seq = ++fieldSearchSeq;
    fieldSearchTimer = window.setTimeout(() => {
      void catalogFields({ project_root: root, q, limit: MAX_COLUMNS })
        .then((page) => {
          if (seq !== fieldSearchSeq) return;
          remoteColumns.value = Array.isArray(page?.rows) ? page.rows : [];
        })
        .catch(() => {
          if (seq === fieldSearchSeq) remoteColumns.value = [];
        });
      void catalogFtsSearch({ project_root: root, query: q, limit: 18 })
        .then((res) => {
          if (seq !== fieldSearchSeq) return;
          ftsHits.value = Array.isArray(res?.hits) ? res.hits : [];
          ftsElapsedMs.value = typeof res?.elapsed_ms === "number" ? res.elapsed_ms : null;
          ftsIndexed.value = Boolean(res?.indexed);
        })
        .catch(() => {
          if (seq !== fieldSearchSeq) return;
          ftsHits.value = [];
          ftsElapsedMs.value = null;
          ftsIndexed.value = false;
        });
    }, 120);
  },
  { immediate: true },
);

const localColumnItems = computed<PaletteItem[]>(() => {
  const q = needle.value;
  if (q.length < 2 || (modeFilter.value !== "all" && modeFilter.value !== "tables")) return [];
  const merged = new Map<string, CatalogColumn>();
  for (const col of remoteColumns.value) {
    merged.set(`${col.table}.${col.name}`, col);
  }
  const localCols = detail.value?.columns ?? [];
  for (const col of localCols) {
    const score = bestFuzzyScore(
      [col.name, col.source_comment, col.confirmed_note, col.meaning, col.draft_comment],
      q,
    );
    if (score > 0 && !merged.has(`${col.table}.${col.name}`)) {
      merged.set(`${col.table}.${col.name}`, col);
    }
  }
  const ranked = Array.from(merged.values())
    .map((col) => ({
      col,
      score: bestFuzzyScore(
        [col.name, `${col.table}.${col.name}`, col.source_comment, col.confirmed_note, col.meaning],
        q,
      ),
    }))
    .filter((entry) => entry.score > 0)
    .sort((a, b) => b.score - a.score || a.col.name.localeCompare(b.col.name))
    .slice(0, MAX_COLUMNS);
  return ranked.map(({ col }) => ({
    id: `col-${col.table}-${col.name}`,
    key: `${col.table}.${col.name}`,
    label: `${col.table}.${col.name}`,
    detail: col.confirmed_note || col.meaning || col.source_comment || undefined,
    badge: col.data_type.toUpperCase(),
    mono: true,
    run: () => void openTable(col.table),
  }));
});

const ftsColumnExtras = computed<PaletteItem[]>(() => {
  if (needle.value.length < 2 || !ftsIndexed.value || (modeFilter.value !== "all" && modeFilter.value !== "tables")) {
    return [];
  }
  const seen = new Set(localColumnItems.value.map((item) => item.key));
  const out: PaletteItem[] = [];
  for (const hit of ftsHits.value) {
    if (hit.entity_type !== "column" || !hit.table_name || !hit.column_name) continue;
    const key = `${hit.table_name}.${hit.column_name}`;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({
      id: `col-fts-${hit.table_name}-${hit.column_name}`,
      key,
      label: key,
      detail: hit.note || hit.comment || undefined,
      badge: hit.data_type ? hit.data_type.toUpperCase() : "FTS5",
      mono: true,
      run: () => void openTable(hit.table_name),
    });
  }
  return out;
});

const columnItems = computed<PaletteItem[]>(() => [...localColumnItems.value, ...ftsColumnExtras.value]);

const savedSqlItems = computed<PaletteItem[]>(() => {
  if (modeFilter.value !== "all" && modeFilter.value !== "actions") return [];
  const q = needle.value;
  const list = savedQueries.value;
  if (!list.length) return [];
  const scored = list
    .map((entry) => ({
      entry,
      score: q ? bestFuzzyScore([entry.title, entry.path, "sql 查询 保存"], q) : 1,
    }))
    .filter((item) => item.score > 0)
    .sort((a, b) => b.score - a.score || a.entry.title.localeCompare(b.entry.title))
    .slice(0, MAX_SAVED_SQL);
  return scored.map(({ entry }) => ({
    id: `sql-${entry.path}`,
    key: entry.path,
    label: entry.title,
    detail: entry.path,
    badge: "SQL",
    run: () => {
      void (async () => {
        const root = projectRoot.value;
        if (!root) return;
        try {
          const opened = await tauriQueryBackend.savedOpen(root, entry.path);
          useQueryPreset(opened.sql, opened.title);
          go("query");
        } catch {
          showToast(state.lang === "zh" ? "无法打开保存的查询" : "Failed to open saved query", { tone: "error" });
        }
      })();
    },
  }));
});

const viewItems = computed<PaletteItem[]>(() => {
  if (modeFilter.value === "tables" || modeFilter.value === "connections") return [];
  const list: PaletteItem[] = [
    { id: "view-overview", key: "navOverview", label: t("navOverview"), keywords: "overview home dashboard 概览 首页", run: () => go("overview") },
    { id: "view-issues", key: "navIssues", label: t("navIssues"), keywords: "issues comments governance 问题 治理 缺失", run: () => go("issues") },
    { id: "view-semantic", key: "navSemantic", label: t("navSemantic"), keywords: "semantic audit check 语义 审查", run: () => go("semantic") },
    { id: "view-query", key: "navQuery", label: t("navQuery"), keywords: "query sql editor console 查询 编辑器", run: () => go("query") },
    { id: "view-ai", key: "navAi", label: state.lang === "zh" ? "AI 工作台" : "AI Studio", keywords: "ai studio assistant agent 智能体 工作台", run: () => go("ai") },
    ...(lineageEnabled.value
      ? [{ id: "view-lineage", key: "navLineage", label: t("navLineage"), keywords: "lineage graph dag sql 血缘", run: () => go("lineage") }]
      : []),
    { id: "view-patrol", key: "navPatrol", label: t("navPatrol"), keywords: "patrol schedule monitor 巡检 监控", run: () => go("patrol") },
  ];
  return list
    .map((item) => ({ item, score: bestFuzzyScore([item.label, item.keywords], needle.value) }))
    .filter((entry) => entry.score > 0)
    .sort((a, b) => (needle.value ? b.score - a.score : 0))
    .map((entry) => entry.item);
});

const connectionItems = computed<PaletteItem[]>(() => {
  if (modeFilter.value === "tables" || modeFilter.value === "actions") return [];
  return connections.value
    .map((conn) => ({ conn, score: bestFuzzyScore([conn.name, conn.type_key], needle.value) }))
    .filter((entry) => entry.score > 0)
    .sort((a, b) => (needle.value ? b.score - a.score : 0))
    .map(({ conn }) => ({
      id: `conn-${conn.id}`,
      key: conn.id,
      label: conn.name,
      badge: conn.id === activeConnectionId.value ? t("badgeActive") : conn.type_key.toUpperCase(),
      mono: true,
      run: () => { if (conn.id !== activeConnectionId.value) selectConnection(conn.id); },
    }));
});

const actionItems = computed<PaletteItem[]>(() => {
  if (modeFilter.value === "tables" || modeFilter.value === "connections") return [];
  const list: PaletteItem[] = [
    { id: "act-scan", key: "actionScan", label: t("actionScan"), keywords: "scan refresh metadata 扫描 刷新", run: () => void runScanAction() },
    {
      id: "act-pii-triage",
      key: "actionPiiTriage",
      label: t("actionPiiTriage"),
      keywords: "pii sensitive triage privacy 敏感 隐私",
      run: () => {
        if (!activeConnection.value) {
          toast(t("emptyTitle"));
          state.connEditId = "";
          state.connOpen = true;
          return;
        }
        state.piiTriageOpen = true;
      },
    },
    {
      id: "act-export",
      key: "actionExport",
      label: t("actionExport"),
      keywords: "export bundle studio markdown 导出 文档",
      run: () => {
        if (!activeConnection.value) {
          toast(t("emptyTitle"));
          state.connEditId = "";
          state.connOpen = true;
          return;
        }
        state.exportOpen = true;
      },
    },
    { id: "act-settings", key: "actionSettings", label: t("actionSettings"), keywords: "settings preferences config 设置 配置 偏好", run: () => (state.settingsOpen = true) },
    { id: "act-new-conn", key: "actionNewConn", label: t("actionNewConn"), keywords: "connection database new add 连接 数据库 新建", run: () => ((state.connEditId = ""), (state.connOpen = true)) },
    { id: "act-shortcuts", key: "actionShortcuts", label: t("actionShortcuts"), keywords: "shortcuts keyboard hotkeys help 快捷键 帮助", run: () => (state.shortcutsOpen = true) },
    {
      id: "act-density",
      key: "actionToggleDensity",
      label: t("actionToggleDensity"),
      keywords: "density compact comfort 密度 紧凑",
      run: () => {
        state.density = state.density === "compact" ? "comfort" : "compact";
        persistPreferences();
        applyDocumentAttrs();
      },
    },
    { id: "act-rail", key: "railCollapse", label: t("railCollapse"), keywords: "sidebar rail collapse toggle 侧栏 折叠", run: () => toggleRailCollapsed() },
    {
      id: "act-theme",
      key: "actionToggleTheme",
      label: t("actionToggleTheme"),
      keywords: "theme dark light mode 主题 暗色 亮色 深色 浅色",
      run: () => setTheme(resolvedTheme.value === "dark" ? "light" : "dark"),
    },
    {
      id: "act-lang",
      key: "actionToggleLang",
      label: t("actionToggleLang"),
      keywords: "language english chinese zh en 语言 中文 英文",
      run: () => setLang(state.lang === "zh" ? "en" : "zh"),
    },
    { id: "act-demo", key: "actionDemo", label: t("actionDemo"), keywords: "demo sample sandbox 演示 示例", confirm: true, run: () => void runDemo() },
  ];
  return list
    .map((item) => ({ item, score: bestFuzzyScore([item.label, item.keywords], needle.value) }))
    .filter((entry) => entry.score > 0)
    .sort((a, b) => (needle.value ? b.score - a.score : 0))
    .map((entry) => entry.item);
});

const recentActionItems = computed<PaletteItem[]>(() => {
  if (modeFilter.value !== "all" || needle.value.length > 0) return [];
  if (!recentCommandIds.value.length) return [];
  const lookup = new Map<string, PaletteItem>();
  for (const item of actionItems.value) lookup.set(item.id, item);
  for (const item of viewItems.value) lookup.set(item.id, item);
  for (const item of connectionItems.value) lookup.set(item.id, item);
  const out: PaletteItem[] = [];
  for (const id of recentCommandIds.value) {
    const found = lookup.get(id);
    if (!found) continue;
    out.push({ ...found, id: `rc-${found.id}`, badge: found.badge || undefined });
  }
  return out;
});

const groups = computed<PaletteGroup[]>(() => {
  const result: PaletteGroup[] = [];
  if (contextItems.value.length) result.push({ id: "context", label: t("cmdkContext"), items: contextItems.value });
  if (recentActionItems.value.length) {
    result.push({ id: "recent-actions", label: t("cmdkRecentActions"), items: recentActionItems.value });
  }
  if (pinnedTableItems.value.length) {
    result.push({ id: "pinned", label: t("treePinned"), items: pinnedTableItems.value });
  }
  if (recentTableItems.value.length) {
    result.push({ id: "recent", label: t("treeRecent"), items: recentTableItems.value });
  }
  const ftsChip = ftsElapsedMs.value !== null ? `FTS5 · ${ftsElapsedMs.value}ms` : undefined;
  const tableHasFts = ftsTableExtras.value.length > 0;
  const columnHasFts = ftsColumnExtras.value.length > 0;
  if (tableItems.value.length) {
    result.push({
      id: "tables",
      label: t("cmdkTables"),
      meta: tableHasFts ? ftsChip : undefined,
      items: tableItems.value,
      overflow: tableHidden.value,
    });
  }
  if (columnItems.value.length) {
    result.push({
      id: "columns",
      label: state.lang === "zh" ? "字段" : "Columns",
      meta: !tableHasFts && columnHasFts ? ftsChip : undefined,
      items: columnItems.value,
    });
  }
  if (savedSqlItems.value.length) {
    result.push({
      id: "saved-sql",
      label: state.lang === "zh" ? "保存的 SQL" : "Saved SQL",
      items: savedSqlItems.value,
    });
  }
  const recentSet = new Set(recentActionItems.value.map((item) => item.id.slice(3)));
  const remainingViews = recentSet.size ? viewItems.value.filter((item) => !recentSet.has(item.id)) : viewItems.value;
  const remainingActions = recentSet.size ? actionItems.value.filter((item) => !recentSet.has(item.id)) : actionItems.value;
  if (remainingViews.length) result.push({ id: "views", label: t("cmdkViews"), items: remainingViews });
  if (connectionItems.value.length && (modeFilter.value === "connections" || needle.value.length > 0)) {
    result.push({ id: "connections", label: t("cmdkConnections"), items: connectionItems.value });
  }
  if (remainingActions.length) result.push({ id: "actions", label: t("cmdkActions"), items: remainingActions });
  return result;
});

const flatRows = computed<PaletteItem[]>(() => groups.value.flatMap((group) => group.items));

const indexMap = computed<Map<string, number>>(() => {
  const map = new Map<string, number>();
  flatRows.value.forEach((item, idx) => map.set(item.id, idx));
  return map;
});

const activeRow = computed<PaletteItem | null>(() => flatRows.value[activeIndex.value] ?? null);

watch(query, () => {
  activeIndex.value = 0;
  pending.value = "";
});

watch(
  () => flatRows.value.length,
  (total) => {
    if (activeIndex.value >= total) activeIndex.value = Math.max(0, total - 1);
  },
);

watch(activeIndex, () => {
  void nextTick(() => {
    const row = activeRow.value;
    if (!row) return;
    document.getElementById(`cmdk-row-${row.id}`)?.scrollIntoView?.({ block: "nearest" });
  });
});

function close(): void {
  state.cmdkOpen = false;
}

function move(delta: number): void {
  const total = flatRows.value.length;
  if (total === 0) return;
  activeIndex.value = (activeIndex.value + delta + total) % total;
}

function pickItem(item: PaletteItem): void {
  if (item.confirm) {
    pending.value = item.id;
    void focusConfirmCancel();
    return;
  }
  recordRecentCommand(item.id);
  close();
  item.run();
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
  const item = flatRows.value.find((entry) => entry.id === pending.value);
  pending.value = "";
  if (!item) return;
  recordRecentCommand(item.id);
  close();
  item.run();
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
  if (row) pickItem(row);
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
          :aria-expanded="flatRows.length > 0"
          :aria-activedescendant="activeRow ? `cmdk-row-${activeRow.id}` : undefined"
          :placeholder="`${t('cmdkTitle')} (${t('cmdkHintPrefix')})`"
          :aria-label="t('cmdkTitle')"
          @keydown="onKeydown"
        />
        <span class="kbd">Esc</span>
      </div>
      <div class="cmdk-mode-pills" role="group" :aria-label="t('cmdkHintPrefix')">
        <button
          type="button"
          class="cmdk-mode-pill"
          :class="{ active: modeFilter === 'all' }"
          @click="setModePrefix('')"
        >{{ t("cmdkModeAll") }}</button>
        <button
          type="button"
          class="cmdk-mode-pill"
          :class="{ active: modeFilter === 'actions' }"
          @click="setModePrefix('>')"
        >{{ t("cmdkModeActions") }}</button>
        <button
          type="button"
          class="cmdk-mode-pill"
          :class="{ active: modeFilter === 'connections' }"
          @click="setModePrefix('@')"
        >{{ t("cmdkModeConnections") }}</button>
        <button
          type="button"
          class="cmdk-mode-pill"
          :class="{ active: modeFilter === 'tables' }"
          @click="setModePrefix('#')"
        >{{ t("cmdkModeTables") }}</button>
      </div>
      <div v-if="pending" class="cmdk-confirm">
        <span>{{ t("cmdkDemoConfirm") }}</span>
        <div class="cmdk-confirm-actions">
          <button ref="confirmCancel" class="btn btn-sm" @click="cancelPending()">{{ t("cancel") }}</button>
          <button class="btn btn-sm btn-primary" @click="confirmPending()">{{ t("cmdkConfirm") }}</button>
        </div>
      </div>
      <div id="cmdk-listbox" class="cmdk-results" role="listbox" :aria-label="t('cmdkTitle')">
        <template v-for="group in groups" :key="group.id">
          <div class="cmdk-group-label">{{ group.label }}<span v-if="group.meta" class="muted"> · {{ group.meta }}</span></div>
          <button
            v-for="item in group.items"
            :id="`cmdk-row-${item.id}`"
            :key="item.id"
            class="cmdk-item"
            :class="{ active: activeIndex === (indexMap.get(item.id) ?? -1) }"
            role="option"
            :aria-selected="activeIndex === (indexMap.get(item.id) ?? -1)"
            @mouseenter="activeIndex = indexMap.get(item.id) ?? 0"
            @click="pickItem(item)"
          >
            <span class="cmdk-item-main">
              <span :class="{ mono: item.mono }">{{ item.label }}</span>
              <span v-if="item.detail" class="cmdk-item-detail">{{ item.detail }}</span>
            </span>
            <span v-if="item.badge" class="badge mono">{{ item.badge }}</span>
          </button>
          <div v-if="group.overflow && group.overflow > 0" class="cmdk-note">{{ t("cmdkMore", group.overflow) }}</div>
        </template>
        <div v-if="!flatRows.length" class="cmdk-empty">{{ t("cmdkEmpty") }}</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.cmdk-item-main {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
  text-align: left;
}

.cmdk-item-detail {
  font-size: 11px;
  color: var(--dc-text-3);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 380px;
}
</style>
