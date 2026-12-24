<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import SegmentedTabs, { type SegmentedTabItem } from "./SegmentedTabs.vue";
import { copyText } from "./clipboard";
import {
  activeConnection,
  detail,
  detailError,
  detailLoading,
  go,
  loadOverview,
  loadTable,
  openLineageForTable,
  openTable,
  prefs,
  projectRoot,
  savePrefs,
  showToast,
  state,
  t,
  toast,
} from "./state";
import { handleHorizontalResizeKey, startHorizontalResize } from "./resize";
import { issueKindKey, objectKindKey } from "./i18n";
import { annotationSave, governanceSaveColumn, governanceSaveTable, lineageEgoGraph, tableQualityProbePlan, tableQualityProbeRun, type CatalogColumn, type CatalogTable, type ColumnQualityMetric, type EgoLineageResult, type TableProbeSqlPlan, type TableQualityProbeReport } from "./api";
import { useQueryPreset } from "./queryBus";
import { useModal } from "./useModal";

const drawer = ref<CatalogColumn | null>(null);
const drawerTab = ref<"overview" | "governance">("overview");
const drawerTabItems = computed<SegmentedTabItem[]>(() => [
  { value: "overview", label: t("drawerTabOverview") },
  { value: "governance", label: t("drawerTabGovernance") },
]);
const drawerEl = ref<HTMLElement | null>(null);
const highlightColumn = ref("");
const TABLE_FOCUS_KEY = "dbcanon.v3.tableFocus";
const DRAWER_MIN = 360;
const DRAWER_MAX_LIMIT = 900;
const DRAWER_DEFAULT = 540;
const drawerWidth = ref(prefs.drawerWidth);

watch(
  () => prefs.drawerWidth,
  (value) => {
    drawerWidth.value = value;
  },
);

function drawerMax(): number {
  return Math.max(DRAWER_MIN, Math.min(DRAWER_MAX_LIMIT, Math.round(window.innerWidth - 80)));
}

function beginDrawerResize(event: PointerEvent): void {
  startHorizontalResize(event, {
    start: drawerWidth.value,
    min: DRAWER_MIN,
    max: drawerMax(),
    invert: true,
    onMove: (value) => {
      drawerWidth.value = value;
    },
    onEnd: (value) => {
      drawerWidth.value = value;
      savePrefs({ drawerWidth: value });
    },
  });
}

function keyDrawerResize(event: KeyboardEvent): void {
  handleHorizontalResizeKey(event, {
    value: drawerWidth.value,
    min: DRAWER_MIN,
    max: drawerMax(),
    invert: true,
    reset: DRAWER_DEFAULT,
    onMove: (value) => {
      drawerWidth.value = value;
    },
    onCommit: (value) => {
      drawerWidth.value = value;
      savePrefs({ drawerWidth: value });
    },
  });
}

function resetDrawerResize(): void {
  drawerWidth.value = DRAWER_DEFAULT;
  savePrefs({ drawerWidth: DRAWER_DEFAULT });
}

const table = computed(() => detail.value?.table ?? null);
const egoLineage = ref<EgoLineageResult | null>(null);
const egoLineageLoading = ref(false);
let egoLineageSeq = 0;

const probeOpen = ref(false);
const probeLoading = ref(false);
const probePlan = ref<TableProbeSqlPlan | null>(null);
const probeError = ref("");
const probeCopied = ref(false);
let probeSeq = 0;
const probeRunLoading = ref(false);
const probeReport = ref<TableQualityProbeReport | null>(null);
const probeRunError = ref("");
let probeRunSeq = 0;

const fullTableName = computed(() => {
  if (!table.value) return "";
  return table.value.schema ? `${table.value.schema}.${table.value.name}` : table.value.name;
});
const canRunProbe = computed(() => Boolean(activeConnection.value?.id && projectRoot.value && fullTableName.value));

const directUpstreamTables = computed(() => {
  const result = egoLineage.value;
  const focus = fullTableName.value.toLowerCase();
  const bare = (table.value?.name ?? "").toLowerCase();
  if (!result) return [] as string[];
  const nodeLabel = new Map(result.graph.nodes.map((node) => [node.id, node.name || node.id]));
  const focusIds = new Set(
    result.graph.nodes
      .filter((node) => {
        const name = (node.name || node.id).toLowerCase();
        return name === focus || name === bare || node.id.toLowerCase() === focus;
      })
      .map((node) => node.id),
  );
  const seen = new Set<string>();
  const list: string[] = [];
  for (const edge of result.graph.edges) {
    if (!focusIds.has(edge.target_node_id) || focusIds.has(edge.source_node_id)) continue;
    const label = nodeLabel.get(edge.source_node_id) ?? edge.source_node_id;
    const key = label.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      list.push(label);
    }
  }
  return list.sort((a, b) => a.localeCompare(b));
});

const directDownstreamTables = computed(() => {
  const result = egoLineage.value;
  const focus = fullTableName.value.toLowerCase();
  const bare = (table.value?.name ?? "").toLowerCase();
  if (!result) return [] as string[];
  const nodeLabel = new Map(result.graph.nodes.map((node) => [node.id, node.name || node.id]));
  const focusIds = new Set(
    result.graph.nodes
      .filter((node) => {
        const name = (node.name || node.id).toLowerCase();
        return name === focus || name === bare || node.id.toLowerCase() === focus;
      })
      .map((node) => node.id),
  );
  const seen = new Set<string>();
  const list: string[] = [];
  for (const edge of result.graph.edges) {
    if (!focusIds.has(edge.source_node_id) || focusIds.has(edge.target_node_id)) continue;
    const label = nodeLabel.get(edge.target_node_id) ?? edge.target_node_id;
    const key = label.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      list.push(label);
    }
  }
  return list.sort((a, b) => a.localeCompare(b));
});

watch(
  [() => projectRoot.value, () => fullTableName.value],
  async ([root, name]) => {
    probeSeq += 1;
    probeOpen.value = false;
    probeLoading.value = false;
    probePlan.value = null;
    probeError.value = "";
    probeCopied.value = false;
    probeRunSeq += 1;
    probeRunLoading.value = false;
    probeReport.value = null;
    probeRunError.value = "";
    const seq = ++egoLineageSeq;
    egoLineage.value = null;
    if (!root || !name) {
      egoLineageLoading.value = false;
      return;
    }
    egoLineageLoading.value = true;
    try {
      const res = await lineageEgoGraph({
        project_root: root,
        focus_table: name,
        direction: "both",
        max_depth: 1,
      });
      if (seq === egoLineageSeq) {
        egoLineage.value = res;
      }
    } catch {
      if (seq === egoLineageSeq) {
        egoLineage.value = null;
      }
    } finally {
      if (seq === egoLineageSeq) {
        egoLineageLoading.value = false;
      }
    }
  },
  { immediate: true },
);

const columns = computed(() => detail.value?.columns ?? []);
const fieldFilterMode = ref<"all" | "missing" | "pii" | "recent7d">("all");
const columnQuery = ref("");
const SEVEN_DAYS_MS = 7 * 24 * 60 * 60 * 1000;

function parseUpdatedAt(value?: string | null): number | null {
  if (!value) return null;
  const ms = Date.parse(value);
  return Number.isFinite(ms) ? ms : null;
}

function isUpdatedWithin7d(row: CatalogColumn): boolean {
  const ms = parseUpdatedAt(row.note_updated_at);
  if (ms === null) return false;
  return Date.now() - ms <= SEVEN_DAYS_MS;
}

function isMissingColumn(row: CatalogColumn): boolean {
  return (row.meaning ?? "").trim() === "" && (row.source_comment ?? "").trim() === "";
}

function isPiiColumn(row: CatalogColumn): boolean {
  return row.pii_state === "confirmed" || row.pii_state === "suspected" || Boolean(row.mask_policy);
}

const missingColCount = computed(() => columns.value.filter(isMissingColumn).length);
const piiColCount = computed(() => columns.value.filter(isPiiColumn).length);
const recent7dCount = computed(() => columns.value.filter(isUpdatedWithin7d).length);

const filteredColumns = computed(() => {
  const needle = columnQuery.value.trim().toLowerCase();
  return columns.value.filter((row) => {
    if (fieldFilterMode.value === "missing" && !isMissingColumn(row)) return false;
    if (fieldFilterMode.value === "pii" && !isPiiColumn(row)) return false;
    if (fieldFilterMode.value === "recent7d" && !isUpdatedWithin7d(row)) return false;
    if (!needle) return true;
    const hay = `${row.name} ${row.data_type} ${row.source_comment ?? ""} ${row.meaning ?? ""}`.toLowerCase();
    return hay.includes(needle);
  });
});

const FIELD_PAGE = 40;
const fieldPage = ref(0);
const fieldPages = computed(() => Math.max(1, Math.ceil(filteredColumns.value.length / FIELD_PAGE)));
const pagedColumns = computed(() => {
  const start = fieldPage.value * FIELD_PAGE;
  return filteredColumns.value.slice(start, start + FIELD_PAGE);
});

watch([fieldFilterMode, columnQuery], () => {
  fieldPage.value = 0;
});

watch(
  () => detail.value?.table?.name ?? "",
  () => {
    fieldFilterMode.value = "all";
    columnQuery.value = "";
    fieldPage.value = 0;
  },
);

const issues = computed(() => detail.value?.issues ?? []);
const issueExpanded = ref(false);

const coveragePct = computed(() => {
  const list = columns.value;
  if (!list.length) return 0;
  const covered = list.filter((row) => (row.meaning ?? "").trim() !== "").length;
  return Math.round((covered / list.length) * 1000) / 10;
});

const coverageFill = computed(() => {
  if (coveragePct.value >= 80) return "dc-bar__fill--ok";
  if (coveragePct.value >= 50) return "dc-bar__fill--warn";
  return "dc-bar__fill--danger";
});

const confirmedCount = computed(() => columns.value.filter((row) => row.status === "confirmed").length);
const inferredCount = computed(() => columns.value.filter((row) => row.status === "inferred").length);

const drawerOpen = computed({
  get: () => drawer.value !== null,
  set: (open: boolean) => {
    if (!open) drawer.value = null;
  },
});

const drawerModal = useModal({
  open: drawerOpen,
  container: drawerEl,
  onClose: () => {
    drawer.value = null;
  },
});

const businessDraft = ref("");
const businessSaving = ref(false);

function formatRelativeTime(value?: string | null): string {
  const ms = parseUpdatedAt(value);
  if (ms === null) return value ?? "";
  const diffSec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (diffSec < 60) return t("tableUpdatedJustNow");
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return t("tableUpdatedMinutesAgo", diffMin);
  const diffHours = Math.floor(diffMin / 60);
  if (diffHours < 24) return t("tableUpdatedHoursAgo", diffHours);
  const diffDays = Math.floor(diffHours / 24);
  if (diffDays <= 30) return t("tableUpdatedDaysAgo", diffDays);
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function formatFullNoteMeta(row?: CatalogColumn | null): string {
  if (!row?.note_updated_at) return "";
  const at = row.note_updated_at;
  const by = (row.note_updated_by ?? "").trim();
  return by ? `${at} (${t("tableUpdatedBy", by)})` : at;
}

const drawerBusinessUpdatedLabel = computed(() => {
  const col = drawer.value;
  if (!col?.note_updated_at) return "";
  return formatRelativeTime(col.note_updated_at);
});

const drawerBusinessUpdatedTitle = computed(() => formatFullNoteMeta(drawer.value));

const businessDirty = computed(() => {
  const col = drawer.value;
  if (!col) return false;
  return businessDraft.value.trim() !== businessOf(col);
});

async function saveBusinessNote(): Promise<void> {
  const root = projectRoot.value;
  const current = table.value;
  const col = drawer.value;
  if (!root || !current || !col || businessSaving.value) return;
  businessSaving.value = true;
  try {
    const cleaned = businessDraft.value.trim();
    const res = await annotationSave({
      project_root: root,
      table: current.name,
      column: col.name,
      note: cleaned || null,
    });
    await loadTable(current.name, true);
    const refreshed = columns.value.find((item) => item.name === col.name);
    if (refreshed) {
      drawer.value = refreshed;
      businessDraft.value = businessOf(refreshed);
    }
    const stamp = res.updated_at ? formatRelativeTime(res.updated_at) : t("tableUpdatedJustNow");
    showToast(t("businessSaved", stamp), { tone: "success" });
  } catch (err) {
    showToast(String(err), { tone: "error" });
  } finally {
    businessSaving.value = false;
  }
}

function openDrawer(row: CatalogColumn): void {
  drawer.value = row;
  businessDraft.value = businessOf(row);
}

function closeDrawer(): void {
  drawerModal.close();
}

function takeFocusRequest(tableName: string): string {
  try {
    const raw = localStorage.getItem(TABLE_FOCUS_KEY);
    if (!raw) return "";
    localStorage.removeItem(TABLE_FOCUS_KEY);
    const parsed = JSON.parse(raw) as { table?: string; column?: string };
    if (parsed.table !== tableName || !parsed.column) return "";
    return parsed.column;
  } catch {
    return "";
  }
}

async function focusRequestedColumn(tableName: string): Promise<void> {
  const column = takeFocusRequest(tableName);
  if (!column) return;
  const index = columns.value.findIndex((item) => item.name === column);
  if (index < 0) return;
  fieldPage.value = Math.floor(index / FIELD_PAGE);
  highlightColumn.value = column;
  drawer.value = columns.value[index];
  await nextTick();
  const row = document.querySelector(".precision-table tbody tr.is-focused");
  row?.scrollIntoView({ block: "nearest" });
}

watch(
  () => state.table,
  async (value) => {
    drawer.value = null;
    fieldPage.value = 0;
    issueExpanded.value = false;
    highlightColumn.value = "";
    if (!value) return;
    await loadTable(value);
    await focusRequestedColumn(value);
  },
  { immediate: true },
);

function retryTable(): void {
  const name = state.table;
  if (name) void loadTable(name);
}

function statusLabel(row: CatalogColumn): string {
  if (row.status === "confirmed") return t("statusConfirmed");
  if (row.status === "conflict") return t("statusConflict");
  if (row.status === "inferred") return t("statusInferred");
  return t("statusPending");
}

function statusTone(row: CatalogColumn): string {
  if (row.status === "confirmed") return "dc-status--confirmed";
  if (row.status === "conflict") return "dc-status--conflict";
  if (row.status === "inferred") return "dc-status--draft";
  return "dc-status--pending";
}

function keysOf(row: CatalogColumn): string[] {
  const keys: string[] = [];
  if (row.primary_key) keys.push("PK");
  if (row.unique && !row.primary_key) keys.push("UK");
  return keys;
}

function commentOf(row: CatalogColumn): string {
  return (row.source_comment ?? "").trim() || (row.draft_comment ?? "").trim();
}

function commentIsDraft(row: CatalogColumn): boolean {
  return !(row.source_comment ?? "").trim() && Boolean((row.draft_comment ?? "").trim());
}

function businessOf(row: CatalogColumn): string {
  return (row.confirmed_note ?? "").trim();
}

const drawerIndex = computed(() => {
  const current = drawer.value;
  if (!current) return -1;
  return filteredColumns.value.findIndex((col) => col.name === current.name);
});

const canStepPrev = computed(() => drawerIndex.value > 0);
const canStepNext = computed(() => drawerIndex.value >= 0 && drawerIndex.value < filteredColumns.value.length - 1);

function stepDrawer(delta: -1 | 1): void {
  const nextIndex = drawerIndex.value + delta;
  const target = filteredColumns.value[nextIndex];
  if (!target) return;
  fieldPage.value = Math.floor(nextIndex / FIELD_PAGE);
  openDrawer(target);
  void nextTick(() => {
    const escaped = target.name.replace(/"/g, '\"');
    const rowEl = document.querySelector(`tr[data-col-name="${escaped}"]`);
    rowEl?.scrollIntoView({ block: "nearest" });
  });
}

function onDrawerStepKey(event: KeyboardEvent): void {
  if (!drawer.value || !event.altKey) return;
  const target = event.target as HTMLElement | null;
  const tag = target?.tagName?.toLowerCase() ?? "";
  if (tag === "input" || tag === "textarea" || tag === "select" || target?.isContentEditable) return;
  if (event.key === "ArrowUp" && canStepPrev.value) {
    event.preventDefault();
    stepDrawer(-1);
  } else if (event.key === "ArrowDown" && canStepNext.value) {
    event.preventDefault();
    stepDrawer(1);
  }
}

const recipeMenuOpen = ref(false);
const recipeMenuRef = ref<HTMLElement | null>(null);
const copiedColName = ref("");

function onRecipeDocClick(event: MouseEvent): void {
  if (!recipeMenuOpen.value) return;
  const target = event.target as Node | null;
  if (recipeMenuRef.value && target && !recipeMenuRef.value.contains(target)) {
    recipeMenuOpen.value = false;
  }
}

function onRecipeKey(event: KeyboardEvent): void {
  if (recipeMenuOpen.value && event.key === "Escape") {
    recipeMenuOpen.value = false;
  }
}

onMounted(() => {
  window.addEventListener("keydown", onDrawerStepKey);
  window.addEventListener("click", onRecipeDocClick);
  window.addEventListener("keydown", onRecipeKey);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onDrawerStepKey);
  window.removeEventListener("click", onRecipeDocClick);
  window.removeEventListener("keydown", onRecipeKey);
});

async function copyColumnName(name: string): Promise<void> {
  await copyText(name);
  copiedColName.value = name;
  toast(t("tableColNameCopied", name));
  window.setTimeout(() => {
    if (copiedColName.value === name) copiedColName.value = "";
  }, 1200);
}

function buildRecipePrompt(kind: "join" | "quality" | "doc"): string {
  const current = table.value;
  if (!current) return "";
  const full = current.schema ? `${current.schema}.${current.name}` : current.name;
  const cols = columns.value;
  const colLines = cols.map((row) => {
    const keys = keysOf(row).join(",");
    const keyTag = keys ? ` [${keys}]` : "";
    const nullTag = row.nullable ? "NULL" : "NOT NULL";
    const desc = businessOf(row) || commentOf(row) || "—";
    return `- ${row.name} (${row.data_type}, ${nullTag})${keyTag}: ${desc}`;
  });
  if (kind === "join") {
    const up = directUpstreamTables.value.length ? `Upstream: ${directUpstreamTables.value.join(", ")}` : "";
    const down = directDownstreamTables.value.length ? `Downstream: ${directDownstreamTables.value.join(", ")}` : "";
    return [
      `Write safe read-only JOIN SQL involving ${full}.`,
      current.comment ? `Table description: ${current.comment}` : "",
      up,
      down,
      "Columns:",
      ...colLines,
    ]
      .filter(Boolean)
      .join("\n");
  }
  if (kind === "quality") {
    return [
      `Generate SQL data quality checks (null rate, duplicate primary keys, freshness, and outlier checks) for ${full}.`,
      current.comment ? `Table description: ${current.comment}` : "",
      "Columns:",
      ...colLines,
    ]
      .filter(Boolean)
      .join("\n");
  }
  const missing = cols.filter(isMissingColumn);
  const targetCols = missing.length ? missing : cols;
  return [
    `Draft concise business descriptions for the following columns in ${full}:`,
    current.comment ? `Table description: ${current.comment}` : "",
    ...targetCols.map((row) => `- ${row.name} (${row.data_type})`),
  ]
    .filter(Boolean)
    .join("\n");
}

async function copyAiRecipe(kind: "join" | "quality" | "doc"): Promise<void> {
  const prompt = buildRecipePrompt(kind);
  if (!prompt) return;
  await copyText(prompt);
  recipeMenuOpen.value = false;
  toast(t("tableRecipeCopied"));
}

async function copyForAi(): Promise<void> {
  const current = table.value;
  if (!current) return;
  const metaParts: string[] = [];
  if (current.security_level) metaParts.push(`Security: ${current.security_level}`);
  if (current.domain) metaParts.push(`Domain: ${current.domain}`);
  if (current.owner) metaParts.push(`Owner: ${current.owner}`);
  if (current.tags?.length) metaParts.push(`Tags: ${current.tags.join(", ")}`);
  const lines = [
    `## ${current.schema}.${current.name} (${t(objectKindKey(current.kind))})`,
  ];
  if (current.comment) lines.push(current.comment);
  if (metaParts.length) lines.push(metaParts.join(" | "));
  if (directUpstreamTables.value.length) lines.push(`Upstream: ${directUpstreamTables.value.join(", ")}`);
  if (directDownstreamTables.value.length) lines.push(`Downstream: ${directDownstreamTables.value.join(", ")}`);
  lines.push("");
  for (const row of columns.value) {
    const piiTag = row.pii_state === "confirmed" || row.mask_policy
      ? ` [PII${row.mask_policy ? `: ${row.mask_policy}` : ""}]`
      : "";
    const nullTag = row.nullable ? "NULL" : "NOT NULL";
    const note = businessOf(row) ? t("copyForAiBusinessNote", businessOf(row)) : "";
    lines.push(`- ${row.name} (${row.data_type}, ${nullTag})${piiTag} — ${commentOf(row) || "—"}${note}`);
  }
  const payload = lines.join("\n");
  await copyText(payload);
  const estTokens = Math.max(1, Math.round(payload.length / 3.5));
  toast(t("aiContextCopied", estTokens));
}

function quoteIdent(name: string, driver: string): string {
  if (driver === "mysql" || driver === "doris") return `\`${name.replace(/\`/g, "\`\`")}\``;
  if (driver === "sqlserver" || driver === "mssql") return `[${name.replace(/]/g, "]]")}]`;
  return `"${name.replace(/"/g, '""')}"`;
}

function previewSql(current: CatalogTable): string {
  const driver = (activeConnection.value?.type_key ?? "").toLowerCase();
  const target = `${quoteIdent(current.schema, driver)}.${quoteIdent(current.name, driver)}`;
  const limit = Math.max(1, prefs.defaultLimit || 100);
  if (driver === "sqlserver" || driver === "mssql") return `select top ${limit} * from ${target}`;
  if (driver === "oracle") return `select * from ${target} fetch first ${limit} rows only`;
  return `select * from ${target} limit ${limit}`;
}

function buildSelectTemplate(current: CatalogTable, cols: CatalogColumn[]): string {
  const driver = (activeConnection.value?.type_key ?? "").toLowerCase();
  const target = `${quoteIdent(current.schema, driver)}.${quoteIdent(current.name, driver)}`;
  const list = cols.length ? cols.map((col) => `  ${quoteIdent(col.name, driver)}`).join(",\n") : "  *";
  if (driver === "sqlserver" || driver === "mssql") {
    return `SELECT TOP 50\n${list}\nFROM ${target};`;
  }
  if (driver === "oracle") {
    return `SELECT\n${list}\nFROM ${target}\nFETCH FIRST 50 ROWS ONLY;`;
  }
  return `SELECT\n${list}\nFROM ${target}\nLIMIT 50;`;
}

async function copySelectTemplate(): Promise<void> {
  const current = table.value;
  if (!current) return;
  const sourceCols = filteredColumns.value.length ? filteredColumns.value : columns.value;
  await copyText(buildSelectTemplate(current, sourceCols));
  toast(t("tableSelectTemplateCopied", sourceCols.length));
}

type DdlDialect = "mysql" | "doris" | "postgres" | "sqlite" | "sqlserver";
const ddlOpen = ref(false);
const ddlEl = ref<HTMLElement | null>(null);
const ddlDialect = ref<DdlDialect>("mysql");
const ddlCopied = ref(false);

const ddlModal = useModal({
  open: ddlOpen,
  container: ddlEl,
  onClose: () => {
    ddlOpen.value = false;
  },
});

function inferDialect(): DdlDialect {
  const key = (activeConnection.value?.type_key ?? "").toLowerCase();
  if (key.includes("postgres") || key === "pg") return "postgres";
  if (key.includes("sqlite")) return "sqlite";
  if (key.includes("sqlserver") || key.includes("mssql")) return "sqlserver";
  if (key.includes("doris")) return "doris";
  return "mysql";
}

function openDdlModal(): void {
  ddlDialect.value = inferDialect();
  ddlCopied.value = false;
  ddlOpen.value = true;
}

function escSqlStr(text: string): string {
  return text.replace(/'/g, "''");
}

const generatedDdl = computed(() => {
  const current = table.value;
  if (!current) return "";
  const d = ddlDialect.value;
  const tblRef =
    d === "sqlite" || !current.schema
      ? quoteIdent(current.name, d)
      : `${quoteIdent(current.schema, d)}.${quoteIdent(current.name, d)}`;
  const bodyLines: string[] = [];
  const pkCols: string[] = [];
  const uniqCols: string[] = [];
  for (const col of columns.value) {
    const keys = keysOf(col);
    if (keys.includes("PK")) pkCols.push(col.name);
    else if (keys.includes("UK") || keys.includes("UQ")) uniqCols.push(col.name);
    const nullClause = col.nullable ? "NULL" : "NOT NULL";
    const desc = (businessOf(col) || commentOf(col)).trim();
    const commentClause = (d === "mysql" || d === "doris") && desc ? ` COMMENT '${escSqlStr(desc)}'` : "";
    bodyLines.push(`  ${quoteIdent(col.name, d)} ${col.data_type || "TEXT"} ${nullClause}${commentClause}`);
  }
  if (pkCols.length) {
    bodyLines.push(`  PRIMARY KEY (${pkCols.map((n) => quoteIdent(n, d)).join(", ")})`);
  }
  for (const u of uniqCols) {
    bodyLines.push(`  UNIQUE (${quoteIdent(u, d)})`);
  }
  const tblComment = (current.comment ?? "").trim();
  if (d === "mysql" || d === "doris") {
    const tail = tblComment ? `) COMMENT='${escSqlStr(tblComment)}';` : ");";
    return `CREATE TABLE ${tblRef} (\n${bodyLines.join(",\n")}\n${tail}`;
  }
  const base = `CREATE TABLE ${tblRef} (\n${bodyLines.join(",\n")}\n);`;
  if (d === "postgres") {
    const extra: string[] = [];
    if (tblComment) extra.push(`COMMENT ON TABLE ${tblRef} IS '${escSqlStr(tblComment)}';`);
    for (const col of columns.value) {
      const desc = (businessOf(col) || commentOf(col)).trim();
      if (desc) extra.push(`COMMENT ON COLUMN ${tblRef}.${quoteIdent(col.name, d)} IS '${escSqlStr(desc)}';`);
    }
    return extra.length ? `${base}\n\n${extra.join("\n")}` : base;
  }
  return base;
});

async function copyDdl(): Promise<void> {
  if (!generatedDdl.value) return;
  await copyText(generatedDdl.value);
  ddlCopied.value = true;
  toast(t("tableDdlCopied"));
  window.setTimeout(() => {
    ddlCopied.value = false;
  }, 1800);
}

function verifySql(): void {
  const current = table.value;
  if (!current) return;
  useQueryPreset(previewSql(current));
  go("query");
}

function openIssues(): void {
  go("issues", table.value?.name ?? "");
}

async function toggleProbePlan(): Promise<void> {
  if (probeOpen.value) {
    probeOpen.value = false;
    return;
  }
  if (!projectRoot.value) {
    showToast(t("tableProbeNoRoot"), { tone: "warn" });
    return;
  }
  if (!fullTableName.value) return;
  const seq = ++probeSeq;
  probeOpen.value = true;
  probeLoading.value = true;
  probeError.value = "";
  probeCopied.value = false;
  try {
    const res = await tableQualityProbePlan({
      project_root: projectRoot.value,
      table: fullTableName.value,
      dialect: activeConnection.value?.type_key || undefined,
    });
    if (seq === probeSeq) {
      probePlan.value = res;
    }
  } catch (err) {
    if (seq === probeSeq) {
      const msg = err instanceof Error ? err.message : String(err);
      probeError.value = t("tableProbeFailed", msg);
      showToast(probeError.value, { tone: "error" });
    }
  } finally {
    if (seq === probeSeq) {
      probeLoading.value = false;
    }
  }
}

async function copyProbeSql(): Promise<void> {
  if (!probePlan.value?.sql) return;
  try {
    await copyText(probePlan.value.sql);
    probeCopied.value = true;
    toast(t("tableProbeCopied"));
    window.setTimeout(() => {
      probeCopied.value = false;
    }, 1800);
  } catch {
    showToast(t("tableProbeCopyFailed"), { tone: "warn" });
  }
}

function probeHealthLabel(health: ColumnQualityMetric["health"]): string {
  if (health === "critical") return t("tableProbeHealthCritical");
  if (health === "warning") return t("tableProbeHealthWarning");
  return t("tableProbeHealthHealthy");
}

function formatProbePct(ratio: number): string {
  if (!Number.isFinite(ratio)) return t("tableProbeNotAvailable");
  return `${(ratio * 100).toFixed(1)}%`;
}

async function runQualityProbe(): Promise<void> {
  if (!projectRoot.value) {
    showToast(t("tableProbeNoRoot"), { tone: "warn" });
    return;
  }
  const connectionId = activeConnection.value?.id;
  if (!connectionId) {
    showToast(t("tableProbeRunNeedConn"), { tone: "warn" });
    return;
  }
  if (!fullTableName.value) return;
  const seq = ++probeRunSeq;
  probeOpen.value = true;
  probeRunLoading.value = true;
  probeRunError.value = "";
  try {
    const report = await tableQualityProbeRun({
      project_root: projectRoot.value,
      connection_id: connectionId,
      table: fullTableName.value,
    });
    if (seq === probeRunSeq) {
      probeReport.value = report;
    }
  } catch (err) {
    if (seq === probeRunSeq) {
      const msg = err instanceof Error ? err.message : String(err);
      probeRunError.value = t("tableProbeRunFailed", msg);
      showToast(probeRunError.value, { tone: "error" });
    }
  } finally {
    if (seq === probeRunSeq) {
      probeRunLoading.value = false;
    }
  }
}

const SECURITY_LEVELS = ["L1", "L2", "L3", "L4"] as const;
const PII_CATEGORIES = ["phone", "email", "id_card", "bank_card", "secret", "name", "address", "ip", "custom"] as const;
const MASK_POLICIES = ["auto", "partial", "redact", "none"] as const;

const tableGovOpen = ref(false);
const tableGovSaving = ref(false);
const tableGovLevel = ref<string>("");
const tableGovOwner = ref("");
const tableGovDomain = ref("");
const tableGovTags = ref("");

const colGovSaving = ref(false);
const colGovLevel = ref<string>("");
const colGovPiiState = ref<string>("");
const colGovPiiCategory = ref<string>("custom");
const colGovMaskPolicy = ref<string>("auto");

const suspectedPiiColumns = computed(() =>
  columns.value.filter((row) => row.pii_state === "suspected"),
);

watch(
  table,
  (current) => {
    tableGovOpen.value = false;
    tableGovLevel.value = current?.security_level ?? "";
    tableGovOwner.value = current?.owner ?? "";
    tableGovDomain.value = current?.domain ?? "";
    tableGovTags.value = (current?.tags ?? []).join(", ");
  },
  { immediate: true },
);

watch(
  drawer,
  (row) => {
    if (!row) return;
    colGovLevel.value = row.security_level ?? "";
    colGovPiiState.value = row.pii_state ?? "";
    colGovPiiCategory.value = row.pii_category ?? "custom";
    colGovMaskPolicy.value = row.mask_policy ?? "auto";
  },
);

function levelClass(level: string | null | undefined): string {
  if (!level) return "gov-lvl--none";
  return `gov-lvl--${level.toLowerCase()}`;
}

function levelLabel(level: string | null | undefined): string {
  if (!level) return t("govLevelUnset");
  return t(`govLevel_${level}`);
}

function piiLabel(stateValue: string | null | undefined): string {
  if (stateValue === "confirmed") return t("govPiiConfirmed");
  if (stateValue === "suspected") return t("govPiiSuspected");
  if (stateValue === "dismissed") return t("govPiiDismissed");
  return "";
}

function maskPreviewText(): string {
  const policy = colGovMaskPolicy.value;
  const cat = colGovPiiCategory.value;
  const effectiveRedact =
    policy === "redact" ||
    (policy === "auto" && (colGovLevel.value === "L4" || (colGovPiiState.value !== "dismissed" && cat === "secret")));
  if (effectiveRedact) return "***REDACTED***";
  const effectiveNone =
    policy === "none" ||
    (policy === "auto" &&
      (colGovPiiState.value === "dismissed" ||
        (!colGovPiiState.value && colGovLevel.value !== "L3" && colGovLevel.value !== "L4")));
  if (effectiveNone) return "13800138000 / alice@corp.com";
  if (cat === "email") return "a***@corp.com";
  if (cat === "id_card") return "1101**********1234";
  if (cat === "bank_card") return "6222 **** **** 8888";
  if (cat === "ip") return "10.24.*.*";
  return "138****8000";
}

function openFirstSuspectedPii(): void {
  const target = suspectedPiiColumns.value[0];
  if (!target) return;
  const idx = columns.value.findIndex((item) => item.name === target.name);
  if (idx >= 0) fieldPage.value = Math.floor(idx / FIELD_PAGE);
  highlightColumn.value = target.name;
  openDrawer(target);
}

async function saveTableGov(): Promise<void> {
  const current = table.value;
  const root = projectRoot.value;
  if (!current || !root || tableGovSaving.value) return;
  tableGovSaving.value = true;
  try {
    await governanceSaveTable({
      project_root: root,
      table: current.name,
      security_level: tableGovLevel.value || null,
      owner: tableGovOwner.value.trim() || null,
      domain: tableGovDomain.value.trim() || null,
      tags: tableGovTags.value.split(",").map((s) => s.trim()).filter(Boolean),
    });
    tableGovOpen.value = false;
    await loadTable(current.name);
    void loadOverview();
    toast(t("govSaved"));
  } catch (reason) {
    toast(String(reason));
  } finally {
    tableGovSaving.value = false;
  }
}

async function saveColGov(overrideState?: string | null): Promise<void> {
  const row = drawer.value;
  const current = table.value;
  const root = projectRoot.value;
  if (!row || !current || !root || colGovSaving.value) return;
  if (overrideState !== undefined) {
    colGovPiiState.value = overrideState ?? "";
  }
  colGovSaving.value = true;
  try {
    await governanceSaveColumn({
      project_root: root,
      table: current.name,
      column: row.name,
      security_level: colGovLevel.value || null,
      pii_state: colGovPiiState.value || null,
      pii_category: colGovPiiState.value === "dismissed" ? null : colGovPiiCategory.value || null,
      mask_policy: colGovMaskPolicy.value || "auto",
      reviewed_by: "manual",
    });
    await loadTable(current.name);
    const updated = columns.value.find((item) => item.name === row.name);
    if (updated) drawer.value = updated;
    void loadOverview();
    toast(t("govSaved"));
  } catch (reason) {
    toast(String(reason));
  } finally {
    colGovSaving.value = false;
  }
}
</script>

<template>
  <div class="canvas-container fluid-wide table-page">
    <div v-if="detailLoading" class="section-note table-loading">{{ t("loading") }}</div>
    <div v-else-if="detailError" class="well table-error-well" role="alert">
      <ErrorBanner :summary="detailError" />
      <button class="dc-btn" :disabled="!state.table" @click="retryTable()">{{ t("retry") }}</button>
      <button class="dc-btn dc-btn--ghost" @click="go('overview')">{{ t("tableBackToOverview") }}</button>
    </div>
    <template v-else-if="table">
      <header class="table-head">
        <div class="page-title-row table-head-top">
          <div class="page-title-main">
            <div class="title-line">
              <h1 class="page-h1 mono">{{ table.schema }}.{{ table.name }}</h1>
              <span class="dc-badge table-kind-badge">{{ t(objectKindKey(table.kind)) }}</span>
              <span class="section-note tabular">{{ table.column_count }} {{ t("tablePart") }}</span>
            </div>
            <p class="page-subtitle">{{ table.comment || t("tableMissing") }}</p>
          </div>
          <div class="title-actions">
            <button type="button" class="dc-btn" :disabled="probeLoading" @click="toggleProbePlan()">
              <Icon name="terminal" :size="13" />
              <span>{{ t("tableProbeBtn") }}</span>
            </button>
            <button type="button" class="dc-btn" @click="openDdlModal()">
              <Icon name="schema" :size="13" />
              <span>{{ t("tableDdlBtn") }}</span>
            </button>
            <button type="button" class="dc-btn" @click="copySelectTemplate()">
              <Icon name="query" :size="13" />
              <span>{{ t("tableCopySelectBtn") }}</span>
            </button>
            <div ref="recipeMenuRef" class="recipe-menu-wrap">
              <button type="button" class="dc-btn" :aria-expanded="recipeMenuOpen" @click.stop="recipeMenuOpen = !recipeMenuOpen">
                <Icon name="sparkles" :size="13" />
                <span>{{ t("tableRecipeBtn") }}</span>
                <Icon name="chevronDown" :size="11" />
              </button>
              <div v-if="recipeMenuOpen" class="recipe-menu-pop" role="menu">
                <button type="button" class="recipe-menu-item" role="menuitem" @click="copyAiRecipe('join')">{{ t("tableRecipeJoin") }}</button>
                <button type="button" class="recipe-menu-item" role="menuitem" @click="copyAiRecipe('quality')">{{ t("tableRecipeQuality") }}</button>
                <button type="button" class="recipe-menu-item" role="menuitem" @click="copyAiRecipe('doc')">{{ t("tableRecipeDoc") }}</button>
              </div>
            </div>
            <button class="dc-btn" @click="copyForAi()">
              <Icon name="copy" :size="13" />
              <span>{{ t("copyAiContext") }}</span>
            </button>
          </div>
        </div>

        <div v-if="columns.length" class="table-health">
          <div class="table-health__cell">
            <span class="table-health__label">{{ t("tableHealthFields") }}</span>
            <span class="table-health__value tabular">{{ columns.length }}</span>
          </div>
          <div class="table-health__cell table-health__cell--bar">
            <span class="table-health__label">{{ t("tableHealthCoverage") }}</span>
            <span class="dc-bar table-health__bar">
              <span class="dc-bar__fill" :class="coverageFill" :style="{ width: `${coveragePct}%` }"></span>
            </span>
            <span class="table-health__value tabular">{{ coveragePct.toFixed(1) }}%</span>
          </div>
          <div class="table-health__cell">
            <span class="table-health__label">{{ t("tableHealthConfirmed") }}</span>
            <span class="table-health__value tabular">{{ confirmedCount }}</span>
          </div>
          <div class="table-health__cell">
            <span class="table-health__label">{{ t("tableHealthInferred") }}</span>
            <span class="table-health__value tabular">{{ inferredCount }}</span>
          </div>
          <div class="table-health__cell" :class="{ 'is-alert': issues.length > 0 }">
            <span class="table-health__label">{{ t("tableHealthIssues") }}</span>
            <span class="table-health__value tabular">{{ issues.length }}</span>
          </div>
        </div>

        <div class="gov-meta-strip">
          <div class="gov-meta-chips">
            <span class="gov-lvl-pill" :class="levelClass(table.security_level)">{{ levelLabel(table.security_level) }}</span>
            <span v-if="table.domain" class="gov-meta-chip">
              <span class="gov-meta-k">{{ t("govDomainLabel") }}</span>
              <strong>{{ table.domain }}</strong>
            </span>
            <span v-if="table.owner" class="gov-meta-chip">
              <span class="gov-meta-k">{{ t("govOwnerLabel") }}</span>
              <strong>{{ table.owner }}</strong>
            </span>
            <span v-for="tag in table.tags ?? []" :key="tag" class="gov-tag-pill">{{ tag }}</span>
            <button
              v-if="suspectedPiiColumns.length"
              type="button"
              class="gov-pii-alert-pill"
              @click="openFirstSuspectedPii()"
            >
              <Icon name="alert" :size="12" />
              <span>{{ t("govPiiSuspectedBanner", suspectedPiiColumns.length) }}</span>
            </button>
          </div>
          <button type="button" class="dc-btn dc-btn--sm" @click="tableGovOpen = !tableGovOpen">
            {{ t("govEditBtn") }}
          </button>
        </div>

        <div v-if="tableGovOpen" class="gov-editor-panel">
          <div class="gov-editor-row">
            <span class="gov-editor-label">{{ t("govLevelLabel") }}</span>
            <div class="gov-lvl-group">
              <button
                type="button"
                class="dc-btn dc-btn--sm"
                :class="{ 'dc-btn--primary': tableGovLevel === '' }"
                @click="tableGovLevel = ''"
              >{{ t("govLevelUnset") }}</button>
              <button
                v-for="lvl in SECURITY_LEVELS"
                :key="lvl"
                type="button"
                class="dc-btn dc-btn--sm"
                :class="{ 'dc-btn--primary': tableGovLevel === lvl }"
                @click="tableGovLevel = lvl"
              >{{ levelLabel(lvl) }}</button>
            </div>
          </div>
          <div class="gov-editor-grid">
            <label class="gov-editor-field">
              <span class="gov-editor-label">{{ t("govOwnerLabel") }}</span>
              <input v-model="tableGovOwner" class="dc-input dc-input--sm" type="text" :placeholder="t('govOwnerPlaceholder')" />
            </label>
            <label class="gov-editor-field">
              <span class="gov-editor-label">{{ t("govDomainLabel") }}</span>
              <input v-model="tableGovDomain" class="dc-input dc-input--sm" type="text" :placeholder="t('govDomainPlaceholder')" />
            </label>
            <label class="gov-editor-field">
              <span class="gov-editor-label">{{ t("govTagsLabel") }}</span>
              <input v-model="tableGovTags" class="dc-input dc-input--sm" type="text" :placeholder="t('govTagsPlaceholder')" />
            </label>
          </div>
          <div class="gov-editor-actions">
            <button type="button" class="dc-btn dc-btn--sm" @click="tableGovOpen = false">{{ t("cancel") }}</button>
            <button type="button" class="dc-btn dc-btn--sm dc-btn--primary" :disabled="tableGovSaving" @click="saveTableGov()">
              {{ t("govSaveBtn") }}
            </button>
          </div>
        </div>
      </header>

      <section v-if="probeOpen" class="well probe-card" aria-live="polite">
        <div class="probe-head">
          <div class="probe-title-row">
            <strong>{{ t("tableProbeTitle") }}</strong>
            <span class="section-note">{{ t("tableProbeReadOnly") }}</span>
          </div>
          <div class="probe-actions">
            <button
              type="button"
              class="dc-btn dc-btn--sm"
              :disabled="probeRunLoading || !canRunProbe"
              :title="!activeConnection?.id ? t('tableProbeRunNeedConn') : undefined"
              @click="runQualityProbe()"
            >
              <Icon name="play" :size="12" />
              <span>{{ probeRunLoading ? t("tableProbeRunning") : t("tableProbeRunBtn") }}</span>
            </button>
            <button
              v-if="probePlan?.sql"
              type="button"
              class="dc-btn dc-btn--sm dc-btn--primary"
              @click="copyProbeSql()"
            >
              <Icon :name="probeCopied ? 'check' : 'copy'" :size="12" />
              <span>{{ probeCopied ? t("tableProbeCopied") : t("tableProbeCopySql") }}</span>
            </button>
            <button type="button" class="dc-btn dc-btn--sm dc-btn--ghost" @click="probeOpen = false">
              {{ t("tableProbeClose") }}
            </button>
          </div>
        </div>
        <div v-if="probeLoading" class="section-note">{{ t("tableProbeLoading") }}</div>
        <div v-else-if="probeError" class="probe-error" role="alert">{{ probeError }}</div>
        <template v-else-if="probePlan">
          <div class="probe-chips">
            <span class="dc-badge mono">{{ t("tableProbeDialect", probePlan.dialect) }}</span>
            <span class="dc-badge tabular">{{ t("tableProbeSampleLimit", probePlan.sample_limit) }}</span>
            <span class="dc-badge mono">
              {{ probePlan.freshness_column ? t("tableProbeFreshness", probePlan.freshness_column) : t("tableProbeFreshnessNone") }}
            </span>
            <span class="dc-badge mono">
              {{ probePlan.pk_columns.length ? t("tableProbePk", probePlan.pk_columns.join(", ")) : t("tableProbePkNone") }}
            </span>
          </div>
          <pre class="probe-sql mono">{{ probePlan.sql }}</pre>
        </template>
        <div v-if="probeRunLoading" class="section-note">{{ t("tableProbeRunning") }}</div>
        <div v-else-if="probeRunError" class="probe-error" role="alert">{{ probeRunError }}</div>
        <div v-else-if="probeReport" class="probe-report">
          <div class="probe-report-summary">
            <div class="probe-summary-item">
              <span class="probe-health-badge" :class="`is-${probeReport.health}`">
                {{ probeHealthLabel(probeReport.health) }}
              </span>
            </div>
            <div class="probe-summary-item">
              <span class="probe-summary-label">{{ t("tableProbeSampledRows") }}</span>
              <strong class="probe-summary-value tabular">{{ probeReport.sampled_rows }}</strong>
            </div>
            <div class="probe-summary-item">
              <span class="probe-summary-label">{{ t("tableProbeLatestFreshness") }}</span>
              <strong class="probe-summary-value mono">
                {{ probeReport.latest_freshness ?? t("tableProbeNotAvailable") }}
              </strong>
              <span v-if="probeReport.freshness_column" class="probe-summary-sub mono">
                {{ probeReport.freshness_column }}
              </span>
            </div>
            <div
              class="probe-summary-item"
              :class="{ 'is-danger': (probeReport.pk_duplicate_count ?? 0) > 0 }"
            >
              <span class="probe-summary-label">{{ t("tableProbePkDuplicates") }}</span>
              <strong class="probe-summary-value tabular">
                {{ probeReport.pk_duplicate_count ?? t("tableProbeNotAvailable") }}
              </strong>
            </div>
          </div>
          <div v-if="probeReport.warnings.length" class="probe-warnings" role="status">
            <div class="probe-warnings-title">{{ t("tableProbeWarningsTitle") }}</div>
            <ul class="probe-warnings-list">
              <li v-for="(warn, idx) in probeReport.warnings" :key="`pw:${idx}`">{{ warn }}</li>
            </ul>
          </div>
          <p v-if="!probeReport.columns.length" class="section-note">{{ t("tableProbeEmptyColumns") }}</p>
          <div v-else class="probe-table-wrap">
            <table class="probe-table">
              <thead>
                <tr>
                  <th>{{ t("tableProbeColName") }}</th>
                  <th class="is-num">{{ t("tableProbeColNullRate") }}</th>
                  <th class="is-num">{{ t("tableProbeColDistinctRatio") }}</th>
                  <th>{{ t("tableProbeColHealth") }}</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="col in probeReport.columns" :key="col.column">
                  <td class="mono">{{ col.column }}</td>
                  <td class="is-num tabular">{{ formatProbePct(col.null_rate) }}</td>
                  <td class="is-num tabular">{{ formatProbePct(col.distinct_ratio) }}</td>
                  <td>
                    <span class="probe-health-badge is-sm" :class="`is-${col.health}`">
                      {{ probeHealthLabel(col.health) }}
                    </span>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
      </section>

      <div v-if="issues.length" class="issue-callout">
        <div class="issue-callout-top">
          <div class="issue-callout-body">
            <span class="issue-icon-wrap"><Icon name="issue" :size="16" /></span>
            <div class="issue-callout-copy">
              <div class="issue-title">{{ t(issueKindKey(issues[0].kind)) }}</div>
              <p class="issue-desc" :class="{ clamped: !issueExpanded }">{{ issues[0].summary }}</p>
              <span v-if="issues.length > 1 && !issueExpanded" class="section-note">
                {{ t("tableIssueMore", issues.length - 1) }}
              </span>
              <div v-if="issueExpanded && issues.length > 1" class="issue-expanded-list">
                <div v-for="(issue, index) in issues.slice(1)" :key="`${issue.id}:${index}`" class="issue-extra">
                  <span class="badge">{{ t(issueKindKey(issue.kind)) }}</span>
                  <span>{{ issue.summary }}</span>
                </div>
              </div>
            </div>
          </div>
          <div class="issue-actions">
            <button class="dc-btn dc-btn--sm" @click="issueExpanded = !issueExpanded">
              {{ issueExpanded ? t("issueCollapse") : t("issueExpand") }}
            </button>
            <button class="dc-btn dc-btn--sm" @click="openIssues()">{{ t("tableIssueOpen") }}</button>
            <button class="dc-btn dc-btn--sm" @click="verifySql()">
              <Icon name="terminal" :size="13" />
              <span>{{ t("verifySql") }}</span>
            </button>
          </div>
        </div>
      </div>

      <div class="well downstream-well">
        <div class="downstream-row">
          <strong>{{ t("tableLineageCardTitle") }}</strong>
          <button
            type="button"
            class="dc-btn dc-btn--sm"
            :disabled="!fullTableName"
            @click="openLineageForTable(fullTableName)"
          >
            {{ t("tableLineageOpenFull") }}
          </button>
        </div>
        <div v-if="egoLineageLoading" class="section-note">{{ t("tableLineageLoading") }}</div>
        <template v-else-if="directUpstreamTables.length || directDownstreamTables.length">
          <div class="downstream-row downstream-row-start">
            <span class="downstream-label">{{ t("tableLineageUpstream") }}:</span>
            <div v-if="directUpstreamTables.length" class="gov-meta-chips">
              <button
                v-for="name in directUpstreamTables"
                :key="`up:${name}`"
                type="button"
                class="dc-btn dc-btn--sm mono"
                @click="openTable(name)"
              >{{ name }}</button>
            </div>
            <span v-else class="section-note">-</span>
          </div>
          <div class="downstream-row downstream-row-start">
            <span class="downstream-label">{{ t("tableLineageDownstream") }}:</span>
            <div v-if="directDownstreamTables.length" class="gov-meta-chips">
              <button
                v-for="name in directDownstreamTables"
                :key="`down:${name}`"
                type="button"
                class="dc-btn dc-btn--sm mono"
                @click="openTable(name)"
              >{{ name }}</button>
            </div>
            <span v-else class="section-note">-</span>
          </div>
        </template>
        <div v-else class="section-note">{{ t("tableLineageEmpty") }}</div>
      </div>

      <div class="well downstream-well">
        <div class="downstream-row">
          <strong>{{ t("downstreamTitle") }}</strong>
          <span class="downstream-boundary">{{ t("downstreamBoundary") }}</span>
        </div>
        <div class="downstream-row downstream-row-start">
          <span class="downstream-label">{{ t("downstreamViews") }}:</span>
          <span v-if="detail?.downstream_views.length" class="mono downstream-value">{{
            detail.downstream_views.join(" · ")
          }}</span>
          <span v-else class="section-note">{{ t("downstreamViewsEmpty") }}</span>
        </div>
        <div v-if="detail?.downstream_sql.length" class="downstream-sql-list">
          <div
            v-for="(item, index) in detail.downstream_sql"
            :key="`${item.path}:${item.line}:${index}`"
            class="downstream-row downstream-row-start"
          >
            <span class="downstream-sql-ref">
              <Icon name="file" :size="13" />
              <span class="mono downstream-value">{{ item.path }}:{{ item.line }}</span>
            </span>
            <span class="downstream-sql-snippet">{{ item.snippet }}</span>
          </div>
        </div>
        <div v-else class="section-note">{{ t("downstreamEmpty") }}</div>
      </div>

      <div class="table-col-toolbar">
        <div class="gov-meta-chips">
          <button
            type="button"
            class="dc-btn dc-btn--sm"
            :class="{ 'dc-btn--primary': fieldFilterMode === 'all' }"
            @click="fieldFilterMode = 'all'"
          >{{ t("tableFilterAll") }} ({{ columns.length }})</button>
          <button
            type="button"
            class="dc-btn dc-btn--sm"
            :class="{ 'dc-btn--primary': fieldFilterMode === 'missing' }"
            @click="fieldFilterMode = 'missing'"
          >{{ t("tableFilterMissing") }} ({{ missingColCount }})</button>
          <button
            type="button"
            class="dc-btn dc-btn--sm"
            :class="{ 'dc-btn--primary': fieldFilterMode === 'pii' }"
            @click="fieldFilterMode = 'pii'"
          >{{ t("tableFilterPii") }} ({{ piiColCount }})</button>
          <button
            type="button"
            class="dc-btn dc-btn--sm"
            :class="{ 'dc-btn--primary': fieldFilterMode === 'recent7d' }"
            @click="fieldFilterMode = 'recent7d'"
          >{{ t("tableFilterRecent7d") }} ({{ recent7dCount }})</button>
        </div>
        <div class="dc-search table-col-search">
          <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
          <input
            v-model="columnQuery"
            class="dc-input dc-input--sm"
            type="text"
            :placeholder="t('tableColSearchPlaceholder')"
            :aria-label="t('tableColSearchPlaceholder')"
          />
        </div>
      </div>

      <div class="table-wrap">
        <table class="precision-table">
          <thead>
            <tr>
              <th>{{ t("colName") }}</th>
              <th>{{ t("colType") }}</th>
              <th>{{ t("colComment") }}</th>
              <th>{{ t("colMeaning") }}</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="row in pagedColumns"
              :key="row.name"
              :data-col-name="row.name"
              class="clickable-row"
              :class="{ 'is-focused': highlightColumn === row.name, 'is-selected': drawer?.name === row.name }"
              tabindex="0"
              @click="openDrawer(row)"
              @keydown.enter.prevent="openDrawer(row)"
              @keydown.space.prevent="openDrawer(row)"
            >
              <td>
                <div class="col-name-cell">
                  <div class="col-name-line">
                    <span class="col-ident">{{ row.name }}</span>
                    <button
                      type="button"
                      class="col-copy-btn"
                      :class="{ 'is-copied': copiedColName === row.name }"
                      :title="t('tableColCopyTitle')"
                      :aria-label="`${t('tableColCopyTitle')} ${row.name}`"
                      @click.stop="copyColumnName(row.name)"
                    >
                      <Icon :name="copiedColName === row.name ? 'check' : 'copy'" :size="11" />
                    </button>
                    <span v-for="key in keysOf(row)" :key="key" class="key-tag dc-key" :class="{ pk: key === 'PK' }">{{ key }}</span>
                    <span v-if="row.security_level" class="gov-lvl-pill gov-lvl-pill--xs" :class="levelClass(row.security_level)">{{ row.security_level }}</span>
                    <span
                      v-if="row.pii_state === 'confirmed' || row.pii_state === 'suspected'"
                      class="gov-pii-pill"
                      :class="`is-${row.pii_state}`"
                    >{{ piiLabel(row.pii_state) }}</span>
                  </div>
                </div>
              </td>
              <td class="col-type-cell">
                <span class="mono">{{ row.data_type }}</span>
                <span class="null-constraint">{{ row.nullable ? t("nullable") : t("nonNull") }}</span>
              </td>
              <td>
                <div class="meaning-cell">
                  <div class="meaning-top">
                    <span class="meaning-text" :class="{ missing: !commentOf(row) }">
                      {{ commentOf(row) || t("statusMissing") }}
                    </span>
                    <span v-if="commentIsDraft(row)" class="badge comment-draft-badge">
                      {{ t("sourceDraft") }}
                    </span>
                  </div>
                </div>
              </td>
              <td>
                <div class="meaning-cell">
                  <div class="meaning-top">
                    <span class="meaning-text" :class="{ missing: !businessOf(row) }">
                      {{ businessOf(row) || "—" }}
                    </span>
                  </div>
                  <div class="provenance-row">
                    <span class="status-mark dc-status" :class="statusTone(row)">
                      <span class="dc-status__dot"></span>
                      <span>{{ statusLabel(row) }}</span>
                    </span>
                    <span
                      v-if="row.note_updated_at"
                      class="mono section-note"
                      :title="formatFullNoteMeta(row)"
                    >
                      {{ formatRelativeTime(row.note_updated_at) }}<template v-if="row.note_updated_by"> · {{ t("tableUpdatedBy", row.note_updated_by) }}</template>
                    </span>
                  </div>
                </div>
              </td>
            </tr>
            <tr v-if="!pagedColumns.length && columns.length">
              <td colspan="4" class="table-col-empty-cell">
                <span>{{ t("tableColFilterEmpty") }}</span>
                <button
                  type="button"
                  class="dc-btn dc-btn--sm"
                  @click="fieldFilterMode = 'all'; columnQuery = ''"
                >
                  {{ t("tableColFilterReset") }}
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
    <div v-if="fieldPages > 1" class="pager-row">
      <button class="dc-btn dc-btn--sm" :disabled="fieldPage === 0" @click="fieldPage -= 1">{{ t("pagePrev") }}</button>
      <span class="mono tabular section-note">{{ t("pageOf", fieldPage + 1, fieldPages, pagedColumns.length) }}</span>
      <button class="dc-btn dc-btn--sm" :disabled="fieldPage + 1 >= fieldPages" @click="fieldPage += 1">{{ t("pageNext") }}</button>
    </div>
  </div>

  <div v-if="drawer" class="backdrop drawer-backdrop" @click.self="drawerModal.closeFromOverlay()">
    <aside
      ref="drawerEl"
      class="drawer-sheet table-drawer"
      role="dialog"
      aria-modal="true"
      aria-labelledby="table-drawer-title"
      :style="{ width: `${drawerWidth}px` }"
    >
      <div
        class="drawer-resizer"
        role="separator"
        tabindex="0"
        aria-orientation="vertical"
        :aria-label="t('layoutResizeDrawer')"
        :aria-valuenow="drawerWidth"
        :aria-valuemin="DRAWER_MIN"
        :aria-valuemax="drawerMax()"
        :title="t('layoutResizeHint')"
        @pointerdown="beginDrawerResize"
        @keydown="keyDrawerResize"
        @dblclick="resetDrawerResize"
      ></div>
      <div class="modal-head table-drawer-head">
        <div class="table-drawer-ident">
          <div id="table-drawer-title" class="modal-title mono">{{ drawer.table }}.{{ drawer.name }}</div>
          <div class="section-note tabular">
            {{ drawer.data_type }} · {{ drawer.nullable ? t("nullable") : t("nonNull") }}<template v-if="drawerIndex >= 0"> · {{ drawerIndex + 1 }} / {{ filteredColumns.length }}</template>
          </div>
        </div>
        <div class="table-drawer-head-actions">
          <button
            type="button"
            class="dc-btn dc-btn--icon dc-btn--sm"
            :disabled="!canStepPrev"
            :aria-label="t('drawerPrevColHint')"
            :title="t('drawerPrevColHint')"
            @click="stepDrawer(-1)"
          >
            <Icon name="chevronUp" :size="14" />
          </button>
          <button
            type="button"
            class="dc-btn dc-btn--icon dc-btn--sm"
            :disabled="!canStepNext"
            :aria-label="t('drawerNextColHint')"
            :title="t('drawerNextColHint')"
            @click="stepDrawer(1)"
          >
            <Icon name="chevronDown" :size="14" />
          </button>
          <button class="dc-btn dc-btn--icon dc-btn--sm" :aria-label="t('close')" @click="closeDrawer()">
            <Icon name="close" :size="14" />
          </button>
        </div>
      </div>
      <div class="table-drawer-tabs">
        <SegmentedTabs v-model="drawerTab" :items="drawerTabItems" mode="filter" size="sm" :aria-label="t('drawerTabOverview')" />
      </div>
      <div class="modal-body table-drawer-body">
        <template v-if="drawerTab === 'overview'">
        <section class="table-drawer-section">
          <div class="section-head"><h2 class="section-title">{{ t("colComment") }}</h2></div>
          <p class="drawer-copy">
            {{ commentOf(drawer) || "—" }}
            <span v-if="commentIsDraft(drawer)" class="badge comment-draft-badge">
              {{ t("sourceDraft") }}
            </span>
          </p>
        </section>
        <section class="table-drawer-section">
          <div class="section-head">
            <h2 class="section-title">{{ t("colMeaning") }}</h2>
            <span
              v-if="drawerBusinessUpdatedLabel"
              class="mono section-note"
              :title="drawerBusinessUpdatedTitle"
            >
              {{ t("businessUpdatedAt", drawerBusinessUpdatedLabel) }}<template v-if="drawer.note_updated_by"> · {{ t("tableUpdatedBy", drawer.note_updated_by) }}</template>
            </span>
          </div>
          <textarea
            v-model="businessDraft"
            class="gov-textarea business-note-input"
            rows="3"
            :placeholder="t('businessNotePlaceholder')"
          />
          <div class="business-note-actions">
            <p class="section-note">{{ t("businessEditHint") }}</p>
            <button
              type="button"
              class="btn btn-sm btn-primary"
              :disabled="businessSaving || !businessDirty"
              @click="saveBusinessNote"
            >
              {{ businessSaving ? t("businessSavingLabel") : t("businessSaveAction") }}
            </button>
          </div>
        </section>
        <section class="table-drawer-section">
          <div class="section-head"><h2 class="section-title">{{ t("colStatus") }}</h2></div>
          <span class="status-mark dc-status" :class="statusTone(drawer)">
            <span class="dc-status__dot"></span>
            <span>{{ statusLabel(drawer) }}</span>
          </span>
          <p v-if="drawer.concept_name" class="section-note drawer-concept">{{ drawer.concept_name }}</p>
        </section>

        </template>
        <section v-else class="table-drawer-section gov-drawer-section">
          <div class="section-head">
            <h2 class="section-title">{{ t("govPiiTitle") }}</h2>
            <span v-if="drawer.pii_state" class="gov-pii-pill" :class="`is-${drawer.pii_state}`">{{ piiLabel(drawer.pii_state) }}</span>
          </div>

          <div class="gov-drawer-block">
            <span class="gov-editor-label">{{ t("govLevelLabel") }}</span>
            <div class="gov-lvl-group">
              <button
                type="button"
                class="dc-btn dc-btn--sm"
                :class="{ 'dc-btn--primary': colGovLevel === '' }"
                @click="colGovLevel = ''"
              >{{ t("govLevelUnset") }}</button>
              <button
                v-for="lvl in SECURITY_LEVELS"
                :key="lvl"
                type="button"
                class="dc-btn dc-btn--sm"
                :class="{ 'dc-btn--primary': colGovLevel === lvl }"
                @click="colGovLevel = lvl"
              >{{ lvl }}</button>
            </div>
          </div>

          <div class="gov-drawer-block">
            <div class="gov-pii-actions">
              <button
                type="button"
                class="dc-btn dc-btn--sm"
                :class="{ 'dc-btn--primary': colGovPiiState === 'confirmed' }"
                :disabled="colGovSaving"
                @click="saveColGov('confirmed')"
              >{{ t("govPiiConfirmBtn") }}</button>
              <button
                type="button"
                class="dc-btn dc-btn--sm"
                :class="{ 'dc-btn--primary': colGovPiiState === 'dismissed' }"
                :disabled="colGovSaving"
                @click="saveColGov('dismissed')"
              >{{ t("govPiiDismissBtn") }}</button>
              <button
                type="button"
                class="dc-btn dc-btn--sm dc-btn--ghost"
                :disabled="colGovSaving"
                @click="saveColGov(null)"
              >{{ t("govPiiResetBtn") }}</button>
            </div>
          </div>

          <div class="gov-drawer-grid">
            <label class="gov-editor-field">
              <span class="gov-editor-label">{{ t("govPiiCategoryLabel") }}</span>
              <select v-model="colGovPiiCategory" class="dc-input dc-input--sm" :disabled="colGovPiiState === 'dismissed'">
                <option v-for="cat in PII_CATEGORIES" :key="cat" :value="cat">{{ t(`govPiiCat_${cat}`) }}</option>
              </select>
            </label>
            <label class="gov-editor-field">
              <span class="gov-editor-label">{{ t("govMaskLabel") }}</span>
              <select v-model="colGovMaskPolicy" class="dc-input dc-input--sm">
                <option v-for="pol in MASK_POLICIES" :key="pol" :value="pol">{{ t(`govMask_${pol}`) }}</option>
              </select>
            </label>
          </div>

          <div class="gov-mask-preview">
            <span class="gov-editor-label">{{ t("govMaskPreview") }}</span>
            <code class="mono">{{ maskPreviewText() }}</code>
          </div>

          <div class="gov-editor-actions">
            <button type="button" class="dc-btn dc-btn--sm dc-btn--primary" :disabled="colGovSaving" @click="saveColGov()">
              {{ t("govSaveBtn") }}
            </button>
          </div>
        </section>
      </div>
    </aside>
  </div>

  <div v-if="ddlOpen && table" class="backdrop" @click.self="ddlModal.closeFromOverlay()">
    <div ref="ddlEl" class="modal-sheet ddl-modal-sheet" role="dialog" aria-modal="true" :aria-label="t('tableDdlTitle')">
      <div class="modal-head">
        <div>
          <div class="modal-title">{{ t("tableDdlTitle") }}</div>
          <div class="section-note mono">{{ table.schema }}.{{ table.name }}</div>
        </div>
        <button type="button" class="dc-btn dc-btn--icon dc-btn--sm" :aria-label="t('tableDdlClose')" @click="ddlModal.close()">
          <Icon name="close" :size="14" />
        </button>
      </div>
      <div class="modal-body">
        <div class="ddl-toolbar">
          <span class="section-note">{{ t("tableDdlDialectLabel") }}</span>
          <div class="ddl-dialect-group">
            <button
              v-for="d in (['mysql', 'doris', 'postgres', 'sqlite', 'sqlserver'] as const)"
              :key="d"
              type="button"
              class="dc-btn dc-btn--sm"
              :class="{ 'dc-btn--primary': ddlDialect === d }"
              @click="ddlDialect = d"
            >
              {{ d }}
            </button>
          </div>
          <button type="button" class="dc-btn dc-btn--sm dc-btn--primary ddl-copy-btn" @click="copyDdl()">
            <Icon :name="ddlCopied ? 'check' : 'copy'" :size="12" />
            <span>{{ ddlCopied ? t("tableDdlCopied") : t("tableDdlCopy") }}</span>
          </button>
        </div>
        <pre class="ddl-pre"><code>{{ generatedDdl }}</code></pre>
        <p class="section-note">{{ t("tableDdlHint") }}</p>
      </div>
    </div>
  </div>
</template>

<style scoped>
.probe-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.probe-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}

.probe-title-row {
  display: flex;
  align-items: baseline;
  gap: 10px;
  flex-wrap: wrap;
}

.probe-actions {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.probe-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.probe-error {
  padding: 8px 12px;
  border-radius: 8px;
  border: 1px solid var(--dc-danger-line);
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
  font-size: 12.5px;
}

.probe-sql {
  margin: 0;
  padding: 10px 12px;
  border-radius: 8px;
  border: 1px solid var(--dc-code-border);
  background: var(--dc-code-bg);
  color: var(--dc-text);
  font-size: 12px;
  line-height: 1.5;
  overflow-x: auto;
  white-space: pre;
}

.probe-report {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-top: 8px;
  border-top: 1px solid var(--dc-line-subtle);
}

.probe-report-summary {
  display: flex;
  flex-wrap: wrap;
  align-items: stretch;
  gap: 8px;
}

.probe-summary-item {
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 2px;
  min-width: 112px;
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid var(--dc-line);
  background: var(--dc-surface);
}

.probe-summary-item.is-danger {
  border-color: var(--dc-danger-line);
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
}

.probe-summary-label {
  font-size: 11.5px;
  color: var(--dc-text-3);
}

.probe-summary-item.is-danger .probe-summary-label {
  color: var(--dc-danger-ink);
}

.probe-summary-value {
  font-size: 13px;
  color: var(--dc-text);
}

.probe-summary-item.is-danger .probe-summary-value {
  color: var(--dc-danger-ink);
}

.probe-summary-sub {
  font-size: 11px;
  color: var(--dc-text-2);
}

.probe-health-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 3px 9px;
  border-radius: 999px;
  border: 1px solid var(--dc-line);
  background: var(--dc-surface);
  color: var(--dc-text-2);
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
}

.probe-health-badge.is-sm {
  padding: 2px 7px;
  font-size: 11px;
}

.probe-health-badge.is-healthy {
  border-color: var(--dc-ok-line);
  background: var(--dc-ok-soft);
  color: var(--dc-ok-ink);
}

.probe-health-badge.is-warning {
  border-color: var(--dc-warn-line);
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
}

.probe-health-badge.is-critical {
  border-color: var(--dc-danger-line);
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
}

.probe-warnings {
  padding: 8px 12px;
  border-radius: 8px;
  border: 1px solid var(--dc-warn-line);
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
  font-size: 12px;
}

.probe-warnings-title {
  font-weight: 600;
  margin-bottom: 4px;
}

.probe-warnings-list {
  margin: 0;
  padding-left: 16px;
}

.probe-table-wrap {
  overflow-x: auto;
  border: 1px solid var(--dc-line);
  border-radius: 8px;
  background: var(--dc-surface);
}

.probe-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}

.probe-table th,
.probe-table td {
  padding: 6px 10px;
  text-align: left;
  border-bottom: 1px solid var(--dc-line-subtle);
}

.probe-table th {
  font-weight: 600;
  color: var(--dc-text-2);
  background: var(--dc-surface);
}

.probe-table tbody tr:last-child td {
  border-bottom: none;
}

.probe-table .is-num {
  text-align: right;
}
</style>
