<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import EmptyState from "../ui/EmptyState.vue";
import { filterTableDocs, formatBytes, gapKindLabel, gapsCopyText, humanAssetFiles, manifestGapBrief, severityLabel } from "../../lib/assets";
import type { AssetsStore } from "../../stores/assets";
import * as api from "../../api";

const props = defineProps<{ assets: AssetsStore; hasProject: boolean }>();

const fieldTerm = ref("");
const showReview = ref(false);
const showTables = ref(false);
const copied = ref(false);

const report = computed(() => props.assets.result?.gaps ?? null);
const brief = computed(() => (props.assets.result ? manifestGapBrief(props.assets.result.manifest.counts) : null));
const filteredTables = computed(() =>
  props.assets.tree ? filterTableDocs(props.assets.tree.tables, fieldTerm.value) : [],
);
const humanFiles = computed(() =>
  props.assets.result ? humanAssetFiles(props.assets.result.manifest.files) : [],
);
const rootFiles = computed(() =>
  humanFiles.value.filter((file) => !file.path.replace(/\\/g, "/").startsWith("knowledge/")),
);

function elapsedSeconds(): string {
  return (props.assets.elapsedMs / 1000).toFixed(1);
}

function importElapsedSeconds(): string {
  return (props.assets.importElapsedMs / 1000).toFixed(1);
}

function importStatusLabel(): string {
  const state = props.assets.importStatus;
  if (state === "running") return "导入中";
  if (state === "success") return "已完成";
  if (state === "error") return "失败";
  if (state === "timeout") return "超时";
  if (state === "cancelled") return "已取消";
  return "就绪";
}

async function copyActionable(): Promise<void> {
  const text = gapsCopyText(props.assets.gapGroups.actionable);
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    copied.value = true;
    setTimeout(() => {
      copied.value = false;
    }, 1600);
  } catch {
    copied.value = false;
  }
}

async function openDir(): Promise<void> {
  const out = props.assets.result?.out_dir;
  if (out) await api.openPath(out);
}

async function openKnowledge(): Promise<void> {
  const out = props.assets.result?.out_dir;
  if (out) await api.openPath(`${out}/knowledge/README.md`);
}

onMounted(() => {
  void props.assets.restore();
});
</script>

<template>
  <section class="assets-tab">
    <header class="assets-head">
      <div class="assets-title">
        <span class="eyebrow">数字资产</span>
        <h2>一键生成数字资产</h2>
        <p class="muted">从当前连接生成可交付的 Markdown 知识库、字段清单与缺口报告，供人和 AI 读取。</p>
      </div>
      <nav class="assets-subnav" aria-label="数字资产分区">
        <button type="button" :class="{ active: assets.section === 'generate' }" @click="assets.show('generate')">生成概览</button>
        <button type="button" :class="{ active: assets.section === 'fields' }" @click="assets.show('fields')">字段梳理</button>
        <button type="button" :class="{ active: assets.section === 'gaps' }" @click="assets.show('gaps')">缺口</button>
        <button type="button" :class="{ active: assets.section === 'knowledge' }" @click="assets.show('knowledge')">知识库</button>
      </nav>
    </header>

    <div v-if="assets.section === 'generate'" class="assets-body">
      <div class="card asset-hero">
        <div class="asset-outdir">
          <label for="assets-out-dir">输出目录</label>
          <input id="assets-out-dir" class="input" type="text" :value="assets.outDir" :placeholder="assets.effectiveOutDir || '先选择项目目录'" @input="assets.outDir = ($event.target as HTMLInputElement).value" />
          <span class="muted mono">实际写入：{{ assets.effectiveOutDir || '（未确定）' }}</span>
        </div>
        <div class="asset-actions">
          <button type="button" class="btn primary" :disabled="!assets.canGenerate" @click="assets.run()">
            {{ assets.running ? "生成中…" : "一键生成数字资产" }}
          </button>
          <button v-if="assets.running" type="button" class="btn" @click="assets.cancel()">取消</button>
          <span v-if="!hasProject && !assets.outDir.trim()" class="muted">先在左侧选择连接或项目，或直接填写输出目录。</span>
        </div>
      </div>

      <div v-if="assets.running" class="loading-state" role="status">
        <span class="spinner"></span>正在生成数字资产 · 已用时 {{ elapsedSeconds() }} 秒
      </div>
      <div v-else-if="assets.status === 'error'" class="card asset-status" role="alert">
        <strong>生成失败</strong>
        <p>{{ assets.error }}</p>
        <div class="actions"><button type="button" class="btn" @click="assets.run()">重新生成</button></div>
      </div>
      <div v-else-if="assets.status === 'timeout'" class="card asset-status" role="alert">
        <strong>生成超时</strong>
        <p>{{ assets.error }}</p>
        <div class="actions"><button type="button" class="btn" @click="assets.run()">重新生成</button></div>
      </div>
      <div v-else-if="assets.status === 'cancelled'" class="card asset-status">
        <strong>已取消</strong>
        <p>{{ assets.error }}</p>
        <div class="actions"><button type="button" class="btn" @click="assets.run()">重新生成</button></div>
      </div>

      <template v-else-if="assets.result">
        <div class="asset-summary">
          <div class="asset-stat"><span>表</span><strong>{{ assets.result.manifest.counts.tables }}</strong></div>
          <div class="asset-stat"><span>视图</span><strong>{{ assets.result.manifest.counts.views }}</strong></div>
          <div class="asset-stat"><span>字段</span><strong>{{ assets.result.manifest.counts.fields }}</strong></div>
          <div class="asset-stat"><span>字段已注释</span><strong>{{ assets.result.manifest.counts.commented_fields }}</strong></div>
          <div class="asset-stat warn"><span>缺表注释</span><strong>{{ assets.result.manifest.counts.missing_table_comments }}</strong></div>
          <div class="asset-stat warn"><span>缺字段注释</span><strong>{{ assets.result.manifest.counts.missing_field_comments }}</strong></div>
          <div class="asset-stat"><span>字段注释覆盖率</span><strong>{{ assets.coverage?.percent ?? '-' }}%</strong></div>
        </div>
        <div class="card">
          <div class="section-head"><h3>输出目录</h3><span>{{ assets.result.manifest.files.length }} 个生成文件</span></div>
          <div class="path-box">{{ assets.result.out_dir }}</div>
          <div class="asset-jump">
            <button type="button" class="btn" @click="assets.show('fields')">查看字段梳理</button>
            <button type="button" class="btn" @click="assets.show('gaps')">查看缺口</button>
            <button type="button" class="btn" @click="assets.show('knowledge')">查看知识库</button>
            <button type="button" class="btn primary" @click="openDir()">打开产物目录</button>
            <button type="button" class="btn" @click="openKnowledge()">打开知识库(README)</button>
          </div>
        </div>
        <div class="card">
          <div class="section-head"><h3>可读产物</h3><span>给你和 AI 看的文件；json/yaml 为程序内部文件，已隐藏</span></div>
          <ul class="file-list asset-file-scroll">
            <li v-for="file in humanFiles" :key="file.path" :title="file.path">
              {{ file.path }}<span class="muted mono">{{ formatBytes(file.bytes) }}</span>
            </li>
          </ul>
          <p class="asset-note">知识库正文在 knowledge/（README 总览、dictionary 字段字典、gaps 缺口清单、tables/ 每表一页）；dictionary.csv 与 field-inventory.csv 可直接用 Excel 打开筛选。</p>
        </div>
      </template>

      <EmptyState v-else title="还没有生成数字资产" detail="确认输出目录后，点击“一键生成数字资产”生成知识库、字段清单与缺口报告。">
        <div class="actions">
          <button type="button" class="btn primary" :disabled="!assets.canGenerate" @click="assets.run()">一键生成数字资产</button>
        </div>
      </EmptyState>
    </div>

    <div v-else-if="assets.section === 'fields'" class="assets-body">
      <template v-if="assets.result">
        <div class="asset-summary">
          <div class="asset-stat"><span>字段总数</span><strong>{{ assets.coverage?.total ?? 0 }}</strong></div>
          <div class="asset-stat"><span>已注释字段</span><strong>{{ assets.coverage?.commented ?? 0 }}</strong></div>
          <div class="asset-stat warn"><span>缺字段注释</span><strong>{{ assets.coverage?.missing ?? 0 }}</strong></div>
          <div class="asset-stat"><span>注释覆盖率</span><strong>{{ assets.coverage?.percent ?? '-' }}%</strong></div>
        </div>
        <div class="card">
          <div class="section-head"><h3>表清单</h3><span>来自知识库 tables/ 明细</span></div>
          <div class="filter-bar">
            <input class="input" type="search" placeholder="搜索表名" aria-label="搜索表名" :value="fieldTerm" @input="fieldTerm = ($event.target as HTMLInputElement).value" />
            <span class="muted">{{ filteredTables.length }} / {{ assets.tree?.tableCount ?? 0 }}</span>
          </div>
          <div v-if="filteredTables.length" class="table-wrap">
            <table class="data-table">
              <thead><tr><th style="width: 55%">表名</th><th>知识库文件</th><th style="width: 90px">大小</th></tr></thead>
              <tbody>
                <tr v-for="table in filteredTables" :key="table.path">
                  <td class="cell-id" :title="table.name">{{ table.name }}</td>
                  <td :title="table.path">{{ table.path }}</td>
                  <td class="muted">{{ formatBytes(table.bytes) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
          <p v-else class="asset-note">没有匹配的表。逐字段明细见输出目录中的 field-inventory.csv / field-inventory.md，打开生成目录查看完整清单。</p>
          <p class="asset-note">逐字段口径、类型与注释状态见 field-inventory.csv（可编辑表格）与 field-inventory.md（摘要），本页仅展示表级清单与总体覆盖。</p>
        </div>
      </template>
      <EmptyState v-else title="还没有字段清单" detail="先在生成概览里一键生成数字资产，再查看字段梳理。">
        <div class="actions"><button type="button" class="btn" @click="assets.show('generate')">去生成</button></div>
      </EmptyState>
    </div>

    <div v-else-if="assets.section === 'gaps'" class="assets-body">
      <template v-if="assets.result">
        <template v-if="report">
          <div class="card asset-hero">
            <div class="assets-title">
              <span class="eyebrow">可行动缺口</span>
              <h3>{{ assets.gapGroups.actionableCount }} 项</h3>
              <p class="muted">缺注释、解析失败、来源失败等需要立刻处理的问题；待复核候选折叠在下方。</p>
            </div>
            <div class="asset-actions">
              <button type="button" class="btn" :disabled="!assets.gapGroups.actionableCount" @click="copyActionable()">{{ copied ? "已复制" : "复制清单" }}</button>
              <button type="button" class="btn primary" @click="assets.run()">重新生成</button>
            </div>
          </div>
          <div v-if="assets.gapGroups.actionable.length" class="gap-group">
            <article v-for="entry in assets.gapGroups.actionable" :key="entry.id" class="gap-entry">
              <div class="gap-entry-head">
                <span class="badge" :class="entry.severity.toLowerCase()">{{ severityLabel(entry.severity) }}</span>
                <strong>{{ gapKindLabel(entry.kind) }}</strong>
                <span class="gap-subject mono" :title="entry.subject">{{ entry.subject }}</span>
                <span v-if="entry.count > 1" class="muted">{{ entry.count }} 项</span>
              </div>
              <p>{{ entry.detail }}</p>
            </article>
          </div>
          <EmptyState v-else title="没有可行动缺口" detail="当前数据没有缺注释、解析失败或来源失败等问题。" />
          <div class="card asset-review">
            <button type="button" class="disclosure-head" :aria-expanded="showReview" @click="showReview = !showReview">
              <span>待复核候选 {{ assets.gapGroups.reviewCount }} 项</span>
              <span class="muted">同名跨表字段、语义冲突候选，不占用行动主清单</span>
              <span>{{ showReview ? "收起" : "展开" }}</span>
            </button>
            <div v-if="showReview" class="disclosure-body">
              <div v-if="assets.gapGroups.review.length" class="gap-group">
                <article v-for="entry in assets.gapGroups.review" :key="entry.id" class="gap-entry">
                  <div class="gap-entry-head">
                    <span class="badge" :class="entry.severity.toLowerCase()">{{ severityLabel(entry.severity) }}</span>
                    <strong>{{ gapKindLabel(entry.kind) }}</strong>
                    <span class="gap-subject mono" :title="entry.subject">{{ entry.subject }}</span>
                    <span v-if="entry.count > 1" class="muted">{{ entry.count }} 项</span>
                  </div>
                  <p>{{ entry.detail }}</p>
                </article>
              </div>
              <p v-else class="asset-note">没有待复核候选。</p>
            </div>
          </div>
        </template>
        <template v-else>
          <div class="card asset-status" role="status">
            <strong>缺口明细暂未由后端返回</strong>
            <p>当前 assets_generate 结果只带汇总计数，没有 actionability 分组明细。完整结构化清单在输出目录的 gaps.json / gaps.md，可打开生成目录查看。</p>
            <div class="asset-summary">
              <div class="asset-stat warn"><span>缺表注释</span><strong>{{ assets.result.manifest.counts.missing_table_comments }}</strong></div>
              <div class="asset-stat warn"><span>缺字段注释</span><strong>{{ assets.result.manifest.counts.missing_field_comments }}</strong></div>
              <div class="asset-stat"><span>同名跨表字段（待复核）</span><strong>{{ brief?.reviewKnown ?? 0 }}</strong></div>
              <div class="asset-stat"><span>登记问题总数</span><strong>{{ assets.result.manifest.counts.issues }}</strong></div>
            </div>
            <div class="path-box">{{ assets.result.out_dir }}/gaps.json</div>
            <div class="actions"><button type="button" class="btn primary" @click="assets.run()">重新生成</button></div>
          </div>
        </template>
      </template>
      <EmptyState v-else title="还没有缺口报告" detail="先在生成概览里一键生成数字资产，再查看缺口。">
        <div class="actions"><button type="button" class="btn" @click="assets.show('generate')">去生成</button></div>
      </EmptyState>
    </div>

    <div v-else class="assets-body">
      <template v-if="assets.result && assets.tree">
        <div class="card">
          <div class="section-head"><h3>Markdown 知识库结构</h3><span>AI 可直接读取</span></div>
          <div class="path-box">{{ assets.result.out_dir }}/knowledge</div>
          <ul class="file-list">
            <li v-for="doc in assets.tree.docs" :key="doc.path" :title="doc.path">
              {{ doc.name }}<span class="muted mono">{{ formatBytes(doc.bytes) }}</span>
            </li>
            <li>
              tables/<span v-if="assets.tree.tableCount" class="muted">{{ assets.tree.tableCount }} 个表文档</span>
              <button v-if="assets.tree.tableCount" type="button" class="btn link" @click="showTables = !showTables">{{ showTables ? "收起" : "查看" }}</button>
            </li>
          </ul>
          <ul v-if="showTables" class="file-list asset-file-scroll">
            <li v-for="table in assets.tree.tables" :key="table.path" :title="table.path">
              {{ table.path }}<span class="muted mono">{{ formatBytes(table.bytes) }}</span>
            </li>
          </ul>
        </div>
        <div class="card">
          <div class="section-head"><h3>可用 Excel / 文本打开</h3><span>CSV 与 Markdown</span></div>
          <ul class="file-list">
            <li v-for="file in rootFiles" :key="file.path" :title="file.path">
              {{ file.path }}<span class="muted mono">{{ formatBytes(file.bytes) }}</span>
            </li>
          </ul>
        </div>
      </template>
      <EmptyState v-else title="还没有知识库" detail="先在生成概览里一键生成数字资产，再查看知识库结构。">
        <div class="actions"><button type="button" class="btn" @click="assets.show('generate')">去生成</button></div>
      </EmptyState>
      <div class="card asset-import">
        <div class="section-head"><h3>导入知识库</h3><span>{{ importStatusLabel() }}</span></div>
        <p class="asset-note">从 Markdown 知识库目录重建数字资产，写入新的输出目录。</p>
        <div class="asset-actions">
          <div class="asset-outdir">
            <label for="asset-import-kb">知识库目录</label>
            <input id="asset-import-kb" class="input" type="text" :value="assets.kbDir" placeholder="含 README.md 与 tables/ 的知识库目录" @input="assets.kbDir = ($event.target as HTMLInputElement).value" />
          </div>
          <div class="asset-outdir">
            <label for="asset-import-out">输出目录</label>
            <input id="asset-import-out" class="input" type="text" :value="assets.outDir" :placeholder="assets.effectiveOutDir || '新的空输出目录'" @input="assets.outDir = ($event.target as HTMLInputElement).value" />
          </div>
        </div>
        <div class="actions">
          <button type="button" class="btn primary" :disabled="!assets.canImport" @click="assets.runImport()">{{ assets.importRunning ? "导入中…" : "导入知识库" }}</button>
          <span v-if="assets.importRunning" class="muted">已用时 {{ importElapsedSeconds() }} 秒</span>
          <button v-if="assets.importStatus !== 'idle'" type="button" class="btn" @click="assets.resetImport()">重置</button>
        </div>
        <div v-if="assets.importStatus === 'error'" class="card asset-status" role="alert">
          <strong>导入失败</strong>
          <p>{{ assets.importError }}</p>
        </div>
        <div v-else-if="assets.importStatus === 'timeout'" class="card asset-status" role="alert">
          <strong>导入超时</strong>
          <p>{{ assets.importError }}</p>
        </div>
        <template v-else-if="assets.importResult">
          <div class="asset-summary">
            <div class="asset-stat"><span>表</span><strong>{{ assets.importResult.manifest.counts.tables }}</strong></div>
            <div class="asset-stat"><span>视图</span><strong>{{ assets.importResult.manifest.counts.views }}</strong></div>
            <div class="asset-stat"><span>字段</span><strong>{{ assets.importResult.manifest.counts.fields }}</strong></div>
            <div class="asset-stat"><span>字段已注释</span><strong>{{ assets.importResult.manifest.counts.commented_fields }}</strong></div>
            <div class="asset-stat warn"><span>缺表注释</span><strong>{{ assets.importResult.manifest.counts.missing_table_comments }}</strong></div>
            <div class="asset-stat warn"><span>缺字段注释</span><strong>{{ assets.importResult.manifest.counts.missing_field_comments }}</strong></div>
          </div>
          <div class="path-box">{{ assets.importResult.out_dir }}</div>
        </template>
      </div>
    </div>
  </section>
</template>
