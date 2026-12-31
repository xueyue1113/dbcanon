<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import SegmentedTabs, { type SegmentedTabItem } from "./SegmentedTabs.vue";
import TableLineageSection from "./table/TableLineageSection.vue";
import TableProbeCard from "./table/TableProbeCard.vue";
import TableDiagramModals from "./table/TableDiagramModals.vue";
import { tryCopyText } from "./clipboard";
import {
  activeConnection,
  detail,
  detailError,
  detailLoading,
  go,
  lineageEnabled,
  loadOverview,
  loadProjectStatus,
  loadTable,
  openLineageForTable,
  openTable,
  overview,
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
import {
  activeColumnImpact,
  activeMaskingViewSql,
  activeQualityRecommend,
  activeQualitySaveRules,
  aiDraftComments,
  annotationSave,
  confirmLogicalRelation,
  enterpriseEntityCodegen,
  exportModelDiagram,
  getTableModeling,
  governanceSaveColumn,
  governanceSaveTable,
  lineageEgoGraph,
  tableNoteSave,
  tableQualityProbePlan,
  tableQualityProbeRun,
  type CatalogColumn,
  type CatalogTable,
  type ColumnImpactReportView,
  type EgoLineageResult,
  type QualityRuleView,
  type TableModelingView,
  type TableProbeSqlPlan,
  type TableQualityProbeReport,
} from "./api";
import { modelRoleI18nKey } from "./standardsHelpers";
import { useQueryPreset } from "./queryBus";
import { askAiWithContext } from "./aiBus";
import { registerDismissable, useModal } from "./useModal";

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
const egoLineageError = ref("");
let egoLineageSeq = 0;

const modeling = ref<TableModelingView | null>(null);
const modelingOpen = ref(false);
const toolsBarOpen = ref(false);
const tableAiDrafting = ref(false);
const modelingBusyKey = ref("");
const diagramExportBusy = ref<"mermaid" | "dbml" | null>(null);
let modelingSeq = 0;

const modelingRoleKey = computed(() => modelRoleI18nKey(modeling.value?.role?.role));
const modelingRoleConfidencePct = computed(() => {
  const raw = modeling.value?.role?.confidence ?? 0;
  return Math.round(raw * 100);
});

async function loadTableModeling(root: string, tableName: string): Promise<void> {
  const seq = ++modelingSeq;
  modeling.value = null;
  if (!root || !tableName) return;
  try {
    const view = await getTableModeling(root, tableName);
    if (seq !== modelingSeq) return;
    modeling.value = view;
  } catch {
    if (seq !== modelingSeq) return;
    modeling.value = null;
  }
}

const activePanel = ref<"masking" | "impact" | "quality" | "codegen" | null>(null);
const activeBusy = ref(false);
const activeError = ref("");
const activeMaskingSql = ref("");
const activeImpactCol = ref("");
const activeImpactReport = ref<ColumnImpactReportView | null>(null);
const activeQualityRules = ref<QualityRuleView[]>([]);
const entityCodegenLang = ref<"rust" | "typescript" | "python" | "go" | "java">("rust");
const entityCodegenCode = ref("");

function fallbackEntityCode(lang: "rust" | "typescript" | "python" | "go" | "java"): string {
  const current = table.value;
  if (!current) return "";
  const cls = current.name.replace(/[^A-Za-z0-9]+/g, " ").trim().split(/\s+/).map((p) => p.charAt(0).toUpperCase() + p.slice(1)).join("") || "Entity";
  const typeOf = (raw: string): string => {
    const t = (raw || "").toLowerCase();
    if (/(bool|bit\(1\))/.test(t)) return lang === "typescript" ? "boolean" : lang === "java" ? "Boolean" : "bool";
    if (/(bigint|int8|bigserial)/.test(t)) return lang === "typescript" ? "number" : lang === "go" ? "int64" : lang === "rust" ? "i64" : lang === "java" ? "Long" : "int";
    if (/(int|serial)/.test(t)) return lang === "typescript" ? "number" : lang === "go" ? "int32" : lang === "rust" ? "i32" : lang === "java" ? "Integer" : "int";
    if (/(decimal|numeric|float|double|real|money)/.test(t)) return lang === "typescript" ? "number" : lang === "go" ? "float64" : lang === "rust" ? "f64" : lang === "java" ? "Double" : "float";
    return lang === "typescript" || lang === "go" ? "string" : lang === "rust" || lang === "java" ? "String" : "str";
  };
  if (lang === "typescript") {
    return [`export interface ${cls} {`, ...columns.value.map((c) => `  ${c.name}: ${typeOf(c.data_type)}${c.nullable ? " | null" : ""};`), "}"].join("\n");
  }
  if (lang === "go") {
    return [`type ${cls} struct {`, ...columns.value.map((c) => `\t${c.name.replace(/[^A-Za-z0-9]+/g, " ").trim().split(/\s+/).map((p) => p.charAt(0).toUpperCase() + p.slice(1)).join("")} ${c.nullable ? "*" : ""}${typeOf(c.data_type)} \`json:"${c.name}"\``), "}"].join("\n");
  }
  if (lang === "rust") {
    return ["#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]", `pub struct ${cls} {`, ...columns.value.map((c) => `    pub ${c.name.toLowerCase()}: ${c.nullable ? `Option<${typeOf(c.data_type)}>` : typeOf(c.data_type)},`), "}"].join("\n");
  }
  if (lang === "java") {
    return [`public class ${cls} {`, ...columns.value.map((c) => `    private ${typeOf(c.data_type)} ${c.name};`), "}"].join("\n");
  }
  return ["from pydantic import BaseModel", "", `class ${cls}(BaseModel):`, ...(columns.value.length ? columns.value.map((c) => `    ${c.name}: ${typeOf(c.data_type)}${c.nullable ? " | None = None" : ""}`) : ["    pass"])].join("\n");
}

async function runActiveCodegen(): Promise<void> {
  const root = projectRoot.value;
  const currentName = table.value?.name;
  if (!currentName) return;
  activeError.value = "";
  activeBusy.value = true;
  try {
    if (!root) throw new Error(t("entCodegenFailed"));
    entityCodegenCode.value = await enterpriseEntityCodegen(root, currentName, entityCodegenLang.value);
  } catch {
    entityCodegenCode.value = fallbackEntityCode(entityCodegenLang.value);
  } finally {
    activeBusy.value = false;
  }
}

async function openActiveCodegen(): Promise<void> {
  if (activePanel.value === "codegen") {
    activePanel.value = null;
    return;
  }
  activePanel.value = "codegen";
  await runActiveCodegen();
}

async function copyActiveCodegen(): Promise<void> {
  if (!entityCodegenCode.value) return;
  const ok = await tryCopyText(entityCodegenCode.value);
  if (ok) showToast(t("entCodegenCopied"));
}

async function openActiveMasking(): Promise<void> {
  if (activePanel.value === "masking") {
    activePanel.value = null;
    return;
  }
  const root = projectRoot.value;
  const currentName = table.value?.name;
  if (!root || !currentName) return;
  activePanel.value = "masking";
  activeError.value = "";
  activeBusy.value = true;
  try {
    activeMaskingSql.value = await activeMaskingViewSql(root, currentName, null);
  } catch (err) {
    activeError.value = err instanceof Error ? err.message : t("activeLoadFailed");
  } finally {
    activeBusy.value = false;
  }
}

async function copyActiveMaskingSql(): Promise<void> {
  if (!activeMaskingSql.value) return;
  const ok = await tryCopyText(activeMaskingSql.value);
  if (ok) showToast(t("activeMaskingCopied"));
}

function openActiveImpact(): void {
  if (activePanel.value === "impact") {
    activePanel.value = null;
    return;
  }
  activePanel.value = "impact";
  activeError.value = "";
  if (!activeImpactCol.value && columns.value.length) {
    activeImpactCol.value = columns.value[0].name;
  }
}

async function runActiveImpact(): Promise<void> {
  const root = projectRoot.value;
  const currentName = table.value?.name;
  const col = activeImpactCol.value.trim();
  if (!root || !currentName || !col) return;
  activeError.value = "";
  activeBusy.value = true;
  try {
    activeImpactReport.value = await activeColumnImpact(root, currentName, col);
  } catch (err) {
    activeError.value = err instanceof Error ? err.message : t("activeLoadFailed");
  } finally {
    activeBusy.value = false;
  }
}

async function openActiveQuality(): Promise<void> {
  if (activePanel.value === "quality") {
    activePanel.value = null;
    return;
  }
  const root = projectRoot.value;
  const currentName = table.value?.name;
  if (!root || !currentName) return;
  activePanel.value = "quality";
  activeError.value = "";
  activeBusy.value = true;
  try {
    activeQualityRules.value = await activeQualityRecommend(root, currentName);
  } catch (err) {
    activeError.value = err instanceof Error ? err.message : t("activeLoadFailed");
  } finally {
    activeBusy.value = false;
  }
}

async function saveActiveQuality(): Promise<void> {
  const root = projectRoot.value;
  const currentName = table.value?.name;
  if (!root || !currentName || !activeQualityRules.value.length) return;
  activeError.value = "";
  activeBusy.value = true;
  try {
    await activeQualitySaveRules(root, currentName, activeQualityRules.value);
    void loadOverview();
    void loadProjectStatus();
    showToast(t("activeQualitySaved", activeQualityRules.value.length));
  } catch (err) {
    activeError.value = err instanceof Error ? err.message : t("activeLoadFailed");
  } finally {
    activeBusy.value = false;
  }
}

watch(
  () => table.value?.name,
  () => {
    activePanel.value = null;
    activeMaskingSql.value = "";
    activeImpactCol.value = "";
    activeImpactReport.value = null;
    activeQualityRules.value = [];
    activeError.value = "";
  },
);

async function handleConfirmRelation(
  rel: Record<string, unknown>,
  status: "confirmed" | "rejected",
): Promise<void> {
  const root = projectRoot.value;
  const currentName = table.value?.name;
  if (!root || !currentName) return;
  const fromTable = String(rel.from_table ?? "");
  const fromColumn = String(rel.from_column ?? "");
  const toTable = String(rel.to_table ?? "");
  const toColumn = String(rel.to_column ?? "");
  const key = `${fromTable}.${fromColumn}->${toTable}.${toColumn}`;
  modelingBusyKey.value = key;
  try {
    await confirmLogicalRelation({
      project_root: root,
      from_table: fromTable,
      from_column: fromColumn,
      to_table: toTable,
      to_column: toColumn,
      cardinality: rel.cardinality ? String(rel.cardinality) : "n:1",
      status,
    });
    toast(t("mdlRelationSaved", status === "confirmed" ? t("mdlStatusConfirmed") : t("mdlStatusRejected")));
    await loadTableModeling(root, currentName);
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  } finally {
    modelingBusyKey.value = "";
  }
}

async function handleExportDiagram(format: "mermaid" | "dbml"): Promise<void> {
  const root = projectRoot.value;
  if (!root || diagramExportBusy.value) return;
  diagramExportBusy.value = format;
  try {
    const text = await exportModelDiagram({ project_root: root, format });
    if (!(await tryCopyText(text))) {
      showToast(t("copyFailed"), { tone: "error" });
      return;
    }
    toast(format === "mermaid" ? t("mdlExportMermaidCopied") : t("mdlExportDbmlCopied"));
  } catch (reason) {
    showToast(`${t("mdlExportFailed")}: ${String(reason)}`, { tone: "error" });
  } finally {
    diagramExportBusy.value = null;
  }
}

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
    egoLineageError.value = "";
    if (!root || !name) {
      egoLineageLoading.value = false;
      modeling.value = null;
      return;
    }
    void loadTableModeling(root, table.value?.name ?? name);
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
    } catch (reason) {
      if (seq === egoLineageSeq) {
        egoLineage.value = null;
        egoLineageError.value = String(reason);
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
const typeFamilyFilter = ref<"all" | "number" | "text" | "datetime" | "other">("all");
const colQueryInput = ref("");
const columnQuery = ref("");
let colQueryTimer: ReturnType<typeof setTimeout> | null = null;
watch(colQueryInput, (val) => {
  if (colQueryTimer !== null) {
    clearTimeout(colQueryTimer);
    colQueryTimer = null;
  }
  if (val === "") {
    columnQuery.value = "";
    return;
  }
  colQueryTimer = setTimeout(() => {
    colQueryTimer = null;
    columnQuery.value = val;
  }, 150);
});
onBeforeUnmount(() => {
  if (colQueryTimer !== null) {
    clearTimeout(colQueryTimer);
    colQueryTimer = null;
  }
});
const SEVEN_DAYS_MS = 7 * 24 * 60 * 60 * 1000;

function classifyTypeFamily(dataType: string): "number" | "text" | "datetime" | "other" {
  const t = (dataType || "").toLowerCase();
  if (/(int|bigint|smallint|tinyint|decimal|numeric|float|double|real|number|money|bit|bool)/.test(t)) return "number";
  if (/(char|varchar|text|clob|string|uuid|enum|set|blob|binary)/.test(t)) return "text";
  if (/(date|time|timestamp|datetime|year|interval)/.test(t)) return "datetime";
  return "other";
}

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

const typeFamilyCounts = computed(() => {
  const counts = { number: 0, text: 0, datetime: 0, other: 0 };
  for (const row of columns.value) {
    counts[classifyTypeFamily(row.data_type)] += 1;
  }
  return counts;
});

const filteredColumns = computed(() => {
  const needle = columnQuery.value.trim().toLowerCase();
  return columns.value.filter((row) => {
    if (fieldFilterMode.value === "missing" && !isMissingColumn(row)) return false;
    if (fieldFilterMode.value === "pii" && !isPiiColumn(row)) return false;
    if (fieldFilterMode.value === "recent7d" && !isUpdatedWithin7d(row)) return false;
    if (typeFamilyFilter.value !== "all" && classifyTypeFamily(row.data_type) !== typeFamilyFilter.value) return false;
    if (!needle) return true;
    const hay = `${row.name} ${row.data_type} ${row.source_comment ?? ""} ${row.meaning ?? ""}`.toLowerCase();
    return hay.includes(needle);
  });
});

const COL_ROW_H = 54;
const COL_OVERSCAN = 12;
const COL_MIN_VIRT = 60;
const colTableScrollRef = ref<HTMLElement | null>(null);
const colTableScrollTop = ref(0);
const colTableViewportH = ref(0);
let colTableObserver: ResizeObserver | null = null;

function measureColTable(): void {
  colTableViewportH.value = colTableScrollRef.value?.clientHeight ?? 0;
}

watch(
  colTableScrollRef,
  (el) => {
    colTableObserver?.disconnect();
    colTableObserver = null;
    if (!el) {
      colTableViewportH.value = 0;
      return;
    }
    measureColTable();
    if (typeof ResizeObserver !== "undefined") {
      colTableObserver = new ResizeObserver(measureColTable);
      colTableObserver.observe(el);
    }
  },
  { immediate: true },
);

const colTableRange = computed(() => {
  const total = filteredColumns.value.length;
  if (colTableViewportH.value <= 0 || total < COL_MIN_VIRT) {
    return { start: 0, end: total, topPad: 0, bottomPad: 0 };
  }
  const clamped = Math.max(0, Math.min(colTableScrollTop.value, Math.max(0, total * COL_ROW_H - colTableViewportH.value)));
  const start = Math.max(0, Math.floor(clamped / COL_ROW_H) - COL_OVERSCAN);
  const end = Math.min(total, start + Math.ceil(colTableViewportH.value / COL_ROW_H) + COL_OVERSCAN * 2);
  return { start, end, topPad: start * COL_ROW_H, bottomPad: Math.max(0, (total - end) * COL_ROW_H) };
});

const visibleColumns = computed(() => {
  const list = filteredColumns.value;
  const { start, end } = colTableRange.value;
  const out: { item: CatalogColumn; index: number }[] = new Array(Math.max(0, end - start));
  for (let i = start; i < end; i += 1) out[i - start] = { item: list[i], index: i };
  return out;
});

const colTableTopPad = computed(() => colTableRange.value.topPad);
const colTableBottomPad = computed(() => colTableRange.value.bottomPad);

function onColTableScroll(event?: Event): void {
  const el = (event?.currentTarget as HTMLElement | null) ?? colTableScrollRef.value;
  if (el) colTableScrollTop.value = el.scrollTop;
}

function scrollToColIndex(index: number): void {
  const el = colTableScrollRef.value;
  if (!el || index < 0) return;
  const top = Math.max(0, Math.min(filteredColumns.value.length - 1, index)) * COL_ROW_H;
  el.scrollTop = top;
  colTableScrollTop.value = top;
}

function resetColTableScroll(): void {
  colTableScrollTop.value = 0;
  if (colTableScrollRef.value) colTableScrollRef.value.scrollTop = 0;
}

const inlineEditCol = ref<string | null>(null);
const inlineEditDraft = ref("");
const inlineEditSaving = ref(false);
const inlineSavedCol = ref<string | null>(null);
let inlineSavedTimer: number | null = null;
let inlineCommittedByKey = false;

onBeforeUnmount(() => {
  colTableObserver?.disconnect();
  colTableObserver = null;
  if (inlineSavedTimer !== null) {
    window.clearTimeout(inlineSavedTimer);
    inlineSavedTimer = null;
  }
});

function focusInlineInput(): void {
  void nextTick(() => {
    const input = colTableScrollRef.value?.querySelector<HTMLInputElement>('input[data-inline-note-input="true"]');
    if (input) {
      input.focus();
      input.select();
    }
  });
}

function startInlineEdit(row: CatalogColumn, index?: number): void {
  inlineEditCol.value = row.name;
  inlineEditDraft.value = businessOf(row);
  inlineCommittedByKey = false;
  if (typeof index === "number" && index >= 0 && colTableViewportH.value > 0 && filteredColumns.value.length >= COL_MIN_VIRT) {
    const rowTop = index * COL_ROW_H;
    const rowBottom = rowTop + COL_ROW_H;
    if (rowTop < colTableScrollTop.value || rowBottom > colTableScrollTop.value + colTableViewportH.value) {
      scrollToColIndex(index);
    }
  }
  focusInlineInput();
}

function cancelInlineEdit(colName?: string): void {
  inlineCommittedByKey = true;
  inlineEditCol.value = null;
  if (colName) {
    void nextTick(() => {
      const escaped = typeof CSS !== "undefined" && CSS.escape ? CSS.escape(colName) : colName.replace(/"/g, '\\"');
      const rowEl = colTableScrollRef.value?.querySelector<HTMLElement>(`tr[data-col-name="${escaped}"]`);
      rowEl?.focus();
    });
  }
}

async function commitInlineEdit(row: CatalogColumn, moveDelta: -1 | 0 | 1): Promise<void> {
  if (inlineEditSaving.value) return;
  const cleaned = inlineEditDraft.value.trim();
  const prevNote = businessOf(row);
  const currentIdx = filteredColumns.value.findIndex((item) => item.name === row.name);
  const nextTarget = moveDelta !== 0 && currentIdx >= 0 ? filteredColumns.value[currentIdx + moveDelta] : undefined;

  inlineCommittedByKey = true;

  if (cleaned !== prevNote) {
    const root = projectRoot.value;
    const current = table.value;
    if (root && current) {
      inlineEditSaving.value = true;
      try {
        const res = await annotationSave({
          project_root: root,
          table: current.name,
          column: row.name,
          note: cleaned || null,
        });
        if (detail.value && detail.value.table.name === current.name) {
          const nextCols = detail.value.columns.map((item) => {
            if (item.name !== row.name) return item;
            return {
              ...item,
              meaning: cleaned || "",
              note_updated_at: res.updated_at ?? item.note_updated_at,
              note_updated_by: res.updated_by ?? item.note_updated_by,
            };
          });
          detail.value = { ...detail.value, columns: nextCols };
          if (drawer.value?.name === row.name) {
            const refreshed = nextCols.find((item) => item.name === row.name);
            if (refreshed) {
              drawer.value = refreshed;
              businessDraft.value = businessOf(refreshed);
            }
          }
        }
        draftByCol.delete(row.name);
        void loadOverview();
        void loadProjectStatus();
        inlineSavedCol.value = row.name;
        if (inlineSavedTimer !== null) window.clearTimeout(inlineSavedTimer);
        inlineSavedTimer = window.setTimeout(() => {
          if (inlineSavedCol.value === row.name) inlineSavedCol.value = null;
          inlineSavedTimer = null;
        }, 1800);
      } catch (err) {
        showToast(String(err), { tone: "error" });
      } finally {
        inlineEditSaving.value = false;
      }
    }
  }

  if (nextTarget) {
    startInlineEdit(nextTarget, currentIdx + moveDelta);
  } else {
    inlineEditCol.value = null;
  }
}

function onInlineBlur(row: CatalogColumn): void {
  if (inlineCommittedByKey) {
    inlineCommittedByKey = false;
    return;
  }
  void commitInlineEdit(row, 0);
}

watch([fieldFilterMode, typeFamilyFilter, columnQuery], () => {
  resetColTableScroll();
});

watch(
  () => detail.value?.table?.name ?? "",
  () => {
    fieldFilterMode.value = "all";
    typeFamilyFilter.value = "all";
    colQueryInput.value = "";
    columnQuery.value = "";
    inlineEditCol.value = null;
    resetColTableScroll();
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
    stashBusinessDraft();
    drawer.value = null;
  },
});

const businessDraft = ref("");
const businessSaving = ref(false);
const draftByCol = new Map<string, string>();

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
    draftByCol.delete(col.name);
    const refreshed = columns.value.find((item) => item.name === col.name);
    if (refreshed) {
      drawer.value = refreshed;
      businessDraft.value = businessOf(refreshed);
    }
    const stamp = res.updated_at ? formatRelativeTime(res.updated_at) : t("tableUpdatedJustNow");
    void loadOverview();
    void loadProjectStatus();
    showToast(t("businessSaved", stamp), { tone: "success" });
  } catch (err) {
    showToast(String(err), { tone: "error" });
  } finally {
    businessSaving.value = false;
  }
}

function stashBusinessDraft(): void {
  const prev = drawer.value;
  if (!prev) return;
  if (businessDirty.value) {
    draftByCol.set(prev.name, businessDraft.value);
  } else {
    draftByCol.delete(prev.name);
  }
}

function openDrawer(row: CatalogColumn): void {
  stashBusinessDraft();
  drawer.value = row;
  businessDraft.value = draftByCol.has(row.name) ? (draftByCol.get(row.name) ?? "") : businessOf(row);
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
  highlightColumn.value = column;
  openDrawer(columns.value[index]);
  await nextTick();
  const filteredIdx = filteredColumns.value.findIndex((item) => item.name === column);
  if (filteredIdx >= 0) scrollToColIndex(filteredIdx);
  await nextTick();
  const row = document.querySelector(".precision-table tbody tr.is-focused");
  row?.scrollIntoView({ block: "nearest" });
}

watch(
  () => state.table,
  async (value) => {
    draftByCol.clear();
    drawer.value = null;
    inlineEditCol.value = null;
    resetColTableScroll();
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
  scrollToColIndex(nextIndex);
  openDrawer(target);
  void nextTick(() => {
    const escaped = typeof CSS !== "undefined" && CSS.escape ? CSS.escape(target.name) : target.name.replace(/"/g, '\\"');
    const rowEl = document.querySelector(`tr[data-col-name="${escaped}"]`);
    rowEl?.scrollIntoView({ block: "nearest" });
  });
}

function onDrawerStepKey(event: KeyboardEvent): void {
  if (!drawer.value || !drawerModal.isTop() || !event.altKey) return;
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

registerDismissable({
  active: () => recipeMenuOpen.value,
  priority: 40,
  onDismiss: () => {
    recipeMenuOpen.value = false;
  },
});

watch(
  drawerOpen,
  (open) => {
    if (open) {
      window.addEventListener("keydown", onDrawerStepKey);
    } else {
      window.removeEventListener("keydown", onDrawerStepKey);
    }
  },
  { immediate: true },
);

onMounted(() => {
  window.addEventListener("click", onRecipeDocClick);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onDrawerStepKey);
  window.removeEventListener("click", onRecipeDocClick);
});

async function copyColumnName(name: string): Promise<void> {
  if (!(await tryCopyText(name))) { showToast(t("copyFailed"), { tone: "error" }); return; }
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

function askTableInAiStudio(): void {
  const current = table.value;
  if (!current) return;
  const full = current.schema ? `${current.schema}.${current.name}` : current.name;
  const missingCount = columns.value.filter(isMissingColumn).length;
  const snippet = [
    `Table: ${full}`,
    current.comment ? `Comment: ${current.comment}` : "",
    `Columns: ${columns.value.length}, Missing descriptions: ${missingCount}`,
  ].filter(Boolean).join("\n");
  recipeMenuOpen.value = false;
  askAiWithContext({
    table: current.name,
    prompt: state.lang === "zh" ? `请解释表 ${full} 的核心字段口径、敏感字段与缺失说明补全建议。` : `Explain core column semantics, sensitive fields, and missing description suggestions for ${full}.`,
    snippet,
    autoSend: false,
  });
}

async function copyAiRecipe(kind: "join" | "quality" | "doc"): Promise<void> {
  const prompt = buildRecipePrompt(kind);
  if (!prompt) return;
  if (!(await tryCopyText(prompt))) { showToast(t("copyFailed"), { tone: "error" }); return; }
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
  if (!(await tryCopyText(payload))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  const estTokens = Math.max(1, Math.round(payload.length / 3.5));
  toast(t("aiContextCopied", estTokens));
}

function quoteIdent(name: string, driver: string): string {
  if (driver === "mysql" || driver === "doris" || driver === "starrocks") return `\`${name.replace(/\`/g, "\`\`")}\``;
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
  if (!(await tryCopyText(buildSelectTemplate(current, sourceCols)))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("tableSelectTemplateCopied", sourceCols.length));
}

const ddlOpen = ref(false);
const compareOpen = ref(false);

function openDdlModal(): void {
  ddlOpen.value = true;
}

function openCompareDrawer(): void {
  compareOpen.value = true;
}

async function jumpNextMissing(): Promise<void> {
  const missing = columns.value.filter(isMissingColumn);
  if (!missing.length) return;
  const currentName = drawer.value?.name ?? "";
  const curIdx = missing.findIndex((item) => item.name === currentName);
  const target = missing[(curIdx + 1) % missing.length];
  const filteredIdx = filteredColumns.value.findIndex((item) => item.name === target.name);
  if (filteredIdx >= 0) scrollToColIndex(filteredIdx);
  highlightColumn.value = target.name;
  drawerTab.value = "overview";
  openDrawer(target);
  await nextTick();
  document.querySelector(".precision-table tbody tr.is-focused")?.scrollIntoView({ block: "nearest" });
}

async function draftTableMissing(): Promise<void> {
  const root = projectRoot.value;
  const current = table.value;
  if (!root || !current || tableAiDrafting.value) return;
  tableAiDrafting.value = true;
  try {
    const result = await aiDraftComments({ project_root: root, table: current.name, limit: 20 });
    await loadTable(current.name, true);
    toast(result.drafts.length > 0 ? t("tableAiDraftDone", result.drafts.length) : t("tableAiDraftEmpty"));
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  } finally {
    tableAiDrafting.value = false;
  }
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
    if (!(await tryCopyText(probePlan.value.sql))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    probeCopied.value = true;
    toast(t("tableProbeCopied"));
    window.setTimeout(() => {
      probeCopied.value = false;
    }, 1800);
  } catch {
    showToast(t("tableProbeCopyFailed"), { tone: "warn" });
  }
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

const tableNoteEditing = ref(false);
const tableNoteDraft = ref("");
const tableNoteSaving = ref(false);
const tableNoteText = computed(() => (detail.value?.table_note ?? "").trim());

watch(
  () => detail.value?.table?.name ?? "",
  () => {
    tableNoteEditing.value = false;
    tableNoteDraft.value = (detail.value?.table_note ?? "").trim();
  },
  { immediate: true },
);

watch(
  () => detail.value?.table_note ?? "",
  (val) => {
    if (!tableNoteEditing.value) tableNoteDraft.value = val.trim();
  },
);

async function saveTableNote(): Promise<void> {
  const current = table.value;
  const root = projectRoot.value;
  if (!current || !root || tableNoteSaving.value) return;
  tableNoteSaving.value = true;
  try {
    const cleaned = tableNoteDraft.value.trim();
    const res = await tableNoteSave({
      project_root: root,
      table: current.name,
      note: cleaned || null,
    });
    if (detail.value && detail.value.table.name === current.name) {
      detail.value = { ...detail.value, table_note: res.note };
    }
    tableNoteDraft.value = (res.note ?? "").trim();
    tableNoteEditing.value = false;
    void loadOverview();
    void loadProjectStatus();
    showToast(t("tableNoteSaved"), { tone: "success" });
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  } finally {
    tableNoteSaving.value = false;
  }
}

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
  const idx = filteredColumns.value.findIndex((item) => item.name === target.name);
  if (idx >= 0) scrollToColIndex(idx);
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

function isSnakeCaseName(name: string): boolean {
  return /^[a-z][a-z0-9_]*$/.test(name);
}

const tableQualityScore = computed(() => {
  const list = columns.value;
  if (!list.length) return { total: 0, cov: 0, pk: 0, naming: 0, tone: "danger" as const };
  const covered = list.filter((row) => (row.meaning ?? "").trim() !== "" || (row.source_comment ?? "").trim() !== "").length;
  const hasPk = list.some((row) => row.primary_key);
  const snakeCount = list.filter((row) => isSnakeCaseName(row.name)).length;
  const cov = Math.round((covered / list.length) * 60);
  const pk = hasPk ? 20 : 0;
  const naming = Math.round((snakeCount / list.length) * 20);
  const total = Math.min(100, cov + pk + naming);
  const tone = total >= 80 ? "ok" : total >= 50 ? "warn" : "danger";
  return { total, cov, pk, naming, tone };
});

const cookbookOpen = ref(false);
const cookbookRef = ref<HTMLElement | null>(null);
const toolsMenuOpen = ref(false);
const toolsMenuRef = ref<HTMLElement | null>(null);

function onCookbookDocClick(event: MouseEvent): void {
  const target = event.target as Node | null;
  if (cookbookOpen.value && cookbookRef.value && target && !cookbookRef.value.contains(target)) {
    cookbookOpen.value = false;
  }
  if (toolsMenuOpen.value && toolsMenuRef.value && target && !toolsMenuRef.value.contains(target)) {
    toolsMenuOpen.value = false;
  }
}

registerDismissable({
  active: () => cookbookOpen.value,
  priority: 40,
  onDismiss: () => {
    cookbookOpen.value = false;
  },
});

registerDismissable({
  active: () => toolsMenuOpen.value,
  priority: 40,
  onDismiss: () => {
    toolsMenuOpen.value = false;
  },
});

function openInQueryPreview(): void {
  const current = table.value;
  if (!current) return;
  useQueryPreset(`SELECT * FROM ${current.name} LIMIT 100;`, current.name);
  go("query");
}

onMounted(() => {
  window.addEventListener("click", onCookbookDocClick);
});

onBeforeUnmount(() => {
  window.removeEventListener("click", onCookbookDocClick);
});

function buildCookbookSql(kind: "null_rate" | "dup_pk" | "top20" | "trend7d"): string {
  const current = table.value;
  if (!current) return "";
  const driver = (activeConnection.value?.type_key ?? "").toLowerCase();
  const target = current.schema
    ? `${quoteIdent(current.schema, driver)}.${quoteIdent(current.name, driver)}`
    : quoteIdent(current.name, driver);
  const cols = columns.value;
  if (kind === "null_rate") {
    const picked = cols.slice(0, 12);
    if (!picked.length) return `SELECT COUNT(*) AS total_rows FROM ${target};`;
    const exprs = [
      "  COUNT(*) AS total_rows",
      ...picked.map((col) => {
        const q = quoteIdent(col.name, driver);
        const alias = quoteIdent(`${col.name}_null_pct`, driver);
        return `  ROUND(SUM(CASE WHEN ${q} IS NULL THEN 1 ELSE 0 END) * 100.0 / NULLIF(COUNT(*), 0), 2) AS ${alias}`;
      }),
    ];
    return `SELECT\n${exprs.join(",\n")}\nFROM ${target};`;
  }
  if (kind === "dup_pk") {
    const pkCols = cols.filter((col) => col.primary_key);
    const idCol = pkCols.length
      ? pkCols.map((col) => col.name)
      : [(cols.find((col) => col.name.toLowerCase() === "id" || col.name.toLowerCase().endsWith("_id")) ?? cols[0])?.name || "id"];
    const qList = idCol.map((n) => quoteIdent(n, driver)).join(", ");
    if (driver === "sqlserver" || driver === "mssql") {
      return `SELECT TOP 50 ${qList}, COUNT(*) AS dup_count\nFROM ${target}\nGROUP BY ${qList}\nHAVING COUNT(*) > 1\nORDER BY dup_count DESC;`;
    }
    if (driver === "oracle") {
      return `SELECT ${qList}, COUNT(*) AS dup_count\nFROM ${target}\nGROUP BY ${qList}\nHAVING COUNT(*) > 1\nORDER BY dup_count DESC\nFETCH FIRST 50 ROWS ONLY;`;
    }
    return `SELECT ${qList}, COUNT(*) AS dup_count\nFROM ${target}\nGROUP BY ${qList}\nHAVING COUNT(*) > 1\nORDER BY dup_count DESC\nLIMIT 50;`;
  }
  if (kind === "top20") {
    const candidate =
      cols.find((col) => /(status|type|kind|category|state|level|code)/i.test(col.name)) ??
      cols.find((col) => classifyTypeFamily(col.data_type) === "text") ??
      cols[0];
    const qCol = quoteIdent(candidate?.name || "id", driver);
    if (driver === "sqlserver" || driver === "mssql") {
      return `SELECT TOP 20 ${qCol}, COUNT(*) AS row_count\nFROM ${target}\nGROUP BY ${qCol}\nORDER BY row_count DESC;`;
    }
    if (driver === "oracle") {
      return `SELECT ${qCol}, COUNT(*) AS row_count\nFROM ${target}\nGROUP BY ${qCol}\nORDER BY row_count DESC\nFETCH FIRST 20 ROWS ONLY;`;
    }
    return `SELECT ${qCol}, COUNT(*) AS row_count\nFROM ${target}\nGROUP BY ${qCol}\nORDER BY row_count DESC\nLIMIT 20;`;
  }
  const dateCol =
    cols.find((col) => classifyTypeFamily(col.data_type) === "datetime") ??
    cols.find((col) => /(created_at|updated_at|_date|_time|^dt$)/i.test(col.name)) ??
    cols[0];
  const qDate = quoteIdent(dateCol?.name || "created_at", driver);
  const bucket =
    driver === "sqlite"
      ? `DATE(${qDate})`
      : driver === "sqlserver" || driver === "mssql"
        ? `CAST(${qDate} AS DATE)`
        : `DATE(${qDate})`;
  return `SELECT ${bucket} AS day_bucket, COUNT(*) AS row_count\nFROM ${target}\nGROUP BY ${bucket}\nORDER BY day_bucket DESC\nLIMIT 7;`;
}

function launchCookbookSql(kind: "null_rate" | "dup_pk" | "top20" | "trend7d"): void {
  const sql = buildCookbookSql(kind);
  if (!sql) return;
  cookbookOpen.value = false;
  useQueryPreset(sql);
  go("query");
}

const erOpen = ref(false);

function openErModal(): void {
  erOpen.value = true;
}
</script>

<template>
  <div class="table-page-root">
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
              <span
                v-if="columns.length"
                class="table-quality-pill tabular"
                :class="`is-${tableQualityScore.tone}`"
                :title="t('tableQualityScoreTitle', tableQualityScore.total, tableQualityScore.cov, tableQualityScore.pk, tableQualityScore.naming)"
              >
                <Icon name="shield" :size="11" />
                <span>{{ t("tableQualityScoreLabel") }} {{ tableQualityScore.total }}</span>
              </span>
            </div>
            <p class="page-subtitle">{{ table.comment || t("tableMissing") }}</p>
            <div v-if="tableNoteEditing" class="table-note-edit-row">
              <input
                v-model="tableNoteDraft"
                class="dc-input dc-input--sm table-note-input"
                type="text"
                :placeholder="t('tableNotePlaceholder')"
                :aria-label="t('tableNoteLabel')"
                @keydown.enter.prevent="saveTableNote()"
                @keydown.esc.prevent="tableNoteEditing = false; tableNoteDraft = tableNoteText"
              />
              <button type="button" class="dc-btn dc-btn--sm dc-btn--primary" :disabled="tableNoteSaving" @click="saveTableNote()">
                {{ t("tableNoteSaveBtn") }}
              </button>
              <button type="button" class="dc-btn dc-btn--sm" @click="tableNoteEditing = false; tableNoteDraft = tableNoteText">
                {{ t("cancel") }}
              </button>
            </div>
            <div v-else-if="tableNoteText" class="table-note-row">
              <span class="table-note-badge">{{ t("tableNoteLabel") }}</span>
              <span class="table-note-text">{{ tableNoteText }}</span>
              <button
                type="button"
                class="dc-btn dc-btn--sm dc-btn--ghost"
                @click="tableNoteDraft = tableNoteText; tableNoteEditing = true"
              >{{ t("tableNoteEditBtn") }}</button>
            </div>
            <div v-else class="table-note-row">
              <button
                type="button"
                class="dc-btn dc-btn--sm dc-btn--ghost"
                @click="tableNoteDraft = ''; tableNoteEditing = true"
              >{{ t("tableNoteEditBtn") }}</button>
            </div>
          </div>
          <div class="title-actions">
            <button type="button" class="dc-btn dc-btn--primary" @click="openInQueryPreview()">
              <Icon name="query" :size="13" />
              <span>{{ t("treeOpenQueryAction") }}</span>
            </button>
            <div ref="cookbookRef" class="recipe-menu-wrap">
              <button type="button" class="dc-btn" :aria-expanded="cookbookOpen" @click.stop="cookbookOpen = !cookbookOpen">
                <Icon name="barChart" :size="13" />
                <span>{{ t("tableCookbookBtn") }}</span>
                <Icon name="chevronDown" :size="11" />
              </button>
              <div v-if="cookbookOpen" class="recipe-menu-pop" role="menu">
                <button type="button" class="recipe-menu-item" role="menuitem" @click="launchCookbookSql('null_rate')">{{ t("tableCookbookNullRate") }}</button>
                <button type="button" class="recipe-menu-item" role="menuitem" @click="launchCookbookSql('dup_pk')">{{ t("tableCookbookDupPk") }}</button>
                <button type="button" class="recipe-menu-item" role="menuitem" @click="launchCookbookSql('top20')">{{ t("tableCookbookTop20") }}</button>
                <button type="button" class="recipe-menu-item" role="menuitem" @click="launchCookbookSql('trend7d')">{{ t("tableCookbookTrend7d") }}</button>
              </div>
            </div>
            <div ref="toolsMenuRef" class="recipe-menu-wrap">
              <button type="button" class="dc-btn" :aria-expanded="toolsMenuOpen" @click.stop="toolsMenuOpen = !toolsMenuOpen">
                <Icon name="schema" :size="13" />
                <span>{{ t("tableToolsBtn") }}</span>
                <Icon name="chevronDown" :size="11" />
              </button>
              <div v-if="toolsMenuOpen" class="recipe-menu-pop" role="menu">
                <button type="button" class="recipe-menu-item" role="menuitem" @click="toolsMenuOpen = false; openErModal()">{{ t("tableErBtn") }}</button>
                <button type="button" class="recipe-menu-item" role="menuitem" @click="toolsMenuOpen = false; openDdlModal()">{{ t("tableDdlBtn") }}</button>
                <button type="button" class="recipe-menu-item" role="menuitem" @click="toolsMenuOpen = false; openActiveCodegen()">{{ t("tableCodegenBtn") }}</button>
                <button type="button" class="recipe-menu-item" role="menuitem" :disabled="probeLoading" @click="toolsMenuOpen = false; toggleProbePlan()">{{ t("tableProbeBtn") }}</button>
                <button type="button" class="recipe-menu-item" role="menuitem" @click="toolsMenuOpen = false; copySelectTemplate()">{{ t("tableCopySelectBtn") }}</button>
              </div>
            </div>
            <button type="button" class="dc-btn" @click="openCompareDrawer()">
              <Icon name="layers" :size="13" />
              <span>{{ t("tableCompareBtn") }}</span>
            </button>
            <div ref="recipeMenuRef" class="recipe-menu-wrap">
              <button type="button" class="dc-btn" :aria-expanded="recipeMenuOpen" @click.stop="recipeMenuOpen = !recipeMenuOpen">
                <Icon name="sparkles" :size="13" />
                <span>{{ t("tableRecipeBtn") }}</span>
                <Icon name="chevronDown" :size="11" />
              </button>
              <div v-if="recipeMenuOpen" class="recipe-menu-pop" role="menu">
                <button type="button" class="recipe-menu-item" role="menuitem" @click="askTableInAiStudio()">{{ state.lang === "zh" ? "问 AI 工作台" : "Ask AI Studio" }}</button>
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
            <button
              v-if="modeling?.role"
              type="button"
              class="mdl-role-badge"
              :class="`role-${modeling.role.role}`"
              :title="`${modeling.role.reason} (${t('mdlConfidence', modelingRoleConfidencePct)})`"
              @click="toolsBarOpen = true; modelingOpen = !modelingOpen"
            >
              <span>{{ t(modelingRoleKey) }}</span>
            </button>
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
          <div class="gov-meta-actions">
            <button
              type="button"
              class="dc-btn dc-btn--sm"
              :class="{ 'dc-btn--primary': toolsBarOpen }"
              :aria-expanded="toolsBarOpen"
              @click="toolsBarOpen = !toolsBarOpen"
            >
              <Icon :name="toolsBarOpen ? 'chevronDown' : 'chevronRight'" :size="12" />
              <span>{{ t("tableModelingToggle") }}</span>
            </button>
            <button type="button" class="dc-btn dc-btn--sm" @click="tableGovOpen = !tableGovOpen">
              {{ t("govEditBtn") }}
            </button>
          </div>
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
          <div class="gov-editor-row table-note-gov-row">
            <label class="gov-editor-field table-note-gov-field">
              <span class="gov-editor-label">{{ t("tableNoteLabel") }}</span>
              <input
                v-model="tableNoteDraft"
                class="dc-input dc-input--sm"
                type="text"
                :placeholder="t('tableNotePlaceholder')"
                @keydown.enter.prevent="saveTableNote()"
              />
            </label>
            <button type="button" class="dc-btn dc-btn--sm" :disabled="tableNoteSaving" @click="saveTableNote()">
              {{ t("tableNoteSaveBtn") }}
            </button>
          </div>
          <div class="gov-editor-actions">
            <button type="button" class="dc-btn dc-btn--sm" @click="tableGovOpen = false">{{ t("cancel") }}</button>
            <button type="button" class="dc-btn dc-btn--sm dc-btn--primary" :disabled="tableGovSaving" @click="saveTableGov()">
              {{ t("govSaveBtn") }}
            </button>
          </div>
        </div>
        <div v-if="toolsBarOpen" class="mdl-panel">
        <div class="mdl-bar">
          <div class="mdl-bar-left">
            <button type="button" class="dc-btn dc-btn--sm" :class="{ 'dc-btn--primary': activePanel === 'masking' }" @click="openActiveMasking()">
              <span>{{ t("activeMaskingDraftBtn") }}</span>
            </button>
            <button type="button" class="dc-btn dc-btn--sm" :class="{ 'dc-btn--primary': activePanel === 'impact' }" @click="openActiveImpact()">
              <span>{{ t("activeImpactBtn") }}</span>
            </button>
            <button type="button" class="dc-btn dc-btn--sm" :class="{ 'dc-btn--primary': activePanel === 'quality' }" @click="openActiveQuality()">
              <span>{{ t("activeQualityBtn") }}</span>
            </button>
          </div>
        </div>
        <div v-if="modeling" class="mdl-bar">
          <div class="mdl-bar-left">
            <button type="button" class="dc-btn dc-btn--sm dc-btn--ghost" @click="modelingOpen = !modelingOpen">
              <Icon :name="modelingOpen ? 'chevronDown' : 'chevronRight'" :size="12" />
              <span>{{ modelingOpen ? t("mdlToggleCollapse") : t("mdlToggleExpand") }}</span>
            </button>
            <span v-if="modeling.grain_columns.length" class="gov-meta-chip mono">
              <span class="gov-meta-k">{{ t("mdlGrainLabel") }}</span>
              <strong>{{ modeling.grain_columns.join(", ") }}</strong>
            </span>
            <span v-if="modeling.findings.length" class="mdl-count-chip is-warn tabular">
              {{ t("mdlFindingsTitle") }}: {{ modeling.findings.length }}
            </span>
            <span v-if="modeling.confirmed_relations.length + modeling.inferred_relations.length" class="mdl-count-chip tabular">
              {{ t("mdlRelationsTitle") }}: {{ modeling.confirmed_relations.length + modeling.inferred_relations.length }}
            </span>
          </div>
          <div class="mdl-bar-actions">
            <button type="button" class="dc-btn dc-btn--sm" :disabled="diagramExportBusy !== null" @click="handleExportDiagram('mermaid')">
              <Icon name="copy" :size="12" />
              <span>{{ t("mdlExportMermaid") }}</span>
            </button>
            <button type="button" class="dc-btn dc-btn--sm" :disabled="diagramExportBusy !== null" @click="handleExportDiagram('dbml')">
              <Icon name="copy" :size="12" />
              <span>{{ t("mdlExportDbml") }}</span>
            </button>
          </div>
        </div>
        </div>

        <div v-if="activePanel" class="mdl-drawer">
          <ErrorBanner v-if="activeError" :summary="activeError" />
          <template v-if="activePanel === 'masking'">
            <div class="active-panel-head">
              <strong>{{ t("activeMaskingDraftTitle") }}</strong>
              <button type="button" class="dc-btn dc-btn--sm" :disabled="!activeMaskingSql" @click="copyActiveMaskingSql()">
                <Icon name="copy" :size="12" />
                <span>{{ t("activeMaskingCopyBtn") }}</span>
              </button>
            </div>
            <pre class="active-sql-preview mono">{{ activeMaskingSql }}</pre>
          </template>
          <template v-else-if="activePanel === 'impact'">
            <div class="active-panel-head">
              <strong>{{ t("activeImpactTitle") }}</strong>
              <div class="active-impact-controls">
                <select v-model="activeImpactCol" class="dc-input dc-input--sm mono">
                  <option v-for="col in columns" :key="col.name" :value="col.name">{{ col.name }}</option>
                </select>
                <button type="button" class="dc-btn dc-btn--sm dc-btn--primary" :disabled="activeBusy || !activeImpactCol" @click="runActiveImpact()">
                  {{ t("activeImpactRunBtn") }}
                </button>
              </div>
            </div>
            <div v-if="activeImpactReport" class="active-impact-body">
              <div class="mdl-rel-info">
                <span class="mdl-count-chip tabular">{{ t("activeImpactTables", activeImpactReport.downstream_tables.length) }}</span>
                <span class="mdl-count-chip tabular">{{ t("activeImpactMetrics", activeImpactReport.impacted_metrics.length) }}</span>
                <span class="mdl-sev-pill" :class="{ 'sev-error': activeImpactReport.risk_level === 'high' }">{{ t("activeImpactRisk", activeImpactReport.risk_level) }}</span>
              </div>
              <p v-if="!activeImpactReport.downstream_tables.length && !activeImpactReport.impacted_metrics.length" class="section-note">{{ t("activeImpactEmpty") }}</p>
              <div v-else class="mdl-rel-list">
                <div v-for="dc in activeImpactReport.downstream_columns.slice(0, 12)" :key="`${dc.table}.${dc.column}`" class="mdl-rel-row mono">
                  <span>{{ dc.table }}.{{ dc.column }}</span>
                  <span class="mdl-rel-status" :class="{ 'is-confirmed': dc.sanitized }">{{ dc.hops }}h</span>
                </div>
              </div>
            </div>
          </template>
          <template v-else-if="activePanel === 'quality'">
            <div class="active-panel-head">
              <strong>{{ t("activeQualityTitle") }}</strong>
              <button type="button" class="dc-btn dc-btn--sm dc-btn--primary" :disabled="activeBusy || !activeQualityRules.length" @click="saveActiveQuality()">
                {{ t("activeQualitySaveBtn") }}
              </button>
            </div>
            <p v-if="!activeQualityRules.length && !activeBusy" class="section-note">{{ t("activeQualityEmpty") }}</p>
            <div v-else class="mdl-rel-list">
              <div v-for="rule in activeQualityRules.slice(0, 20)" :key="rule.id" class="mdl-rel-row">
                <div class="mdl-rel-info">
                  <span class="mdl-rel-status">{{ rule.kind }}</span>
                  <span class="mono">{{ rule.column || table.name }}</span>
                </div>
                <span class="mdl-sev-pill">{{ rule.severity }}</span>
              </div>
            </div>
          </template>
          <template v-else-if="activePanel === 'codegen'">
            <div class="active-panel-head">
              <strong>{{ t("entCodegenTitle") }}</strong>
              <div class="active-impact-controls">
                <select
                  v-model="entityCodegenLang"
                  class="dc-input dc-input--sm mono"
                  :aria-label="t('entCodegenLangLabel')"
                  @change="runActiveCodegen()"
                >
                  <option value="rust">rust</option>
                  <option value="typescript">typescript</option>
                  <option value="python">python</option>
                  <option value="go">go</option>
                  <option value="java">java</option>
                </select>
                <button type="button" class="dc-btn dc-btn--sm" :disabled="!entityCodegenCode" @click="copyActiveCodegen()">
                  <Icon name="copy" :size="12" />
                  <span>{{ t("entCodegenCopyBtn") }}</span>
                </button>
              </div>
            </div>
            <pre class="active-sql-preview mono">{{ entityCodegenCode }}</pre>
          </template>
        </div>

        <div v-if="toolsBarOpen && modeling && modelingOpen" class="mdl-drawer">
          <div class="mdl-section">
            <div class="mdl-section-title">{{ t("mdlFindingsTitle") }}</div>
            <div v-if="!modeling.findings.length" class="section-note">{{ t("mdlNoFindings") }}</div>
            <ul v-else class="mdl-findings-list">
              <li v-for="(f, idx) in modeling.findings" :key="`mf-${idx}`" class="mdl-finding-item">
                <span class="mdl-sev-pill" :class="`sev-${f.severity}`">{{ f.rule_code }}</span>
                <span v-if="f.column" class="mono">{{ f.column }}</span>
                <span>{{ f.message }}</span>
                <span v-if="f.suggestion" class="section-note">{{ f.suggestion }}</span>
              </li>
            </ul>
          </div>

          <div class="mdl-section">
            <div class="mdl-section-title">{{ t("mdlRelationsTitle") }}</div>
            <div v-if="!modeling.confirmed_relations.length && !modeling.inferred_relations.length" class="section-note">
              {{ t("mdlNoRelations") }}
            </div>
            <div v-else class="mdl-rel-list">
              <div
                v-for="(rel, idx) in [...modeling.confirmed_relations, ...modeling.inferred_relations]"
                :key="`rel-${idx}`"
                class="mdl-rel-row"
              >
                <div class="mdl-rel-info mono">
                  <span>{{ rel.from_table }}.{{ rel.from_column }}</span>
                  <span class="section-note">→</span>
                  <span>{{ rel.to_table }}.{{ rel.to_column }}</span>
                  <span class="mdl-rel-status" :class="`is-${String(rel.status ?? 'inferred')}`">
                    {{
                      rel.status === "confirmed"
                        ? t("mdlStatusConfirmed")
                        : rel.status === "rejected"
                          ? t("mdlStatusRejected")
                          : t("mdlStatusInferred")
                    }}
                  </span>
                  <span v-if="typeof rel.confidence === 'number'" class="section-note tabular">
                    {{ t("mdlConfidence", Math.round(rel.confidence * 100)) }}
                  </span>
                </div>
                <div class="mdl-rel-actions">
                  <button
                    type="button"
                    class="dc-btn dc-btn--sm"
                    :disabled="modelingBusyKey === `${rel.from_table}.${rel.from_column}->${rel.to_table}.${rel.to_column}` || rel.status === 'confirmed'"
                    @click="handleConfirmRelation(rel, 'confirmed')"
                  >
                    {{ t("mdlConfirmBtn") }}
                  </button>
                  <button
                    type="button"
                    class="dc-btn dc-btn--sm dc-btn--ghost"
                    :disabled="modelingBusyKey === `${rel.from_table}.${rel.from_column}->${rel.to_table}.${rel.to_column}` || rel.status === 'rejected'"
                    @click="handleConfirmRelation(rel, 'rejected')"
                  >
                    {{ t("mdlRejectBtn") }}
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </header>

      <TableProbeCard
        :open="probeOpen"
        :loading="probeLoading"
        :error="probeError"
        :plan="probePlan"
        :copied="probeCopied"
        :can-run="canRunProbe"
        :has-connection="Boolean(activeConnection?.id)"
        :run-loading="probeRunLoading"
        :run-error="probeRunError"
        :report="probeReport"
        @close="probeOpen = false"
        @run="runQualityProbe()"
        @copy="copyProbeSql()"
      />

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

      <TableLineageSection
        :full-table-name="fullTableName"
        :lineage-enabled="lineageEnabled"
        :ego-lineage-loading="egoLineageLoading"
        :ego-lineage-error="egoLineageError"
        :upstream-tables="directUpstreamTables"
        :downstream-tables="directDownstreamTables"
        :downstream-views="detail?.downstream_views ?? []"
        :downstream-sql="detail?.downstream_sql ?? []"
        @open-lineage="openLineageForTable"
        @open-table="openTable"
      />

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
        <div v-if="missingColCount > 0" class="table-missing-actions">
          <button type="button" class="dc-btn dc-btn--sm" @click="jumpNextMissing()">
            <span>{{ t("tableNextMissingBtn", missingColCount) }}</span>
          </button>
          <button type="button" class="dc-btn dc-btn--sm" :disabled="tableAiDrafting" @click="draftTableMissing()">
            <Icon name="sparkles" :size="12" />
            <span>{{ tableAiDrafting ? t("tableAiDraftingBtn") : t("tableAiDraftMissingBtn") }}</span>
          </button>
        </div>
        <div class="table-col-toolbar-row">
          <div class="gov-meta-chips">
            <button
              type="button"
              class="dc-btn dc-btn--sm"
              :class="{ 'dc-btn--primary': typeFamilyFilter === 'all' }"
              @click="typeFamilyFilter = 'all'"
            >{{ t("tableTypeAll") }}</button>
            <button
              type="button"
              class="dc-btn dc-btn--sm"
              :class="{ 'dc-btn--primary': typeFamilyFilter === 'number' }"
              @click="typeFamilyFilter = 'number'"
            >{{ t("tableTypeNumber") }} ({{ typeFamilyCounts.number }})</button>
            <button
              type="button"
              class="dc-btn dc-btn--sm"
              :class="{ 'dc-btn--primary': typeFamilyFilter === 'text' }"
              @click="typeFamilyFilter = 'text'"
            >{{ t("tableTypeText") }} ({{ typeFamilyCounts.text }})</button>
            <button
              type="button"
              class="dc-btn dc-btn--sm"
              :class="{ 'dc-btn--primary': typeFamilyFilter === 'datetime' }"
              @click="typeFamilyFilter = 'datetime'"
            >{{ t("tableTypeDatetime") }} ({{ typeFamilyCounts.datetime }})</button>
            <button
              type="button"
              class="dc-btn dc-btn--sm"
              :class="{ 'dc-btn--primary': typeFamilyFilter === 'other' }"
              @click="typeFamilyFilter = 'other'"
            >{{ t("tableTypeOther") }} ({{ typeFamilyCounts.other }})</button>
          </div>
          <div class="dc-search table-col-search">
            <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
            <input
              v-model="colQueryInput"
              class="dc-input dc-input--sm"
              type="text"
              :placeholder="t('tableColSearchPlaceholder')"
              :aria-label="t('tableColSearchPlaceholder')"
            />
          </div>
        </div>
      </div>

      <div ref="colTableScrollRef" class="table-wrap col-virt-scroll" @scroll="onColTableScroll">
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
            <tr v-if="colTableTopPad > 0" aria-hidden="true">
              <td colspan="4" :style="{ height: `${colTableTopPad}px`, padding: 0, border: 0 }"></td>
            </tr>
            <tr
              v-for="{ item: row, index: rowIdx } in visibleColumns"
              :key="row.name"
              :data-col-name="row.name"
              class="clickable-row"
              :class="{ 'is-focused': highlightColumn === row.name, 'is-selected': drawer?.name === row.name }"
              tabindex="0"
              @click="openDrawer(row)"
              @keydown.enter.prevent="startInlineEdit(row, rowIdx)"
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
                    <span
                      v-if="isMissingColumn(row)"
                      class="col-lint-dot is-warn"
                      :title="t('tableLintMissingComment')"
                    ></span>
                    <span
                      v-if="!isSnakeCaseName(row.name)"
                      class="col-lint-dot is-naming"
                      :title="t('tableLintNonSnake')"
                    ></span>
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
              <td @dblclick.stop="startInlineEdit(row, rowIdx)">
                <div class="meaning-cell">
                  <div v-if="inlineEditCol === row.name" class="inline-note-editor" @click.stop>
                    <input
                      v-model="inlineEditDraft"
                      data-inline-note-input="true"
                      type="text"
                      class="dc-input dc-input--sm inline-note-input"
                      :placeholder="t('businessPlaceholder')"
                      :disabled="inlineEditSaving"
                      @click.stop
                      @keydown.stop
                      @keydown.enter.prevent="commitInlineEdit(row, 1)"
                      @keydown.tab.exact.prevent="commitInlineEdit(row, 1)"
                      @keydown.shift.tab.prevent="commitInlineEdit(row, -1)"
                      @keydown.esc.prevent="cancelInlineEdit(row.name)"
                      @blur="onInlineBlur(row)"
                    />
                    <span v-if="inlineEditSaving" class="inline-note-status">{{ t("businessSavingLabel") }}</span>
                  </div>
                  <div v-else class="meaning-top inline-note-row">
                    <span class="meaning-text" :class="{ missing: !businessOf(row) }">
                      {{ businessOf(row) || "—" }}
                    </span>
                    <span v-if="inlineSavedCol === row.name" class="inline-note-saved">
                      <Icon name="check" :size="11" />
                    </span>
                    <button
                      type="button"
                      class="col-copy-btn inline-note-edit-btn"
                      :title="t('businessEditHint')"
                      :aria-label="`${t('businessEditHint')} ${row.name}`"
                      @click.stop="startInlineEdit(row, rowIdx)"
                    >
                      <Icon name="pencil" :size="11" />
                    </button>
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
            <tr v-if="colTableBottomPad > 0" aria-hidden="true">
              <td colspan="4" :style="{ height: `${colTableBottomPad}px`, padding: 0, border: 0 }"></td>
            </tr>
            <tr v-if="!filteredColumns.length && columns.length">
              <td colspan="4" class="table-col-empty-cell">
                <span>{{ t("tableColFilterEmpty") }}</span>
                <button
                  type="button"
                  class="dc-btn dc-btn--sm"
                  @click="fieldFilterMode = 'all'; typeFamilyFilter = 'all'; colQueryInput = ''; columnQuery = ''"
                >
                  {{ t("tableColFilterReset") }}
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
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
            {{ drawer.data_type }} · {{ drawer.nullable ? t("nullable") : t("nonNull") }}
          </div>
        </div>
        <div class="table-drawer-head-actions">
          <button
            type="button"
            class="dc-btn dc-btn--sm"
            :disabled="!canStepPrev"
            :aria-label="t('drawerPrevColHint')"
            :title="t('drawerPrevColHint')"
            @click="stepDrawer(-1)"
          >
            <span>← {{ t("drawerPrevCol") }}</span>
          </button>
          <span v-if="drawerIndex >= 0" class="drawer-step-counter mono tabular">
            {{ drawerIndex + 1 }} / {{ filteredColumns.length }}
          </span>
          <button
            type="button"
            class="dc-btn dc-btn--sm"
            :disabled="!canStepNext"
            :aria-label="t('drawerNextColHint')"
            :title="t('drawerNextColHint')"
            @click="stepDrawer(1)"
          >
            <span>{{ t("drawerNextCol") }} →</span>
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
            @keydown.ctrl.enter.prevent="businessDirty && !businessSaving && saveBusinessNote()"
            @keydown.meta.enter.prevent="businessDirty && !businessSaving && saveBusinessNote()"
          />
          <div class="business-note-actions">
            <p class="section-note">{{ t("businessEditHint") }}</p>
            <button
              type="button"
              class="dc-btn dc-btn--sm dc-btn--primary"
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

  <TableDiagramModals
    :table="table"
    :columns="columns"
    :all-tables="overview?.tables ?? []"
    :project-root="projectRoot"
    :dialect-key="activeConnection?.type_key ?? ''"
    :direct-upstream-tables="directUpstreamTables"
    :direct-downstream-tables="directDownstreamTables"
    v-model:ddl-open="ddlOpen"
    v-model:compare-open="compareOpen"
    v-model:er-open="erOpen"
    @open-table="openTable"
  />
  </div>
</template>

<style scoped>
.mdl-role-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  border: 1px solid var(--dc-info-line);
  background: var(--dc-info-soft);
  color: var(--dc-info-ink);
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
  white-space: nowrap;
}

.mdl-role-badge.role-fact_txn,
.mdl-role-badge.role-fact_snapshot {
  border-color: var(--dc-accent-line);
  background: var(--dc-accent-soft);
  color: var(--dc-accent-ink);
}

.mdl-role-badge.role-dim_scd2,
.mdl-role-badge.role-bridge {
  border-color: var(--dc-warn-line);
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
}

.mdl-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding-top: 6px;
}

.mdl-bar-left,
.mdl-bar-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.mdl-count-chip {
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11px;
  background: var(--dc-inset);
  color: var(--dc-text-2);
}

.mdl-count-chip.is-warn {
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
}

.mdl-drawer {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid var(--dc-line);
  border-radius: 10px;
  background: var(--dc-surface);
}

.mdl-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.mdl-section-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--dc-text);
}

.mdl-findings-list {
  margin: 0;
  padding: 0;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.mdl-finding-item {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--dc-text);
}

.mdl-sev-pill {
  padding: 1px 6px;
  border-radius: 4px;
  font-size: 11px;
  font-weight: 600;
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
}

.mdl-sev-pill.sev-error {
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
}

.mdl-rel-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.mdl-rel-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 8px;
  border: 1px solid var(--dc-line-subtle);
  border-radius: 8px;
  background: var(--dc-inset);
}

.mdl-rel-info,
.mdl-rel-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  font-size: 12px;
}

.mdl-rel-status {
  padding: 1px 6px;
  border-radius: 999px;
  font-size: 11px;
  background: var(--dc-info-soft);
  color: var(--dc-info-ink);
}

.mdl-rel-status.is-confirmed {
  background: var(--dc-ok-soft);
  color: var(--dc-ok-ink);
}

.mdl-rel-status.is-rejected {
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
}

.active-panel-head,
.active-impact-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.active-sql-preview {
  margin: 0;
  padding: 10px 12px;
  max-height: 220px;
  overflow: auto;
  border: 1px solid var(--dc-line-subtle);
  border-radius: 8px;
  background: var(--dc-inset);
  font-size: 12px;
  line-height: 1.5;
  white-space: pre;
}

.active-impact-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.table-note-row,
.table-note-edit-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-top: 4px;
}

.table-note-badge {
  display: inline-flex;
  align-items: center;
  padding: 1px 7px;
  border-radius: 999px;
  border: 1px solid var(--dc-line);
  background: var(--dc-inset);
  color: var(--dc-text-2);
  font-size: 11px;
  font-weight: 500;
}

.table-note-text {
  font-size: 12.5px;
  color: var(--dc-text-2);
  overflow-wrap: anywhere;
}

.table-note-input {
  flex: 1 1 260px;
  max-width: 520px;
}

.table-note-gov-row {
  align-items: flex-end;
  gap: 8px;
}

.table-note-gov-field {
  flex: 1 1 260px;
}

.drawer-step-counter {
  font-size: 11.5px;
  color: var(--dc-text-3);
  padding: 0 2px;
  white-space: nowrap;
}

.col-virt-scroll {
  max-height: calc(100vh - 280px);
  min-height: 320px;
  overflow: auto;
}

.inline-note-editor {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
}

.inline-note-input {
  flex: 1 1 auto;
  min-width: 160px;
  height: 26px;
  font-size: 12px;
}

.inline-note-status {
  font-size: 11px;
  color: var(--dc-text-3);
  white-space: nowrap;
}

.inline-note-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.inline-note-saved {
  display: inline-flex;
  align-items: center;
  color: var(--dc-ok);
  flex-shrink: 0;
}

.inline-note-edit-btn {
  opacity: 0;
  transition: opacity 0.12s ease;
  flex-shrink: 0;
}

tr.clickable-row:hover .inline-note-edit-btn,
tr.clickable-row:focus-within .inline-note-edit-btn,
.inline-note-edit-btn:focus-visible {
  opacity: 1;
}
</style>
