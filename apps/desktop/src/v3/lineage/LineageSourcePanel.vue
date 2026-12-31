<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import GovSwitch from "../GovSwitch.vue";
import Icon from "../Icon.vue";
import { tryCopyText } from "../clipboard";
import {
  queryHeatGet,
  queryHeatImport,
  type CatalogLineageOverview,
  type EgoLineageResult,
  type HubTableRank,
  type LineageCleaningRuleItem,
  type LineageIndexEntry,
  type LineageCatalogSqlSummary,
  type LineageProgressEvent,
  type LineageStaleInfo,
  type NormalizedLineageTaskView,
  type QueryHeatReportView,
} from "../api";
import { tauriQueryBackend } from "../../api/query-backend";
import type { SavedSqlEntry } from "../../types";
import type { Lang } from "../i18n";
import { projectRoot, state, t, toast, showToast } from "../state";
import { formatStamp } from "../time";
import type { CsvMappingConfig } from "./useLineageGraph";

export interface LineageInputFile {
  id: number;
  name: string;
  content: string;
}

const props = defineProps<{
  busy: boolean;
  error: string;
  files: LineageInputFile[];
  csvMappings: Record<number, CsvMappingConfig>;
  pasteName: string;
  pasteContent: string;
  useAi: boolean;
  customFormatHint?: string;
  analyzeProgress?: LineageProgressEvent | null;
  analyzeElapsedSec?: number;
  savedCleaningRules?: LineageCleaningRuleItem[];
  activeCleaningRuleId?: string | null;
  hasProjectRoot?: boolean;
  aiCleaningSummary?: string | null;
  normalizedTasks?: NormalizedLineageTaskView[];
  aiBatchTotal?: number | null;
  aiBatchSucceeded?: number | null;
  aiBatchFallback?: number | null;
  aiDroppedSegments?: number | null;
  providerReady: boolean;
  aiModelLabel?: string;
  aiError?: string;
  runHint: string;
  sideTab: "sources" | "saved" | "catalog";
  saved: LineageIndexEntry[];
  visibleSaved: LineageIndexEntry[];
  savedQuery: string;
  currentId: string;
  staleInfo: LineageStaleInfo[];
  catalogOverview: CatalogLineageOverview | null;
  catalogBusy: boolean;
  catalogSqlSummary?: LineageCatalogSqlSummary | null;
  catalogExtractBusy?: boolean;
  egoFocusQuery: string;
  egoTableOptions: string[];
  egoDirection: "both" | "upstream" | "downstream";
  egoDepth: 1 | 2 | 3;
  egoMaxNodes: 40 | 60 | 100;
  egoHistory: string[];
  activeDomainFilter: string;
  activeEgo: EgoLineageResult | null;
  filteredHubTables: HubTableRank[];
  lang: Lang;
}>();

const showSavedSqlPicker = ref(false);
const savedSqlItems = ref<SavedSqlEntry[]>([]);
const savedSqlLoading = ref(false);
const showNormalizedPreview = ref(false);

async function toggleSavedSqlPicker(): Promise<void> {
  showSavedSqlPicker.value = !showSavedSqlPicker.value;
  if (!showSavedSqlPicker.value) return;
  const root = projectRoot.value;
  if (!root) {
    savedSqlItems.value = [];
    return;
  }
  savedSqlLoading.value = true;
  try {
    const list = await tauriQueryBackend.savedList(root);
    savedSqlItems.value = Array.isArray(list) ? list : [];
  } catch {
    savedSqlItems.value = [];
  } finally {
    savedSqlLoading.value = false;
  }
}

async function pickSavedSql(entry: SavedSqlEntry): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    const opened = await tauriQueryBackend.savedOpen(root, entry.path);
    if (opened?.sql?.trim()) {
      emit("addSavedSql", entry.title || "saved.sql", opened.sql);
      showSavedSqlPicker.value = false;
    }
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  }
}

const suggestedCleaningRule = computed(() => {
  const rules = props.savedCleaningRules ?? [];
  if (!rules.length || !props.files.length) return null;
  const names = props.files.map((f) => f.name.toLowerCase());
  return (
    rules.find((rule) => {
      if (props.activeCleaningRuleId === rule.id) return false;
      const key = rule.name.trim().toLowerCase();
      if (!key) return false;
      const tokens = key.split(/[\s_\-\/]+/).filter((tok) => tok.length >= 2);
      return tokens.some((tok) => names.some((n) => n.includes(tok)));
    }) ?? null
  );
});

const hasAiQualitySummary = computed(
  () =>
    (props.aiBatchTotal != null && props.aiBatchTotal > 0) ||
    Boolean(props.normalizedTasks && props.normalizedTasks.length > 0) ||
    Boolean(props.aiCleaningSummary),
);

const hasFallbackOrWarnings = computed(
  () =>
    (props.aiBatchFallback != null && props.aiBatchFallback > 0) ||
    (props.aiDroppedSegments != null && props.aiDroppedSegments > 0) ||
    Boolean(props.aiError),
);

const emit = defineEmits<{
  "update:sideTab": [value: "sources" | "saved" | "catalog"];
  "update:pasteName": [value: string];
  "update:pasteContent": [value: string];
  "update:useAi": [value: boolean];
  "update:customFormatHint": [value: string];
  "update:savedQuery": [value: string];
  "update:egoFocusQuery": [value: string];
  "update:egoDirection": [value: "both" | "upstream" | "downstream"];
  "update:egoDepth": [value: 1 | 2 | 3];
  "update:egoMaxNodes": [value: 40 | 60 | 100];
  "update:activeDomainFilter": [value: string];
  pickFiles: [event: Event];
  dropFiles: [files: FileList];
  clearFiles: [];
  removeFile: [id: number];
  addPasted: [];
  analyzePasted: [];
  analyze: [];
  searchSaved: [];
  openSaved: [entry: LineageIndexEntry];
  deleteSaved: [entry: LineageIndexEntry];
  refreshCatalog: [];
  autoExtractCatalog: [];
  openEgo: [tableName: string];
  updateCsvMapping: [fileId: number, patch: Partial<CsvMappingConfig>];
  selectCleaningRule: [rule: LineageCleaningRuleItem];
  saveCleaningRule: [name: string];
  deleteCleaningRule: [id: string];
  addSavedSql: [name: string, sql: string];
  askAiDeepDive: [];
}>();

const picker = ref<HTMLInputElement | null>(null);
const dragOver = ref(false);
const catalogGuideOpen = ref(true);
const ruleSaveOpen = ref(false);
const ruleSaveName = ref("");

const progressPercent = computed(() => {
  const raw = props.analyzeProgress?.percent ?? 0;
  return Math.max(4, Math.min(100, Math.round(raw)));
});

const progressPhaseLabel = computed(() => {
  const p = props.analyzeProgress;
  if (!p) return "";
  if (p.phase === "ai_cleaning") {
    if (p.total_batches > 0) {
      return props.lang === "zh"
        ? `AI 分批清洗 ${p.current_batch}/${p.total_batches}`
        : `AI Cleaning ${p.current_batch}/${p.total_batches}`;
    }
    return props.lang === "zh" ? "AI 清洗中" : "AI Cleaning";
  }
  if (p.phase === "ast_merging") {
    return props.lang === "zh" ? "AST 构建中" : "AST Merging";
  }
  if (p.phase === "catalog_align") {
    return props.lang === "zh" ? "Catalog 对齐" : "Catalog Align";
  }
  if (p.phase === "fallback") {
    return props.lang === "zh" ? "规则回退解析" : "Rule Fallback";
  }
  if (p.phase === "done") {
    return props.lang === "zh" ? "完成" : "Done";
  }
  return props.lang === "zh" ? "准备中" : "Preparing";
});

function openRuleSave(): void {
  const active = props.savedCleaningRules?.find((r) => r.id === props.activeCleaningRuleId);
  ruleSaveName.value = active?.name ?? "";
  ruleSaveOpen.value = true;
}

function submitRuleSave(): void {
  const clean = ruleSaveName.value.trim();
  if (!clean) return;
  emit("saveCleaningRule", clean);
  ruleSaveOpen.value = false;
  ruleSaveName.value = "";
}

function cancelRuleSave(): void {
  ruleSaveOpen.value = false;
  ruleSaveName.value = "";
}

const formatPresets = computed(() => [
  {
    key: "csv",
    label: props.lang === "zh" ? "CSV 任务表" : "CSV ETL Sheet",
    hint:
      props.lang === "zh"
        ? "按 CSV/TSV 行解析任务：识别任务名列、目标表列与 SQL/源表列，自动去掉周期后缀（如 _2h、_d）并忽略表头注释。"
        : "Parse rows as ETL tasks: detect task name, target table, and SQL or source table columns; strip schedule suffixes such as _2h or _d.",
  },
  {
    key: "python",
    label: props.lang === "zh" ? "PySpark / Python" : "PySpark / Python",
    hint:
      props.lang === "zh"
        ? "从 Python/PySpark/Shell 脚本中提取 spark.table、read.table、saveAsTable、insertInto 及 SQL 字符串里的读写表和字段映射。"
        : "Extract read/write tables and column mappings from Python, PySpark, or Shell scripts including spark.table, saveAsTable, insertInto, and embedded SQL.",
  },
  {
    key: "json",
    label: props.lang === "zh" ? "JSON / 映射文档" : "JSON / Mapping Doc",
    hint:
      props.lang === "zh"
        ? "从 JSON/YAML/Markdown/XML 映射文档中提取目标表、源表列表、字段映射表达式与血缘说明，输出标准任务结构。"
        : "Extract target tables, source tables, column mapping expressions, and lineage notes from JSON, YAML, Markdown, or XML mapping documents.",
  },
]);

function applyFormatPreset(hint: string): void {
  emit("update:customFormatHint", hint);
}

const heatPicker = ref<HTMLInputElement | null>(null);
const heatBusy = ref(false);
const heatReport = ref<QueryHeatReportView | null>(null);

async function loadQueryHeat(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    heatReport.value = null;
    return;
  }
  try {
    heatReport.value = await queryHeatGet({ project_root: root });
  } catch {
    heatReport.value = null;
  }
}

async function onPickHeatFile(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  const root = projectRoot.value;
  if (!file || !root || heatBusy.value) return;
  heatBusy.value = true;
  try {
    const content = await file.text();
    const res = await queryHeatImport({
      project_root: root,
      content,
      filename: file.name,
    });
    heatReport.value = res;
    showToast(
      props.lang === "en"
        ? `Parsed ${res.total_queries_parsed} queries (${res.hot_count} hot, ${res.zombie_count} zombie)`
        : `已解析 ${res.total_queries_parsed} 条查询（热表 ${res.hot_count}，僵尸表 ${res.zombie_count}）`,
      { tone: "success" },
    );
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  } finally {
    heatBusy.value = false;
  }
}

onMounted(() => {
  void loadQueryHeat();
});

watch(projectRoot, () => {
  void loadQueryHeat();
});

function onDropFiles(event: DragEvent): void {
  dragOver.value = false;
  if (props.busy) return;
  const list = event.dataTransfer?.files;
  if (list && list.length) emit("dropFiles", list);
}

function staleOf(id: string): LineageStaleInfo | null {
  return props.staleInfo.find((item) => item.id === id && item.stale) ?? null;
}

function fileKb(content: string): string {
  const kb = content.length / 1024;
  return kb >= 1 ? kb.toFixed(1) : kb.toFixed(2);
}

function onSelectCatalogTab(): void {
  emit("update:sideTab", "catalog");
  if (!props.catalogOverview) emit("refreshCatalog");
}

function onChangeDirection(dir: "both" | "upstream" | "downstream"): void {
  emit("update:egoDirection", dir);
  if (props.activeEgo) emit("openEgo", props.activeEgo.focus_table);
}

function onChangeDepth(depth: 1 | 2 | 3): void {
  emit("update:egoDepth", depth);
  if (props.activeEgo) emit("openEgo", props.activeEgo.focus_table);
}

function onChangeMaxNodes(cap: 40 | 60 | 100): void {
  emit("update:egoMaxNodes", cap);
  if (props.activeEgo) emit("openEgo", props.activeEgo.focus_table);
}

function onCsvModeChange(fileId: number, event: Event): void {
  const value = (event.target as HTMLSelectElement).value as CsvMappingConfig["mode"];
  emit("updateCsvMapping", fileId, { mode: value });
}

function onCsvColChange(fileId: number, field: "nameCol" | "sqlCol", event: Event): void {
  const value = Number((event.target as HTMLSelectElement).value);
  emit("updateCsvMapping", fileId, { [field]: value });
}

const sourceSearch = ref("");
const previewFileId = ref<number | null>(null);
const copiedFileId = ref<number | null>(null);
let copiedFileTimer: number | null = null;

function countOccurrences(text: string, query: string): number {
  if (!query) return 0;
  const hay = text.toLowerCase();
  const needle = query.toLowerCase();
  let count = 0;
  let pos = 0;
  while ((pos = hay.indexOf(needle, pos)) !== -1) {
    count += 1;
    pos += needle.length;
  }
  return count;
}

const filteredFiles = computed(() => {
  const q = sourceSearch.value.trim();
  if (!q) return props.files;
  const ql = q.toLowerCase();
  return props.files.filter(
    (f) => f.name.toLowerCase().includes(ql) || f.content.toLowerCase().includes(ql),
  );
});

const totalMatchStats = computed(() => {
  const q = sourceSearch.value.trim();
  if (!q) return null;
  let matches = 0;
  let filesMatched = 0;
  for (const f of props.files) {
    const n = countOccurrences(f.content, q) + (f.name.toLowerCase().includes(q.toLowerCase()) ? 1 : 0);
    if (n > 0) {
      matches += n;
      filesMatched += 1;
    }
  }
  return { matches, filesMatched };
});

function togglePreview(fileId: number): void {
  previewFileId.value = previewFileId.value === fileId ? null : fileId;
}

function snippetLines(content: string): Array<{ num: number; text: string; hit: boolean }> {
  const q = sourceSearch.value.trim().toLowerCase();
  const raw = content.split(/\r?\n/);
  const maxLines = 120;
  const out: Array<{ num: number; text: string; hit: boolean }> = [];
  for (let i = 0; i < raw.length && out.length < maxLines; i++) {
    const line = raw[i];
    const hit = q ? line.toLowerCase().includes(q) : false;
    if (!q || hit) {
      out.push({ num: i + 1, text: line, hit });
    }
  }
  return out;
}

async function copySqlSnippet(file: LineageInputFile): Promise<void> {
  const payload = `-- Source: ${file.name}\n${file.content}`;
  try {
    if (!(await tryCopyText(payload))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    copiedFileId.value = file.id;
    if (copiedFileTimer !== null) window.clearTimeout(copiedFileTimer);
    copiedFileTimer = window.setTimeout(() => { copiedFileId.value = null; }, 1600);
    toast(t("lineageSourceCopied", file.name));
  } catch {
    toast(t("lineageTableCopyFailed"));
  }
}
</script>

<template>
  <aside class="lineage-side">
    <div class="lineage-side-tabs" role="tablist">
      <button
        type="button"
        role="tab"
        class="lineage-side-tab"
        :class="{ active: sideTab === 'sources' }"
        :aria-selected="sideTab === 'sources'"
        @click="emit('update:sideTab', 'sources')"
      >
        <span>{{ t("lineageTabSources") }}</span>
        <span v-if="files.length" class="lineage-tab-count">{{ files.length }}</span>
      </button>
      <button
        type="button"
        role="tab"
        class="lineage-side-tab"
        :class="{ active: sideTab === 'saved' }"
        :aria-selected="sideTab === 'saved'"
        @click="emit('update:sideTab', 'saved')"
      >
        <span>{{ t("lineageTabSaved") }}</span>
        <span v-if="saved.length" class="lineage-tab-count">{{ saved.length }}</span>
      </button>
      <button
        type="button"
        role="tab"
        class="lineage-side-tab"
        :class="{ active: sideTab === 'catalog' }"
        :aria-selected="sideTab === 'catalog'"
        @click="onSelectCatalogTab"
      >
        <span>{{ t("lineageTabCatalog") }}</span>
        <span v-if="catalogOverview?.total_tables" class="lineage-tab-count tabular">{{ catalogOverview.total_tables }}</span>
      </button>
    </div>

    <div v-show="sideTab === 'sources'" class="lineage-side-pane">
      <section v-if="catalogSqlSummary && catalogSqlSummary.total > 0" class="lineage-card">
        <div class="lineage-card-head">
          <div>
            <h2 class="section-title">{{ t("lineageAutoExtractCompact", catalogSqlSummary.total) }}</h2>
            <p class="section-note">{{ t("lineageAutoExtractHint", catalogSqlSummary.view_count, catalogSqlSummary.routine_count) }}</p>
          </div>
        </div>
        <div v-if="hasAiQualitySummary" class="agent-step-card">
          <div class="lineage-saved-rules-list">
            <span v-if="aiBatchTotal" class="chip mono">
              {{ lang === "zh" ? `AI 清洗 ${aiBatchSucceeded ?? 0}/${aiBatchTotal} 批` : `AI ${aiBatchSucceeded ?? 0}/${aiBatchTotal} batches` }}
            </span>
            <span v-if="aiBatchFallback" class="chip mono">
              {{ lang === "zh" ? `回退静态 ${aiBatchFallback} 批` : `Fallback ${aiBatchFallback}` }}
            </span>
            <span v-if="aiDroppedSegments" class="chip mono">
              {{ lang === "zh" ? `丢弃片段 ${aiDroppedSegments}` : `Dropped ${aiDroppedSegments}` }}
            </span>
            <span v-if="normalizedTasks?.length" class="chip mono">
              {{ lang === "zh" ? `产出 ${normalizedTasks.length} 条标准任务` : `${normalizedTasks.length} tasks` }}
            </span>
          </div>
          <div v-if="normalizedTasks?.length || hasFallbackOrWarnings" class="lineage-paste-foot">
            <button
              v-if="normalizedTasks?.length"
              type="button"
              class="btn btn-sm btn-quiet"
              @click="showNormalizedPreview = !showNormalizedPreview"
            >
              {{ showNormalizedPreview ? (lang === "zh" ? "收起标准任务" : "Hide tasks") : (lang === "zh" ? `预览标准任务 (${normalizedTasks.length})` : `Preview tasks (${normalizedTasks.length})`) }}
            </button>
            <button
              v-if="hasFallbackOrWarnings"
              type="button"
              class="btn btn-sm"
              @click="emit('askAiDeepDive')"
            >
              <Icon name="spark" :size="12" />
              <span>{{ lang === "zh" ? "发给 AI 工作台深挖" : "Deep dive in AI" }}</span>
            </button>
          </div>
          <div v-if="showNormalizedPreview && normalizedTasks?.length" class="lineage-saved-rules-list">
            <div v-for="(task, idx) in normalizedTasks.slice(0, 12)" :key="idx" class="section-note mono">
              {{ task.task_name }} → {{ task.target_table }} ← {{ task.source_tables.length }}{{ lang === "zh" ? " 源表" : " src" }}
              <span v-if="task.confidence != null"> ({{ Math.round(task.confidence * 100) }}%)</span>
            </div>
          </div>
        </div>

        <div class="lineage-run-bar">
          <span class="lineage-run-hint"></span>
          <button
            class="btn btn-sm btn-primary"
            type="button"
            :disabled="busy || catalogExtractBusy"
            @click="emit('autoExtractCatalog')"
          >
            <Icon :name="catalogExtractBusy ? 'scan' : 'sparkles'" :size="12" />
            <span>{{ catalogExtractBusy ? t("lineageAnalyzingShort") : t("lineageAutoExtractCompact", catalogSqlSummary.total) }}</span>
          </button>
        </div>
      </section>
      <section
        class="lineage-card lineage-drop-card"
        :class="{ 'is-drag-over': dragOver }"
        @dragover.prevent="dragOver = true"
        @dragleave.self="dragOver = false"
        @drop.prevent="onDropFiles"
      >
        <div class="lineage-card-head">
          <div>
            <h2 class="section-title">{{ t("lineageSourceFilesTitle") }}</h2>
          </div>
          <div class="lineage-file-actions">
            <input
              ref="picker"
              class="lineage-file-input"
              type="file"
              multiple
              accept=".sql,.csv,.tsv,.json,.jsonl,.log,.yaml,.yml,.py,.sh,.md,.txt,.xml,.hql,.ddl,.dml,.markdown,.xlsx"
              @change="emit('pickFiles', $event)"
            />
            <input
              ref="heatPicker"
              class="lineage-file-input"
              type="file"
              accept=".jsonl,.json,.csv,.log,.sql"
              @change="onPickHeatFile"
            />
            <button class="btn btn-sm" type="button" :disabled="busy" @click="picker?.click()">
              <Icon name="file" :size="13" />
              <span>{{ t("lineagePickFiles") }}</span>
            </button>
            <button
              class="btn btn-sm btn-quiet"
              type="button"
              :disabled="busy || heatBusy || !projectRoot"
              @click="heatPicker?.click()"
            >
              <Icon name="barChart" :size="13" />
              <span>{{ heatBusy ? (lang === "en" ? "Importing..." : "导入中...") : (lang === "en" ? "Import Query Log" : "导入查询日志（表热度）") }}</span>
            </button>
            <button
              v-if="files.length"
              class="btn btn-sm btn-quiet"
              type="button"
              :disabled="busy"
              @click="emit('clearFiles')"
            >
              {{ t("lineageClearFiles") }}
            </button>
          </div>
        </div>
        <button
          v-if="!files.length"
          type="button"
          class="lineage-dropzone"
          :class="{ 'is-drag-over': dragOver }"
          :disabled="busy"
          @click="picker?.click()"
        >
          <Icon name="download" :size="18" />
          <span>{{ dragOver ? t("lineageDropActive") : t("lineageDropTitle") }}</span>
          <span class="muted" style="font-size: 11px;">SQL / CSV / dbt manifest.json / DolphinScheduler JSON</span>
        </button>
        <div v-if="heatReport" style="display:flex;flex-wrap:wrap;align-items:center;gap:6px;margin-top:8px;">
          <span class="chip tabular">{{ lang === "en" ? `Hot ${heatReport.hot_count}` : `热表 ${heatReport.hot_count}` }}</span>
          <span class="chip tabular">{{ lang === "en" ? `Warm ${heatReport.warm_count}` : `温表 ${heatReport.warm_count}` }}</span>
          <span class="chip tabular">{{ lang === "en" ? `Cold ${heatReport.cold_count}` : `冷表 ${heatReport.cold_count}` }}</span>
          <span class="chip tabular">{{ lang === "en" ? `Zombie ${heatReport.zombie_count}` : `僵尸表 ${heatReport.zombie_count}` }}</span>
          <span
            v-for="(j, ji) in heatReport.frequent_joins.slice(0, 3)"
            :key="`${j.left_table}-${j.right_table}-${ji}`"
            class="badge mono tabular"
          >{{ j.left_table }} ⋈ {{ j.right_table }} ({{ j.frequency }})</span>
        </div>
        <div v-if="files.length" class="lineage-source-search-bar">
          <div class="lineage-table-search-wrap">
            <Icon name="search" :size="12" />
            <input
              v-model="sourceSearch"
              type="search"
              class="input lineage-table-search"
              :placeholder="t('lineageSourceSearchPlaceholder')"
            />
          </div>
          <span v-if="totalMatchStats" class="section-note tabular lineage-source-match">
            {{ t("lineageSourceMatchCount", totalMatchStats.matches, totalMatchStats.filesMatched) }}
          </span>
        </div>
        <div v-if="files.length && filteredFiles.length" class="lineage-file-list">
          <div v-for="file in filteredFiles" :key="file.id" class="lineage-file-item">
            <div class="lineage-file-chip">
              <span class="mono lineage-file-name">{{ file.name }}</span>
              <span class="section-note lineage-file-meta">{{ t("lineageFileSize", fileKb(file.content)) }}</span>
              <span v-if="csvMappings[file.id]" class="badge lineage-chip lineage-chip-parsed">
                {{ csvMappings[file.id].sqlCount > 0 ? t("lineageCsvSqlBadge", csvMappings[file.id].sqlCount, csvMappings[file.id].rowCount) : t("lineageCsvHeaderBadge", csvMappings[file.id].headers.length) }}
              </span>
              <button
                type="button"
                class="btn btn-sm btn-quiet"
                :title="t('lineageSourceCopySql')"
                @click="copySqlSnippet(file)"
              >
                <Icon :name="copiedFileId === file.id ? 'check' : 'copy'" :size="12" />
              </button>
              <button
                type="button"
                class="btn btn-sm btn-quiet"
                :aria-expanded="previewFileId === file.id || Boolean(sourceSearch.trim())"
                @click="togglePreview(file.id)"
              >
                {{ previewFileId === file.id ? t("lineageSourcePreviewClose") : t("lineageSourcePreview") }}
              </button>
              <button
                v-if="csvMappings[file.id]"
                type="button"
                class="btn btn-sm btn-quiet"
                :disabled="busy"
                @click="emit('updateCsvMapping', file.id, { expanded: !csvMappings[file.id].expanded })"
              >
                {{ t("lineageCsvMapBtn") }}
              </button>
              <button
                type="button"
                class="btn btn-sm btn-quiet"
                :disabled="busy"
                :aria-label="`${t('lineageRemoveFile')} ${file.name}`"
                @click="emit('removeFile', file.id)"
              >
                <Icon name="close" :size="12" />
              </button>
            </div>
            <div v-if="previewFileId === file.id || sourceSearch.trim()" class="lineage-source-snippet">
              <div class="lineage-source-snippet-head">
                <span class="mono section-note">{{ file.name }}</span>
                <button type="button" class="btn btn-sm btn-quiet" @click="copySqlSnippet(file)">
                  <Icon :name="copiedFileId === file.id ? 'check' : 'copy'" :size="11" />
                  <span>{{ t("lineageSourceCopySql") }}</span>
                </button>
              </div>
              <div class="lineage-source-code mono">
                <div
                  v-for="row in snippetLines(file.content)"
                  :key="row.num"
                  class="lineage-code-line"
                  :class="{ 'is-hit': row.hit }"
                >
                  <span class="lineage-code-ln tabular">{{ row.num }}</span>
                  <span class="lineage-code-txt">{{ row.text || " " }}</span>
                </div>
              </div>
            </div>
            <div v-if="csvMappings[file.id]?.expanded" class="lineage-csv-map-panel">
              <label class="lineage-csv-map-field">
                <span>{{ t("lineageCsvModeLabel") }}</span>
                <select
                  class="select select-sm"
                  :value="csvMappings[file.id].mode"
                  @change="onCsvModeChange(file.id, $event)"
                >
                  <option value="auto">{{ t("lineageCsvModeAuto") }}</option>
                  <option value="sql-batch">{{ t("lineageCsvModeSqlBatch") }}</option>
                  <option value="header-only">{{ t("lineageCsvModeHeaderOnly") }}</option>
                </select>
              </label>
              <label v-if="csvMappings[file.id].mode === 'sql-batch'" class="lineage-csv-map-field">
                <span>{{ t("lineageCsvNameCol") }}</span>
                <select
                  class="select select-sm"
                  :value="csvMappings[file.id].nameCol"
                  @change="onCsvColChange(file.id, 'nameCol', $event)"
                >
                  <option v-for="(h, idx) in csvMappings[file.id].headers" :key="idx" :value="idx">{{ h || `#${idx + 1}` }}</option>
                </select>
              </label>
              <label v-if="csvMappings[file.id].mode === 'sql-batch'" class="lineage-csv-map-field">
                <span>{{ t("lineageCsvSqlCol") }}</span>
                <select
                  class="select select-sm"
                  :value="csvMappings[file.id].sqlCol"
                  @change="onCsvColChange(file.id, 'sqlCol', $event)"
                >
                  <option v-for="(h, idx) in csvMappings[file.id].headers" :key="idx" :value="idx">{{ h || `#${idx + 1}` }}</option>
                </select>
              </label>
            </div>
          </div>
        </div>
        <p v-else-if="files.length" class="section-note lineage-file-empty">{{ t("lineageSourceFilterEmpty") }}</p>
        <p v-else class="section-note lineage-file-empty">{{ t("lineageNeedFiles") }}</p>
        <div class="lineage-paste">
          <input
            class="input"
            type="text"
            :value="pasteName"
            :placeholder="t('lineagePasteName')"
            :aria-label="t('lineagePasteName')"
            :disabled="busy"
            @input="emit('update:pasteName', ($event.target as HTMLInputElement).value)"
          />
          <textarea
            class="input lineage-paste-area"
            rows="4"
            :value="pasteContent"
            :placeholder="t('lineagePastePlaceholder')"
            :aria-label="t('lineagePastePlaceholder')"
            :disabled="busy"
            @input="emit('update:pasteContent', ($event.target as HTMLTextAreaElement).value)"
          ></textarea>
          <div class="lineage-paste-foot">
            <button class="btn btn-sm btn-primary" type="button" :disabled="busy || !pasteContent.trim()" @click="emit('analyzePasted')">
              <Icon :name="busy ? 'scan' : 'play'" :size="12" />
              <span>{{ busy ? t("lineageAnalyzingShort") : t("lineageAnalyzePasted") }}</span>
            </button>
            <button class="btn btn-sm" type="button" :disabled="busy || !pasteContent.trim()" @click="emit('addPasted')">
              {{ t("lineageAddPaste") }}
            </button>
            <button
              v-if="hasProjectRoot"
              class="btn btn-sm"
              type="button"
              :disabled="busy"
              @click="toggleSavedSqlPicker"
            >
              <Icon name="file" :size="12" />
              <span>{{ lang === "zh" ? "从已保存 SQL 选取" : "Pick Saved SQL" }}</span>
            </button>
          </div>
          <div v-if="showSavedSqlPicker" class="agent-step-card">
            <p v-if="savedSqlLoading" class="section-note">{{ lang === "zh" ? "正在读取常用 SQL…" : "Loading saved SQL..." }}</p>
            <p v-else-if="!savedSqlItems.length" class="section-note">{{ lang === "zh" ? "暂无已保存 SQL（可在查询台或 AI 工作台保存）" : "No saved SQL yet" }}</p>
            <div v-else class="lineage-saved-rules-list">
              <button
                v-for="item in savedSqlItems"
                :key="item.path"
                type="button"
                class="lineage-history-chip mono"
                :disabled="busy"
                @click="pickSavedSql(item)"
              >
                {{ item.title }}
              </button>
            </div>
          </div>
        </div>
      </section>

      <section class="lineage-card">
        <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
          <GovSwitch
            :model-value="useAi"
            :label="providerReady ? (lang === 'zh' ? 'AI 主导解析（自定义格式清洗）' : 'AI-First Parsing (Custom Format Cleaning)') : t('lineageUseAi')"
            :aria-label="providerReady ? (lang === 'zh' ? 'AI 主导解析（自定义格式清洗）' : 'AI-First Parsing (Custom Format Cleaning)') : t('lineageUseAi')"
            :disabled="busy || !providerReady"
            @update:model-value="emit('update:useAi', $event)"
          />
          <span v-if="providerReady && aiModelLabel" class="badge lineage-chip mono">{{ aiModelLabel }}</span>
          <button
            v-else-if="!providerReady"
            type="button"
            class="btn btn-sm btn-quiet"
            @click="state.settingsSection = 'ai'; state.settingsOpen = true"
          >
            {{ lang === "zh" ? "去配置 AI" : "Configure AI" }}
          </button>
        </div>
        <p v-if="!providerReady" class="section-note">
          {{ t("lineageAiNoProviderHint") }}
        </p>
        <div
          v-if="useAi && providerReady"
          class="lineage-format-box"
        >
          <div class="lineage-format-head">
            <span class="section-note lineage-format-title">
              {{ lang === "zh" ? "自定义格式 / 清洗说明（可选）" : "Custom Format / Cleaning Hint (optional)" }}
            </span>
            <div class="lineage-format-actions">
              <button
                type="button"
                class="btn btn-sm btn-quiet"
                :disabled="busy || !customFormatHint?.trim() || !hasProjectRoot"
                @click="openRuleSave"
              >
                {{ lang === "zh" ? "保存到项目" : "Save to Project" }}
              </button>
              <button
                v-if="customFormatHint"
                type="button"
                class="btn btn-sm btn-quiet"
                :disabled="busy"
                @click="emit('update:customFormatHint', '')"
              >
                {{ lang === "zh" ? "清空" : "Clear" }}
              </button>
            </div>
          </div>
          <div v-if="ruleSaveOpen" class="lineage-rule-save-row">
            <input
              v-model="ruleSaveName"
              class="input input-sm"
              type="text"
              :placeholder="lang === 'zh' ? '规则名称，如：数仓 CSV 任务表' : 'Rule name, e.g. DW CSV ETL Sheet'"
              :aria-label="lang === 'zh' ? '清洗规则名称' : 'Cleaning rule name'"
              @keydown.enter.prevent="submitRuleSave"
              @keydown.esc.prevent="cancelRuleSave"
            />
            <button type="button" class="btn btn-sm btn-primary" :disabled="!ruleSaveName.trim()" @click="submitRuleSave">
              {{ lang === "zh" ? "保存" : "Save" }}
            </button>
            <button type="button" class="btn btn-sm btn-quiet" @click="cancelRuleSave">
              {{ lang === "zh" ? "取消" : "Cancel" }}
            </button>
          </div>
          <div v-if="suggestedCleaningRule" class="lineage-saved-rules-head">
            <span class="section-note">
              {{ lang === "zh" ? `文件名匹配规则「${suggestedCleaningRule.name}」` : `Filename matches rule "${suggestedCleaningRule.name}"` }}
            </span>
            <button
              type="button"
              class="btn btn-sm btn-quiet"
              :disabled="busy"
              @click="emit('selectCleaningRule', suggestedCleaningRule)"
            >
              {{ lang === "zh" ? "应用规则" : "Apply" }}
            </button>
          </div>
          <div v-if="savedCleaningRules && savedCleaningRules.length > 0" class="lineage-saved-rules">
            <div class="lineage-saved-rules-head">
              <span class="section-note">{{ lang === "zh" ? "项目已保存规则" : "Project Rules" }}</span>
              <span class="section-note mono">.dbcanon/lineage-cleaning-rules.json</span>
            </div>
            <div class="lineage-saved-rules-list">
              <div
                v-for="rule in savedCleaningRules"
                :key="rule.id"
                class="lineage-rule-pill"
                :class="{ active: activeCleaningRuleId === rule.id }"
              >
                <button
                  type="button"
                  class="lineage-rule-pill-btn"
                  :disabled="busy"
                  :title="rule.hint"
                  @click="emit('selectCleaningRule', rule)"
                >
                  {{ rule.name }}
                </button>
                <button
                  type="button"
                  class="lineage-rule-pill-del"
                  :disabled="busy"
                  :aria-label="lang === 'zh' ? `删除规则 ${rule.name}` : `Delete rule ${rule.name}`"
                  @click.stop="emit('deleteCleaningRule', rule.id)"
                >
                  ×
                </button>
              </div>
            </div>
          </div>
          <div class="lineage-preset-row">
            <button
              v-for="preset in formatPresets"
              :key="preset.key"
              type="button"
              class="lineage-history-chip"
              :class="{ active: customFormatHint === preset.hint }"
              :disabled="busy"
              @click="applyFormatPreset(preset.hint)"
            >
              {{ preset.label }}
            </button>
          </div>
          <textarea
            class="input"
            rows="2"
            :value="customFormatHint ?? ''"
            :placeholder="lang === 'zh' ? '例如：第 1 列是目标表，第 3 列是 SQL，去掉 _2h 周期后缀' : 'e.g. col 1 is target table, col 3 is SQL, strip _2h schedule suffix'"
            :aria-label="lang === 'zh' ? '自定义格式与清洗说明' : 'Custom format and cleaning hint'"
            :disabled="busy"
            @input="emit('update:customFormatHint', ($event.target as HTMLTextAreaElement).value)"
          ></textarea>
        </div>
        <div
          v-if="aiError"
          class="lineage-ai-notice"
          role="alert"
          style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;margin-top:6px;"
        >
          <span>{{ aiError }}</span>
          <div style="display:flex;gap:6px;flex-shrink:0;">
            <button
              type="button"
              class="btn btn-sm"
              :disabled="busy"
              @click="files.length ? emit('analyze') : emit('autoExtractCatalog')"
            >
              {{ lang === "zh" ? "重试" : "Retry" }}
            </button>
            <button
              v-if="/auth|key|config|disabled|provider|401|403/i.test(aiError)"
              type="button"
              class="btn btn-sm btn-quiet"
              @click="state.settingsSection = 'ai'; state.settingsOpen = true"
            >
              {{ lang === "zh" ? "AI 设置" : "AI Settings" }}
            </button>
          </div>
        </div>

        <div v-if="hasAiQualitySummary" class="agent-step-card">
          <div class="lineage-saved-rules-list">
            <span v-if="aiBatchTotal" class="chip mono">
              {{ lang === "zh" ? `AI 清洗 ${aiBatchSucceeded ?? 0}/${aiBatchTotal} 批` : `AI ${aiBatchSucceeded ?? 0}/${aiBatchTotal} batches` }}
            </span>
            <span v-if="aiBatchFallback" class="chip mono">
              {{ lang === "zh" ? `回退静态 ${aiBatchFallback} 批` : `Fallback ${aiBatchFallback}` }}
            </span>
            <span v-if="aiDroppedSegments" class="chip mono">
              {{ lang === "zh" ? `丢弃片段 ${aiDroppedSegments}` : `Dropped ${aiDroppedSegments}` }}
            </span>
            <span v-if="normalizedTasks?.length" class="chip mono">
              {{ lang === "zh" ? `产出 ${normalizedTasks.length} 条标准任务` : `${normalizedTasks.length} tasks` }}
            </span>
          </div>
          <div v-if="normalizedTasks?.length || hasFallbackOrWarnings" class="lineage-paste-foot">
            <button
              v-if="normalizedTasks?.length"
              type="button"
              class="btn btn-sm btn-quiet"
              @click="showNormalizedPreview = !showNormalizedPreview"
            >
              {{ showNormalizedPreview ? (lang === "zh" ? "收起标准任务" : "Hide tasks") : (lang === "zh" ? `预览标准任务 (${normalizedTasks.length})` : `Preview tasks (${normalizedTasks.length})`) }}
            </button>
            <button
              v-if="hasFallbackOrWarnings"
              type="button"
              class="btn btn-sm"
              @click="emit('askAiDeepDive')"
            >
              <Icon name="spark" :size="12" />
              <span>{{ lang === "zh" ? "发给 AI 工作台深挖" : "Deep dive in AI" }}</span>
            </button>
          </div>
          <div v-if="showNormalizedPreview && normalizedTasks?.length" class="lineage-saved-rules-list">
            <div v-for="(task, idx) in normalizedTasks.slice(0, 12)" :key="idx" class="section-note mono">
              {{ task.task_name }} → {{ task.target_table }} ← {{ task.source_tables.length }}{{ lang === "zh" ? " 源表" : " src" }}
              <span v-if="task.confidence != null"> ({{ Math.round(task.confidence * 100) }}%)</span>
            </div>
          </div>
        </div>

        <div class="lineage-run-bar">
          <span class="lineage-run-hint">
            <span v-if="files.length" class="badge lineage-chip lineage-chip-parsed">{{ t("lineageAnalyzeCount", files.length) }}</span>
            <span v-else>{{ runHint }}</span>
          </span>
          <button class="btn btn-primary" type="button" :disabled="busy || !files.length" @click="emit('analyze')">
            <Icon :name="busy ? 'scan' : 'play'" :size="13" />
            <span>{{ busy ? t("lineageAnalyzingShort") : t("lineageAnalyze") }}</span>
          </button>
        </div>

        <div v-if="busy && analyzeProgress" class="lineage-progress-card" role="status" aria-live="polite">
          <div class="lineage-progress-top">
            <span class="badge lineage-chip mono">{{ progressPhaseLabel }}</span>
            <span class="lineage-progress-metrics tabular">
              <strong>{{ progressPercent }}%</strong>
              <span>{{ analyzeElapsedSec ?? 0 }}s</span>
            </span>
          </div>
          <div class="lineage-progress-track">
            <div class="lineage-progress-fill" :style="{ width: `${progressPercent}%` }"></div>
          </div>
          <div class="lineage-progress-meta">
            <span class="lineage-progress-msg">{{ analyzeProgress.message }}</span>
            <span v-if="analyzeProgress.cleaned_tasks > 0" class="tabular">
              {{ lang === "zh" ? `已清洗 ${analyzeProgress.cleaned_tasks} 条任务` : `${analyzeProgress.cleaned_tasks} tasks cleaned` }}
            </span>
          </div>
        </div>
      </section>
    </div>

    <div v-show="sideTab === 'saved'" class="lineage-side-pane">
      <section class="lineage-card">
        <div class="lineage-card-head">
          <div>
            <h2 class="section-title">{{ t("lineageSavedTitle") }}</h2>
          </div>
        </div>
        <input
          class="input"
          type="search"
          :value="savedQuery"
          :placeholder="t('lineageSavedSearch')"
          :aria-label="t('lineageSavedSearch')"
          @input="emit('update:savedQuery', ($event.target as HTMLInputElement).value); emit('searchSaved')"
        />
        <p v-if="!visibleSaved.length" class="section-note lineage-file-empty">{{ t("lineageSavedEmpty") }}</p>
        <div v-else class="lineage-saved-list">
          <article
            v-for="entry in visibleSaved"
            :key="entry.id"
            class="lineage-saved-item"
            :class="{ active: entry.id === currentId }"
          >
            <div class="lineage-saved-head">
              <strong class="mono lineage-saved-name">{{ entry.name }}</strong>
              <span v-if="staleOf(entry.id)" class="badge lineage-chip lineage-chip-warn">
                <Icon name="alert" :size="12" />
                <span>{{ t("lineageStaleBadge") }}</span>
              </span>
            </div>
            <p class="section-note lineage-saved-meta">
              {{ formatStamp(entry.updated_at, lang) }} ·
              {{ t("lineageSavedCounts", entry.node_count, entry.edge_count) }}
            </p>
            <div class="lineage-saved-actions">
              <button class="btn btn-sm" type="button" :disabled="busy" @click="emit('openSaved', entry)">
                {{ t("lineageSavedOpen") }}
              </button>
              <button class="btn btn-sm btn-quiet" type="button" :disabled="busy" @click="emit('deleteSaved', entry)">
                <Icon name="trash" :size="12" />
                <span>{{ t("lineageSavedDelete") }}</span>
              </button>
            </div>
          </article>
        </div>
      </section>
    </div>

    <div v-show="sideTab === 'catalog'" class="lineage-side-pane">
      <section class="lineage-card">
        <div class="lineage-card-head">
          <div>
            <h2 class="section-title">{{ t("lineageCatalogTitle") }}</h2>
            <p v-if="catalogOverview" class="section-note tabular">
              {{ t("lineageCatalogMeta", catalogOverview.total_tables, catalogOverview.total_edges, catalogOverview.domains.length) }}
            </p>
          </div>
          <span v-if="catalogOverview?.is_large_catalog" class="badge lineage-chip lineage-chip-parsed">
            {{ t("lineageCatalogLargeBadge") }}
          </span>
        </div>

        <div v-if="catalogGuideOpen" class="lineage-catalog-guide" role="note">
          <div class="lineage-catalog-guide-head">
            <strong>{{ t("lineageCatalogGuideTitle") }}</strong>
            <button
              type="button"
              class="btn btn-sm btn-quiet"
              :aria-label="t('close')"
              @click="catalogGuideOpen = false"
            >
              <Icon name="close" :size="12" />
            </button>
          </div>
          <p class="section-note">{{ t("lineageCatalogGuideBody") }}</p>
        </div>

        <div class="lineage-ego-controls">
          <div class="lineage-ego-search-row">
            <input
              class="input"
              type="search"
              list="lineage-table-options"
              :value="egoFocusQuery"
              :placeholder="t('lineageCatalogSearchPlaceholder')"
              @input="emit('update:egoFocusQuery', ($event.target as HTMLInputElement).value)"
              @keydown.enter="emit('openEgo', egoFocusQuery)"
            />
            <datalist id="lineage-table-options">
              <option v-for="tbl in egoTableOptions" :key="tbl" :value="tbl"></option>
            </datalist>
            <button
              class="btn btn-sm btn-primary"
              type="button"
              :disabled="busy || !egoFocusQuery.trim()"
              @click="emit('openEgo', egoFocusQuery)"
            >
              {{ t("lineageCatalogFocusRun") }}
            </button>
          </div>
          <div class="lineage-ego-pills">
            <span class="lineage-ego-pill-label">{{ t("lineageCatalogDirLabel") }}</span>
            <button
              type="button"
              class="export-aikb-pill"
              :class="{ active: egoDirection === 'both' }"
              @click="onChangeDirection('both')"
            >
              {{ t("lineageCatalogDirBoth") }}
            </button>
            <button
              type="button"
              class="export-aikb-pill"
              :class="{ active: egoDirection === 'upstream' }"
              @click="onChangeDirection('upstream')"
            >
              {{ t("lineageCatalogDirUp") }}
            </button>
            <button
              type="button"
              class="export-aikb-pill"
              :class="{ active: egoDirection === 'downstream' }"
              @click="onChangeDirection('downstream')"
            >
              {{ t("lineageCatalogDirDown") }}
            </button>
          </div>
          <div class="lineage-ego-pills">
            <span class="lineage-ego-pill-label">{{ t("lineageCatalogDepthLabel") }}</span>
            <button
              v-for="d in ([1, 2, 3] as const)"
              :key="d"
              type="button"
              class="export-aikb-pill mono"
              :class="{ active: egoDepth === d }"
              @click="onChangeDepth(d)"
            >
              {{ t("lineageCatalogDepth", d) }}
            </button>
            <span class="lineage-ego-pill-label">{{ t("lineageCatalogCapLabel") }}</span>
            <button
              v-for="cap in ([40, 60, 100] as const)"
              :key="cap"
              type="button"
              class="export-aikb-pill mono"
              :class="{ active: egoMaxNodes === cap }"
              @click="onChangeMaxNodes(cap)"
            >
              {{ t("lineageCatalogMaxNodes", cap) }}
            </button>
          </div>
          <div v-if="egoHistory.length" class="lineage-history-row">
            <span class="section-note">{{ t("lineageHistoryLabel") }}</span>
            <button
              v-for="item in egoHistory"
              :key="item"
              type="button"
              class="lineage-history-chip mono"
              @click="emit('openEgo', item)"
            >
              {{ item }}
            </button>
          </div>

        </div>

        <template v-if="catalogOverview && (catalogOverview.domains.length || catalogOverview.hub_tables.length)">
          <div v-if="catalogOverview.health" class="lineage-scale-section">
            <div class="section-note">{{ t("lineageHealthTitle") }}</div>
            <div class="lineage-health-grid tabular">
              <span class="badge lineage-chip">{{ t("lineageHealthOrphans", catalogOverview.health.orphan_count) }}</span>
              <span class="badge lineage-chip">{{ t("lineageHealthDeadEnds", catalogOverview.health.dead_end_count) }}</span>
              <span
                class="badge lineage-chip"
                :class="catalogOverview.health.cycle_count > 0 ? 'lineage-chip-warn' : ''"
              >
                {{ t("lineageHealthCycles", catalogOverview.health.cycle_count) }}
              </span>
              <span
                class="badge lineage-chip"
                :class="catalogOverview.health.reverse_layer_count > 0 ? 'lineage-chip-warn' : ''"
              >
                {{ t("lineageHealthReverse", catalogOverview.health.reverse_layer_count) }}
              </span>
              <span
                class="badge lineage-chip"
                :class="catalogOverview.health.pii_unclassified_downstream_count > 0 ? 'lineage-chip-warn' : ''"
              >
                {{ t("lineageHealthPiiAlerts", catalogOverview.health.pii_unclassified_downstream_count) }}
              </span>
            </div>
          </div>

          <div v-if="catalogOverview.layer_distribution?.length" class="lineage-scale-section">
            <div class="section-note">{{ t("lineageLayersTitle") }}</div>
            <div class="lineage-domain-chips">
              <span
                v-for="item in catalogOverview.layer_distribution"
                :key="item.layer"
                class="semantic-table-chip"
              >
                <span class="mono">{{ item.layer }}</span>
                <span class="section-note tabular">{{ item.table_count }}</span>
              </span>
            </div>
          </div>

          <div v-if="catalogOverview.domains.length" class="lineage-scale-section">
            <div class="lineage-catalog-sec-head">
              <span class="section-note">{{ t("lineageCatalogDomainsTitle") }}</span>
              <button
                v-if="activeDomainFilter"
                type="button"
                class="btn btn-sm btn-quiet"
                @click="emit('update:activeDomainFilter', '')"
              >
                {{ t("lineageCatalogClearDomain") }}
              </button>
            </div>
            <div class="lineage-domain-chips">
              <button
                v-for="dom in catalogOverview.domains.slice(0, 12)"
                :key="dom.domain"
                type="button"
                class="semantic-table-chip"
                :class="{ active: activeDomainFilter === dom.domain }"
                @click="emit('update:activeDomainFilter', activeDomainFilter === dom.domain ? '' : dom.domain)"
              >
                <span class="mono">{{ dom.domain }}</span>
                <span class="section-note tabular">{{ dom.table_count }}</span>
              </button>
            </div>
          </div>

          <div v-if="catalogOverview.domain_flows.length" class="lineage-scale-section">
            <div class="section-note">{{ t("lineageCatalogFlowsTitle") }}</div>
            <div class="lineage-flow-list">
              <div
                v-for="(flow, fi) in catalogOverview.domain_flows.slice(0, 8)"
                :key="fi"
                class="lineage-flow-row mono tabular"
              >
                <span>{{ flow.from_domain }} → {{ flow.to_domain }}</span>
                <span class="section-note">{{ flow.edge_count }}</span>
              </div>
            </div>
          </div>

          <div class="lineage-scale-section">
            <div class="lineage-catalog-sec-head">
              <span class="section-note">{{ t("lineageCatalogHubsTitle") }}</span>
              <span class="section-note lineage-catalog-hubs-hint">{{ t("lineageCatalogHubsHint") }}</span>
            </div>
            <div class="lineage-hub-list">
              <button
                v-for="hub in filteredHubTables"
                :key="hub.table"
                type="button"
                class="lineage-hub-item"
                :class="{ active: activeEgo?.focus_table === hub.table }"
                @click="emit('openEgo', hub.table)"
              >
                <span class="lineage-hub-head-row">
                  <span class="lineage-hub-name mono">{{ hub.table }}</span>
                  <span class="lineage-hub-badges">
                    <span v-if="hub.risk_tier" class="badge lineage-chip mono">{{ hub.risk_tier }}</span>
                    <span v-if="hub.has_pii_risk" class="badge lineage-chip lineage-chip-warn">{{ t("govPiiConfirmed") }}</span>
                  </span>
                </span>
                <span class="section-note tabular">
                  {{ t("lineageCatalogHubMeta", hub.upstream_count, hub.downstream_count, hub.blast_radius) }}
                </span>
              </button>
            </div>
          </div>
        </template>
                <div v-else-if="!catalogBusy" class="dc-empty lineage-catalog-empty">
          <p class="dc-empty__hint">{{ t("lineageCatalogEmpty") }}</p>
          <button type="button" class="btn btn-sm btn-primary" @click="emit('update:sideTab', 'sources')">
            {{ t("lineageCatalogGoSources") }}
          </button>
        </div>
      </section>
    </div>
  </aside>
</template>

<style scoped>
.lineage-format-box {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--dc-line);
}

.lineage-format-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  flex-wrap: wrap;
}

.lineage-format-title {
  font-weight: 500;
  color: var(--dc-text-2);
}

.lineage-format-actions {
  display: flex;
  align-items: center;
  gap: 4px;
}

.lineage-rule-save-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.lineage-rule-save-row .input {
  flex: 1;
  min-width: 0;
}

.lineage-saved-rules {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 6px 8px;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-sm);
  background: var(--dc-inset);
}

.lineage-saved-rules-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  flex-wrap: wrap;
}

.lineage-saved-rules-list {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.lineage-rule-pill {
  display: inline-flex;
  align-items: center;
  border: 1px solid var(--dc-line);
  border-radius: 999px;
  background: var(--dc-surface);
  color: var(--dc-text-2);
  overflow: hidden;
  transition: border-color 0.15s ease, background 0.15s ease, color 0.15s ease;
}

.lineage-rule-pill:hover {
  border-color: var(--dc-line-strong);
  color: var(--dc-text);
}

.lineage-rule-pill.active {
  border-color: var(--dc-text);
  background: var(--dc-text);
  color: var(--dc-surface);
}

.lineage-rule-pill-btn {
  border: 0;
  background: transparent;
  color: inherit;
  font-size: 11px;
  line-height: 1.2;
  padding: 3px 6px 3px 9px;
  cursor: pointer;
}

.lineage-rule-pill-del {
  border: 0;
  background: transparent;
  color: inherit;
  opacity: 0.65;
  font-size: 12px;
  line-height: 1;
  padding: 3px 7px 3px 2px;
  cursor: pointer;
}

.lineage-rule-pill-del:hover {
  opacity: 1;
}

.lineage-preset-row {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.lineage-progress-card {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 8px;
  padding: 10px 12px;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-sm);
  background: var(--dc-inset);
}

.lineage-progress-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.lineage-progress-metrics {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 11px;
  color: var(--dc-text-2);
}

.lineage-progress-metrics strong {
  color: var(--dc-text);
  font-weight: 600;
}

.lineage-progress-track {
  position: relative;
  height: 5px;
  width: 100%;
  border-radius: 999px;
  background: var(--dc-line);
  overflow: hidden;
}

.lineage-progress-fill {
  height: 100%;
  border-radius: 999px;
  background: var(--dc-text);
  transition: width 0.35s ease;
}

.lineage-progress-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 11px;
  color: var(--dc-text-3);
}

.lineage-progress-msg {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
