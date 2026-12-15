<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import {
  openPath,
  semanticAudit,
  type ConnectionForm,
  type SemanticAuditResult,
  type SemanticCheckRow,
  type SemanticFieldStats,
} from "../api";
import type { CatalogTable } from "./api";
import {
  activeConnection,
  loadOverview,
  overview,
  overviewLoading,
  state,
  t,
  toast,
} from "./state";

type ScopeMode = "all" | "pick";
type ResultFilter = "all" | "mismatch" | "partial" | "ok" | "info" | "other";

const SAMPLE_OPTIONS = [200, 500, 1000, 2000, 5000];
const RESULT_FILTERS: ResultFilter[] = ["all", "mismatch", "partial", "ok", "info", "other"];
const ALL_TABLES_CAP = 30;
const MAX_SELECTED_TABLES = 200;
const PAGE_SIZE = 50;

const sampleRows = ref(200);
const scopeMode = ref<ScopeMode>("all");
const selected = ref<Record<string, boolean>>({});
const expandedPrefixes = ref<Record<string, boolean>>({});
const tableQuery = ref("");
const busy = ref(false);
const error = ref("");
const result = ref<SemanticAuditResult | null>(null);
const filter = ref<ResultFilter>("all");
const visibleCount = ref(PAGE_SIZE);

const tables = computed<CatalogTable[]>(() =>
  (overview.value?.tables ?? []).filter((item) => item.kind === "table"),
);

const groups = computed(() => {
  const query = tableQuery.value.trim().toLowerCase();
  const map = new Map<string, CatalogTable[]>();
  for (const table of tables.value) {
    if (query && !`${table.name} ${table.prefix}`.toLowerCase().includes(query)) continue;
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
const queriesEstimate = computed(() =>
  scopeMode.value === "all" ? Math.min(ALL_TABLES_CAP, tables.value.length) : selectedCount.value,
);

const connectionKey = computed(
  () => `${activeConnection.value?.id ?? ""}|${activeConnection.value?.project_root ?? ""}`,
);

function isSelected(name: string): boolean {
  return selected.value[name] === true;
}

function setTables(names: string[], value: boolean): void {
  let hitLimit = false;
  for (const name of names) {
    if (!value) {
      delete selected.value[name];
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
}

function toggleTable(name: string): void {
  if (isSelected(name)) delete selected.value[name];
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
  setTables(
    groups.value.flatMap((group) => group.items.map((item) => item.name)),
    true,
  );
}

function clearAll(): void {
  selected.value = {};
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
  busy.value = true;
  error.value = "";
  try {
    const options =
      scopeMode.value === "pick"
        ? {
            sampleRows: sampleRows.value,
            maxTables: selectedCount.value,
            tables: selectedNames.value,
          }
        : {
            sampleRows: sampleRows.value,
            maxTables: ALL_TABLES_CAP,
            tables: null,
          };
    const next = await semanticAudit(form, connection.id, options);
    result.value = next;
    filter.value = "all";
    visibleCount.value = PAGE_SIZE;
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

const rows = computed<SemanticCheckRow[]>(() => result.value?.report.rows ?? []);
const filteredRows = computed<SemanticCheckRow[]>(() => {
  if (filter.value === "all") return rows.value;
  if (filter.value === "other") {
    return rows.value.filter(
      (row) => !["mismatch", "partial", "ok", "info"].includes(row.status),
    );
  }
  return rows.value.filter((row) => row.status === filter.value);
});
const pagedRows = computed(() => filteredRows.value.slice(0, visibleCount.value));
const otherCount = computed(
  () => rows.value.filter((row) => !["mismatch", "partial", "ok", "info"].includes(row.status)).length,
);
const infoCount = computed(() => rows.value.filter((row) => row.status === "info").length);

function countFor(key: ResultFilter): number {
  if (key === "all") return rows.value.length;
  if (key === "mismatch") return result.value?.report.mismatch_fields ?? 0;
  if (key === "partial") return result.value?.report.partial_fields ?? 0;
  if (key === "ok") return result.value?.report.ok_fields ?? 0;
  if (key === "info") return result.value?.report.info_fields ?? infoCount.value;
  return otherCount.value;
}

function filterLabel(key: ResultFilter): string {
  if (key === "all") return t("semanticFilterAll");
  if (key === "other") return t("semanticFilterOther");
  if (key === "mismatch") return t("semanticMismatch", countFor(key));
  if (key === "partial") return t("semanticPartial", countFor(key));
  if (key === "info") return t("semanticInfo", countFor(key));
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
  return rules.map((rule) => t(`semanticRule_${rule}`)).join(" · ");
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
  if (status === "partial" || status === "empty") return "pending";
  if (status === "ok") return "confirmed";
  if (status === "info") return "source";
  return "missing";
}

async function copyList(): Promise<void> {
  if (!result.value) return;
  await copyText(result.value.markdown);
  toast(t("toastCopied"));
}

async function copyPrompt(): Promise<void> {
  if (!result.value) return;
  await copyText(result.value.ai_prompt);
  toast(t("toastCopied"));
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

watch(connectionKey, () => {
  result.value = null;
  error.value = "";
  selected.value = {};
  expandedPrefixes.value = {};
  tableQuery.value = "";
  filter.value = "all";
  visibleCount.value = PAGE_SIZE;
  if (state.surface === "semantic" && activeConnection.value) void loadOverview();
});

onMounted(() => {
  if (!overview.value && !overviewLoading.value && activeConnection.value) void loadOverview();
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

    <section class="well semantic-config-card">
      <div class="semantic-config-row">
        <span class="semantic-config-label">{{ t("semanticRowsLabel") }}</span>
        <div class="seg-tabs" role="group" :aria-label="t('semanticRowsLabel')">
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
        </div>
      </div>
      <p class="section-note semantic-config-note">{{ t("semanticRowsNote") }}</p>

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
          />
          <button class="btn btn-sm" :disabled="busy || !groups.length" @click="selectShown()">
            {{ t("semanticSelectAll") }}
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

      <div class="semantic-run-bar">
        <span class="section-note">
          {{ queriesEstimate > 0 ? t("semanticQueriesEstimate", queriesEstimate) : "" }}
        </span>
        <button
          class="btn btn-teal"
          :disabled="busy || !activeConnection || !tables.length || (scopeMode === 'pick' && selectedCount === 0)"
          @click="run()"
        >
          <Icon :name="busy ? 'scan' : 'play'" :size="13" />
          <span>{{ busy ? t("semanticLoading") : result ? t("semanticRerun") : t("semanticRun") }}</span>
        </button>
      </div>
      <p v-if="error" class="section-note semantic-error">{{ error }}</p>
    </section>

    <section v-if="busy" class="well semantic-loading">
      <span class="semantic-spinner"></span>
      <span>{{ t("semanticLoading") }}</span>
    </section>

    <template v-else-if="result">
      <div class="semantic-result-head">
        <h2 class="semantic-result-title">{{ t("semanticResultTitle") }}</h2>
        <div class="semantic-filter-tabs" role="tablist" :aria-label="t('semanticResultTitle')">
          <button
            v-for="key in RESULT_FILTERS"
            :key="key"
            type="button"
            class="seg-tab"
            :class="{ active: filter === key }"
            @click="filter = key"
          >
            {{ filterLabel(key) }}
            <span v-if="key === 'all' || key === 'other'" class="mono">{{ countFor(key) }}</span>
          </button>
        </div>
      </div>

      <div class="semantic-summary">
        <span class="badge teal">{{ t("semanticChecked", result.report.checked_fields) }}</span>
        <span v-if="result.report.mismatch_fields" class="badge issue">
          {{ t("semanticMismatch", result.report.mismatch_fields) }}
        </span>
        <span v-if="result.report.partial_fields" class="badge warn">
          {{ t("semanticPartial", result.report.partial_fields) }}
        </span>
        <span class="badge">{{ t("semanticOk", result.report.ok_fields) }}</span>
        <span v-if="infoCount" class="badge">{{ t("semanticInfo", infoCount) }}</span>
        <span v-if="otherCount" class="badge warn">{{ t("semanticFilterOther") }} {{ otherCount }}</span>
      </div>
      <p class="section-note semantic-meta">
        {{ t("semanticMeta", result.report.sample_rows, result.report.sampled_tables, result.report.queries) }}
      </p>
      <p v-if="result.report.skipped_fields" class="section-note semantic-warning">
        {{ t("semanticSkipped", result.report.max_tables, result.report.skipped_fields) }}
      </p>
      <p class="section-note mono semantic-path">{{ t("semanticSaved", result.directory) }}</p>

      <p v-if="!rows.length" class="section-note semantic-empty">{{ t("semanticEmpty") }}</p>
      <template v-else>
        <p v-if="!filteredRows.length" class="section-note semantic-empty">
          {{ t("semanticNoRowsFiltered") }}
        </p>
        <div v-else class="semantic-rows">
          <div
            v-for="row in pagedRows"
            :key="`${row.table}.${row.column}`"
            class="well semantic-row"
            :class="`status-${row.status}`"
          >
            <div class="semantic-row-head">
              <span class="mono" style="font-weight: 600">{{ row.table }}.{{ row.column }}</span>
              <span class="section-note mono">{{ row.data_type }}</span>
              <span class="status-mark" :class="markClass(row.status)">{{ statusLabel(row.status) }}</span>
            </div>
            <div class="semantic-row-line">
              <span class="semantic-label">{{ t("semanticComment") }}</span>
              <span>{{ row.comment }}</span>
            </div>
            <div v-if="row.rules?.length" class="semantic-row-line">
              <span class="semantic-label">{{ t("semanticRulesLabel") }}</span>
              <span class="semantic-rules">{{ ruleLabels(row.rules) }}</span>
            </div>
            <div v-if="row.declared.length" class="semantic-row-line">
              <span class="semantic-label">{{ t("semanticDeclared") }}</span>
              <span class="mono">{{ mappingText(row) }}</span>
            </div>
            <div class="semantic-row-line">
              <span class="semantic-label">{{ t("semanticObserved") }}</span>
              <span class="mono">{{ observedText(row) }}</span>
            </div>
            <div v-if="row.stats" class="semantic-row-line">
              <span class="semantic-label">{{ t("semanticStatsLabel") }}</span>
              <span class="section-note">{{ statsText(row.stats) }}</span>
            </div>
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
              <span v-if="row.missing.length" class="badge warn">
                {{ t("semanticMissing", row.missing.join("、")) }}
              </span>
              <span v-if="row.note" class="section-note">{{ row.note }}</span>
            </div>
          </div>
        </div>
        <div v-if="filteredRows.length > visibleCount" class="semantic-more">
          <span class="section-note">{{ t("semanticShowing", visibleCount, filteredRows.length) }}</span>
          <button class="btn btn-sm" @click="loadMore()">{{ t("semanticLoadMore") }}</button>
        </div>
      </template>

      <div class="semantic-actions">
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
</template>
