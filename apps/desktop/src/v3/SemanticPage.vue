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
type ResultFilter = "all" | "mismatch" | "partial" | "ok" | "other";

const SAMPLE_OPTIONS = [200, 500, 1000, 2000, 5000];
const RESULT_FILTERS: ResultFilter[] = ["all", "mismatch", "partial", "ok", "other"];
const ALL_TABLES_CAP = 30;
const MAX_SELECTED_TABLES = 200;

const sampleRows = ref(200);
const scopeMode = ref<ScopeMode>("all");
const selected = ref<Record<string, boolean>>({});
const tableQuery = ref("");
const busy = ref(false);
const error = ref("");
const result = ref<SemanticAuditResult | null>(null);
const filter = ref<ResultFilter>("all");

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
    return rows.value.filter((row) => !["mismatch", "partial", "ok"].includes(row.status));
  }
  return rows.value.filter((row) => row.status === filter.value);
});
const otherCount = computed(
  () => rows.value.filter((row) => !["mismatch", "partial", "ok"].includes(row.status)).length,
);

function countFor(key: ResultFilter): number {
  if (key === "all") return rows.value.length;
  if (key === "mismatch") return result.value?.report.mismatch_fields ?? 0;
  if (key === "partial") return result.value?.report.partial_fields ?? 0;
  if (key === "ok") return result.value?.report.ok_fields ?? 0;
  return otherCount.value;
}

function mappingText(row: SemanticCheckRow): string {
  return row.declared.map((item) => `${item.value}=${item.label}`).join(" · ");
}

function observedText(row: SemanticCheckRow): string {
  if (!row.observed.length) return "—";
  return row.observed.map((item) => `${item.value} (${item.count})`).join(" · ");
}

function statusLabel(status: string): string {
  return t(`semanticStatus_${status}`);
}

function markClass(status: string): string {
  if (status === "mismatch" || status === "error") return "issue";
  if (status === "partial" || status === "empty") return "pending";
  if (status === "ok") return "confirmed";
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

watch(connectionKey, () => {
  result.value = null;
  error.value = "";
  selected.value = {};
  tableQuery.value = "";
  filter.value = "all";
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
        </div>
        <div class="semantic-prefix-groups">
          <div v-for="group in groups" :key="group.key" class="semantic-prefix-group">
            <button
              type="button"
              class="semantic-prefix-head"
              :class="{
                active: groupState(group.items) === 'all',
                partial: groupState(group.items) === 'some',
              }"
              :disabled="busy"
              :aria-pressed="groupState(group.items) === 'all'"
              @click="toggleGroup(group.items)"
            >
              <span class="semantic-check" aria-hidden="true"></span>
              <span class="mono">{{ group.label }}</span>
              <span class="section-note">{{ group.items.length }}</span>
            </button>
            <div class="semantic-table-grid">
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
            {{
              key === "all"
                ? t("semanticFilterAll")
                : key === "other"
                  ? t("semanticFilterOther")
                  : key === "mismatch"
                    ? t("semanticMismatch", countFor(key))
                    : key === "partial"
                      ? t("semanticPartial", countFor(key))
                      : t("semanticOk", countFor(key))
            }}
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
            v-for="row in filteredRows"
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
            <div class="semantic-row-line">
              <span class="semantic-label">{{ t("semanticDeclared") }}</span>
              <span class="mono">{{ mappingText(row) }}</span>
            </div>
            <div class="semantic-row-line">
              <span class="semantic-label">{{ t("semanticObserved") }}</span>
              <span class="mono">{{ observedText(row) }}</span>
            </div>
            <div v-if="row.unexpected.length || row.missing.length || row.note" class="semantic-row-foot">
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
