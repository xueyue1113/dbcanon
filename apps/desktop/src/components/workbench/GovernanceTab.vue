<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { translate, type UiLang } from "../../lib/i18n";
import { headingForIssue, kindText, scopeCount, severityText, suggestionForIssue } from "../../lib/pick";
import type { Evidence, FieldMapping, Issue, Metric } from "../../types";

const props = defineProps<{ workbench: any }>();

type Group = "family" | "metric" | "low" | "batch";
type View = "decision" | "batch" | "all" | "concepts";

interface GovItem {
  key: string;
  kind: "issue" | "mapping";
  group: Group;
  title: string;
  chipLabel: string;
  chipMute: boolean;
  table: string;
  summary: string;
  sev: string;
  sevMute: boolean;
  recommendation: string;
  recConceptId: string | null;
  confidence: number | null;
  issue?: Issue;
  mapping?: FieldMapping;
}

const view = ref<View>("decision");
const selectedKey = ref("");
const selectedConcept = ref("");
const search = ref("");
const pickChoice = ref("first");
const pickConcept = ref("");

const RESOLVED = ["Confirmed", "confirmed", "resolved", "Resolved", "ignored", "Ignored", "deferred"];
const LOW_THRESHOLD = 0.6;
const BATCH_THRESHOLD = 0.8;

function unwrap(value: any): any {
  return value && typeof value === "object" && "value" in value ? value.value : value;
}

const workbench = props.workbench;
const lang = computed<UiLang>(() => unwrap(workbench.lang) ?? "en");
const isZh = computed(() => lang.value === "zh");
const t = (key: string) => translate(lang.value, key);

const mappings = computed<FieldMapping[]>(() => unwrap(workbench.mappings) ?? []);
const issues = computed<Issue[]>(() => unwrap(workbench.issues) ?? []);
const concepts = computed<any[]>(() => unwrap(workbench.concepts) ?? []);
const metrics = computed<Metric[]>(() => unwrap(workbench.metrics) ?? []);
const busy = computed(() => unwrap(workbench.busy) ?? null);
const publishResult = computed<any>(() => unwrap(workbench.publishResult) ?? null);

const total = computed(() => mappings.value.length);
const confirmed = computed(() => mappings.value.filter((item) => item.status === "Confirmed").length);
const percent = computed(() => (total.value ? Math.round((confirmed.value / total.value) * 1000) / 10 : 0));

const hasContent = computed(() => total.value > 0 || issues.value.length > 0 || concepts.value.length > 0);

function isDeferred(kind: string, key: string): boolean {
  return typeof workbench.isDeferred === "function" ? workbench.isDeferred(kind, key) : false;
}

function fieldKeyOf(item: FieldMapping): string {
  return `${item.field.table}.${item.field.column}`;
}

function conflictLabel(kind: string): string {
  return kindText(kind, isZh.value);
}

function conceptName(id: string | null): string {
  if (!id) return isZh.value ? "未归类" : "Unmapped";
  return concepts.value.find((item) => item.id === id)?.name ?? id;
}

function scopeOf(issue: Issue): string {
  const count = scopeCount(issue, mappings.value);
  if (count > 0) return `${count} ${isZh.value ? "张表" : "tables"}`;
  return isZh.value ? "字段族" : "field family";
}

function issueFields(issue: Issue): { title: string; table: string; sev: string; sevMute: boolean } {
  const heading = headingForIssue(issue, metrics.value, concepts.value, mappings.value, isZh.value);
  const severity = issue.severity.trim().toLowerCase();
  return {
    title: heading.title,
    table: heading.table && !heading.title.includes(heading.table) ? heading.table : "",
    sev: severityText(issue.severity, isZh.value),
    sevMute: severity === "low" || severity === "info",
  };
}

function metaOf(item: GovItem | null): string {
  if (!item) return "";
  return [item.summary, item.sev].filter(Boolean).join(" · ");
}

const issueItems = computed<GovItem[]>(() => {
  const result: GovItem[] = [];
  for (const issue of issues.value) {
    if (result.length >= 300) break;
    if (RESOLVED.includes(issue.status)) continue;
    if (!["metric_conflict", "same_comment_different_data", "same_name_different_meaning"].includes(issue.kind)) continue;
    if (isDeferred("issue", issue.id)) continue;
    result.push({
      key: `issue:${issue.id}`,
      kind: "issue",
      group: issue.kind === "metric_conflict" ? "metric" : "family",
      ...issueFields(issue),
      chipLabel: conflictLabel(issue.kind),
      chipMute: false,
      summary: `${scopeOf(issue)} · ${issue.evidence.length} ${isZh.value ? "条证据" : "evidence"}`,
      recommendation: suggestionForIssue(issue, metrics.value, concepts.value, isZh.value),
      recConceptId: null,
      confidence: null,
      issue,
    });
  }
  return result;
});

const lowCount = computed(
  () =>
    mappings.value.filter(
      (item) =>
        item.status !== "Confirmed" &&
        Boolean(item.concept_id) &&
        item.confidence !== null &&
        (item.confidence ?? 1) < LOW_THRESHOLD &&
        !isDeferred("mapping", fieldKeyOf(item)),
    ).length,
);

const lowItems = computed<GovItem[]>(() => {
  const result: GovItem[] = [];
  for (const item of mappings.value) {
    if (result.length >= 300) break;
    if (item.status === "Confirmed") continue;
    if (!item.concept_id) continue;
    if (item.confidence === null || (item.confidence ?? 1) >= LOW_THRESHOLD) continue;
    if (isDeferred("mapping", fieldKeyOf(item))) continue;
    result.push({
      key: `mapping:${fieldKeyOf(item)}`,
      kind: "mapping",
      group: "low",
      title: fieldKeyOf(item),
      chipLabel: t("gov.groupLow"),
      chipMute: true,
      summary: `${conceptName(item.concept_id)} · ${(item.confidence ?? 0).toFixed(2)}`,
      recommendation: conceptName(item.concept_id),
      recConceptId: item.concept_id,
      confidence: item.confidence,
      table: "",
      sev: "",
      sevMute: false,
      mapping: item,
    });
  }
  return result;
});

const batchCount = computed(
  () =>
    mappings.value.filter(
      (item) =>
        item.status !== "Confirmed" &&
        Boolean(item.concept_id) &&
        item.confidence !== null &&
        (item.confidence ?? 0) >= BATCH_THRESHOLD &&
        !isDeferred("mapping", fieldKeyOf(item)),
    ).length,
);

const batchItems = computed<GovItem[]>(() => {
  const result: GovItem[] = [];
  for (const item of mappings.value) {
    if (result.length >= 300) break;
    if (item.status === "Confirmed") continue;
    if (!item.concept_id) continue;
    if (item.confidence === null || (item.confidence ?? 0) < BATCH_THRESHOLD) continue;
    if (isDeferred("mapping", fieldKeyOf(item))) continue;
    result.push({
      key: `mapping:${fieldKeyOf(item)}`,
      kind: "mapping",
      group: "batch",
      title: fieldKeyOf(item),
      chipLabel: t("today.batchable"),
      chipMute: true,
      summary: `${conceptName(item.concept_id)} · ${(item.confidence ?? 0).toFixed(2)}`,
      recommendation: conceptName(item.concept_id),
      recConceptId: item.concept_id,
      confidence: item.confidence,
      table: "",
      sev: "",
      sevMute: false,
      mapping: item,
    });
  }
  return result;
});

const conceptGroups = computed(() => {
  const by = new Map<string, { conceptId: string; name: string; items: FieldMapping[] }>();
  for (const item of mappings.value) {
    if (item.status === "Confirmed" || !item.concept_id) continue;
    const group = by.get(item.concept_id) ?? { conceptId: item.concept_id, name: conceptName(item.concept_id), items: [] };
    group.items.push(item);
    by.set(item.concept_id, group);
  }
  return [...by.values()].sort((a, b) => b.items.length - a.items.length).slice(0, 300);
});

const governmentIssueCount = computed(
  () =>
    issues.value.filter(
      (issue) =>
        !RESOLVED.includes(issue.status) &&
        ["metric_conflict", "same_comment_different_data", "same_name_different_meaning"].includes(issue.kind) &&
        !isDeferred("issue", issue.id),
    ).length,
);
const decisionCount = computed(() => governmentIssueCount.value + lowCount.value);
const pendingCount = computed(() => decisionCount.value + batchCount.value);

const familyItems = computed(() => issueItems.value.filter((item) => item.group === "family"));
const metricItems = computed(() => issueItems.value.filter((item) => item.group === "metric"));

const needle = computed(() => search.value.trim().toLowerCase());
function matchItem(item: GovItem): boolean {
  if (!needle.value) return true;
  return `${item.title} ${item.summary} ${item.recommendation} ${item.chipLabel}`.toLowerCase().includes(needle.value);
}

const visibleFamily = computed(() => familyItems.value.filter(matchItem));
const visibleMetric = computed(() => metricItems.value.filter(matchItem));
const visibleLow = computed(() => lowItems.value.filter(matchItem));
const visibleBatch = computed(() => batchItems.value.filter(matchItem));

const viewItems = computed<GovItem[]>(() => {
  if (view.value === "decision") return [...visibleFamily.value, ...visibleMetric.value, ...visibleLow.value];
  if (view.value === "batch") return visibleBatch.value;
  if (view.value === "all") return [...visibleFamily.value, ...visibleMetric.value, ...visibleLow.value, ...visibleBatch.value];
  return [];
});

const currentItem = computed<GovItem | null>(() => viewItems.value.find((item) => item.key === selectedKey.value) ?? null);
const currentGroup = computed(() => conceptGroups.value.find((group) => group.conceptId === selectedConcept.value) ?? null);

watch(
  [view, viewItems],
  () => {
    if (view.value === "concepts") {
      if (!currentGroup.value) selectedConcept.value = conceptGroups.value[0]?.conceptId ?? "";
      return;
    }
    if (!currentItem.value) selectedKey.value = viewItems.value[0]?.key ?? "";
  },
  { immediate: true },
);

watch(currentItem, (item) => {
  pickChoice.value = "first";
  pickConcept.value = item?.recConceptId ?? item?.mapping?.concept_id ?? "";
});

const evidenceBuckets = computed(() => {
  const list: Evidence[] = currentItem.value?.issue?.evidence ?? currentItem.value?.mapping?.evidence ?? [];
  const sql = list.filter((entry) => entry.kind === "sql" || /^(select|with)\b/i.test(entry.summary.trim()));
  const rest = list.filter((entry) => !sql.includes(entry));
  const sourceNotes = rest.filter((entry) => /comment|annotation|note|注释|schema/i.test(`${entry.kind} ${entry.summary}`));
  const distribution = rest.filter((entry) => !sourceNotes.includes(entry));
  return { sourceNotes, distribution, sql };
});

function selectRow(item: GovItem): void {
  selectedKey.value = item.key;
}

function selectConcept(group: { conceptId: string }): void {
  selectedConcept.value = group.conceptId;
}

async function confirmItem(item: GovItem | null): Promise<void> {
  if (!item) return;
  if (item.kind === "issue" && item.issue) {
    if (typeof workbench.resolveIssue === "function") {
      await workbench.resolveIssue(item.issue.id, pickChoice.value || "first", null);
    }
    return;
  }
  if (item.mapping) {
    const conceptId = pickConcept.value || item.recConceptId || item.mapping.concept_id;
    if (!conceptId) return;
    if (typeof workbench.confirmMapping === "function") {
      await workbench.confirmMapping(item.mapping.field.table, item.mapping.field.column, conceptId, "Governance confirmation");
    }
  }
}

function swapItem(item: GovItem): void {
  selectedKey.value = item.key;
  pickConcept.value = item.recConceptId ?? item.mapping?.concept_id ?? "";
  pickChoice.value = "second";
}

function skipItem(item: GovItem): void {
  if (typeof workbench.toggleDefer !== "function") return;
  if (item.kind === "issue" && item.issue) workbench.toggleDefer("issue", item.issue.id);
  else if (item.mapping) workbench.toggleDefer("mapping", fieldKeyOf(item.mapping));
}

async function confirmBatch(): Promise<void> {
  if (typeof workbench.confirmMappingsBatch !== "function") return;
  const confirmations = batchItems.value
    .filter((item) => item.mapping && item.recConceptId)
    .map((item) => ({
      table: item.mapping!.field.table,
      column: item.mapping!.field.column,
      concept_id: item.recConceptId as string,
      note: "Batch confirmed from governance queue",
    }));
  if (confirmations.length) await workbench.confirmMappingsBatch(confirmations);
}

async function confirmGroup(): Promise<void> {
  if (typeof workbench.confirmMappingsBatch !== "function" || !currentGroup.value) return;
  await workbench.confirmMappingsBatch(
    currentGroup.value.items.map((item) => ({
      table: item.field.table,
      column: item.field.column,
      concept_id: currentGroup.value!.conceptId,
      note: `Batch confirmed concept ${currentGroup.value!.name}`,
    })),
  );
}

async function publish(): Promise<void> {
  if (typeof workbench.runPublish === "function") await workbench.runPublish();
}

function connect(): void {
  if (typeof workbench.openConnectionDialog === "function") workbench.openConnectionDialog();
}

function runDemo(): void {
  if (typeof workbench.runDemo === "function") workbench.runDemo();
}
</script>

<template>
  <div class="gov">
    <div class="gov-main">
      <div class="gov-head">
        <div class="gov-hrow">
          <h1>{{ t("gov.title") }}</h1>
          <div class="gov-prog">
            <span>{{ t("triage.confirmed") }} <b class="num">{{ confirmed }} / {{ total }}</b></span>
            <span class="m"><i :style="{ width: percent + '%' }"></i></span>
            <button type="button" class="wb-linkbtn" :disabled="busy" @click="publish">{{ t("triage.publish") }}</button>
          </div>
        </div>

        <div v-if="publishResult?.directory" class="gov-published">
          {{ t("gov.published") }} <b>{{ publishResult.directory }}</b>
        </div>

        <div class="gov-tabs">
          <button type="button" class="gov-tab" :class="{ on: view === 'decision' }" @click="view = 'decision'">
            {{ t("gov.tabDecision") }}<span class="n">{{ decisionCount }}</span>
          </button>
          <button type="button" class="gov-tab" :class="{ on: view === 'batch' }" @click="view = 'batch'">
            {{ t("gov.tabBatch") }}<span class="n">{{ batchCount }}</span>
          </button>
          <button type="button" class="gov-tab" :class="{ on: view === 'all' }" @click="view = 'all'">
            {{ t("gov.tabAll") }}<span class="n">{{ pendingCount }}</span>
          </button>
          <button type="button" class="gov-tab" :class="{ on: view === 'concepts' }" @click="view = 'concepts'">
            {{ t("triage.tabConcepts") + " (" + conceptGroups.length + ")" }}
          </button>
        </div>

        <div v-if="batchCount > 0 && view !== 'concepts'" class="gov-batch">
          <div class="t"><b class="num">{{ batchCount }}</b> {{ t("gov.batchReady") }}</div>
          <div class="bact">
            <button type="button" class="gov-btn" :disabled="busy" @click="confirmBatch">{{ t("gov.batchConfirm") }}</button>
          </div>
        </div>

        <div v-if="view !== 'concepts'" class="gov-filters">
          <label class="gov-fsearch">
            <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
              <circle cx="7" cy="7" r="4.6" /><path d="M10.5 10.5 14 14" />
            </svg>
            <input v-model="search" type="text" :placeholder="t('gov.search')" />
          </label>
        </div>
      </div>

      <div v-if="!hasContent" class="gov-empty">
        <strong>{{ t("gov.empty") }}</strong>
        <p>{{ t("gov.emptyHint") }}</p>
        <div class="today-empty-actions">
          <button type="button" class="a" @click="connect">{{ isZh ? "连接数据库" : "Connect database" }}</button>
          <button type="button" class="a ghost" @click="runDemo">{{ isZh ? "一键体验示例库" : "Try demo" }}</button>
        </div>
      </div>

      <div v-else-if="view === 'concepts'" class="gov-list">
        <div class="gov-ghead"><b>{{ t("triage.tabConcepts") }}</b><span class="hint">{{ isZh ? "按概念批量确认" : "Confirm a whole concept at once" }}</span><span class="n">{{ conceptGroups.length }}</span></div>
        <div v-if="!conceptGroups.length" class="gov-empty"><strong>{{ isZh ? "没有待批量确认的概念组" : "No concept groups waiting" }}</strong></div>
        <template v-else>
          <div
            v-for="group in conceptGroups"
            :key="group.conceptId"
            class="gov-concept-row"
            :class="{ sel: group.conceptId === selectedConcept }"
            @click="selectConcept(group)"
          >
            <span>{{ group.name }}</span>
            <span class="cf">{{ group.items.length }} {{ isZh ? "个字段" : "fields" }}</span>
          </div>
          <div v-if="currentGroup" class="gov-concept-fields">
            <div class="gov-filters">
              <button type="button" class="gov-btn" :disabled="busy" @click="confirmGroup">
                {{ t("triage.confirmConcept") }} ({{ currentGroup.items.length }})
              </button>
            </div>
            <ul class="gov-concept-fields">
              <li v-for="item in currentGroup.items" :key="fieldKeyOf(item)">
                <span class="mono">{{ fieldKeyOf(item) }}</span>
                <span>{{ conceptName(item.concept_id) }} · {{ (item.confidence ?? 0).toFixed(2) }}</span>
              </li>
            </ul>
          </div>
        </template>
      </div>

      <div v-else class="gov-list">
        <template v-if="view !== 'batch'">
          <template v-if="visibleFamily.length">
            <div class="gov-ghead"><b>{{ t("gov.groupFamily") }}</b><span class="hint">{{ t("gov.groupFamilyHint") }}</span><span class="n">{{ visibleFamily.length }}</span></div>
            <div
              v-for="item in visibleFamily"
              :key="item.key"
              class="gov-card"
              :class="{ sel: item.key === selectedKey }"
              @click="selectRow(item)"
            >
              <div>
                <p class="gov-cq"><span class="t">{{ item.title }}</span><span class="gov-chip">{{ item.chipLabel }}</span></p>
                <p class="gov-cr">
                  <span v-if="item.table" class="tbl">{{ item.table }}</span><em>{{ isZh ? "推荐" : "Rec" }}</em><b>{{ item.recommendation }}</b>
                </p>
              </div>
              <div class="gov-cev"><span>{{ item.summary }}</span><span v-if="item.sev" class="sev" :class="{ mute: item.sevMute }">{{ item.sev }}</span></div>
              <div class="gov-cacts">
                <button type="button" class="a ok" @click.stop="confirmItem(item)">{{ t("gov.confirm") }}</button>
                <button type="button" class="a" @click.stop="swapItem(item)">{{ t("gov.swap") }}</button>
                <button type="button" class="a" @click.stop="skipItem(item)">{{ t("gov.skip") }}</button>
              </div>
            </div>
          </template>

          <template v-if="visibleMetric.length">
            <div class="gov-ghead"><b>{{ t("gov.groupMetric") }}</b><span class="hint">{{ t("gov.groupMetricHint") }}</span><span class="n">{{ visibleMetric.length }}</span></div>
            <div
              v-for="item in visibleMetric"
              :key="item.key"
              class="gov-card"
              :class="{ sel: item.key === selectedKey }"
              @click="selectRow(item)"
            >
              <div>
                <p class="gov-cq"><span class="t">{{ item.title }}</span><span class="gov-chip">{{ item.chipLabel }}</span></p>
                <p class="gov-cr">
                  <span v-if="item.table" class="tbl">{{ item.table }}</span><em>{{ isZh ? "推荐" : "Rec" }}</em><b>{{ item.recommendation }}</b>
                </p>
              </div>
              <div class="gov-cev"><span>{{ item.summary }}</span><span v-if="item.sev" class="sev" :class="{ mute: item.sevMute }">{{ item.sev }}</span></div>
              <div class="gov-cacts">
                <button type="button" class="a ok" @click.stop="confirmItem(item)">{{ t("gov.confirm") }}</button>
                <button type="button" class="a" @click.stop="swapItem(item)">{{ t("gov.swap") }}</button>
                <button type="button" class="a" @click.stop="skipItem(item)">{{ t("gov.skip") }}</button>
              </div>
            </div>
          </template>

          <template v-if="visibleLow.length">
            <div class="gov-ghead"><b>{{ t("gov.groupLow") }}</b><span class="hint">{{ t("gov.groupLowHint") }}</span><span class="n">{{ lowCount }}</span></div>
            <div
              v-for="item in visibleLow"
              :key="item.key"
              class="gov-card"
              :class="{ sel: item.key === selectedKey }"
              @click="selectRow(item)"
            >
              <div>
                <p class="gov-cq"><span class="t">{{ item.title }}</span><span class="gov-chip mute">{{ item.chipLabel }}</span></p>
                <p class="gov-cr">
                  <span v-if="item.table" class="tbl">{{ item.table }}</span><em>{{ isZh ? "推荐" : "Rec" }}</em><b>{{ item.recommendation }}</b>
                </p>
              </div>
              <div class="gov-cev"><span>{{ item.summary }}</span><span v-if="item.sev" class="sev" :class="{ mute: item.sevMute }">{{ item.sev }}</span></div>
              <div class="gov-cacts">
                <button type="button" class="a ok" @click.stop="confirmItem(item)">{{ t("gov.confirm") }}</button>
                <button type="button" class="a" @click.stop="swapItem(item)">{{ t("gov.swap") }}</button>
                <button type="button" class="a" @click.stop="skipItem(item)">{{ t("gov.skip") }}</button>
              </div>
            </div>
          </template>
        </template>

        <template v-if="view === 'batch' || view === 'all'">
          <template v-if="visibleBatch.length">
            <div class="gov-ghead"><b>{{ t("gov.tabBatch") }}</b><span class="hint">{{ t("gov.batchReady") }}</span><span class="n">{{ batchCount }}</span></div>
            <div
              v-for="item in visibleBatch"
              :key="item.key"
              class="gov-card"
              :class="{ sel: item.key === selectedKey }"
              @click="selectRow(item)"
            >
              <div>
                <p class="gov-cq"><span class="t">{{ item.title }}</span><span class="gov-chip mute">{{ item.chipLabel }}</span></p>
                <p class="gov-cr">
                  <span v-if="item.table" class="tbl">{{ item.table }}</span><em>{{ isZh ? "推荐" : "Rec" }}</em><b>{{ item.recommendation }}</b>
                </p>
              </div>
              <div class="gov-cev"><span>{{ item.summary }}</span><span v-if="item.sev" class="sev" :class="{ mute: item.sevMute }">{{ item.sev }}</span></div>
              <div class="gov-cacts">
                <button type="button" class="a ok" @click.stop="confirmItem(item)">{{ t("gov.confirm") }}</button>
                <button type="button" class="a" @click.stop="skipItem(item)">{{ t("gov.skip") }}</button>
              </div>
            </div>
          </template>
        </template>

        <div v-if="!viewItems.length" class="gov-empty">
          <strong>{{ t("gov.empty") }}</strong>
          <p>{{ t("gov.emptyHint") }}</p>
        </div>
      </div>
    </div>

    <aside class="gov-pane">
      <template v-if="currentItem">
        <div class="gov-phead">
          <div class="gov-eyeb">{{ currentItem.kind === "issue" ? (isZh ? "决策问题" : "Decision issue") : (isZh ? "字段映射" : "Field mapping") }}</div>
          <h2>{{ currentItem.title }}<span class="gov-chip" :class="{ mute: currentItem.chipMute }">{{ currentItem.chipLabel }}</span></h2>
          <p>{{ metaOf(currentItem) }}</p>
        </div>

        <div class="gov-pbody">
          <div class="gov-sec">
            <h4>{{ t("gov.recommended") }}</h4>
            <div class="gov-rec">{{ currentItem.recommendation }}</div>
            <div v-if="currentItem.kind === 'mapping'" class="field" style="margin-top: 8px">
              <select v-model="pickConcept" class="input">
                <option v-for="option in concepts" :key="option.id" :value="option.id">{{ option.name }}</option>
              </select>
            </div>
            <div v-else class="field" style="margin-top: 8px">
              <select v-model="pickChoice" class="input">
                <option value="first">{{ t("triage.choiceFirst") }}</option>
                <option value="second">{{ t("triage.choiceSecond") }}</option>
                <option value="different">{{ t("triage.choiceDifferent") }}</option>
                <option value="accept">{{ t("triage.choiceAccept") }}</option>
              </select>
            </div>
          </div>

          <div v-if="evidenceBuckets.sourceNotes.length" class="gov-sec">
            <h4>{{ t("gov.sourceNotes") }}<span>{{ evidenceBuckets.sourceNotes.length }}</span></h4>
            <div v-for="(entry, index) in evidenceBuckets.sourceNotes" :key="index" class="gov-ev">
              <div class="k">{{ entry.source || entry.kind }}</div>
              <div class="v"><em>{{ entry.summary }}</em><i v-if="entry.score !== null">score {{ entry.score }}</i></div>
            </div>
          </div>

          <div v-if="evidenceBuckets.distribution.length" class="gov-sec">
            <h4>{{ t("gov.distribution") }}<span>{{ evidenceBuckets.distribution.length }}</span></h4>
            <div class="gov-dist">
              <div v-for="(entry, index) in evidenceBuckets.distribution" :key="index" class="r">
                <code>{{ entry.source || entry.kind }}</code><span>{{ entry.summary }}</span>
              </div>
            </div>
          </div>

          <div v-if="evidenceBuckets.sql.length" class="gov-sec">
            <h4>{{ t("gov.viewSql") }}</h4>
            <pre class="gov-pre">{{ evidenceBuckets.sql.map((entry) => entry.summary).join("\n") }}</pre>
          </div>
        </div>

        <div class="gov-pfoot">
          <button type="button" class="btn-primary" :disabled="busy" @click="confirmItem(currentItem)">
            {{ currentItem.kind === "issue" ? t("triage.resolve") : t("gov.confirm") }}
          </button>
          <button type="button" class="btn-ghost" :disabled="busy" @click="swapItem(currentItem)">{{ t("gov.swap") }}</button>
          <button type="button" class="a" @click="skipItem(currentItem)">{{ t("gov.skip") }}</button>
          <span v-if="publishResult?.directory" class="sp">{{ t("gov.published") }} {{ publishResult.directory }}</span>
        </div>
      </template>

      <div v-else class="gov-empty">
        <strong>{{ t("gov.pickHint") }}</strong>
      </div>
    </aside>
  </div>
</template>
