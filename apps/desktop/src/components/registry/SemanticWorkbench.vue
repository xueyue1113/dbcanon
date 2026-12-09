<script setup lang="ts">
import { computed, ref, watch } from "vue";
import EmptyState from "../ui/EmptyState.vue";

const props = defineProps<{ workbench: any }>();

const PAGE = 20;
const page = ref(0);
const chosen = ref("");
const selectedKey = ref("");

function unwrap(value: any): any {
  return value && typeof value === "object" && "value" in value ? value.value : value;
}

const mappings = computed<any[]>(() => unwrap(props.workbench.mappings) ?? []);
const concepts = computed<any[]>(() => unwrap(props.workbench.concepts) ?? []);
const issues = computed<any[]>(() => unwrap(props.workbench.issues) ?? []);
const busy = computed(() => unwrap(props.workbench.busy) ?? null);
const loading = computed(() => busy.value === "load" || busy.value === "scan");
const exportDir = computed(() => unwrap(props.workbench.exportResult)?.directory ?? "");

const CONFLICT_KINDS = ["metric_conflict", "same_comment_different_data"];
const CONFLICT_LABELS: Record<string, string> = {
  metric_conflict: "指标口径冲突",
  same_comment_different_data: "注释一致但数据不一致",
};

function fieldKey(item: any): string {
  return `${item.field.table}.${item.field.column}`;
}

function conceptName(id: string | null): string {
  if (!id) return "未归类";
  return concepts.value.find((item) => item.id === id)?.name ?? id;
}

function confidenceText(value: number | null): string {
  return value === null || value === undefined ? "—" : `${Math.round(value * 100)}%`;
}

const fieldsTodo = computed(() =>
  mappings.value
    .filter((item) => item.status !== "Confirmed" && !props.workbench.isDeferred("field", fieldKey(item)))
    .sort((left, right) => {
      const leftUnmapped = left.concept_id ? 1 : 0;
      const rightUnmapped = right.concept_id ? 1 : 0;
      if (leftUnmapped !== rightUnmapped) return leftUnmapped - rightUnmapped;
      return (left.confidence ?? 1) - (right.confidence ?? 1);
    }),
);

const conflictsTodo = computed(() =>
  issues.value.filter(
    (item) =>
      CONFLICT_KINDS.includes(item.kind) &&
      item.status !== "resolved" &&
      item.status !== "ignored" &&
      !props.workbench.isDeferred("conflict", item.id),
  ),
);

const confirmed = computed(() => mappings.value.filter((item) => item.status === "Confirmed").length);
const total = computed(() => mappings.value.length);
const remaining = computed(() => total.value - confirmed.value);
const percent = computed(() => (total.value ? Math.round((confirmed.value / total.value) * 100) : 0));
const hasRegistry = computed(() => total.value > 0 || concepts.value.length > 0);

const pageCount = computed(() => Math.max(1, Math.ceil(fieldsTodo.value.length / PAGE)));
const paged = computed(() => fieldsTodo.value.slice(page.value * PAGE, (page.value + 1) * PAGE));

const currentField = computed(() => {
  if (!selectedKey.value.startsWith("field:")) return null;
  const key = selectedKey.value.slice("field:".length);
  return fieldsTodo.value.find((item) => fieldKey(item) === key) ?? null;
});

const currentConflict = computed(() => {
  if (!selectedKey.value.startsWith("conflict:")) return null;
  const id = selectedKey.value.slice("conflict:".length);
  return conflictsTodo.value.find((item) => item.id === id) ?? null;
});

watch(
  [paged, conflictsTodo],
  () => {
    if (currentField.value || currentConflict.value) return;
    if (paged.value.length) selectedKey.value = `field:${fieldKey(paged.value[0])}`;
    else if (conflictsTodo.value.length) selectedKey.value = `conflict:${conflictsTodo.value[0].id}`;
    else selectedKey.value = "";
  },
  { immediate: true },
);

watch(currentField, (item) => {
  chosen.value = item?.concept_id ?? "";
});

function selectField(item: any): void {
  selectedKey.value = `field:${fieldKey(item)}`;
}

function selectConflict(item: any): void {
  selectedKey.value = `conflict:${item.id}`;
}

async function confirmCurrent(): Promise<void> {
  const item = currentField.value;
  if (!item) return;
  const conceptId = chosen.value || item.concept_id || concepts.value[0]?.id;
  if (!conceptId) return;
  await props.workbench.confirmMapping(item.field.table, item.field.column, conceptId, "治理确认");
}

function deferCurrent(): void {
  const item = currentField.value;
  if (item) props.workbench.toggleDefer("field", fieldKey(item));
}

function deferConflict(item: any): void {
  props.workbench.toggleDefer("conflict", item.id);
}

function inspect(item: any): void {
  props.workbench.select({ type: "issue", id: item.id });
}

async function confirmPage(): Promise<void> {
  for (const item of paged.value) {
    if (!item.concept_id) continue;
    await props.workbench.confirmMapping(item.field.table, item.field.column, item.concept_id, "批量确认");
  }
}

async function publish(): Promise<void> {
  await props.workbench.runExport();
}
</script>

<template>
  <section class="triage">
    <div class="card triage-top">
      <div class="triage-progress">
        <span class="triage-label">字段口径</span>
        <strong>{{ confirmed }} / {{ total }}</strong>
        <span class="muted">还差 {{ remaining }} 项</span>
      </div>
      <div class="triage-bar"><span :style="{ width: percent + '%' }"></span></div>
      <button type="button" class="btn primary" :disabled="!!busy || !hasRegistry" @click="publish">发布数据字典</button>
    </div>

    <div v-if="exportDir" class="card triage-published">
      <span class="muted">已发布到</span>
      <span class="mono">{{ exportDir }}</span>
    </div>

    <div v-if="loading" class="card triage-loading" role="status">正在读取数据库结构…</div>

    <EmptyState
      v-else-if="!hasRegistry"
      title="还没有可治理的字段"
      detail="先选择连接并读取数据库结构。"
    >
      <div class="actions">
        <button type="button" class="btn primary" @click="workbench.openConnectionDialog()">选择或新建连接</button>
        <button type="button" class="btn" :disabled="!!busy" @click="workbench.runScan()">读取数据库结构</button>
      </div>
    </EmptyState>

    <div v-else class="triage-body">
      <div class="card triage-list">
        <div class="section-head"><h3>认字段</h3><span>{{ fieldsTodo.length }}</span></div>
        <ul>
          <li
            v-for="item in paged"
            :key="fieldKey(item)"
            :class="{ active: selectedKey === 'field:' + fieldKey(item) }"
            @click="selectField(item)"
          >
            {{ fieldKey(item) }}
            <span class="muted">→ {{ conceptName(item.concept_id) }}</span>
          </li>
        </ul>
        <div class="triage-pager">
          <button type="button" class="btn" :disabled="page === 0" @click="page -= 1">上一页</button>
          <span class="muted">{{ page + 1 }} / {{ pageCount }}</span>
          <button type="button" class="btn" :disabled="page + 1 >= pageCount" @click="page += 1">下一页</button>
          <button type="button" class="btn" :disabled="!!busy || !paged.length" @click="confirmPage">确认本页</button>
        </div>

        <div class="section-head"><h3>定冲突</h3><span>{{ conflictsTodo.length }}</span></div>
        <ul>
          <li
            v-for="item in conflictsTodo"
            :key="item.id"
            :class="{ active: selectedKey === 'conflict:' + item.id }"
            @click="selectConflict(item)"
          >
            {{ CONFLICT_LABELS[item.kind] ?? item.kind }}
          </li>
        </ul>
      </div>

      <div class="card triage-card">
        <template v-if="currentField">
          <div class="section-head">
            <h3>{{ fieldKey(currentField) }}</h3>
            <span>认字段</span>
          </div>
          <p>
            系统建议：<strong>{{ conceptName(currentField.concept_id) }}</strong>
            · 把握 {{ confidenceText(currentField.confidence) }}
          </p>
          <ul class="chips">
            <li v-for="(entry, index) in currentField.evidence.slice(0, 3)" :key="index" class="badge">{{ entry.summary }}</li>
          </ul>
          <div class="field">
            <label for="triage-concept">换一个</label>
            <select id="triage-concept" class="input" v-model="chosen">
              <option v-for="option in concepts" :key="option.id" :value="option.id">{{ option.name }}</option>
            </select>
          </div>
          <div class="actions">
            <button type="button" class="btn primary" :disabled="!!busy" @click="confirmCurrent">确认</button>
            <button type="button" class="btn" :disabled="!!busy" @click="deferCurrent">先不管</button>
          </div>
        </template>

        <template v-else-if="currentConflict">
          <div class="section-head">
            <h3>{{ CONFLICT_LABELS[currentConflict.kind] ?? currentConflict.kind }}</h3>
            <span>定冲突</span>
          </div>
          <ul class="chips">
            <li v-for="(entry, index) in currentConflict.evidence.slice(0, 4)" :key="index" class="badge">{{ entry.summary }}</li>
          </ul>
          <div class="actions">
            <button type="button" class="btn" @click="inspect(currentConflict)">查看依据</button>
            <button type="button" class="btn" @click="deferConflict(currentConflict)">先不管</button>
          </div>
        </template>

        <p v-else class="muted">没有待处理项</p>
      </div>
    </div>
  </section>
</template>

<style scoped>
.triage { display: flex; flex-direction: column; gap: 12px; padding: 12px 16px; }
.triage-top { display: flex; align-items: center; gap: 12px; }
.triage-progress { display: flex; align-items: baseline; gap: 8px; }
.triage-label { font-weight: 600; }
.triage-bar { flex: 1; height: 6px; border-radius: 999px; overflow: hidden; background: var(--muted, rgba(128, 128, 128, 0.2)); }
.triage-bar span { display: block; height: 100%; background: var(--primary, #4e92df); }
.triage-published { display: flex; align-items: baseline; gap: 8px; }
.triage-body { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr); gap: 12px; align-items: start; }
.triage-list ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
.triage-list li { padding: 6px 8px; border-radius: var(--radius, 6px); cursor: pointer; font-family: var(--font-mono, monospace); font-size: 12px; }
.triage-list li.active { background: var(--muted, rgba(128, 128, 128, 0.16)); }
.triage-pager { display: flex; align-items: center; gap: 8px; margin: 8px 0 12px; }
.chips { list-style: none; display: flex; flex-wrap: wrap; gap: 6px; padding: 0; margin: 8px 0; }
</style>
