<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { registryConfirm, registryUndo } from "../../data/registry";
import VirtualTable from "../ui/VirtualTable.vue";
import {
  filterGroups,
  isLatinOnly,
  findGroup,
  statusMeta,
  NONE_CALIBER,
  type DictFacetKey,
  type DictGroup,
  type DictModel,
  type DictStatus,
} from "../../lib/dictionary";

const props = defineProps<{
  workbench: any;
  model: DictModel | null;
  loading: boolean;
  loaded: number;
  total: number;
  error: string;
  retry: () => void;
}>();

const EMPTY_MODEL: DictModel = { groups: [], totals: { groups: 0, fields: 0 }, facets: [] };
const model = computed<DictModel>(() => props.model ?? EMPTY_MODEL);

const GRACE = 10000;
const BATCH_CAP = 200;

const facet = ref<DictFacetKey>("conflict");
const search = ref("");
const selectedKey = ref<string | null>(null);
const evidenceOpen = ref(true);
const previewOpen = ref(false);
const editingKey = ref<string | null>(null);
const editDraft = ref("");
const toast = ref("");
const searchEl = ref<HTMLInputElement | null>(null);

const overrides = reactive<Record<string, { status?: DictStatus; caliber?: string }>>({});
const lastAction = ref<{ label: string; keys: string[] } | null>(null);
const undoTimer = ref<number | null>(null);

const meta = statusMeta;
const LEGEND: DictStatus[] = ["confirmed", "suggest", "conflict", "none"];

const visible = computed(() => filterGroups(model.value, search.value, facet.value));
const selected = computed<DictGroup | null>(() => findGroup(model.value, selectedKey.value));
const busy = computed(() => props.workbench.busy.value !== null);

function rowKey(group: DictGroup): string {
  return group.key;
}

function onRange(): void {}

function statusOf(group: DictGroup): DictStatus {
  return overrides[group.key]?.status ?? group.status;
}

function caliberOf(group: DictGroup): string {
  return overrides[group.key]?.caliber ?? group.caliber;
}

const queueRemaining = computed(() =>
  model.value.groups.reduce(
    (sum, group) => (statusOf(group) === "conflict" || statusOf(group) === "none" ? sum + group.fieldCount : sum),
    0,
  ),
);

const batchTargets = computed(() =>
  facet.value === "propagate"
    ? visible.value.filter((group) => statusOf(group) === "suggest").slice(0, BATCH_CAP)
    : [],
);

function showToast(message: string): void {
  toast.value = message;
  window.clearTimeout((showToast as any)._t);
  (showToast as any)._t = window.setTimeout(() => (toast.value = ""), 3200);
}

function armUndo(label: string, keys: string[]): void {
  lastAction.value = { label, keys };
  if (undoTimer.value !== null) window.clearTimeout(undoTimer.value);
  undoTimer.value = window.setTimeout(() => {
    lastAction.value = null;
    undoTimer.value = null;
  }, GRACE);
}

function revertLast(): void {
  const action = lastAction.value;
  if (!action) return;
  for (const key of action.keys) delete overrides[key];
  lastAction.value = null;
  if (undoTimer.value !== null) {
    window.clearTimeout(undoTimer.value);
    undoTimer.value = null;
  }
  showToast("已撤销");
}

function projectRoot(): string {
  return String(props.workbench.form.project_root ?? "").trim();
}

async function persist(confirmations: { table: string; column: string; concept_id: string; note?: string | null }[]): Promise<boolean> {
  if (!confirmations.length) return true;
  try {
    await registryConfirm(projectRoot(), confirmations);
    return true;
  } catch {
    return false;
  }
}

function stopEdit(): void {
  editingKey.value = null;
  editDraft.value = "";
}

function selectGroup(group: DictGroup): void {
  selectedKey.value = group.key;
  evidenceOpen.value = true;
  previewOpen.value = false;
  stopEdit();
}

function ensureSelection(): void {
  if (!visible.value.length) {
    selectedKey.value = null;
    return;
  }
  if (!visible.value.some((group) => group.key === selectedKey.value)) {
    selectedKey.value = visible.value[0].key;
  }
}

watch([visible, model], ensureSelection, { immediate: true });

function pendingAfter(key: string | null): string | null {
  const pending = visible.value.filter((group) => statusOf(group) !== "confirmed");
  if (!pending.length) return null;
  const index = pending.findIndex((group) => group.key === key);
  if (index === -1) return pending[0].key;
  return pending[(index + 1) % pending.length].key;
}

async function applyPropagate(group: DictGroup, caliber: string): Promise<void> {
  const chosen = group.meanings.find((meaning) => meaning.value === caliber) ?? null;
  const fallbackConcept = chosen?.conceptId ?? group.conceptIds[0] ?? null;
  const confirmations = group.members
    .filter((member) => member.conceptId || fallbackConcept)
    .map((member) => ({
      table: member.table,
      column: member.column,
      concept_id: member.conceptId ?? (fallbackConcept as string),
      note: caliber,
    }));
  const previous = overrides[group.key];
  overrides[group.key] = { status: "confirmed", caliber };
  const ok = await persist(confirmations);
  if (!ok) {
    if (previous) overrides[group.key] = previous;
    else delete overrides[group.key];
    showToast("保存没有成功，请稍后重试。");
    return;
  }
  armUndo(`传播「${group.name}」到 ${confirmations.length} 处`, [group.key]);
  showToast(`已传播到 ${confirmations.length} 处 · 10 秒内可撤销`);
  const next = pendingAfter(group.key);
  if (next) selectedKey.value = next;
}

function chooseMeaning(group: DictGroup, value: string): void {
  void applyPropagate(group, value);
}

function startDefine(group: DictGroup): void {
  editingKey.value = group.key;
  editDraft.value = caliberOf(group);
}

function commitDefine(group: DictGroup): void {
  const text = editDraft.value.trim();
  const current = caliberOf(group).trim();
  stopEdit();
  if (!text) {
    showToast("口径不能为空");
    return;
  }
  if (text === current) return;
  void applyPropagate(group, text);
}

async function acceptAllPropagate(): Promise<void> {
  const targets = batchTargets.value;
  if (!targets.length) {
    showToast("没有可接受的建议");
    return;
  }
  const backups: Record<string, { status?: DictStatus; caliber?: string } | undefined> = {};
  const confirmations: { table: string; column: string; concept_id: string; note?: string | null }[] = [];
  for (const group of targets) {
    backups[group.key] = overrides[group.key];
    overrides[group.key] = { status: "confirmed", caliber: caliberOf(group) };
    const fallback = group.conceptIds[0] ?? null;
    for (const member of group.members) {
      const conceptId = member.conceptId ?? fallback;
      if (!conceptId) continue;
      confirmations.push({ table: member.table, column: member.column, concept_id: conceptId, note: group.caliber || null });
    }
  }
  const ok = await persist(confirmations);
  if (!ok) {
    for (const group of targets) {
      const backup = backups[group.key];
      if (backup) overrides[group.key] = backup;
      else delete overrides[group.key];
    }
    showToast("保存没有成功，请稍后重试。");
    return;
  }
  armUndo(`接受 ${targets.length} 组建议`, targets.map((group) => group.key));
  showToast(`已接受 ${targets.length} 组建议 · 10 秒内可撤销`);
}

async function undo(): Promise<void> {
  if (!lastAction.value) {
    showToast("没有可撤销的操作");
    return;
  }
  const result = await registryUndo(projectRoot());
  if (result.ok) revertLast();
  else showToast(result.reason ? `撤销没有成功：${result.reason}` : "撤销没有成功，可能已超过 10 秒。");
}

async function publish(): Promise<void> {
  await props.workbench.runPublish();
  showToast("已发布到数据字典/口径目录");
}

function evidenceItems(group: DictGroup): { summary: string; source: string; score: string }[] {
  return (group.evidence ?? [])
    .filter((entry) => {
      const kind = (entry.kind ?? "").toLowerCase();
      return (
        kind.includes("comment") ||
        entry.kind.includes("注释") ||
        kind.includes("sql") ||
        kind.includes("view") ||
        entry.kind.includes("视图") ||
        kind.includes("name_tokens")
      );
    })
    .slice(0, 6)
    .map((entry) => ({
      summary: entry.summary ?? "",
      source: entry.source ?? "core",
      score: entry.score === null || entry.score === undefined ? "" : entry.score.toFixed(2),
    }));
}

function previewMembers(group: DictGroup): { table: string; column: string; meaning: string }[] {
  return group.members.slice(0, 60).map((member) => ({
    table: member.table,
    column: member.column,
    meaning: member.meaning || NONE_CALIBER,
  }));
}

function onKey(event: KeyboardEvent): void {
  const target = event.target as HTMLElement | null;
  const tag = target?.tagName?.toLowerCase() ?? "";
  const typing = tag === "input" || tag === "textarea" || tag === "select" || (target?.isContentEditable ?? false);

  if (event.key === "Escape") {
    if (editingKey.value) {
      stopEdit();
      event.preventDefault();
      return;
    }
    if (typing) return;
    evidenceOpen.value = false;
    event.preventDefault();
    return;
  }

  if (typing) return;

  if (event.key === "/") {
    event.preventDefault();
    searchEl.value?.focus();
    return;
  }
  if (event.key === "z" || event.key === "Z") {
    event.preventDefault();
    undo();
    return;
  }

  const rows = visible.value;
  if (!rows.length) return;
  const index = rows.findIndex((group) => group.key === selectedKey.value);

  if (event.key === "j" || event.key === "J" || event.key === "ArrowDown") {
    event.preventDefault();
    const next = rows[Math.min(rows.length - 1, Math.max(0, index) + (index === -1 ? 0 : 1))];
    if (next) selectGroup(next);
    return;
  }
  if (event.key === "k" || event.key === "K" || event.key === "ArrowUp") {
    event.preventDefault();
    const next = rows[Math.max(0, (index === -1 ? 0 : index) - 1)];
    if (next) selectGroup(next);
    return;
  }
  if (event.key === "Enter") {
    const group = selected.value;
    if (!group) return;
    event.preventDefault();
    if (statusOf(group) === "conflict" && group.meanings.length) {
      applyPropagate(group, group.meanings[0].value);
    } else {
      startDefine(group);
    }
    return;
  }
  if (/^[1-9]$/.test(event.key)) {
    const group = selected.value;
    if (!group) return;
    const option = group.meanings[Number(event.key) - 1];
    if (option) {
      event.preventDefault();
      chooseMeaning(group, option.value);
    }
  }
}

onMounted(() => window.addEventListener("keydown", onKey));
onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  if (undoTimer.value !== null) window.clearTimeout(undoTimer.value);
});
</script>

<template>
  <div class="dict" :class="{ 'no-evidence': !evidenceOpen }">
    <div v-if="loading" class="dict-empty">
      <div class="dict-empty-card">
        <h2>正在读取数据字典</h2>
        <p>按分页拉取全部字段并按字段名归组：{{ loaded }} / {{ total }}。</p>
      </div>
    </div>
    <div v-else-if="error" class="dict-empty">
      <div class="dict-empty-card">
        <h2>读取没有成功</h2>
        <p>{{ error }}</p>
        <button type="button" class="canon-btn primary" @click="retry()">重试</button>
      </div>
    </div>
    <div v-else-if="!model.totals.groups" class="dict-empty">
      <div class="dict-empty-card">
        <h2>还没有可看的数据字典</h2>
        <p>先连接一个数据源并读取结构，这里会把全部字段按「字段名」归组，同名同义的定义一次、传播到所有表。</p>
        <button type="button" class="canon-btn primary" @click="workbench.openConnectionDialog()">连接数据源</button>
      </div>
    </div>

    <template v-else>
      <aside class="dict-dir" aria-label="工作队列">
        <div class="dict-dir-head">
          <input ref="searchEl" v-model="search" type="search" class="dict-search" placeholder="搜索字段名 / 口径（/）" aria-label="搜索" />
        </div>
        <div class="dict-facets">
          <button
            v-for="item in model.facets"
            :key="item.key"
            type="button"
            class="dict-facet"
            :class="{ on: facet === item.key }"
            @click="facet = item.key"
          >
            <span class="dict-facet-label">{{ item.label }}</span>
            <span class="dict-facet-counts"><b>{{ item.groupCount }}</b> 组 · {{ item.fieldCount }} 字段</span>
          </button>
        </div>
        <div class="dict-dir-foot">还剩 <b>{{ queueRemaining }}</b> 个字段需要你处理</div>
      </aside>

      <section class="dict-fields" aria-label="字段名组">
        <div class="dict-fields-head">
          <h2 class="dict-fields-title">字段名组</h2>
          <span class="dict-fields-sub">当前队列 {{ visible.length }} 组 · 虚拟滚动恒定渲染</span>
        </div>
        <div class="dict-table-wrap">
          <div class="dict-grid-head" aria-hidden="true">
            <span class="hc col-name">字段名</span>
            <span class="hc col-count">出现表数</span>
            <span class="hc col-caliber">口径</span>
            <span class="hc col-status">状态</span>
          </div>
          <VirtualTable
            class="dict-vtable"
            :rows="visible"
            :total="visible.length"
            :row-height="44"
            :height="560"
            :row-key="rowKey"
            @select="selectGroup"
            @range="onRange"
          >
            <template #default="{ row }">
              <div class="dict-vrow" :class="{ on: row.key === selectedKey }">
                <span class="col-name"><span class="dict-col-name">{{ row.name }}</span></span>
                <span class="col-count"><span class="dict-count">{{ row.tableCount }}</span><span class="dict-count-sub">表 · {{ row.fieldCount }} 处</span></span>
                <span class="col-caliber">
                  <span v-if="statusOf(row) === 'conflict'" class="dict-conflict-hint">{{ row.meanings.length }} 种说法 · 二选一</span>
                  <span v-else-if="caliberOf(row)" class="dict-caliber">{{ caliberOf(row) }}</span>
                  <span v-else-if="row.suggestion" class="dict-sug">建议：{{ row.suggestion }}</span>
                  <span v-else-if="row.translationPending" class="dict-tag">待翻译</span>
                  <span v-else class="dict-none">{{ NONE_CALIBER }}</span>
                </span>
                <span class="col-status">
                  <span class="dict-status" :style="{ color: meta(statusOf(row)).token }">
                    <span class="dict-status-mark" aria-hidden="true">{{ meta(statusOf(row)).mark }}</span>
                    {{ meta(statusOf(row)).label }}
                  </span>
                </span>
              </div>
            </template>
          </VirtualTable>
        </div>
      </section>

      <aside v-if="evidenceOpen" class="dict-evidence" aria-label="依据与传播">
        <div v-if="selected" class="dict-ev-head">
          <div class="dict-ev-kicker">字段名组 · {{ selected.fieldCount }} 处 · {{ selected.tableCount }} 表</div>
          <h2 class="dict-ev-title">{{ selected.name }}</h2>
          <span class="dict-status dict-ev-status" :style="{ color: meta(statusOf(selected)).token }">
            <span class="dict-status-mark" aria-hidden="true">{{ meta(statusOf(selected)).mark }}</span>
            {{ meta(statusOf(selected)).label }}
          </span>
        </div>

        <div v-if="selected" class="dict-ev-body">
          <section v-if="statusOf(selected) === 'conflict' && selected.meanings.length" class="dict-ev-block">
            <h3 class="dict-ev-h3">同名不同义 · 选一条并传播</h3>
            <div class="dict-meanings">
              <button
                v-for="(meaning, i) in selected.meanings"
                :key="meaning.value"
                type="button"
                class="dict-meaning"
                @click="chooseMeaning(selected, meaning.value)"
              >
                <span class="dict-meaning-key">{{ i + 1 }}</span>
                <span class="dict-meaning-text">{{ meaning.value }}</span>
                <span class="dict-meaning-count">{{ meaning.count }} 处</span>
              </button>
            </div>
          </section>

          <section class="dict-ev-block">
            <h3 class="dict-ev-h3">定义口径（一次定义，传播到 {{ selected.fieldCount }} 处）</h3>
            <div v-if="editingKey === selected.key" class="dict-edit">
              <input
                v-model="editDraft"
                class="dict-edit-input"
                :aria-label="`定义 ${selected.name} 的口径`"
                @keydown.enter.stop.prevent="commitDefine(selected)"
                @keydown.esc.stop.prevent="stopEdit"
              />
              <div class="dict-edit-actions">
                <button type="button" class="canon-btn primary" @click="commitDefine(selected)">定义并传播</button>
                <button type="button" class="canon-btn" @click="stopEdit">取消</button>
              </div>
            </div>
            <template v-else>
              <p class="dict-ev-caliber" :class="{ none: !caliberOf(selected) }">{{ caliberOf(selected) || NONE_CALIBER }}</p>
              <div class="dict-edit-actions">
                <button type="button" class="canon-btn primary" @click="startDefine(selected)">定义一次</button>
                <button type="button" class="canon-btn" @click="previewOpen = !previewOpen">{{ previewOpen ? "收起影响预览" : "预览影响" }}</button>
              </div>
            </template>
          </section>

          <section v-if="previewOpen" class="dict-ev-block">
            <h3 class="dict-ev-h3">影响预览 · 前 {{ previewMembers(selected).length }} 处</h3>
            <ul class="dict-members">
              <li v-for="member in previewMembers(selected)" :key="`${member.table}.${member.column}`">
                <code>{{ member.table }}.{{ member.column }}</code>
                <span>{{ member.meaning }}</span>
              </li>
            </ul>
          </section>

          <section class="dict-ev-block">
            <h3 class="dict-ev-h3">关键属性</h3>
            <dl class="dict-ev-props">
              <dt>业务名词</dt><dd>{{ selected.conceptIds.join("、") || "未指定" }}</dd>
              <dt>出现处数</dt><dd>{{ selected.fieldCount }}</dd>
              <dt>涉及表数</dt><dd>{{ selected.tableCount }}</dd>
              <dt>数据校验</dt><dd>{{ selected.members.some((member) => member.verified) ? "已校验" : "未校验" }}</dd>
            </dl>
          </section>

          <section v-if="evidenceItems(selected).length" class="dict-ev-block">
            <h3 class="dict-ev-h3">依据</h3>
            <article v-for="(item, i) in evidenceItems(selected)" :key="i" class="dict-ev-item">
              <p class="dict-ev-summary">{{ item.summary }}</p>
              <div class="dict-ev-meta"><code>{{ item.source }}</code><span v-if="item.score">置信 {{ item.score }}</span></div>
            </article>
          </section>
        </div>
        <div v-else class="dict-ev-empty">
          <p>从中间选一个字段名组，查看它的说法、依据，并把口径定义一次、传播到所有表。</p>
        </div>
      </aside>

      <footer class="dict-foot">
        <div class="dict-legend">
          <span v-for="status in LEGEND" :key="status" class="dict-legend-item" :style="{ color: meta(status).token }">
            <span class="dict-status-mark" aria-hidden="true">{{ meta(status).mark }}</span>{{ meta(status).label }}
          </span>
        </div>
        <div class="dict-foot-actions">
          <button v-if="lastAction" type="button" class="canon-btn" @click="undo">撤销（Z）</button>
          <button
            v-if="facet === 'propagate'"
            type="button"
            class="canon-btn"
            :disabled="busy || !batchTargets.length"
            @click="acceptAllPropagate"
          >接受本类全部建议（{{ batchTargets.length }} 组）</button>
          <button type="button" class="canon-btn primary" :disabled="busy" @click="publish">发布字典/口径</button>
        </div>
      </footer>

      <transition name="dict-toast">
        <div v-if="toast" class="dict-toast" role="status">{{ toast }}</div>
      </transition>
    </template>
  </div>
</template>
