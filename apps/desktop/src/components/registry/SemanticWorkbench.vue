<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import EmptyState from "../ui/EmptyState.vue";
import { translate, type UiLang } from "../../lib/i18n";

const props = defineProps<{ workbench: any }>();

const PAGE = 20;
const page = ref(0);
const chosen = ref("");
const selectedKey = ref("");
const subTab = ref<"traps" | "concepts" | "fields" | "changes">("traps");
const resolveChoice = ref("first");
const resolveNote = ref("");

function unwrap(value: any): any {
  return value && typeof value === "object" && "value" in value ? value.value : value;
}

const lang = computed<UiLang>(() => unwrap(props.workbench.lang) ?? "en");
const t = (key: string) => translate(lang.value, key);

const mappings = computed<any[]>(() => unwrap(props.workbench.mappings) ?? []);
const concepts = computed<any[]>(() => unwrap(props.workbench.concepts) ?? []);
const issues = computed<any[]>(() => unwrap(props.workbench.issues) ?? []);
const busy = computed(() => unwrap(props.workbench.busy) ?? null);
const loading = computed(() => busy.value === "load" || busy.value === "scan");
const exportDir = computed(() => unwrap(props.workbench.publishResult)?.directory ?? unwrap(props.workbench.exportResult)?.directory ?? "");
const changesResult = computed(() => unwrap(props.workbench.changesResult) ?? null);

const CONFLICT_KINDS = ["metric_conflict", "same_comment_different_data", "same_name_different_meaning"];
function conflictLabel(kind: string): string {
  if (lang.value === "zh") {
    if (kind === "metric_conflict") return "指标口径冲突";
    if (kind === "same_comment_different_data") return "注释一致但数据不一致";
    if (kind === "same_name_different_meaning") return "同名不同义";
    return kind;
  }
  if (kind === "metric_conflict") return "Metric definition conflict";
  if (kind === "same_comment_different_data") return "Same comment, different data";
  if (kind === "same_name_different_meaning") return "Same column name, different meaning";
  return kind;
}

function fieldKey(item: any): string {
  return `${item.field.table}.${item.field.column}`;
}

function conceptName(id: string | null): string {
  if (!id) return lang.value === "zh" ? "未归类" : "Unmapped";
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
      item.status !== "Confirmed" &&
      item.status !== "resolved" &&
      item.status !== "ignored" &&
      !props.workbench.isDeferred("conflict", item.id),
  ),
);

interface ConceptGroup {
  conceptId: string;
  conceptName: string;
  items: any[];
}

const conceptGroups = computed<ConceptGroup[]>(() => {
  const byConcept = new Map<string, any[]>();
  for (const item of fieldsTodo.value) {
    if (!item.concept_id) continue;
    const list = byConcept.get(item.concept_id) ?? [];
    list.push(item);
    byConcept.set(item.concept_id, list);
  }
  return Array.from(byConcept.entries())
    .map(([conceptId, items]) => ({
      conceptId,
      conceptName: conceptName(conceptId),
      items,
    }))
    .sort((a, b) => b.items.length - a.items.length);
});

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

const currentGroup = computed(() => {
  if (!selectedKey.value.startsWith("concept:")) return null;
  const id = selectedKey.value.slice("concept:".length);
  return conceptGroups.value.find((item) => item.conceptId === id) ?? null;
});

watch(
  [subTab, paged, conflictsTodo, conceptGroups],
  () => {
    if (subTab.value === "traps") {
      if (!currentConflict.value) {
        selectedKey.value = conflictsTodo.value.length ? `conflict:${conflictsTodo.value[0].id}` : "";
      }
    } else if (subTab.value === "concepts") {
      if (!currentGroup.value) {
        selectedKey.value = conceptGroups.value.length ? `concept:${conceptGroups.value[0].conceptId}` : "";
      }
    } else if (subTab.value === "fields") {
      if (!currentField.value) {
        selectedKey.value = paged.value.length ? `field:${fieldKey(paged.value[0])}` : "";
      }
    }
  },
  { immediate: true },
);

watch(currentField, (item) => {
  chosen.value = item?.concept_id ?? "";
});

watch(currentConflict, () => {
  resolveChoice.value = "first";
  resolveNote.value = "";
});

function selectField(item: any): void {
  selectedKey.value = `field:${fieldKey(item)}`;
}

function selectConflict(item: any): void {
  selectedKey.value = `conflict:${item.id}`;
}

function selectGroup(group: ConceptGroup): void {
  selectedKey.value = `concept:${group.conceptId}`;
}

async function confirmCurrent(): Promise<void> {
  const item = currentField.value;
  if (!item) return;
  const conceptId = chosen.value || item.concept_id || concepts.value[0]?.id;
  if (!conceptId) return;
  await props.workbench.confirmMapping(item.field.table, item.field.column, conceptId, "Canon triage confirmation");
}

async function confirmCurrentGroup(): Promise<void> {
  const group = currentGroup.value;
  if (!group || !group.items.length) return;
  if (typeof props.workbench.confirmMappingsBatch === "function") {
    await props.workbench.confirmMappingsBatch(
      group.items.map((item) => ({
        table: item.field.table,
        column: item.field.column,
        concept_id: group.conceptId,
        note: `Batch confirmed concept ${group.conceptName}`,
      })),
    );
  } else {
    for (const item of group.items) {
      await props.workbench.confirmMapping(item.field.table, item.field.column, group.conceptId, "Batch confirmed");
    }
  }
}

async function resolveCurrentConflict(): Promise<void> {
  const item = currentConflict.value;
  if (!item) return;
  if (typeof props.workbench.resolveIssue === "function") {
    await props.workbench.resolveIssue(
      item.id,
      resolveChoice.value,
      resolveNote.value.trim() || null,
    );
  }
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
  const items = paged.value.filter((item) => Boolean(item.concept_id));
  if (!items.length) return;
  if (typeof props.workbench.confirmMappingsBatch === "function") {
    await props.workbench.confirmMappingsBatch(
      items.map((item) => ({
        table: item.field.table,
        column: item.field.column,
        concept_id: item.concept_id,
        note: "Batch confirmed page",
      })),
    );
  } else {
    for (const item of items) {
      await props.workbench.confirmMapping(item.field.table, item.field.column, item.concept_id, "Batch confirmed");
    }
  }
}

async function publish(): Promise<void> {
  if (typeof props.workbench.runPublish === "function") {
    await props.workbench.runPublish();
  } else {
    await props.workbench.runExport();
  }
}

async function checkChanges(): Promise<void> {
  if (typeof props.workbench.runScanChanges === "function") {
    await props.workbench.runScanChanges();
  }
}

function moveSelection(delta: number): void {
  if (subTab.value === "traps" && conflictsTodo.value.length) {
    const idx = conflictsTodo.value.findIndex((item) => `conflict:${item.id}` === selectedKey.value);
    const next = Math.max(0, Math.min(conflictsTodo.value.length - 1, (idx < 0 ? 0 : idx) + delta));
    selectedKey.value = `conflict:${conflictsTodo.value[next].id}`;
  } else if (subTab.value === "concepts" && conceptGroups.value.length) {
    const idx = conceptGroups.value.findIndex((item) => `concept:${item.conceptId}` === selectedKey.value);
    const next = Math.max(0, Math.min(conceptGroups.value.length - 1, (idx < 0 ? 0 : idx) + delta));
    selectedKey.value = `concept:${conceptGroups.value[next].conceptId}`;
  } else if (subTab.value === "fields" && paged.value.length) {
    const idx = paged.value.findIndex((item) => `field:${fieldKey(item)}` === selectedKey.value);
    const next = Math.max(0, Math.min(paged.value.length - 1, (idx < 0 ? 0 : idx) + delta));
    selectedKey.value = `field:${fieldKey(paged.value[next])}`;
  }
}

function onKeydown(event: KeyboardEvent): void {
  const tag = (event.target as HTMLElement | null)?.tagName ?? "";
  if (["INPUT", "TEXTAREA", "SELECT"].includes(tag)) return;
  if (event.key === "j") {
    event.preventDefault();
    moveSelection(1);
  } else if (event.key === "k") {
    event.preventDefault();
    moveSelection(-1);
  } else if (event.key === "Enter") {
    if (subTab.value === "concepts" && currentGroup.value) {
      event.preventDefault();
      void confirmCurrentGroup();
    } else if (subTab.value === "fields" && currentField.value) {
      event.preventDefault();
      void confirmCurrent();
    }
  } else if (event.key === "s") {
    if (subTab.value === "traps" && currentConflict.value) {
      event.preventDefault();
      deferConflict(currentConflict.value);
    } else if (subTab.value === "fields" && currentField.value) {
      event.preventDefault();
      deferCurrent();
    }
  }
}

onMounted(() => window.addEventListener("keydown", onKeydown));
onUnmounted(() => window.removeEventListener("keydown", onKeydown));
</script>

<template>
  <section class="triage">
    <div class="triage-top">
      <div class="triage-progress">
        <span class="triage-label">{{ t("triage.confirmed") }}</span>
        <strong class="tabular">{{ confirmed }} / {{ total }}</strong>
        <span class="muted tabular">{{ remaining }} {{ t("triage.remaining") }}</span>
      </div>
      <div class="triage-bar"><span :style="{ width: percent + '%' }"></span></div>
      <div class="triage-top-actions">
        <button type="button" class="btn" :disabled="!!busy || !hasRegistry" @click="subTab = 'changes'; checkChanges()">
          {{ t("triage.checkChanges") }}
        </button>
        <button type="button" class="btn primary" :disabled="!!busy || !hasRegistry" @click="publish">
          {{ busy === "export" ? t("triage.publishing") : t("triage.publish") }}
        </button>
      </div>
    </div>

    <div v-if="exportDir" class="triage-published">
      <span class="muted">{{ lang === "zh" ? "已发布到" : "Published to" }}</span>
      <span class="mono">{{ exportDir }}</span>
    </div>

    <div v-if="loading" class="triage-loading" role="status">
      {{ lang === "zh" ? "正在读取数据库结构…" : "Reading database schema…" }}
    </div>

    <EmptyState
      v-else-if="!hasRegistry"
      :title="t('triage.emptyTitle')"
      :detail="t('triage.emptyDetail')"
    >
      <div class="actions">
        <button v-if="typeof workbench.runDemo === 'function'" type="button" class="btn primary" :disabled="!!busy" @click="workbench.runDemo()">
          {{ t("context.demoBtn") }}
        </button>
        <button type="button" class="btn" @click="workbench.openConnectionDialog()">
          {{ t("context.connectBtn") }}
        </button>
      </div>
    </EmptyState>

    <template v-else>
      <div class="triage-subnav-row">
        <nav class="assets-subnav" aria-label="Triage inbox views">
          <button type="button" :class="{ active: subTab === 'traps' }" @click="subTab = 'traps'">
            {{ t("triage.tabTraps") }} <span class="tabular">({{ conflictsTodo.length }})</span>
          </button>
          <button type="button" :class="{ active: subTab === 'concepts' }" @click="subTab = 'concepts'">
            {{ t("triage.tabConcepts") }} <span class="tabular">({{ conceptGroups.length }})</span>
          </button>
          <button type="button" :class="{ active: subTab === 'fields' }" @click="subTab = 'fields'">
            {{ t("triage.tabFields") }} <span class="tabular">({{ fieldsTodo.length }})</span>
          </button>
          <button type="button" :class="{ active: subTab === 'changes' }" @click="subTab = 'changes'">
            {{ t("triage.tabChanges") }}
          </button>
        </nav>
        <span class="muted mono shortcut-hint">{{ t("triage.shortcuts") }}</span>
      </div>

      <div v-if="subTab === 'traps'" class="triage-body">
        <div class="triage-list">
          <ul>
            <li
              v-for="item in conflictsTodo"
              :key="item.id"
              :class="{ active: selectedKey === 'conflict:' + item.id }"
              @click="selectConflict(item)"
            >
              <span class="badge sev-high">{{ item.severity }}</span>
              <span>{{ conflictLabel(item.kind) }}</span>
            </li>
          </ul>
          <p v-if="!conflictsTodo.length" class="muted">
            {{ lang === "zh" ? "所有高优先冲突已处理完毕。" : "All high-priority traps & conflicts are resolved." }}
          </p>
        </div>

        <div class="triage-card">
          <template v-if="currentConflict">
            <div class="section-head">
              <h3>{{ conflictLabel(currentConflict.kind) }}</h3>
              <span class="mono muted">{{ currentConflict.id }}</span>
            </div>
            <ul class="chips">
              <li v-for="(entry, index) in currentConflict.evidence.slice(0, 6)" :key="index" class="badge">
                {{ entry.summary }}
              </li>
            </ul>
            <div class="field">
              <label for="resolve-choice">{{ t("triage.resolveChoice") }}</label>
              <select id="resolve-choice" v-model="resolveChoice" class="input">
                <option value="first">{{ t("triage.choiceFirst") }}</option>
                <option value="second">{{ t("triage.choiceSecond") }}</option>
                <option value="different">{{ t("triage.choiceDifferent") }}</option>
                <option value="accept">{{ t("triage.choiceAccept") }}</option>
              </select>
            </div>
            <div class="field">
              <label for="resolve-note">{{ t("triage.resolveNote") }}</label>
              <input
                id="resolve-note"
                v-model="resolveNote"
                class="input"
                type="text"
                :placeholder="t('triage.resolvePlaceholder')"
              />
            </div>
            <div class="actions">
              <button type="button" class="btn primary" :disabled="!!busy" @click="resolveCurrentConflict">
                {{ t("triage.resolve") }}
              </button>
              <button type="button" class="btn" @click="inspect(currentConflict)">
                {{ lang === "zh" ? "查看依据" : "Inspect" }}
              </button>
              <button type="button" class="btn" @click="deferConflict(currentConflict)">
                {{ t("triage.defer") }}
              </button>
            </div>
          </template>
          <p v-else class="muted">{{ lang === "zh" ? "没有待处置冲突" : "No pending conflicts" }}</p>
        </div>
      </div>

      <div v-else-if="subTab === 'concepts'" class="triage-body">
        <div class="triage-list">
          <ul>
            <li
              v-for="group in conceptGroups"
              :key="group.conceptId"
              :class="{ active: selectedKey === 'concept:' + group.conceptId }"
              @click="selectGroup(group)"
            >
              <span>{{ group.conceptName }}</span>
              <span class="muted tabular">{{ group.items.length }} {{ lang === "zh" ? "个字段" : "fields" }}</span>
            </li>
          </ul>
          <p v-if="!conceptGroups.length" class="muted">
            {{ lang === "zh" ? "没有待批量确认的概念组。" : "No concept groups waiting for confirmation." }}
          </p>
        </div>

        <div class="triage-card">
          <template v-if="currentGroup">
            <div class="section-head">
              <h3>{{ currentGroup.conceptName }}</h3>
              <span class="badge tabular">{{ currentGroup.items.length }} {{ lang === "zh" ? "个映射字段" : "mapped fields" }}</span>
            </div>
            <ul class="concept-fields-list">
              <li v-for="item in currentGroup.items" :key="fieldKey(item)">
                <span class="mono">{{ fieldKey(item) }}</span>
                <span class="muted tabular">{{ confidenceText(item.confidence) }}</span>
              </li>
            </ul>
            <div class="actions">
              <button type="button" class="btn primary" :disabled="!!busy" @click="confirmCurrentGroup">
                {{ t("triage.confirmConcept") }} ({{ currentGroup.items.length }})
              </button>
            </div>
          </template>
          <p v-else class="muted">{{ lang === "zh" ? "没有待处理概念组" : "No pending concept groups" }}</p>
        </div>
      </div>

      <div v-else-if="subTab === 'fields'" class="triage-body">
        <div class="triage-list">
          <ul>
            <li
              v-for="item in paged"
              :key="fieldKey(item)"
              :class="{ active: selectedKey === 'field:' + fieldKey(item) }"
              @click="selectField(item)"
            >
              <span class="mono">{{ fieldKey(item) }}</span>
              <span class="muted">→ {{ conceptName(item.concept_id) }}</span>
            </li>
          </ul>
          <div class="triage-pager">
            <button type="button" class="btn" :disabled="page === 0" @click="page -= 1">
              {{ lang === "zh" ? "上一页" : "Prev" }}
            </button>
            <span class="muted tabular">{{ page + 1 }} / {{ pageCount }}</span>
            <button type="button" class="btn" :disabled="page + 1 >= pageCount" @click="page += 1">
              {{ lang === "zh" ? "下一页" : "Next" }}
            </button>
            <button type="button" class="btn" :disabled="!!busy || !paged.length" @click="confirmPage">
              {{ t("triage.confirmPage") }}
            </button>
          </div>
        </div>

        <div class="triage-card">
          <template v-if="currentField">
            <div class="section-head">
              <h3 class="mono">{{ fieldKey(currentField) }}</h3>
              <span class="muted tabular">{{ confidenceText(currentField.confidence) }}</span>
            </div>
            <p>
              {{ lang === "zh" ? "系统建议：" : "Suggested:" }}
              <strong>{{ conceptName(currentField.concept_id) }}</strong>
            </p>
            <ul class="chips">
              <li v-for="(entry, index) in currentField.evidence.slice(0, 4)" :key="index" class="badge">{{ entry.summary }}</li>
            </ul>
            <div class="field">
              <label for="triage-concept">{{ lang === "zh" ? "概念归属" : "Assign concept" }}</label>
              <select id="triage-concept" class="input" v-model="chosen">
                <option v-for="option in concepts" :key="option.id" :value="option.id">{{ option.name }}</option>
              </select>
            </div>
            <div class="actions">
              <button type="button" class="btn primary" :disabled="!!busy" @click="confirmCurrent">{{ t("triage.confirmField") }}</button>
              <button type="button" class="btn" :disabled="!!busy" @click="deferCurrent">{{ t("triage.defer") }}</button>
            </div>
          </template>
          <p v-else class="muted">{{ lang === "zh" ? "没有待处理项" : "No pending fields" }}</p>
        </div>
      </div>

      <div v-else class="triage-changes">
        <div v-if="!changesResult" class="triage-card">
          <p class="muted">{{ t("triage.changesNeedScan") }}</p>
          <div class="actions">
            <button type="button" class="btn primary" :disabled="!!busy" @click="checkChanges">
              {{ t("triage.checkChanges") }}
            </button>
          </div>
        </div>
        <div v-else class="triage-card">
          <div class="section-head">
            <h3>{{ t("triage.tabChanges") }}</h3>
            <span class="badge tabular">{{ changesResult.suppressed }} {{ t("triage.suppressed") }}</span>
          </div>
          <ul v-if="changesResult.notes?.length" class="changes-notes">
            <li v-for="(note, idx) in changesResult.notes" :key="idx">{{ note }}</li>
          </ul>
          <pre class="preview-code mono">{{ JSON.stringify(changesResult.changes, null, 2) }}</pre>
        </div>
      </div>
    </template>
  </section>
</template>
