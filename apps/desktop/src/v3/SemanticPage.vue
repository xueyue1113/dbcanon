<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import { formatStamp } from "./time";
import {
  openPath,
  semanticAudit,
  semanticAuditCancel,
  semanticAuditProgress,
  semanticChecklistText,
  semanticFields,
  semanticReopen,
  semanticReopenBatch,
  semanticReport,
  semanticResolve,
  semanticResolveBatch,
  type ConnectionForm,
  type SemanticAuditProgress,
  type SemanticAuditResult,
  type SemanticAuditView,
  type SemanticCheckRow,
  type SemanticCheckReport,
  type SemanticFieldPreview,
  type SemanticFieldRef,
  type SemanticFieldStats,
} from "../api";
import type { CatalogTable } from "./api";
import {
  activeConnection,
  loadOverview,
  loadProjectStatus,
  openTable,
  overview,
  overviewLoading,
  prefs,
  projectRoot,
  projectStatus,
  runScan,
  savePrefs,
  state,
  t,
  toast,
} from "./state";
import { handleHorizontalResizeKey, startHorizontalResize } from "./resize";

type ScopeMode = "all" | "pick";
type ResultFilter = "all" | "mismatch" | "partial" | "ok" | "info" | "other";

const SAMPLE_OPTIONS = [200, 500, 1000, 2000, 5000, 10000];
const FULL_TABLE_SAMPLE = 0;
const CONCURRENCY_OPTIONS = [1, 2, 4];
const TIMEOUT_OPTIONS = [10, 30, 60, 120];
const BATCH_OPTIONS = [20, 40, 60];
const PAUSE_OPTIONS = [0, 100, 300];
const RESULT_FILTERS: ResultFilter[] = ["all", "mismatch", "partial", "ok", "info", "other"];
const ALL_TABLES_CAP = 30;
const MAX_SELECTED_TABLES = 200;
const PAGE_SIZE = 50;

const sampleRows = ref(200);
const concurrency = ref(1);
const timeoutSeconds = ref(30);
const batchColumns = ref(60);
const pauseMs = ref(0);
const scopeMode = ref<ScopeMode>("all");
const selected = ref<Record<string, boolean>>({});
const expandedPrefixes = ref<Record<string, boolean>>({});
const tableQuery = ref("");
const allFields = ref<SemanticFieldPreview[]>([]);
const fieldsLoading = ref(false);
const fieldsError = ref("");
const excludedFields = ref<Record<string, boolean>>({});
const touchedFields = ref<Record<string, boolean>>({});
const expandedFieldTables = ref<Record<string, boolean>>({});
const fieldQuery = ref("");
const fieldTypeFilter = ref("all");
const fieldRuleFilter = ref("all");
const busy = computed(() => state.busy !== "");
const auditing = computed(() => state.busy === "semantic");
const auditProgress = ref<SemanticAuditProgress | null>(null);
const progressEl = ref<HTMLElement | null>(null);
const canceling = ref(false);
const error = ref("");
const result = ref<SemanticAuditResult | null>(null);
const filter = ref<ResultFilter>("all");
const visibleCount = ref(PAGE_SIZE);

const tables = computed<CatalogTable[]>(() =>
  (overview.value?.tables ?? []).filter((item) => item.kind === "table"),
);

const snapshotStamp = computed(() => projectStatus.value?.scanned_at ?? null);
const snapshotTime = computed(() => formatStamp(snapshotStamp.value, state.lang));
const snapshotStale = computed(() => {
  const stamp = snapshotStamp.value;
  if (!stamp) return true;
  const time = new Date(stamp).getTime();
  if (Number.isNaN(time)) return true;
  return Date.now() - time > 24 * 60 * 60 * 1000;
});
const rescanning = ref(false);
const SEMANTIC_MIN = 320;
const SEMANTIC_MAX_LIMIT = 760;
const SEMANTIC_DEFAULT = 440;
const semanticLeft = ref(prefs.semanticLeft);

watch(
  () => prefs.semanticLeft,
  (value) => {
    semanticLeft.value = value;
  },
);

function semanticMax(): number {
  return Math.max(SEMANTIC_MIN, Math.min(SEMANTIC_MAX_LIMIT, Math.round(window.innerWidth * 0.55)));
}

function beginSemanticResize(event: PointerEvent): void {
  startHorizontalResize(event, {
    start: semanticLeft.value,
    min: SEMANTIC_MIN,
    max: semanticMax(),
    onMove: (value) => {
      semanticLeft.value = value;
    },
    onEnd: (value) => {
      semanticLeft.value = value;
      savePrefs({ semanticLeft: value });
    },
  });
}

function keySemanticResize(event: KeyboardEvent): void {
  handleHorizontalResizeKey(event, {
    value: semanticLeft.value,
    min: SEMANTIC_MIN,
    max: semanticMax(),
    reset: SEMANTIC_DEFAULT,
    onMove: (value) => {
      semanticLeft.value = value;
    },
    onCommit: (value) => {
      semanticLeft.value = value;
      savePrefs({ semanticLeft: value });
    },
  });
}

function resetSemanticResize(): void {
  semanticLeft.value = SEMANTIC_DEFAULT;
  savePrefs({ semanticLeft: SEMANTIC_DEFAULT });
}

async function rescanFromSemantic(): Promise<void> {
  if (busy.value || rescanning.value || !activeConnection.value) return;
  rescanning.value = true;
  error.value = "";
  try {
    await runScan();
    await loadProjectStatus();
    await loadFields();
  } catch (reason) {
    error.value = String(reason);
  } finally {
    rescanning.value = false;
  }
}

const tableTokens = computed(() =>
  tableQuery.value
    .split(/[,，;；\n]+/)
    .map((token) => token.trim().toLowerCase())
    .filter(Boolean),
);

const matchedTables = computed(() => {
  const tokens = tableTokens.value;
  if (!tokens.length) return tables.value;
  const chosen = new Set<string>();
  for (const token of tokens) {
    const exact = tables.value.filter((table) => table.name.toLowerCase() === token);
    if (exact.length) {
      for (const table of exact) chosen.add(table.name);
      continue;
    }
    const prefix = tables.value.filter((table) => {
      const name = table.name.toLowerCase();
      const groupPrefix = (table.prefix || "").toLowerCase();
      return name.startsWith(token) || (groupPrefix !== "" && groupPrefix === token);
    });
    if (prefix.length) {
      for (const table of prefix) chosen.add(table.name);
      continue;
    }
    for (const table of tables.value) {
      if (`${table.name} ${table.prefix}`.toLowerCase().includes(token)) chosen.add(table.name);
    }
  }
  return tables.value.filter((table) => chosen.has(table.name));
});

const groups = computed(() => {
  const map = new Map<string, CatalogTable[]>();
  for (const table of matchedTables.value) {
    const key = table.prefix || "";
    const list = map.get(key) ?? [];
    list.push(table);
    map.set(key, list);
  }
  return [...map.entries()]
    .map(([prefix, items]) => ({
      key: prefix || "__other__",
      label: prefix || t("semanticPrefixOther"),
      items,
    }))
    .sort((left, right) => right.items.length - left.items.length || left.label.localeCompare(right.label));
});

const selectedNames = computed(() => {
  const known = new Set(tables.value.map((table) => table.name));
  return Object.keys(selected.value)
    .filter((name) => selected.value[name] && known.has(name))
    .sort();
});
const selectedCount = computed(() => selectedNames.value.length);

const fieldsByTable = computed(() => {
  const map = new Map<string, SemanticFieldPreview[]>();
  for (const field of allFields.value) {
    const list = map.get(field.table) ?? [];
    list.push(field);
    map.set(field.table, list);
  }
  return map;
});

function fieldKey(table: string, column: string): string {
  return `${table}.${column}`;
}

function isFieldExcluded(table: string, column: string): boolean {
  return excludedFields.value[fieldKey(table, column)] === true;
}

function fieldSkipReason(field: SemanticFieldPreview): string {
  return field.skip_reason ? t(`semanticSkip_${field.skip_reason}`) : "";
}

function applyDefaultSkips(): void {
  for (const field of allFields.value) {
    if (!field.skip_reason) continue;
    const key = fieldKey(field.table, field.column);
    if (touchedFields.value[key]) continue;
    excludedFields.value[key] = true;
  }
}

const selectedFieldTotal = computed(() =>
  selectedNames.value.reduce(
    (sum, name) => sum + (fieldsByTable.value.get(name)?.length ?? 0),
    0,
  ),
);

const activeFieldKeys = computed<SemanticFieldRef[]>(() => {
  const list: SemanticFieldRef[] = [];
  for (const name of selectedNames.value) {
    for (const field of fieldsByTable.value.get(name) ?? []) {
      if (excludedFields.value[fieldKey(field.table, field.column)]) continue;
      list.push({ table: field.table, column: field.column });
    }
  }
  return list;
});
const activeFieldCount = computed(() => activeFieldKeys.value.length);
const defaultSkippedCount = computed(() => {
  let count = 0;
  for (const field of selectedFieldsAll.value) {
    if (field.skip_reason && isFieldExcluded(field.table, field.column)) count += 1;
  }
  return count;
});
const selectedFieldsKnown = computed(() => selectedFieldTotal.value > 0);

const activeTableCount = computed(() => {
  let count = 0;
  for (const name of selectedNames.value) {
    const fields = fieldsByTable.value.get(name) ?? [];
    if (fields.some((field) => !isFieldExcluded(field.table, field.column))) count += 1;
  }
  return count;
});

const queriesEstimate = computed(() => {
  if (scopeMode.value === "all") return Math.min(ALL_TABLES_CAP, tables.value.length);
  if (!selectedFieldsKnown.value) return selectedCount.value;
  let queries = 0;
  for (const name of selectedNames.value) {
    const fields = fieldsByTable.value.get(name) ?? [];
    const active = fields.filter((field) => !isFieldExcluded(field.table, field.column)).length;
    if (active <= 0) continue;
    queries +=
      sampleRows.value === FULL_TABLE_SAMPLE
        ? active
        : Math.ceil(active / batchColumns.value) * 4;
  }
  return queries;
});

const connectionKey = computed(
  () => `${activeConnection.value?.id ?? ""}|${activeConnection.value?.project_root ?? ""}`,
);

interface SemanticScopeState {
  scopeMode: ScopeMode;
  sampleRows: number;
  concurrency: number;
  timeoutSeconds: number;
  batchColumns: number;
  pauseMs: number;
  selectedTables: string[];
  excludedFields: Record<string, boolean>;
  touchedFields: Record<string, boolean>;
  fieldTypeFilter: string;
  fieldRuleFilter: string;
  fieldQuery: string;
}

const SCOPE_KEY = "dbcanon.v3.semanticScope";
let restoringScope = false;
let pendingScopeRestore = false;

function scopeStorageKey(): string {
  return `${SCOPE_KEY}.${activeConnection.value?.id ?? ""}`;
}

function saveScope(): void {
  if (restoringScope || !activeConnection.value) return;
  const snapshot: SemanticScopeState = {
    scopeMode: scopeMode.value,
    sampleRows: sampleRows.value,
    concurrency: concurrency.value,
    timeoutSeconds: timeoutSeconds.value,
    batchColumns: batchColumns.value,
    pauseMs: pauseMs.value,
    selectedTables: selectedNames.value,
    excludedFields: { ...excludedFields.value },
    touchedFields: { ...touchedFields.value },
    fieldTypeFilter: fieldTypeFilter.value,
    fieldRuleFilter: fieldRuleFilter.value,
    fieldQuery: fieldQuery.value,
  };
  try {
    localStorage.setItem(scopeStorageKey(), JSON.stringify(snapshot));
  } catch {
    undefined;
  }
}

function restoreScope(): void {
  const connection = activeConnection.value;
  if (!connection) return;
  restoringScope = true;
  try {
    const raw = localStorage.getItem(scopeStorageKey());
    if (raw) {
      const saved = JSON.parse(raw) as Partial<SemanticScopeState>;
      if (saved.scopeMode === "all" || saved.scopeMode === "pick") {
        scopeMode.value = saved.scopeMode;
      }
      if (
        typeof saved.sampleRows === "number" &&
        (saved.sampleRows === FULL_TABLE_SAMPLE || SAMPLE_OPTIONS.includes(saved.sampleRows))
      ) {
        sampleRows.value = saved.sampleRows;
      }
      if (
        typeof saved.concurrency === "number" &&
        CONCURRENCY_OPTIONS.includes(saved.concurrency)
      ) {
        concurrency.value = saved.concurrency;
      }
      if (
        typeof saved.timeoutSeconds === "number" &&
        TIMEOUT_OPTIONS.includes(saved.timeoutSeconds)
      ) {
        timeoutSeconds.value = saved.timeoutSeconds;
      }
      if (typeof saved.batchColumns === "number" && BATCH_OPTIONS.includes(saved.batchColumns)) {
        batchColumns.value = saved.batchColumns;
      }
      if (typeof saved.pauseMs === "number" && PAUSE_OPTIONS.includes(saved.pauseMs)) {
        pauseMs.value = saved.pauseMs;
      }
      const known = new Set(tables.value.map((table) => table.name));
      selected.value = {};
      for (const name of saved.selectedTables ?? []) {
        if (known.has(name)) selected.value[name] = true;
      }
      excludedFields.value = saved.excludedFields ?? {};
      touchedFields.value = saved.touchedFields ?? {};
      fieldTypeFilter.value = saved.fieldTypeFilter ?? "all";
      fieldRuleFilter.value = saved.fieldRuleFilter ?? "all";
      fieldQuery.value = saved.fieldQuery ?? "";
    }
  } catch {
    undefined;
  } finally {
    restoringScope = false;
  }
}

function isSelected(name: string): boolean {
  return selected.value[name] === true;
}

function setTables(names: string[], value: boolean): void {
  let hitLimit = false;
  for (const name of names) {
    if (!value) {
      delete selected.value[name];
      for (const field of fieldsByTable.value.get(name) ?? []) {
        const key = fieldKey(field.table, field.column);
        delete excludedFields.value[key];
        delete touchedFields.value[key];
      }
      continue;
    }
    if (selected.value[name]) continue;
    if (selectedCount.value >= MAX_SELECTED_TABLES) {
      hitLimit = true;
      break;
    }
    selected.value[name] = true;
  }
  if (hitLimit) toast(t("semanticTableLimit", MAX_SELECTED_TABLES));
  if (value) applyDefaultSkips();
}

function toggleTable(name: string): void {
  if (isSelected(name)) setTables([name], false);
  else setTables([name], true);
}

function groupState(items: CatalogTable[]): "all" | "some" | "none" {
  const count = items.filter((item) => isSelected(item.name)).length;
  if (count === 0) return "none";
  return count === items.length ? "all" : "some";
}

function toggleGroup(items: CatalogTable[]): void {
  const all = groupState(items) === "all";
  setTables(
    items.map((item) => item.name),
    !all,
  );
}

function selectedInGroup(items: CatalogTable[]): number {
  return items.filter((item) => isSelected(item.name)).length;
}

const searchingTables = computed(() => tableQuery.value.trim().length > 0);
const allGroupsOpen = computed(
  () =>
    groups.value.length > 0 &&
    groups.value.every((group) => expandedPrefixes.value[group.key] === true),
);

function isGroupOpen(key: string): boolean {
  return searchingTables.value || expandedPrefixes.value[key] === true;
}

function toggleGroupOpen(key: string): void {
  expandedPrefixes.value[key] = !expandedPrefixes.value[key];
}

function toggleAllGroups(): void {
  const next = !allGroupsOpen.value;
  const map: Record<string, boolean> = {};
  for (const group of groups.value) map[group.key] = next;
  expandedPrefixes.value = map;
}

function selectShown(): void {
  if (busy.value || !matchedTables.value.length) return;
  const wanted = matchedTables.value.map((item) => item.name);
  const keep = new Set(wanted);
  for (const name of selectedNames.value) {
    if (keep.has(name)) continue;
    for (const field of fieldsByTable.value.get(name) ?? []) {
      const key = fieldKey(field.table, field.column);
      delete excludedFields.value[key];
      delete touchedFields.value[key];
    }
  }
  selected.value = {};
  setTables(wanted, true);
}

function clearAll(): void {
  selected.value = {};
  excludedFields.value = {};
  touchedFields.value = {};
}

const searchingFields = computed(() => fieldQuery.value.trim().length > 0);
const fieldFiltersActive = computed(
  () =>
    searchingFields.value ||
    fieldTypeFilter.value !== "all" ||
    fieldRuleFilter.value !== "all",
);

function baseDataType(type: string): string {
  return (type || "")
    .trim()
    .toLowerCase()
    .replace(/\(.*$/, "")
    .replace(/<.*$/, "");
}

const selectedFieldsAll = computed<SemanticFieldPreview[]>(() => {
  const list: SemanticFieldPreview[] = [];
  for (const name of selectedNames.value) {
    list.push(...(fieldsByTable.value.get(name) ?? []));
  }
  return list;
});

const fieldTypeOptions = computed(() => {
  const counts = new Map<string, number>();
  for (const field of selectedFieldsAll.value) {
    const key = baseDataType(field.data_type) || "unknown";
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return [...counts.entries()]
    .sort((left, right) => right[1] - left[1] || left[0].localeCompare(right[0]))
    .map(([key, count]) => ({ key, count }));
});

const fieldRuleOptions = computed(() => {
  const rules: string[] = [];
  for (const field of selectedFieldsAll.value) {
    for (const rule of field.rules) {
      if (!rules.includes(rule)) rules.push(rule);
    }
  }
  return rules;
});

function ruleLabel(rule: string): string {
  return ruleLabels([rule]);
}

function visibleFields(fields: SemanticFieldPreview[]): SemanticFieldPreview[] {
  const query = fieldQuery.value.trim().toLowerCase();
  const typeFilter = fieldTypeFilter.value;
  const ruleFilter = fieldRuleFilter.value;
  return fields.filter((field) => {
    if (typeFilter !== "all" && (baseDataType(field.data_type) || "unknown") !== typeFilter) {
      return false;
    }
    if (ruleFilter === "any" && field.rules.length === 0) return false;
    if (ruleFilter === "none" && field.rules.length > 0) return false;
    if (
      ruleFilter !== "all" &&
      ruleFilter !== "any" &&
      ruleFilter !== "none" &&
      !field.rules.includes(ruleFilter)
    ) {
      return false;
    }
    if (!query) return true;
    return `${field.column} ${field.comment} ${field.table} ${field.data_type}`
      .toLowerCase()
      .includes(query);
  });
}

const fieldGroups = computed(() =>
  selectedNames.value
    .map((name) => {
      const all = fieldsByTable.value.get(name) ?? [];
      return { name, all, fields: visibleFields(all) };
    })
    .filter((group) => group.all.length > 0 && group.fields.length > 0),
);

const allFieldTablesOpen = computed(
  () =>
    fieldGroups.value.length > 0 &&
    fieldGroups.value.every((group) => expandedFieldTables.value[group.name] === true),
);

function isFieldTableOpen(name: string): boolean {
  return searchingFields.value || expandedFieldTables.value[name] === true;
}

function toggleFieldTableOpen(name: string): void {
  expandedFieldTables.value[name] = !expandedFieldTables.value[name];
}

function toggleAllFieldTables(): void {
  const next = !allFieldTablesOpen.value;
  const map: Record<string, boolean> = {};
  for (const group of fieldGroups.value) map[group.name] = next;
  expandedFieldTables.value = map;
}

function fieldGroupState(fields: SemanticFieldPreview[]): "all" | "some" | "none" {
  if (!fields.length) return "none";
  const active = fields.filter((field) => !isFieldExcluded(field.table, field.column)).length;
  if (active === 0) return "none";
  return active === fields.length ? "all" : "some";
}

function activeInGroup(fields: SemanticFieldPreview[]): number {
  return fields.filter((field) => !isFieldExcluded(field.table, field.column)).length;
}

function setFieldSelection(fields: SemanticFieldPreview[], active: boolean): void {
  for (const field of fields) {
    const key = fieldKey(field.table, field.column);
    touchedFields.value[key] = true;
    if (active) delete excludedFields.value[key];
    else excludedFields.value[key] = true;
  }
}

function toggleField(field: SemanticFieldPreview): void {
  if (busy.value) return;
  const key = fieldKey(field.table, field.column);
  touchedFields.value[key] = true;
  if (excludedFields.value[key]) delete excludedFields.value[key];
  else excludedFields.value[key] = true;
}

function toggleFieldGroup(fields: SemanticFieldPreview[]): void {
  if (busy.value) return;
  setFieldSelection(fields, fieldGroupState(fields) !== "all");
}

function selectAllFields(): void {
  for (const field of selectedFieldsAll.value) {
    touchedFields.value[fieldKey(field.table, field.column)] = true;
  }
  excludedFields.value = {};
}

function clearFields(): void {
  for (const name of selectedNames.value) {
    setFieldSelection(fieldsByTable.value.get(name) ?? [], false);
  }
}

const filteredFieldList = computed(() => fieldGroups.value.flatMap((group) => group.fields));

function selectFilteredFields(): void {
  if (busy.value) return;
  setFieldSelection(filteredFieldList.value, true);
}

function selectRuleFields(): void {
  for (const name of selectedNames.value) {
    for (const field of fieldsByTable.value.get(name) ?? []) {
      const key = fieldKey(field.table, field.column);
      touchedFields.value[key] = true;
      if (field.rules.length > 0) delete excludedFields.value[key];
      else excludedFields.value[key] = true;
    }
  }
}

let fieldRequest = 0;

async function loadFields(): Promise<void> {
  const connection = activeConnection.value;
  if (!connection) {
    allFields.value = [];
    return;
  }
  const ticket = ++fieldRequest;
  fieldsLoading.value = true;
  fieldsError.value = "";
  try {
    const list = await semanticFields(connection.project_root, connection.id);
    if (ticket !== fieldRequest) return;
    allFields.value = Array.isArray(list) ? list : [];
    applyDefaultSkips();
  } catch (reason) {
    if (ticket !== fieldRequest) return;
    fieldsError.value = String(reason);
  } finally {
    if (ticket === fieldRequest) fieldsLoading.value = false;
  }
}

function ensureFields(): void {
  if (allFields.value.length || fieldsLoading.value || fieldsError.value) return;
  void loadFields();
}

function scanForm(): ConnectionForm | null {
  const connection = activeConnection.value;
  if (!connection) return null;
  return {
    project_root: connection.project_root,
    driver: connection.type_key,
    sqlite_path: connection.sqlite_path ?? "",
    host: connection.host ?? "",
    port: connection.port ?? "",
    database: connection.database ?? "",
    username: connection.username ?? "",
    sql_directory: connection.sql_directory ?? "",
    with_profile: false,
  };
}

async function run(): Promise<void> {
  if (busy.value) return;
  const connection = activeConnection.value;
  const form = scanForm();
  if (!connection || !form) {
    error.value = t("semanticNoConnection");
    return;
  }
  if (!tables.value.length) {
    error.value = t("semanticNoTables");
    return;
  }
  if (scopeMode.value === "pick" && selectedCount.value === 0) {
    error.value = t("semanticNoSelection");
    return;
  }
  if (scopeMode.value === "pick" && selectedFieldsKnown.value && activeFieldCount.value === 0) {
    error.value = t("semanticNoFields");
    return;
  }
  state.busy = "semantic";
  canceling.value = false;
  error.value = "";
  auditProgress.value = { phase: "prepare", current: 0, total: 0, percent: 1, detail: null };
  void nextTick(() => progressEl.value?.scrollIntoView({ block: "nearest" }));
  let polling = true;
  const poll = async (): Promise<void> => {
    try {
      const next = await semanticAuditProgress();
      if (polling && next) auditProgress.value = next;
    } catch {
      undefined;
    }
  };
  const timer = window.setInterval(() => void poll(), 120);
  try {
    const tuning = {
      sampleRows: sampleRows.value,
      concurrency: concurrency.value,
      timeoutSeconds: timeoutSeconds.value,
      batchColumns: batchColumns.value,
      pauseMs: pauseMs.value,
    };
    const options =
      scopeMode.value === "pick"
        ? {
            ...tuning,
            maxTables: selectedCount.value,
            tables: selectedNames.value,
            fields: selectedFieldsKnown.value ? activeFieldKeys.value : null,
          }
        : {
            ...tuning,
            maxTables: ALL_TABLES_CAP,
            tables: null,
          };
    const next = await semanticAudit(form, connection.id, options);
    result.value = next;
    filter.value = "all";
    visibleCount.value = PAGE_SIZE;
    saveScope();
    toast(t("semanticDoneToast", next.report.checked_fields));
    void loadOverview();
  } catch (reason) {
    const text = String(reason);
    error.value = text.includes("canceled") ? t("semanticCanceled") : text;
  } finally {
    polling = false;
    window.clearInterval(timer);
    auditProgress.value = null;
    canceling.value = false;
    if (state.busy === "semantic") state.busy = "";
  }
}

async function cancelAudit(): Promise<void> {
  if (!auditing.value || canceling.value) return;
  canceling.value = true;
  try {
    await semanticAuditCancel();
  } catch {
    canceling.value = false;
  }
}

function applyView(view: SemanticAuditView): void {
  if (!result.value) return;
  result.value = { ...result.value, report: view.report, changes: view.changes };
}

async function loadPersisted(): Promise<void> {
  const connection = activeConnection.value;
  if (!connection) return;
  try {
    const view = await semanticReport(connection.project_root);
    if (!view || result.value) return;
    result.value = {
      report: view.report,
      markdown: "",
      ai_prompt: "",
      directory: "",
      markdown_path: "",
      csv_path: "",
      changes: view.changes,
    };
    filter.value = "all";
    visibleCount.value = PAGE_SIZE;
    try {
      const text = await semanticChecklistText(connection.project_root);
      if (result.value && !result.value.markdown) {
        result.value = {
          ...result.value,
          markdown: text.markdown,
          ai_prompt: text.ai_prompt,
          directory: text.directory,
          markdown_path: text.markdown_path,
          csv_path: text.csv_path,
        };
      }
    } catch {
      undefined;
    }
  } catch {
    undefined;
  }
}

async function resolveRow(row: SemanticCheckRow, action: "confirmed" | "ignored"): Promise<void> {
  const connection = activeConnection.value;
  if (!connection || busy.value) return;
  try {
    const view = await semanticResolve({
      project_root: connection.project_root,
      table: row.table,
      column: row.column,
      action,
    });
    applyView(view);
    unselectRow(row);
  } catch (reason) {
    error.value = String(reason);
  }
}

async function reopenRow(row: SemanticCheckRow): Promise<void> {
  const connection = activeConnection.value;
  if (!connection || busy.value) return;
  try {
    const view = await semanticReopen({
      project_root: connection.project_root,
      table: row.table,
      column: row.column,
    });
    applyView(view);
    unselectRow(row);
  } catch (reason) {
    error.value = String(reason);
  }
}


const rows = computed<SemanticCheckRow[]>(() => result.value?.report.rows ?? []);
const estimateLabel = computed(() => {
  if (!queriesEstimate.value) return "";
  if (scopeMode.value === "pick" && selectedFieldsKnown.value) {
    return t(
      "semanticQueriesEstimateFields",
      queriesEstimate.value,
      activeTableCount.value,
      activeFieldCount.value,
    );
  }
  return t("semanticQueriesEstimate", queriesEstimate.value);
});
const ROW_FILTER_KEY = "dbcanon.v3.semanticRowFilters";
interface StoredRowFilters {
  query: string;
  sort: "default" | "table" | "field";
  table: string;
  resolved: "all" | "open" | "done";
}
function readRowFilters(): Partial<StoredRowFilters> {
  try {
    const raw = localStorage.getItem(ROW_FILTER_KEY);
    return raw ? (JSON.parse(raw) as Partial<StoredRowFilters>) : {};
  } catch {
    return {};
  }
}
const savedRowFilters = readRowFilters();
const rowQuery = ref(typeof savedRowFilters.query === "string" ? savedRowFilters.query : "");
const rowSort = ref<"default" | "table" | "field">(
  savedRowFilters.sort === "table" || savedRowFilters.sort === "field"
    ? savedRowFilters.sort
    : "default",
);
const rowTable = ref(typeof savedRowFilters.table === "string" ? savedRowFilters.table : "all");
const rowResolved = ref<"all" | "open" | "done">(
  savedRowFilters.resolved === "open" || savedRowFilters.resolved === "done"
    ? savedRowFilters.resolved
    : "all",
);
const rowTableOptions = computed(() =>
  [...new Set(rows.value.map((row) => row.table))].sort((left, right) => left.localeCompare(right)),
);
const rowFiltersActive = computed(
  () =>
    rowQuery.value.trim().length > 0 ||
    rowTable.value !== "all" ||
    rowResolved.value !== "all" ||
    filter.value !== "all",
);
const filteredRows = computed<SemanticCheckRow[]>(() => {
  let list = rows.value;
  if (filter.value === "other") {
    list = list.filter((row) => !["mismatch", "partial", "ok", "info"].includes(row.status));
  } else if (filter.value !== "all") {
    list = list.filter((row) => row.status === filter.value);
  }
  if (rowTable.value !== "all") {
    list = list.filter((row) => row.table === rowTable.value);
  }
  if (rowResolved.value === "open") {
    list = list.filter((row) => !row.resolved);
  } else if (rowResolved.value === "done") {
    list = list.filter((row) => Boolean(row.resolved));
  }
  const query = rowQuery.value.trim().toLowerCase();
  if (query) {
    list = list.filter((row) =>
      `${row.table}.${row.column} ${row.data_type} ${row.comment} ${observedText(row)} ${mappingText(row)} ${ruleLabels(row.rules ?? [])} ${(row.rule_issues ?? []).join(" ")} ${row.note ?? ""} ${statusLabel(row.status)}`
        .toLowerCase()
        .includes(query),
    );
  }
  if (rowSort.value === "table") {
    return [...list].sort((left, right) => left.table.localeCompare(right.table) || left.column.localeCompare(right.column));
  }
  if (rowSort.value === "field") {
    return [...list].sort((left, right) => left.column.localeCompare(right.column) || left.table.localeCompare(right.table));
  }
  return list;
});
watch([rowQuery, rowSort, rowTable, rowResolved], () => {
  visibleCount.value = PAGE_SIZE;
  try {
    localStorage.setItem(
      ROW_FILTER_KEY,
      JSON.stringify({
        query: rowQuery.value,
        sort: rowSort.value,
        table: rowTable.value,
        resolved: rowResolved.value,
      }),
    );
  } catch {
    undefined;
  }
});
watch(rowTableOptions, (options) => {
  if (rowTable.value !== "all" && !options.includes(rowTable.value)) rowTable.value = "all";
});

function resetRowFilters(): void {
  rowQuery.value = "";
  rowTable.value = "all";
  rowResolved.value = "all";
  filter.value = "all";
}
const pagedRows = computed(() => filteredRows.value.slice(0, visibleCount.value));
const batchBusy = ref(false);
const selectedMap = ref<Record<string, boolean>>({});

function rowKey(row: SemanticCheckRow): string {
  return `${row.table}.${row.column}`;
}

function isRowSelected(row: SemanticCheckRow): boolean {
  return selectedMap.value[rowKey(row)] === true;
}

function toggleRow(row: SemanticCheckRow): void {
  const key = rowKey(row);
  const next = { ...selectedMap.value };
  if (next[key]) delete next[key];
  else next[key] = true;
  selectedMap.value = next;
}

function unselectRow(row: SemanticCheckRow): void {
  const key = rowKey(row);
  if (!selectedMap.value[key]) return;
  const next = { ...selectedMap.value };
  delete next[key];
  selectedMap.value = next;
}

function clearSelection(): void {
  selectedMap.value = {};
}

const filteredMismatchRows = computed(() =>
  filteredRows.value.filter((row) => row.status === "mismatch"),
);
const selectedMismatchRows = computed(() =>
  rows.value.filter((row) => row.status === "mismatch" && isRowSelected(row)),
);
const selectedOpenRows = computed(() =>
  selectedMismatchRows.value.filter((row) => !row.resolved),
);
const selectedResolvedRows = computed(() =>
  selectedMismatchRows.value.filter((row) => Boolean(row.resolved)),
);
const selectedFilteredCount = computed(
  () => filteredMismatchRows.value.filter(isRowSelected).length,
);
const allFilteredSelected = computed(
  () =>
    filteredMismatchRows.value.length > 0 &&
    selectedFilteredCount.value === filteredMismatchRows.value.length,
);

function toggleAllFiltered(): void {
  const next = { ...selectedMap.value };
  if (allFilteredSelected.value) {
    for (const row of filteredMismatchRows.value) delete next[rowKey(row)];
  } else {
    for (const row of filteredMismatchRows.value) next[rowKey(row)] = true;
  }
  selectedMap.value = next;
}

function selectionItems(list: SemanticCheckRow[]): { table: string; column: string }[] {
  return list.map((row) => ({ table: row.table, column: row.column }));
}

async function resolveSelected(action: "confirmed" | "ignored"): Promise<void> {
  const connection = activeConnection.value;
  const list = selectedOpenRows.value;
  if (!connection || busy.value || batchBusy.value || !list.length) return;
  batchBusy.value = true;
  try {
    const view = await semanticResolveBatch({
      project_root: connection.project_root,
      items: selectionItems(list),
      action,
    });
    applyView(view);
    clearSelection();
    toast(
      t(
        action === "confirmed"
          ? "semanticBatchDoneConfirm"
          : "semanticBatchDoneIgnore",
        list.length,
      ),
    );
  } catch (reason) {
    error.value = String(reason);
  } finally {
    batchBusy.value = false;
  }
}

async function reopenSelected(): Promise<void> {
  const connection = activeConnection.value;
  const list = selectedResolvedRows.value;
  if (!connection || busy.value || batchBusy.value || !list.length) return;
  batchBusy.value = true;
  try {
    const view = await semanticReopenBatch({
      project_root: connection.project_root,
      items: selectionItems(list),
    });
    applyView(view);
    clearSelection();
    toast(t("semanticBatchDoneReopen", list.length));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    batchBusy.value = false;
  }
}

watch([filter, rowQuery, rowTable, rowResolved], () => {
  clearSelection();
});
watch(
  () => result.value?.report.generated_at,
  () => {
    clearSelection();
  },
);
const otherCount = computed(
  () =>
    rows.value.filter((row) => !["mismatch", "partial", "ok", "info"].includes(row.status)).length,
);
const infoCount = computed(() => rows.value.filter((row) => row.status === "info").length);
const partialCount = computed(
  () =>
    result.value?.report.partial_fields ?? rows.value.filter((row) => row.status === "partial").length,
);

function countFor(key: ResultFilter): number {
  if (key === "all") return rows.value.length;
  if (key === "mismatch") return result.value?.report.mismatch_fields ?? 0;
  if (key === "ok") return result.value?.report.ok_fields ?? 0;
  if (key === "info") return result.value?.report.info_fields ?? infoCount.value;
  if (key === "partial") return partialCount.value;
  return otherCount.value;
}

function filterLabel(key: ResultFilter): string {
  if (key === "all") return t("semanticFilterAll");
  if (key === "other") return t("semanticFilterOther");
  if (key === "mismatch") return t("semanticMismatch", countFor(key));
  if (key === "info") return t("semanticInfo", countFor(key));
  if (key === "partial") return t("semanticPartial", countFor(key));
  return t("semanticOk", countFor(key));
}

function loadMore(): void {
  visibleCount.value += PAGE_SIZE;
}

function mappingText(row: SemanticCheckRow): string {
  return row.declared.map((item) => `${item.value}=${item.label}`).join(" · ");
}

function observedText(row: SemanticCheckRow): string {
  if (!row.observed.length) return "—";
  return row.observed.map((item) => `${item.value} (${item.count})`).join(" · ");
}

function ruleLabels(rules: string[]): string {
  return rules
    .map((rule) => {
      const key = `semanticRule_${rule}`;
      const label = t(key);
      return label === key ? rule.replace(/_/g, " ") : label;
    })
    .join(" · ");
}

function statsText(stats?: SemanticFieldStats): string {
  if (!stats) return "";
  const parts = [
    t("semanticStatRows", stats.sampled),
    t("semanticStatNulls", stats.nulls),
  ];
  if (stats.empty > 0) parts.push(t("semanticStatEmpty", stats.empty));
  parts.push(t("semanticStatDistinct", stats.distinct));
  if (stats.min_length !== null && stats.max_length !== null) {
    parts.push(t("semanticStatLength", stats.min_length, stats.max_length));
  }
  if (stats.min_value !== null && stats.max_value !== null) {
    parts.push(t("semanticStatRange", stats.min_value, stats.max_value));
  }
  return parts.join(" · ");
}

function statusLabel(status: string): string {
  return t(`semanticStatus_${status}`);
}

function markClass(status: string): string {
  if (status === "mismatch" || status === "error") return "issue";
  if (status === "empty" || status === "partial") return "pending";
  if (status === "ok") return "confirmed";
  if (status === "info") return "source";
  return "missing";
}

async function ensureChecklistText(): Promise<{
  markdown: string;
  csv: string;
  ai_prompt: string;
} | null> {
  if (!result.value) return null;
  if (result.value.markdown && result.value.ai_prompt) {
    return { markdown: result.value.markdown, csv: "", ai_prompt: result.value.ai_prompt };
  }
  const root = projectRoot.value;
  if (!root) return null;
  try {
    const text = await semanticChecklistText(root);
    result.value = {
      ...result.value,
      markdown: text.markdown,
      ai_prompt: text.ai_prompt,
      directory: text.directory,
      markdown_path: text.markdown_path,
      csv_path: text.csv_path,
    };
    return { markdown: text.markdown, csv: text.csv, ai_prompt: text.ai_prompt };
  } catch (reason) {
    toast(String(reason));
    return null;
  }
}

async function copyList(): Promise<void> {
  if (!result.value) return;
  const text = await ensureChecklistText();
  if (!text) return;
  await copyText(text.markdown);
  toast(t("toastCopied"));
}

async function copyCsv(): Promise<void> {
  if (!result.value) return;
  const root = projectRoot.value;
  if (!root) return;
  try {
    const text = await semanticChecklistText(root);
    await copyText(text.csv);
    toast(t("toastCopied"));
  } catch (reason) {
    toast(String(reason));
  }
}

async function copyPrompt(): Promise<void> {
  if (!result.value) return;
  const text = await ensureChecklistText();
  if (!text) return;
  await copyText(text.ai_prompt);
  toast(t("toastCopied"));
}

async function copyRow(row: SemanticCheckRow): Promise<void> {
  const lines = [
    `${row.table}.${row.column} · ${statusLabel(row.status)} · ${t("semanticAiTitle")}`,
    `${t("semanticComment")}：${row.comment}`,
    `${t("semanticHintRulesLabel")}：${ruleLabels(row.rules ?? []) || "—"}`,
    `${t("semanticDeclared")}：${mappingText(row) || "—"}`,
    `${t("semanticObserved")}：${observedText(row)}`,
  ];
  await copyText(lines.join("\n"));
  toast(t("toastCopied"));
}

function openRowTable(row: SemanticCheckRow): void {
  void openTable(row.table);
}

async function openFolder(): Promise<void> {
  if (!result.value) return;
  try {
    await openPath(result.value.directory);
  } catch (reason) {
    error.value = String(reason);
  }
}

watch(filter, () => {
  visibleCount.value = PAGE_SIZE;
});

watch(scopeMode, (mode) => {
  if (mode === "pick") ensureFields();
});

watch([fieldTypeOptions, fieldRuleOptions], () => {
  if (
    fieldTypeFilter.value !== "all" &&
    !fieldTypeOptions.value.some((item) => item.key === fieldTypeFilter.value)
  ) {
    fieldTypeFilter.value = "all";
  }
  const rule = fieldRuleFilter.value;
  if (
    rule !== "all" &&
    rule !== "any" &&
    rule !== "none" &&
    !fieldRuleOptions.value.includes(rule)
  ) {
    fieldRuleFilter.value = "all";
  }
});

watch(overview, () => {
  if (pendingScopeRestore && tables.value.length) {
    restoreScope();
    pendingScopeRestore = false;
  }
});

watch(
  [
    scopeMode,
    sampleRows,
    concurrency,
    timeoutSeconds,
    batchColumns,
    pauseMs,
    selected,
    excludedFields,
    fieldTypeFilter,
    fieldRuleFilter,
    fieldQuery,
  ],
  () => {
    if (restoringScope) return;
    error.value = "";
    saveScope();
  },
  { deep: true },
);

watch(connectionKey, () => {
  result.value = null;
  error.value = "";
  selected.value = {};
  expandedPrefixes.value = {};
  tableQuery.value = "";
  allFields.value = [];
  excludedFields.value = {};
  touchedFields.value = {};
  expandedFieldTables.value = {};
  fieldQuery.value = "";
  fieldTypeFilter.value = "all";
  fieldRuleFilter.value = "all";
  fieldsError.value = "";
  fieldsLoading.value = false;
  fieldRequest += 1;
  filter.value = "all";
  visibleCount.value = PAGE_SIZE;
  pendingScopeRestore = Boolean(activeConnection.value);
  if (state.surface === "semantic" && activeConnection.value) void loadOverview();
  if (scopeMode.value === "pick" && activeConnection.value) ensureFields();
  if (activeConnection.value) void loadPersisted();
});

onMounted(() => {
  if (overview.value && tables.value.length) restoreScope();
  else if (activeConnection.value) pendingScopeRestore = true;
  if (!overview.value && !overviewLoading.value && activeConnection.value) void loadOverview();
  if (activeConnection.value) {
    void loadPersisted();
    void loadProjectStatus();
  }
});
</script>

<template>
  <div class="canvas-container semantic-page">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("semanticTitle") }}</h1>
        <p class="page-subtitle">{{ t("semanticDesc") }}</p>
      </div>
    </div>

    <div
      v-if="activeConnection"
      class="well semantic-scan-notice"
      :class="{ stale: snapshotStale }"
    >
      <div class="semantic-scan-copy">
        <strong>{{ snapshotStale ? t("semanticScanStaleTitle") : t("semanticScanFreshTitle") }}</strong>
        <p class="section-note">
          {{ snapshotStamp ? t("semanticScanNotice", snapshotTime) : t("semanticScanMissing") }}
        </p>
      </div>
      <button
        class="btn btn-sm"
        :class="{ 'btn-teal': snapshotStale }"
        :disabled="busy"
        @click="rescanFromSemantic()"
      >
        {{ state.busy === "scan" ? t("semanticRescanning") : t("semanticRescan") }}
      </button>
    </div>

    <div class="semantic-split" :style="{ gridTemplateColumns: `${semanticLeft}px 8px minmax(0, 1fr)` }">
    <div class="semantic-pane-left">
    <section class="well semantic-config-card">
      <div class="semantic-config-row">
        <span class="semantic-config-label">{{ t("semanticRowsLabel") }}</span>
        <div class="seg-tabs semantic-rows-tabs" role="group" :aria-label="t('semanticRowsLabel')">
          <button
            v-for="option in SAMPLE_OPTIONS"
            :key="option"
            class="seg-tab"
            :class="{ active: sampleRows === option }"
            :disabled="busy"
            @click="sampleRows = option"
          >
            {{ option }}
          </button>
          <button
            class="seg-tab"
            :class="{ active: sampleRows === FULL_TABLE_SAMPLE }"
            :disabled="busy"
            @click="sampleRows = FULL_TABLE_SAMPLE"
          >
            {{ t("semanticFullTable") }}
          </button>
        </div>
      </div>
      <p class="section-note semantic-config-note">
        {{ sampleRows === FULL_TABLE_SAMPLE ? t("semanticFullTableNote") : t("semanticRowsNote") }}
      </p>

      <div class="semantic-config-row">
        <span class="semantic-config-label">{{ t("semanticScopeLabel") }}</span>
        <div class="seg-tabs" role="group" :aria-label="t('semanticScopeLabel')">
          <button
            class="seg-tab"
            :class="{ active: scopeMode === 'all' }"
            :disabled="busy"
            @click="scopeMode = 'all'"
          >
            {{ t("semanticScopeAll") }}
          </button>
          <button
            class="seg-tab"
            :class="{ active: scopeMode === 'pick' }"
            :disabled="busy"
            @click="scopeMode = 'pick'"
          >
            {{ t("semanticScopePick") }}
          </button>
        </div>
        <span v-if="scopeMode === 'pick'" class="section-note">
          {{ t("semanticScopePickNote", selectedCount, MAX_SELECTED_TABLES) }}
        </span>
      </div>

      <p v-if="!tables.length" class="section-note semantic-config-note">
        {{ overviewLoading ? t("semanticLoading") : t("semanticNoTables") }}
      </p>
      <p v-else-if="scopeMode === 'all'" class="section-note semantic-config-note">
        {{ t("semanticScopeAllNote", tables.length, ALL_TABLES_CAP) }}
      </p>

      <template v-if="scopeMode === 'pick' && tables.length">
        <div class="semantic-pick-toolbar">
          <input
            v-model="tableQuery"
            class="tree-search-input semantic-table-search"
            type="text"
            :placeholder="t('semanticTableSearch')"
            :aria-label="t('semanticTableSearch')"
            @keydown.enter.prevent="selectShown()"
          />
          <button
            class="btn btn-sm"
            :disabled="busy || !matchedTables.length"
            :title="t('semanticSelectMatched', matchedTables.length)"
            @click="selectShown()"
          >
            {{ t("semanticSelectMatched", matchedTables.length) }}
          </button>
          <button class="btn btn-sm" :disabled="busy || !selectedCount" @click="clearAll()">
            {{ t("semanticClearAll") }}
          </button>
          <button
            class="btn btn-sm"
            :disabled="busy || !groups.length || searchingTables"
            @click="toggleAllGroups()"
          >
            {{ allGroupsOpen ? t("semanticCollapseAll") : t("semanticExpandAll") }}
          </button>
        </div>
        <div class="semantic-prefix-groups">
          <div v-for="group in groups" :key="group.key" class="semantic-prefix-group">
            <div
              class="semantic-prefix-head"
              :class="{
                active: groupState(group.items) === 'all',
                partial: groupState(group.items) === 'some',
              }"
            >
              <button
                type="button"
                class="semantic-prefix-select"
                :disabled="busy"
                :aria-pressed="groupState(group.items) === 'all'"
                :aria-label="t('semanticSelectPrefix', group.label)"
                @click="toggleGroup(group.items)"
              >
                <span class="semantic-check" aria-hidden="true"></span>
              </button>
              <button
                type="button"
                class="semantic-prefix-toggle"
                :disabled="busy"
                :aria-expanded="isGroupOpen(group.key)"
                @click="toggleGroupOpen(group.key)"
              >
                <Icon
                  name="chevron"
                  :size="12"
                  class="semantic-prefix-caret"
                  :class="{ open: isGroupOpen(group.key) }"
                />
                <span class="mono">{{ group.label }}</span>
                <span class="section-note">{{ group.items.length }}</span>
              </button>
              <span v-if="selectedInGroup(group.items)" class="section-note semantic-prefix-selected">
                {{ t("semanticPrefixSelected", selectedInGroup(group.items)) }}
              </span>
            </div>
            <div v-if="isGroupOpen(group.key)" class="semantic-table-grid">
              <button
                v-for="table in group.items"
                :key="table.name"
                type="button"
                class="semantic-table-chip"
                :class="{ active: isSelected(table.name) }"
                :disabled="busy"
                :aria-pressed="isSelected(table.name)"
                @click="toggleTable(table.name)"
              >
                <span class="semantic-check" aria-hidden="true"></span>
                <span class="mono">{{ table.name }}</span>
              </button>
            </div>
          </div>
          <p v-if="!groups.length" class="section-note">{{ t("semanticNoRowsFiltered") }}</p>
        </div>
      </template>

      <div v-if="scopeMode === 'pick' && tables.length && selectedCount > 0" class="semantic-field-section">
        <div class="semantic-field-bar">
          <span class="semantic-config-label">{{ t("semanticFieldsLabel") }}</span>
          <span class="section-note">{{ t("semanticFieldsCount", activeFieldCount, selectedFieldTotal) }}</span>
          <span v-if="defaultSkippedCount" class="section-note semantic-key-skip-note">
            {{ t("semanticKeyFieldsDefault", defaultSkippedCount) }}
          </span>
          <span v-if="fieldsLoading" class="section-note">{{ t("semanticFieldsLoading") }}</span>
        </div>
        <p v-if="fieldsError" class="section-note semantic-error">{{ fieldsError }}</p>
        <template v-else-if="!fieldsLoading && selectedFieldTotal > 0">
          <div class="semantic-pick-toolbar">
            <input
              v-model="fieldQuery"
              class="tree-search-input semantic-table-search"
              type="text"
              :placeholder="t('semanticFieldSearch')"
              :aria-label="t('semanticFieldSearch')"
            />
            <select
              v-model="fieldTypeFilter"
              class="semantic-field-select"
              :aria-label="t('semanticFieldTypeLabel')"
              :disabled="busy"
            >
              <option value="all">{{ t("semanticFieldTypeAll") }}</option>
              <option v-for="item in fieldTypeOptions" :key="item.key" :value="item.key">
                {{ item.key }} ({{ item.count }})
              </option>
            </select>
            <select
              v-model="fieldRuleFilter"
              class="semantic-field-select"
              :aria-label="t('semanticFieldRuleLabel')"
              :disabled="busy"
            >
              <option value="all">{{ t("semanticFieldRuleAll") }}</option>
              <option value="any">{{ t("semanticFieldRuleAny") }}</option>
              <option value="none">{{ t("semanticFieldRuleNone") }}</option>
              <option v-for="rule in fieldRuleOptions" :key="rule" :value="rule">
                {{ ruleLabel(rule) }}
              </option>
            </select>
            <button
              class="btn btn-sm"
              :disabled="busy || activeFieldCount === selectedFieldTotal"
              @click="selectAllFields()"
            >
              {{ t("semanticFieldsSelectAll") }}
            </button>
            <button class="btn btn-sm" :disabled="busy || !activeFieldCount" @click="clearFields()">
              {{ t("semanticFieldsClearAll") }}
            </button>
            <button
              class="btn btn-sm"
              :disabled="busy || !activeFieldCount"
              @click="selectRuleFields()"
            >
              {{ t("semanticFieldsRulesOnly") }}
            </button>
            <button
              v-if="fieldFiltersActive"
              class="btn btn-sm"
              :disabled="busy || !filteredFieldList.length"
              @click="selectFilteredFields()"
            >
              {{ t("semanticFieldsSelectFiltered", filteredFieldList.length) }}
            </button>
            <button
              class="btn btn-sm"
              :disabled="busy || !fieldGroups.length || searchingFields"
              @click="toggleAllFieldTables()"
            >
              {{ allFieldTablesOpen ? t("semanticCollapseAll") : t("semanticExpandAll") }}
            </button>
          </div>
          <p class="section-note semantic-config-note">{{ t("semanticFieldsNote") }}</p>
          <div class="semantic-prefix-groups semantic-field-groups">
            <div v-for="group in fieldGroups" :key="group.name" class="semantic-prefix-group">
              <div
                class="semantic-prefix-head"
                :class="{
                  active: fieldGroupState(group.fields) === 'all',
                  partial: fieldGroupState(group.fields) === 'some',
                }"
              >
                <button
                  type="button"
                  class="semantic-prefix-select"
                  :disabled="busy"
                  :aria-pressed="fieldGroupState(group.fields) === 'all'"
                  :aria-label="t('semanticSelectFieldsOfTable', group.name)"
                  @click="toggleFieldGroup(group.fields)"
                >
                  <span class="semantic-check" aria-hidden="true"></span>
                </button>
                <button
                  type="button"
                  class="semantic-prefix-toggle"
                  :disabled="busy"
                  :aria-expanded="isFieldTableOpen(group.name)"
                  @click="toggleFieldTableOpen(group.name)"
                >
                  <Icon
                    name="chevron"
                    :size="12"
                    class="semantic-prefix-caret"
                    :class="{ open: isFieldTableOpen(group.name) }"
                  />
                  <span class="mono">{{ group.name }}</span>
                  <span class="section-note">
                    {{
                      fieldFiltersActive
                        ? t("semanticFieldCount", activeInGroup(group.fields), group.fields.length)
                        : t("semanticFieldCount", activeInGroup(group.all), group.all.length)
                    }}
                  </span>
                </button>
              </div>
              <div v-if="isFieldTableOpen(group.name)" class="semantic-table-grid">
                <button
                  v-for="field in group.fields"
                  :key="field.column"
                  type="button"
                  class="semantic-table-chip semantic-field-chip"
                  :class="{
                    active: !isFieldExcluded(field.table, field.column),
                    'has-rules': field.rules.length > 0,
                  }"
                  :disabled="busy"
                  :aria-pressed="!isFieldExcluded(field.table, field.column)"
                  :title="field.comment"
                  @click="toggleField(field)"
                >
                  <span class="semantic-check" aria-hidden="true"></span>
                  <span class="mono">{{ field.column }}</span>
                  <span v-if="field.skip_reason" class="semantic-field-skip">
                    {{ fieldSkipReason(field) }}
                  </span>
                  <span v-if="field.rules.length" class="semantic-field-rule">
                    {{ ruleLabels(field.rules) }}
                  </span>
                </button>
              </div>
            </div>
            <p v-if="!fieldGroups.length" class="section-note">
              {{ selectedFieldTotal === 0 ? t("semanticFieldsEmpty") : t("semanticFieldNoMatch") }}
            </p>
          </div>
        </template>
        <p v-else-if="!fieldsLoading" class="section-note">{{ t("semanticFieldsEmpty") }}</p>
      </div>

      <div class="semantic-tuning">
        <div class="semantic-tuning-head">
          <span class="semantic-config-label">{{ t("semanticTuningLabel") }}</span>
          <span class="section-note">{{ t("semanticTuningNote") }}</span>
        </div>
        <div class="semantic-tuning-grid">
          <div class="semantic-config-row">
            <span class="semantic-tuning-label">{{ t("semanticConcurrencyLabel") }}</span>
            <div class="seg-tabs" role="group" :aria-label="t('semanticConcurrencyLabel')">
              <button
                v-for="option in CONCURRENCY_OPTIONS"
                :key="option"
                class="seg-tab"
                :class="{ active: concurrency === option }"
                :disabled="busy"
                :aria-label="`${t('semanticConcurrencyLabel')} ${option}`"
                @click="concurrency = option"
              >
                {{
                  option === 1
                    ? t("semanticConcurrencySafe")
                    : option === 2
                      ? t("semanticConcurrencyBalanced")
                      : t("semanticConcurrencyFast")
                }}
              </button>
            </div>
          </div>
          <div class="semantic-config-row">
            <span class="semantic-tuning-label">{{ t("semanticTimeoutLabel") }}</span>
            <div class="seg-tabs" role="group" :aria-label="t('semanticTimeoutLabel')">
              <button
                v-for="option in TIMEOUT_OPTIONS"
                :key="option"
                class="seg-tab"
                :class="{ active: timeoutSeconds === option }"
                :disabled="busy"
                @click="timeoutSeconds = option"
              >
                {{ t("semanticTimeoutOption", option) }}
              </button>
            </div>
          </div>
          <div class="semantic-config-row">
            <span class="semantic-tuning-label">{{ t("semanticBatchLabel") }}</span>
            <div class="seg-tabs" role="group" :aria-label="t('semanticBatchLabel')">
              <button
                v-for="option in BATCH_OPTIONS"
                :key="option"
                class="seg-tab"
                :class="{ active: batchColumns === option }"
                :disabled="busy"
                @click="batchColumns = option"
              >
                {{ t("semanticBatchOption", option) }}
              </button>
            </div>
          </div>
          <div class="semantic-config-row">
            <span class="semantic-tuning-label">{{ t("semanticPauseLabel") }}</span>
            <div class="seg-tabs" role="group" :aria-label="t('semanticPauseLabel')">
              <button
                v-for="option in PAUSE_OPTIONS"
                :key="option"
                class="seg-tab"
                :class="{ active: pauseMs === option }"
                :disabled="busy"
                @click="pauseMs = option"
              >
                {{ option === 0 ? t("semanticPauseNone") : t("semanticPauseOption", option) }}
              </button>
            </div>
          </div>
        </div>
      </div>

      <div class="semantic-run-bar">
        <span class="section-note">{{ estimateLabel }}</span>
        <button
          class="btn btn-teal"
          :disabled="
            busy ||
            !activeConnection ||
            !tables.length ||
            (scopeMode === 'pick' &&
              (selectedCount === 0 || (selectedFieldsKnown && activeFieldCount === 0)))
          "
          @click="run()"
        >
          <Icon :name="auditing ? 'scan' : 'play'" :size="13" />
          <span>
            {{
              auditing
                ? t("semanticLoading")
                : busy
                  ? t("semanticBusyOther")
                  : result
                    ? t("semanticRerun")
                    : t("semanticRun")
            }}
          </span>
        </button>
      </div>
      <p v-if="error" class="section-note semantic-error">{{ error }}</p>
    </section>
      </div>
      <div
        class="split-resizer semantic-split-resizer"
        role="separator"
        tabindex="0"
        aria-orientation="vertical"
        :aria-label="t('layoutResizeSemantic')"
        :aria-valuenow="semanticLeft"
        :aria-valuemin="SEMANTIC_MIN"
        :aria-valuemax="semanticMax()"
        :title="t('layoutResizeHint')"
        @pointerdown="beginSemanticResize"
        @keydown="keySemanticResize"
        @dblclick="resetSemanticResize"
      ></div>
      <div class="semantic-pane-right">
    <section v-if="auditing" ref="progressEl" class="well semantic-loading">
      <span class="semantic-spinner"></span>
      <span>{{ auditProgress ? t(`semanticPhase_${auditProgress.phase}`) : t("semanticLoading") }}</span>
      <span v-if="auditProgress?.detail" class="mono">{{ auditProgress.detail }}</span>
      <span v-if="auditProgress && auditProgress.total" class="mono tabular">
        {{ auditProgress.current }}/{{ auditProgress.total }}
      </span>
      <span class="mono tabular">{{ auditProgress ? `${auditProgress.percent}%` : "…" }}</span>
      <button class="btn btn-sm" :disabled="canceling" @click="cancelAudit()">
        {{ canceling ? t("semanticStopping") : t("semanticStop") }}
      </button>
    </section>
    <section v-else-if="busy" class="well semantic-loading">
      <span>{{ t("semanticBusyOther") }}</span>
    </section>
    <div
      v-if="auditing && auditProgress"
      class="semantic-audit-progress"
      role="progressbar"
      :aria-valuenow="auditProgress.percent"
      aria-valuemin="0"
      aria-valuemax="100"
      :aria-label="t('semanticAuditProgressLabel')"
    >
      <span :style="{ width: `${auditProgress.percent}%` }"></span>
    </div>

    <template v-if="result && !auditing">
      <div class="semantic-result-head">
        <h2 class="semantic-result-title">{{ t("semanticResultTitle") }}</h2>
        <div class="tabs-line semantic-filter-tabs" role="tablist" :aria-label="t('semanticResultTitle')">
          <button
            v-for="key in RESULT_FILTERS"
            v-show="key !== 'partial' || partialCount"
            :key="key"
            type="button"
            class="tab-line"
            :class="{ active: filter === key }"
            @click="filter = key"
          >
            {{ filterLabel(key) }}
            <span v-if="key === 'all' || key === 'other'" class="mono">{{ countFor(key) }}</span>
          </button>
        </div>
      </div>
      <div class="semantic-result-tools">
        <input
          v-model="rowQuery"
          class="tree-search-input semantic-row-search"
          type="text"
          :placeholder="t('semanticRowSearch')"
          :aria-label="t('semanticRowSearch')"
        />
        <select
          v-model="rowTable"
          class="input semantic-row-filter"
          :aria-label="t('semanticRowTableFilter')"
        >
          <option value="all">{{ t("semanticRowTableAll", rowTableOptions.length) }}</option>
          <option v-for="name in rowTableOptions" :key="name" :value="name">{{ name }}</option>
        </select>
        <select
          v-model="rowResolved"
          class="input semantic-row-filter"
          :aria-label="t('semanticRowResolvedFilter')"
        >
          <option value="all">{{ t("semanticRowResolvedAll") }}</option>
          <option value="open">{{ t("semanticRowResolvedOpen") }}</option>
          <option value="done">{{ t("semanticRowResolvedDone") }}</option>
        </select>
        <select v-model="rowSort" class="input semantic-row-sort" :aria-label="t('semanticRowSort')">
          <option value="default">{{ t("semanticSortDefault") }}</option>
          <option value="table">{{ t("semanticSortTable") }}</option>
          <option value="field">{{ t("semanticSortField") }}</option>
        </select>
        <button
          v-if="rowFiltersActive"
          type="button"
          class="btn btn-sm btn-quiet"
          @click="resetRowFilters()"
        >
          {{ t("semanticRowReset") }}
        </button>
        <span class="semantic-row-count mono tabular">
          {{ t("semanticRowCount", filteredRows.length, rows.length) }}
        </span>
      </div>

      <div v-if="filteredMismatchRows.length" class="well semantic-batch-bar">
        <label class="semantic-batch-check">
          <input
            type="checkbox"
            :checked="allFilteredSelected"
            :indeterminate.prop="selectedFilteredCount > 0 && !allFilteredSelected"
            :aria-label="t('semanticBatchSelectFiltered', filteredMismatchRows.length)"
            @change="toggleAllFiltered()"
          />
          <span>{{ t("semanticBatchSelectFiltered", filteredMismatchRows.length) }}</span>
        </label>
        <span class="section-note">{{ t("semanticBatchSelected", selectedMismatchRows.length) }}</span>
        <button
          v-if="selectedMismatchRows.length"
          type="button"
          class="btn btn-sm btn-quiet"
          :disabled="batchBusy"
          @click="clearSelection()"
        >
          {{ t("semanticBatchClear") }}
        </button>
        <span class="semantic-batch-spacer"></span>
        <button
          type="button"
          class="btn btn-sm"
          :disabled="batchBusy || busy || !selectedOpenRows.length"
          @click="resolveSelected('confirmed')"
        >
          {{ t("semanticBatchConfirm", selectedOpenRows.length) }}
        </button>
        <button
          type="button"
          class="btn btn-sm"
          :disabled="batchBusy || busy || !selectedOpenRows.length"
          @click="resolveSelected('ignored')"
        >
          {{ t("semanticBatchIgnore", selectedOpenRows.length) }}
        </button>
        <button
          type="button"
          class="btn btn-sm"
          :disabled="batchBusy || busy || !selectedResolvedRows.length"
          @click="reopenSelected()"
        >
          {{ t("semanticBatchReopen", selectedResolvedRows.length) }}
        </button>
      </div>

      <p class="section-note semantic-meta">
        {{ t("semanticChecked", result.report.checked_fields) }} ·
        {{
          result.report.full_table
            ? t("semanticMetaFullTable", result.report.sampled_tables, result.report.queries)
            : t("semanticMeta", result.report.sample_rows, result.report.sampled_tables, result.report.queries)
        }}
        <template v-if="result.report.generated_at">
          · {{ t("semanticGeneratedAt", formatStamp(result.report.generated_at, state.lang)) }}
        </template>
      </p>
      <p class="section-note semantic-tuning-summary">
        {{
          t(
            "semanticTuningSummary",
            result.report.concurrency ?? 1,
            result.report.timeout_seconds ?? 30,
            result.report.batch_columns ?? 60,
            result.report.pause_ms ?? 0,
          )
        }}
      </p>
      <div class="well semantic-ai-callout">
        <div class="semantic-ai-copy">
          <strong>{{ t("semanticAiTitle") }}</strong>
          <p class="section-note">{{ t("semanticAiHint") }}</p>
        </div>
        <button class="btn btn-sm btn-teal" @click="copyPrompt()">{{ t("semanticCopyAi") }}</button>
      </div>
      <p
        v-if="result.changes && (result.changes.new_keys.length || result.changes.gone_keys.length)"
        class="section-note"
      >
        {{ t("semanticChanges", result.changes.new_keys.length, result.changes.gone_keys.length) }}
      </p>
      <p v-if="result.report.skipped_fields" class="section-note semantic-warning">
        {{ t("semanticSkipped", result.report.max_tables, result.report.skipped_fields) }}
      </p>
      <p v-if="result.report.auto_skipped_fields" class="section-note">
        {{ t("semanticAutoSkipped", result.report.auto_skipped_fields) }}
      </p>
      <p v-if="result.directory" class="section-note mono semantic-path">{{ t("semanticSaved", result.directory) }}</p>
      <div v-if="result.directory" class="well semantic-export-bar">
        <div class="semantic-export-copy">
          <strong>{{ t("semanticExportTitle") }}</strong>
          <span class="section-note">{{ t("semanticExportHint") }}</span>
        </div>
        <div class="semantic-export-actions">
          <button class="btn btn-sm btn-teal" @click="copyList()">{{ t("copyMarkdown") }}</button>
          <button class="btn btn-sm" @click="copyCsv()">{{ t("semanticCopyCsv") }}</button>
          <button class="btn btn-sm" @click="copyPrompt()">{{ t("semanticCopyAi") }}</button>
          <button class="btn btn-sm" @click="openFolder()">{{ t("semanticOpenFolder") }}</button>
        </div>
      </div>

      <p v-if="!rows.length" class="section-note semantic-empty">{{ t("semanticEmpty") }}</p>
      <template v-else>
        <p v-if="!filteredRows.length" class="section-note semantic-empty">
          {{ t("semanticNoRowsFiltered") }}
        </p>
        <div v-else class="table-wrap semantic-table-wrap">
          <table class="precision-table semantic-table">
            <thead>
              <tr>
                <th>{{ t("semanticColField") }}</th>
                <th>{{ t("colType") }}</th>
                <th>{{ t("semanticComment") }}</th>
                <th>{{ t("semanticHintRulesLabel") }}</th>
                <th>{{ t("semanticDeclared") }}</th>
                <th>{{ t("semanticObserved") }}</th>
                <th>{{ t("semanticStatsLabel") }}</th>
                <th>{{ t("colStatus") }}</th>
                <th>{{ t("semanticRowActions") }}</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="row in pagedRows"
                :key="`${row.table}.${row.column}`"
                class="semantic-row"
                :class="[`status-${row.status}`, { 'is-resolved': Boolean(row.resolved) }]"
              >
                <td class="semantic-cell-field">
                  <label v-if="row.status === 'mismatch'" class="semantic-row-check">
                    <input
                      type="checkbox"
                      :checked="isRowSelected(row)"
                      :aria-label="t('semanticBatchRow', row.table, row.column)"
                      @change="toggleRow(row)"
                    />
                  </label>
                  <span class="mono semantic-field-name">{{ row.table }}.{{ row.column }}</span>
                  <span v-if="row.resolved" class="badge semantic-resolved-badge">
                    {{ row.resolved === "confirmed" ? t("semanticResolvedConfirmed") : t("semanticResolvedIgnored") }}
                  </span>
                </td>
                <td class="mono semantic-cell-type">{{ row.data_type }}</td>
                <td class="semantic-cell-comment">{{ row.comment }}</td>
                <td class="semantic-cell-rules">{{ row.rules?.length ? ruleLabels(row.rules) : "—" }}</td>
                <td class="mono semantic-cell-declared">{{ row.declared.length ? mappingText(row) : "—" }}</td>
                <td class="mono semantic-cell-observed">
                  <span>{{ observedText(row) }}</span>
                  <div
                    v-if="row.unexpected.length || row.missing.length || row.rule_issues?.length || row.note"
                    class="semantic-row-foot"
                  >
                    <span v-for="issue in row.rule_issues ?? []" :key="issue" class="badge issue">
                      {{ issue }}
                    </span>
                    <span v-if="row.unexpected.length" class="badge issue">
                      {{ t("semanticUnexpected", row.unexpected.join("、")) }}
                    </span>
                    <span v-if="row.missing.length" class="badge">
                      {{ t("semanticMissing", row.missing.join("、")) }}
                    </span>
                    <span v-if="row.note" class="section-note">{{ row.note }}</span>
                  </div>
                </td>
                <td class="section-note semantic-cell-stats">{{ row.stats ? statsText(row.stats) : "—" }}</td>
                <td class="semantic-cell-status">
                  <span class="status-mark" :class="markClass(row.status)">{{ statusLabel(row.status) }}</span>
                </td>
                <td class="semantic-cell-actions">
                  <div class="semantic-row-actions">
                    <button
                      type="button"
                      class="btn btn-sm btn-quiet"
                      :title="t('semanticOpenTable')"
                      :aria-label="`${t('semanticOpenTable')} ${row.table}`"
                      @click="openRowTable(row)"
                    >
                      <Icon name="table" :size="12" />
                    </button>
                    <button
                      type="button"
                      class="btn btn-sm btn-quiet"
                      :title="t('semanticCopyRow')"
                      :aria-label="`${t('semanticCopyRow')} ${row.table}.${row.column}`"
                      @click="copyRow(row)"
                    >
                      <Icon name="copy" :size="12" />
                    </button>
                  </div>
                  <div v-if="row.status === 'mismatch'" class="semantic-row-resolve">
                    <template v-if="!row.resolved">
                      <button
                        type="button"
                        class="btn btn-sm"
                        :disabled="busy"
                        @click="resolveRow(row, 'confirmed')"
                      >
                        {{ t("semanticMarkConfirmed") }}
                      </button>
                      <button
                        type="button"
                        class="btn btn-sm"
                        :disabled="busy"
                        @click="resolveRow(row, 'ignored')"
                      >
                        {{ t("semanticMarkIgnored") }}
                      </button>
                    </template>
                    <button
                      v-else
                      type="button"
                      class="btn btn-sm"
                      :disabled="busy"
                      @click="reopenRow(row)"
                    >
                      {{ t("semanticReopen") }}
                    </button>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <div v-if="filteredRows.length > visibleCount" class="semantic-more">
          <span class="section-note">{{ t("semanticShowing", visibleCount, filteredRows.length) }}</span>
          <button class="btn btn-sm" @click="loadMore()">{{ t("semanticLoadMore") }}</button>
        </div>
      </template>

      <div v-if="result.directory" class="semantic-actions">
        <button class="btn btn-sm" @click="copyList()">{{ t("copyMarkdown") }}</button>
        <button class="btn btn-sm" @click="copyPrompt()">{{ t("semanticCopyAi") }}</button>
        <button class="btn btn-sm" @click="openFolder()">{{ t("semanticOpenFolder") }}</button>
      </div>
    </template>

    <section v-else class="well semantic-idle">
      <div class="semantic-idle-title">{{ t("semanticIdleTitle") }}</div>
      <p class="section-note" style="margin: 0">{{ t("semanticIdleDesc") }}</p>
    </section>
      </div>
    </div>
  </div>
</template>
