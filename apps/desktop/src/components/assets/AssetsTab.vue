<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { filterTableDocs, formatBytes, gapKindLabel, gapsCopyText, humanAssetFiles, manifestGapBrief, severityLabel } from "../../lib/assets";
import { translate, type UiLang } from "../../lib/i18n";
import type { AssetsStore } from "../../stores/assets";
import * as api from "../../api";
import type { ConfirmContractResult, SqlDraftResult } from "../../types";

const props = defineProps<{
  assets: AssetsStore;
  hasProject: boolean;
  lang?: UiLang;
  busy?: boolean;
}>();

const emit = defineEmits<{
  "open-connection": [];
  "run-demo": [];
}>();

const currentLang = computed<UiLang>(() => props.lang ?? "en");
const t = (key: string) => translate(currentLang.value, key);

const fieldTerm = ref("");
const showReview = ref(false);
const showTables = ref(false);
const copied = ref(false);
const copiedPreview = ref(false);
const copiedMcp = ref(false);
const confirmBusy = ref(false);
const draftBusy = ref(false);
const confirmMsg = ref("");
const draftMsg = ref("");

const report = computed(() => props.assets.result?.gaps ?? null);
const brief = computed(() => (props.assets.result ? manifestGapBrief(props.assets.result.manifest.counts) : null));
const filteredTables = computed(() =>
  props.assets.tree ? filterTableDocs(props.assets.tree.tables, fieldTerm.value) : [],
);
const humanFiles = computed(() =>
  props.assets.result ? humanAssetFiles(props.assets.result.manifest.files) : [],
);
const readableFiles = computed(() =>
  humanFiles.value.filter((file) => !file.path.replace(/\\/g, "/").startsWith("knowledge/tables/")),
);

const previewFiles = computed(() => props.assets.preview?.files ?? []);
const activePreview = computed(() => {
  const files = previewFiles.value;
  if (!files.length) return null;
  return files.find((item) => item.key === props.assets.activePreviewKey) ?? files[0];
});

const mcpCommand = computed(() => {
  const dir = props.assets.result?.out_dir ?? props.assets.effectiveOutDir;
  return dir ? `dbcanon mcp "${dir}"` : `dbcanon mcp .db-context`;
});

function elapsedSeconds(): string {
  return (props.assets.elapsedMs / 1000).toFixed(1);
}

function importElapsedSeconds(): string {
  return (props.assets.importElapsedMs / 1000).toFixed(1);
}

function importStatusLabel(): string {
  const state = props.assets.importStatus;
  if (state === "running") return currentLang.value === "zh" ? "导入中" : "Importing";
  if (state === "success") return currentLang.value === "zh" ? "已完成" : "Done";
  if (state === "error") return currentLang.value === "zh" ? "失败" : "Failed";
  if (state === "timeout") return currentLang.value === "zh" ? "超时" : "Timed out";
  if (state === "cancelled") return currentLang.value === "zh" ? "已取消" : "Cancelled";
  return currentLang.value === "zh" ? "就绪" : "Ready";
}

async function copyText(value: string, flag: typeof copied): Promise<void> {
  if (!value) return;
  try {
    await navigator.clipboard.writeText(value);
    flag.value = true;
    setTimeout(() => {
      flag.value = false;
    }, 1600);
  } catch {
    flag.value = false;
  }
}

async function copyActionable(): Promise<void> {
  await copyText(gapsCopyText(props.assets.gapGroups.actionable), copied);
}

async function copyActivePreview(): Promise<void> {
  if (!activePreview.value) return;
  await copyText(activePreview.value.content, copiedPreview);
}

async function copyMcpCommand(): Promise<void> {
  await copyText(mcpCommand.value, copiedMcp);
}

async function openDir(): Promise<void> {
  const out = props.assets.result?.out_dir;
  if (out) await api.openPath(out);
}

async function openKnowledge(): Promise<void> {
  const out = props.assets.result?.out_dir;
  if (out) await api.openPath(`${out}/knowledge/README.md`);
}

function projectRootDir(): string {
  return (props.assets.result?.out_dir || props.assets.effectiveOutDir || "").trim();
}

async function runConfirmContract(): Promise<void> {
  const root = projectRootDir();
  if (!root) return;
  confirmBusy.value = true;
  confirmMsg.value = "";
  try {
    const r: ConfirmContractResult = await api.confirmContract(root);
    confirmMsg.value =
      currentLang.value === "zh"
        ? `已读回口径：确认 ${r.confirmed} 个字段（新增 ${r.added.length}，修改 ${r.changed.length}）`
        : `Contract read back: ${r.confirmed} confirmed (added ${r.added.length}, changed ${r.changed.length})`;
    await props.assets.refreshPreview();
  } catch (e) {
    confirmMsg.value = api.describeError(e);
  } finally {
    confirmBusy.value = false;
  }
}

async function runSqlDraft(): Promise<void> {
  const root = projectRootDir();
  if (!root) return;
  draftBusy.value = true;
  draftMsg.value = "";
  try {
    const r: SqlDraftResult = await api.sqlDraft(root);
    draftMsg.value =
      currentLang.value === "zh"
        ? `已生成 SQL 草稿（${r.fields} 个字段，${r.dialect}）：${r.draft_path}`
        : `SQL draft written (${r.fields} fields, ${r.dialect}): ${r.draft_path}`;
  } catch (e) {
    draftMsg.value = api.describeError(e);
  } finally {
    draftBusy.value = false;
  }
}

onMounted(() => {
  void props.assets.restore();
});

watch(
  () => props.assets.effectiveOutDir,
  () => {
    void props.assets.restore();
  },
);
</script>

<template>
  <section class="assets-tab">
    <header class="assets-head">
      <div class="assets-title">
        <h2>{{ t("context.title") }}</h2>
        <p class="muted">{{ t("context.subtitle") }}</p>
      </div>
      <nav class="assets-subnav" aria-label="Context workspace sections">
        <button type="button" :class="{ active: assets.section === 'generate' }" @click="assets.show('generate')">
          {{ t("context.tabStudio") }}
        </button>
        <button type="button" :class="{ active: assets.section === 'fields' }" @click="assets.show('fields')">
          {{ t("context.tabFields") }}
        </button>
        <button type="button" :class="{ active: assets.section === 'gaps' }" @click="assets.show('gaps')">
          {{ t("context.tabGaps") }}
        </button>
        <button type="button" :class="{ active: assets.section === 'knowledge' }" @click="assets.show('knowledge')">
          {{ t("context.tabKnowledge") }}
        </button>
      </nav>
    </header>

    <div v-if="assets.section === 'generate'" class="assets-body">
      <div v-if="!hasProject && !assets.result && !assets.running" class="onboarding-panel">
        <div class="onboarding-copy">
          <h3>{{ t("context.emptyTitle") }}</h3>
          <p class="muted">{{ t("context.emptyDetail") }}</p>
          <div class="onboarding-actions">
            <button type="button" class="btn primary" :disabled="busy" @click="emit('run-demo')">
              {{ t("context.demoBtn") }}
            </button>
            <button type="button" class="btn" :disabled="busy" @click="emit('open-connection')">
              {{ t("context.connectBtn") }}
            </button>
          </div>
        </div>
        <div class="onboarding-artifacts">
          <div class="artifact-row">
            <span class="mono artifact-name">llms.txt</span>
            <span class="muted">{{ currentLang === "zh" ? "低 Token 数据库地图与表索引" : "Token-budgeted schema map & table index" }}</span>
          </div>
          <div class="artifact-row">
            <span class="mono artifact-name">traps.md</span>
            <span class="muted">{{ currentLang === "zh" ? "语义陷阱、冲突口径与临时表避坑清单" : "Semantic traps, metric conflicts & temp-table warnings" }}</span>
          </div>
          <div class="artifact-row">
            <span class="mono artifact-name">.cursor/rules / CLAUDE.md</span>
            <span class="muted">{{ currentLang === "zh" ? "一键提交进 Git，全团队 AI 自动读取" : "Drop-in agent rules committed alongside your code" }}</span>
          </div>
          <div class="artifact-row">
            <span class="mono artifact-name">dbcanon mcp</span>
            <span class="muted">{{ currentLang === "zh" ? "零数据库凭据只读 MCP，安全无写路径" : "Zero-credential read-only stdio MCP server" }}</span>
          </div>
        </div>
      </div>

      <template v-else>
        <div class="assets-panel assets-controls">
          <div class="assets-dir-row">
            <label for="assets-out-dir">{{ currentLang === "zh" ? "输出目录" : "Output directory" }}</label>
            <input
              id="assets-out-dir"
              v-model="assets.outDir"
              class="input mono"
              type="text"
              :placeholder="assets.effectiveOutDir || (currentLang === 'zh' ? '填写输出目录路径' : 'Path to output directory')"
              :disabled="assets.running"
            />
          </div>
          <div class="assets-actions">
            <button type="button" class="btn primary" :disabled="!assets.canGenerate" @click="assets.run()">
              {{ assets.running ? t("context.generating") : t("context.generateBtn") }}
            </button>
            <button v-if="assets.running" type="button" class="btn" @click="assets.cancel()">
              {{ t("sidebar.cancel") }}
            </button>
            <button v-if="assets.result" type="button" class="btn" @click="openDir">
              {{ t("context.openDir") }}
            </button>
            <button v-if="assets.result" type="button" class="btn" @click="openKnowledge">
              {{ currentLang === "zh" ? "打开知识库(README)" : "Open Knowledge (README)" }}
            </button>
            <button v-if="assets.result" type="button" class="btn" :disabled="confirmBusy" @click="runConfirmContract">
              {{ currentLang === "zh" ? "读回口径文件" : "Read back contract" }}
            </button>
            <button v-if="assets.result" type="button" class="btn" :disabled="draftBusy" @click="runSqlDraft">
              {{ currentLang === "zh" ? "生成SQL草稿" : "Generate SQL draft" }}
            </button>
          </div>
          <p v-if="confirmMsg" class="asset-note muted">{{ confirmMsg }}</p>
          <p v-if="draftMsg" class="asset-note muted">{{ draftMsg }}</p>
          <ul v-if="assets.result" class="asset-file-list">
            <li>
              <span class="mono">{{ projectRootDir() }}/报告</span>
              <span class="muted">{{ currentLang === "zh" ? "人读报告" : "Reports" }}</span>
            </li>
            <li>
              <span class="mono">{{ projectRootDir() }}/knowledge</span>
              <span class="muted">{{ currentLang === "zh" ? "知识库(供AI)" : "Knowledge (for AI)" }}</span>
            </li>
            <li>
              <span class="mono">{{ projectRootDir() }}/报告/sql草稿</span>
              <span class="muted">{{ currentLang === "zh" ? "SQL草稿" : "SQL draft" }}</span>
            </li>
          </ul>
        </div>

        <div v-if="assets.running" class="assets-panel assets-progress" role="status">
          <span class="assets-spinner" aria-hidden="true"></span>
          <span>
            {{ currentLang === "zh" ? `正在扫描并生成数字资产… 已用时 ${elapsedSeconds()}s` : `Scanning and generating digital assets… ${elapsedSeconds()}s` }}
          </span>
        </div>

        <div v-if="assets.error" class="assets-panel assets-error" role="alert">
          <strong>{{ currentLang === "zh" ? "生成失败" : "Generation failed" }}</strong>
          <span>{{ assets.error }}</span>
        </div>

        <template v-if="assets.result">
          <div class="metric-strip">
            <div class="metric-item">
              <span class="metric-label">{{ currentLang === "zh" ? "表" : "Tables" }}</span>
              <strong class="metric-value tabular">{{ assets.result.manifest.counts.tables }}</strong>
            </div>
            <div class="metric-item">
              <span class="metric-label">{{ currentLang === "zh" ? "视图" : "Views" }}</span>
              <strong class="metric-value tabular">{{ assets.result.manifest.counts.views }}</strong>
            </div>
            <div class="metric-item">
              <span class="metric-label">{{ currentLang === "zh" ? "字段" : "Columns" }}</span>
              <strong class="metric-value tabular">{{ assets.result.manifest.counts.fields }}</strong>
            </div>
            <div class="metric-item">
              <span class="metric-label">{{ currentLang === "zh" ? "注释覆盖" : "Commented" }}</span>
              <strong class="metric-value tabular">{{ assets.coverage?.percent ?? 0 }}%</strong>
            </div>
            <div class="metric-item">
              <span class="metric-label">{{ currentLang === "zh" ? "缺口/陷阱" : "Gaps & Traps" }}</span>
              <strong class="metric-value tabular">{{ brief?.gaps ?? assets.result.manifest.counts.gaps }}</strong>
            </div>
            <div class="metric-item">
              <span class="metric-label">{{ currentLang === "zh" ? "概念" : "Concepts" }}</span>
              <strong class="metric-value tabular">{{ assets.result.manifest.counts.concepts }}</strong>
            </div>
          </div>

          <div class="assets-panel mcp-strip">
            <div class="mcp-strip-left">
              <span class="mcp-strip-label">{{ t("context.mcpQuick") }}</span>
              <code class="mono mcp-cmd">{{ mcpCommand }}</code>
            </div>
            <button type="button" class="btn" @click="copyMcpCommand">
              {{ copiedMcp ? t("context.copied") : t("context.copy") }}
            </button>
          </div>

          <div class="assets-panel preview-studio">
            <div class="preview-header">
              <div class="preview-tabs" role="tablist" aria-label="Generated Digital Asset Files">
                <button
                  v-for="file in previewFiles"
                  :key="file.key"
                  type="button"
                  role="tab"
                  class="preview-tab"
                  :aria-selected="activePreview?.key === file.key"
                  @click="assets.activePreviewKey = file.key"
                >
                  <span class="mono">{{ file.label }}</span>
                  <span class="token-chip tabular">~{{ file.estimated_tokens }}</span>
                </button>
              </div>
              <div v-if="activePreview" class="preview-actions">
                <span class="muted mono tabular">
                  {{ formatBytes(activePreview.bytes) }} · ~{{ activePreview.estimated_tokens }} {{ t("context.tokens") }}
                </span>
                <button type="button" class="btn" @click="copyActivePreview">
                  {{ copiedPreview ? t("context.copied") : t("context.copy") }}
                </button>
              </div>
            </div>
            <pre v-if="activePreview" class="preview-code mono">{{ activePreview.content }}</pre>
            <p v-else class="muted preview-empty">{{ t("context.noPreview") }}</p>
          </div>

          <div class="assets-panel">
            <div class="section-head">
              <h3>{{ currentLang === "zh" ? "可读产物" : "Readable Products" }}</h3>
              <span class="muted">{{ currentLang === "zh" ? "给你和 AI 看的文件；json/yaml 为程序内部文件，已隐藏" : "Files for you and AI; internal json/yaml are hidden" }}</span>
            </div>
            <ul class="asset-file-list asset-file-scroll">
              <li v-for="file in readableFiles" :key="file.path">
                <span class="mono">{{ file.path }}</span>
                <span class="muted tabular">{{ formatBytes(file.bytes) }}</span>
              </li>
            </ul>
            <p class="asset-note">{{ currentLang === "zh" ? "知识库正文在 knowledge/（README 总览、dictionary 字段字典、gaps 缺口清单、tables/ 每表一页）；dictionary.csv 与 field-inventory.csv 可直接用 Excel 打开筛选。" : "Knowledge base lives in knowledge/ (README, dictionary, gaps, tables/); dictionary.csv and field-inventory.csv open directly in Excel." }}</p>
            <div v-if="assets.tree && assets.tree.tables.length" class="table-docs-toggle">
              <button type="button" class="btn link" @click="showTables = !showTables">
                {{ showTables ? (currentLang === "zh" ? "收起单表文档" : "Hide table docs") : (currentLang === "zh" ? `展开 ${assets.tree.tables.length} 张表文档` : `Show ${assets.tree.tables.length} table docs`) }}
              </button>
              <ul v-if="showTables" class="asset-file-list">
                <li v-for="table in assets.tree.tables" :key="table.path">
                  <span class="mono">{{ table.path }}</span>
                  <span class="muted tabular">{{ formatBytes(table.bytes) }}</span>
                </li>
              </ul>
            </div>
          </div>
        </template>
      </template>
    </div>

    <div v-else-if="assets.section === 'fields'" class="assets-body">
      <div v-if="!assets.result" class="assets-panel">
        <p class="muted">{{ t("context.noPreview") }}</p>
      </div>
      <template v-else>
        <div class="assets-panel">
          <div class="section-head">
            <h3>{{ t("context.tabFields") }}</h3>
            <input
              v-model="fieldTerm"
              class="input"
              type="text"
              :placeholder="currentLang === 'zh' ? '按表名过滤…' : 'Filter by table name…'"
            />
          </div>
          <ul class="asset-file-list">
            <li v-for="table in filteredTables" :key="table.path">
              <span class="mono">{{ table.name }}</span>
              <span class="muted mono tabular">{{ table.path }} · {{ formatBytes(table.bytes) }}</span>
            </li>
          </ul>
        </div>
      </template>
    </div>

    <div v-else-if="assets.section === 'gaps'" class="assets-body">
      <div v-if="!report" class="assets-panel">
        <p class="muted">{{ t("context.noPreview") }}</p>
      </div>
      <template v-else>
        <div class="assets-panel">
          <div class="section-head">
            <h3>{{ currentLang === "zh" ? "可行动缺口" : "Actionable Gaps" }} ({{ assets.gapGroups.actionable.length }})</h3>
            <button type="button" class="btn" :disabled="!assets.gapGroups.actionable.length" @click="copyActionable">
              {{ copied ? t("context.copied") : t("context.copy") }}
            </button>
          </div>
          <ul v-if="assets.gapGroups.actionable.length" class="gap-list">
            <li v-for="item in assets.gapGroups.actionable" :key="item.id" class="gap-row">
              <span class="badge" :class="'sev-' + item.severity">{{ severityLabel(item.severity) }}</span>
              <span class="mono gap-subject">{{ item.subject }}</span>
              <span class="muted">{{ gapKindLabel(item.kind) }}</span>
              <span class="gap-detail">{{ item.detail }}</span>
            </li>
          </ul>
          <p v-else class="muted">{{ currentLang === "zh" ? "没有高优先可行动缺口。" : "No actionable gaps found." }}</p>
        </div>

        <div class="assets-panel">
          <div class="section-head">
            <h3>{{ currentLang === "zh" ? "待复核项" : "Review Candidates" }} ({{ assets.gapGroups.review.length }})</h3>
            <button type="button" class="btn link" @click="showReview = !showReview">
              {{ showReview ? (currentLang === "zh" ? "收起" : "Hide") : (currentLang === "zh" ? "展开" : "Show") }}
            </button>
          </div>
          <ul v-if="showReview && assets.gapGroups.review.length" class="gap-list">
            <li v-for="item in assets.gapGroups.review" :key="item.id" class="gap-row">
              <span class="badge" :class="'sev-' + item.severity">{{ severityLabel(item.severity) }}</span>
              <span class="mono gap-subject">{{ item.subject }}</span>
              <span class="gap-detail">{{ item.detail }}</span>
            </li>
          </ul>
        </div>
      </template>
    </div>

    <div v-else class="assets-body">
      <div class="assets-panel">
        <div class="section-head">
          <h3>{{ t("context.tabKnowledge") }}</h3>
          <button v-if="assets.result" type="button" class="btn" @click="openKnowledge">
            {{ currentLang === "zh" ? "打开 README.md" : "Open README.md" }}
          </button>
        </div>
        <div class="assets-dir-row">
          <label for="assets-kb-dir">{{ currentLang === "zh" ? "从 Markdown 知识库回流导入" : "Import Markdown Knowledge Base" }}</label>
          <input
            id="assets-kb-dir"
            v-model="assets.kbDir"
            class="input mono"
            type="text"
            :placeholder="currentLang === 'zh' ? '输入 knowledge 目录路径' : 'Path to knowledge/ directory'"
            :disabled="assets.importRunning"
          />
        </div>
        <div class="assets-actions">
          <button type="button" class="btn primary" :disabled="!assets.canImport" @click="assets.runImport()">
            {{ assets.importRunning ? `${importStatusLabel()} (${importElapsedSeconds()}s)` : (currentLang === "zh" ? "导入并重建资产" : "Import & Rebuild") }}
          </button>
          <span class="muted">{{ importStatusLabel() }}</span>
        </div>
        <div v-if="assets.importError" class="assets-error" role="alert">{{ assets.importError }}</div>
      </div>
    </div>
  </section>
</template>
