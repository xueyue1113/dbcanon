<script setup lang="ts">
import { computed, ref } from "vue";
import GovSwitch from "../GovSwitch.vue";
import Icon from "../Icon.vue";
import { tryCopyText } from "../clipboard";
import type {
  CatalogLineageOverview,
  EgoLineageResult,
  HubTableRank,
  LineageIndexEntry,
  LineageCatalogSqlSummary,
  LineageStaleInfo,
} from "../api";
import type { Lang } from "../i18n";
import { state, t, toast, showToast } from "../state";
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
}>();

const picker = ref<HTMLInputElement | null>(null);
const dragOver = ref(false);
const catalogGuideOpen = ref(true);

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
            <p class="section-note">{{ t("lineageSourceFilesHint") }}</p>
          </div>
          <div class="lineage-file-actions">
            <input
              ref="picker"
              class="lineage-file-input"
              type="file"
              multiple
              accept=".sql,.csv,.tsv,.json,.jsonl,.yaml,.yml,.py,.sh,.md,.txt,.xml,.hql,.ddl,.dml,.markdown,.xlsx"
              @change="emit('pickFiles', $event)"
            />
            <button class="btn btn-sm" type="button" :disabled="busy" @click="picker?.click()">
              <Icon name="file" :size="13" />
              <span>{{ t("lineagePickFiles") }}</span>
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
        </button>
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
        <p class="section-note">
          {{
            providerReady
              ? (lang === "zh"
                ? "开启后由 AI 自动识别任意自定义格式并清洗为标准血缘任务与 SQL，支持 CSV、Python、JSON、Markdown、XML 等。"
                : "AI automatically detects custom formats and normalizes them into standard lineage tasks and SQL for CSV, Python, JSON, Markdown, XML, and more.")
              : t("lineageAiNoProviderHint")
          }}
        </p>
        <div
          v-if="useAi && providerReady"
          style="display:flex;flex-direction:column;gap:6px;margin-top:8px;padding-top:8px;border-top:1px solid var(--border-subtle, #e4e4e7);"
        >
          <div style="display:flex;align-items:center;justify-content:space-between;gap:6px;flex-wrap:wrap;">
            <span class="section-note" style="font-weight:500;">
              {{ lang === "zh" ? "自定义格式 / 清洗说明（可选）" : "Custom Format / Cleaning Hint (optional)" }}
            </span>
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
          <div style="display:flex;flex-wrap:wrap;gap:6px;">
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
      </section>
    </div>

    <div v-show="sideTab === 'saved'" class="lineage-side-pane">
      <section class="lineage-card">
        <div class="lineage-card-head">
          <div>
            <h2 class="section-title">{{ t("lineageSavedTitle") }}</h2>
            <p class="section-note">{{ t("lineageSavedHint") }}</p>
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
