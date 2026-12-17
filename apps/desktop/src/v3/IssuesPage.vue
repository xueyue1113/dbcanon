<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import VimViewer from "./VimViewer.vue";
import {
  confirmGroup,
  confirmPrefillBatch,
  registryGroupMembers,
  registryPage,
  registrySummary,
  registryUndo,
  undoBatch,
  type RegistryRow,
  type RegistrySummary,
} from "../data/registry";
import { ensureRegistry, go, loadOverview, openTable, projectRoot, state, t, toast } from "./state";
import { formatStamp } from "./time";
import { copyText } from "./clipboard";
import {
  annotationSave,
  aiExplainIssue,
  exportArtifact,
  remediationPreview,
  remediationResolved,
  type AiExplainView,
  type RemediationPreview,
  type RemediationResolved,
} from "./api";
import {
  semanticReopen,
  semanticReport,
  semanticResolve,
  type SemanticAuditView,
  type SemanticCheckRow,
} from "../api";

type Facet = "all" | "conflict" | "prefill" | "suggest" | "none" | "confirmed";

interface Member {
  table: string;
  column: string;
  conceptId: string | null;
  comment: string;
  state: string;
  status: string;
  prefill: boolean;
  businessNote: string;
  evidence: { kind: string; summary: string }[];
}

type MeaningChoice = number | "custom" | null;

type IssueTab = "open" | "remediation" | "resolved" | "semantic";
const tab = ref<IssueTab>("open");
const semanticView = ref<SemanticAuditView | null>(null);
const semanticBusy = ref(false);
const semanticError = ref("");

async function loadSemantic(): Promise<void> {
  const root = projectRoot.value;
  if (!root || semanticBusy.value) return;
  semanticBusy.value = true;
  semanticError.value = "";
  try {
    semanticView.value = await semanticReport(root);
  } catch (reason) {
    semanticError.value = String(reason);
  } finally {
    semanticBusy.value = false;
  }
}

async function resolveSemantic(row: SemanticCheckRow, action: "confirmed" | "ignored"): Promise<void> {
  const root = projectRoot.value;
  if (!root || semanticBusy.value) return;
  semanticBusy.value = true;
  try {
    semanticView.value = await semanticResolve({ project_root: root, table: row.table, column: row.column, action });
  } catch (reason) {
    semanticError.value = String(reason);
  } finally {
    semanticBusy.value = false;
  }
}

async function reopenSemantic(row: SemanticCheckRow): Promise<void> {
  const root = projectRoot.value;
  if (!root || semanticBusy.value) return;
  semanticBusy.value = true;
  try {
    semanticView.value = await semanticReopen({ project_root: root, table: row.table, column: row.column });
  } catch (reason) {
    semanticError.value = String(reason);
  } finally {
    semanticBusy.value = false;
  }
}

const semanticFindings = computed(() => (semanticView.value?.report.rows ?? []).filter((row) => row.status === "mismatch"));

const facet = ref<Facet>("conflict");
const facetGuideOpen = ref(false);
const summary = ref<RegistrySummary | null>(null);
const rows = ref<RegistryRow[]>([]);
const matched = ref(0);
const loading = ref(false);
const error = ref("");
const selected = ref<RegistryRow | null>(null);
const members = ref<Member[]>([]);
const membersBusy = ref(false);
const choice = ref<MeaningChoice>(null);
const expandedTables = ref<Record<string, boolean>>({});
const TABLE_CHIP_LIMIT = 6;
const undoTarget = ref(false);
const undoTimer = ref<number | null>(null);
const customMeaning = ref("");
const actor = ref(localStorage.getItem("dbcanon.v3.actor") ?? "");
const batchOpen = ref(false);
const batchRunning = ref(false);
const batchDone = ref(0);
const batchTotal = ref(0);
const batchUndoable = ref(false);
const search = ref("");
const remediation = ref<RemediationPreview | null>(null);
const remediationBusy = ref(false);
const resolved = ref<RemediationResolved | null>(null);
const resolvedBusy = ref(false);
const remediationError = ref("");
const explainBusy = ref(false);
const explainView = ref<AiExplainView | null>(null);
const explainError = ref("");

async function explainIssue(): Promise<void> {
  const root = projectRoot.value;
  const row = selected.value;
  if (!root || !row?.name || explainBusy.value) return;
  explainBusy.value = true;
  explainError.value = "";
  explainView.value = null;
  try {
    explainView.value = await aiExplainIssue({
      project_root: root,
      field_name: row.name,
      kind: row.kind ?? null,
      severity: row.severity ?? null,
    });
  } catch (reason) {
    explainError.value = String(reason);
  } finally {
    explainBusy.value = false;
  }
}

function kindLabel(kind: string): string {
  return t(`remed_kind_${kind}`);
}

function actionLabel(code: string): string {
  return t(`remed_action_${code}`);
}

function reasonLabel(code: string | null): string {
  return code ? t(`remed_reason_${code}`) : "";
}

async function loadRemediation(): Promise<void> {
  const root = projectRoot.value;
  if (!root || remediationBusy.value) return;
  remediationBusy.value = true;
  remediationError.value = "";
  try {
    remediation.value = await remediationPreview({ project_root: root, lang: state.lang });
  } catch (reason) {
    remediationError.value = String(reason);
  } finally {
    remediationBusy.value = false;
  }
}

async function loadResolved(): Promise<void> {
  const root = projectRoot.value;
  if (!root || resolvedBusy.value) return;
  resolvedBusy.value = true;
  remediationError.value = "";
  try {
    resolved.value = await remediationResolved({ project_root: root, lang: state.lang });
  } catch (reason) {
    remediationError.value = String(reason);
  } finally {
    resolvedBusy.value = false;
  }
}

async function exportRemediation(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    const info = await exportArtifact({ project_root: root, key: "remediation", lang: state.lang });
    toast(t("exportOneDone", t("artifact_remediation")));
    remediation.value = await remediationPreview({ project_root: root, lang: state.lang });
    if (!info.exists) toast(String(info.path));
  } catch (reason) {
    remediationError.value = String(reason);
  }
}

async function copyDraftSql(): Promise<void> {
  if (!remediation.value?.sql_draft) return;
  await copyText(remediation.value.sql_draft);
  toast(t("toastCopied"));
}

watch(tab, (value) => {
  if (value === "remediation" && !remediation.value) void loadRemediation();
  if (value === "resolved" && !resolved.value) void loadResolved();
  if (value === "semantic") void loadSemantic();
});

const PAGE = 60;
let loadSeq = 0;

const facets = computed(() => summary.value?.group_facets ?? null);

const FACETS: { key: Facet; label: string }[] = [
  { key: "all", label: "facetAll" },
  { key: "conflict", label: "facetConflict" },
  { key: "prefill", label: "facetPrefill" },
  { key: "suggest", label: "facetSuggest" },
  { key: "none", label: "facetNone" },
  { key: "confirmed", label: "facetConfirmed" },
];

function facetCount(key: Facet, kind: "groups" | "fields"): number {
  const value = facets.value;
  if (!value) return 0;
  if (key === "all") return kind === "groups" ? value.all_groups : value.all_fields;
  const record = value as unknown as Record<string, number>;
  return record[`${key}_${kind}`] ?? 0;
}

async function loadSummary(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    await ensureRegistry(root);
    summary.value = await registrySummary(root);
  } catch (reason) {
    error.value = String(reason);
  }
}

async function loadPage(reset: boolean): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const seq = ++loadSeq;
  loading.value = true;
  try {
    await ensureRegistry(root);
    const offset = reset ? 0 : rows.value.length;
    const page = await registryPage({
      project_root: root,
      view: "groups",
      q: search.value.trim(),
      facet: facet.value === "all" ? "" : facet.value,
      offset,
      limit: PAGE,
      lang: state.lang,
    });
    if (seq !== loadSeq) return;
    rows.value = reset ? page.rows : rows.value.concat(page.rows);
    matched.value = page.matched;
    if (rows.value[0] && !selected.value) void select(rows.value[0]);
  } catch (reason) {
    if (seq === loadSeq) error.value = String(reason);
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

async function select(row: RegistryRow): Promise<void> {
  selected.value = row;
  explainView.value = null;
  explainError.value = "";
  members.value = [];
  membersBusy.value = true;
  choice.value = null;
  customMeaning.value = "";
  expandedTables.value = {};
  expandedBusinessGroups.value = {};
  void nextTick(() => {
    if (detailEl.value) detailEl.value.scrollTop = 0;
  });
  const root = projectRoot.value;
  if (!root) {
    membersBusy.value = false;
    return;
  }
  try {
    const page = await registryGroupMembers(root, row.name ?? "");
    members.value = page.rows.map((item) => {
      const evidence = (item.evidence ?? []).map((entry) => ({
        kind: entry.kind,
        summary: entry.summary,
      }));
      const note = evidence.find((entry) => entry.kind === "manual_confirmation");
      return {
        table: item.table ?? "",
        column: item.column ?? "",
        conceptId: item.concept_id ?? null,
        comment: item.draft?.comment ?? "",
        state: item.draft?.state ?? "none",
        status: item.status ?? "",
        prefill: Boolean(item.draft?.prefill),
        businessNote: (note?.summary ?? "").trim(),
        evidence,
      };
    });
  } catch (reason) {
    error.value = String(reason);
  } finally {
    membersBusy.value = false;
  }
}

const businessSaving = ref<Record<string, boolean>>({});
const businessError = ref("");
const expandedBusinessGroups = ref<Record<string, boolean>>({});
const detailEl = ref<HTMLElement | null>(null);

function memberKey(member: Member): string {
  return `${member.table}.${member.column}`;
}

function memberTexts(member: Member): string[] {
  const list: string[] = [];
  const draft = member.comment.trim();
  if (draft) list.push(draft);
  for (const entry of member.evidence) {
    const kind = entry.kind.toLowerCase();
    if (kind.includes("comment") || entry.kind.includes("注释")) {
      const summary = entry.summary.trim();
      if (summary) list.push(summary);
    }
  }
  return list;
}

function memberComment(member: Member): string {
  return memberTexts(member)[0] ?? "";
}

const businessGroups = computed(() => {
  const map = new Map<string, Member[]>();
  for (const member of members.value) {
    const key = memberComment(member) || "—";
    map.set(key, [...(map.get(key) ?? []), member]);
  }
  return [...map.entries()]
    .map(([comment, list]) => ({
      key: comment,
      comment,
      members: list,
      tables: uniqueTables(list),
    }))
    .sort((left, right) => right.members.length - left.members.length || left.key.localeCompare(right.key));
});

function businessGroupOpen(group: { key: string; members: Member[] }): boolean {
  const explicit = expandedBusinessGroups.value[group.key];
  if (explicit !== undefined) return explicit;
  return group.members.length <= 3;
}

function toggleBusinessGroup(group: { key: string }): void {
  const current = businessGroupOpen(
    businessGroups.value.find((item) => item.key === group.key) ?? { key: group.key, members: [] },
  );
  expandedBusinessGroups.value = { ...expandedBusinessGroups.value, [group.key]: !current };
}

async function saveBusinessNote(member: Member): Promise<void> {
  const root = projectRoot.value;
  if (!root || businessSaving.value[memberKey(member)]) return;
  const key = memberKey(member);
  businessSaving.value = { ...businessSaving.value, [key]: true };
  businessError.value = "";
  try {
    const text = member.businessNote.trim();
    const saved = await annotationSave({
      project_root: root,
      table: member.table,
      column: member.column,
      note: text ? text : null,
    });
    member.businessNote = (saved.note ?? "").trim();
    member.evidence = member.evidence.filter(
      (entry) => entry.kind !== "manual_confirmation",
    );
    if (member.businessNote) {
      member.evidence.push({ kind: "manual_confirmation", summary: member.businessNote });
      member.status = "Confirmed";
    } else if (member.status.toLowerCase() === "confirmed") {
      member.status = "Inferred";
    }
    toast(t("businessSaved", member.column));
    void loadSummary();
    void loadPage(true);
  } catch (reason) {
    businessError.value = String(reason);
  } finally {
    businessSaving.value = { ...businessSaving.value, [key]: false };
  }
}

const manualNote = computed(() => {
  for (const member of members.value) {
    const hit = member.evidence.find((entry) => entry.kind === "manual_confirmation");
    if (hit && hit.summary.trim()) return hit.summary;
  }
  return "";
});

const manualStamp = computed(() => {
  for (const member of members.value) {
    const hit = member.evidence.find((entry) => entry.kind === "manual_confirmation_actor");
    if (hit && hit.summary.trim()) return hit.summary;
  }
  return "";
});

const meaningOptions = computed(() => {
  const options = (selected.value?.meaning_forms ?? []).map((form) => ({
    forms: form.forms,
    fields: form.fields,
    members: [] as Member[],
  }));
  if (!options.length) {
    const grouped = new Map<string, Member[]>();
    for (const member of members.value) {
      const key = memberComment(member) || t("statusNone");
      grouped.set(key, [...(grouped.get(key) ?? []), member]);
    }
    return [...grouped.entries()].map(([key, list]) => ({ forms: [key], fields: list.length, members: list }));
  }
  return options.map((option) => {
    const matched = members.value.filter((member) =>
      option.forms.some((form) => memberTexts(member).includes(form.trim())),
    );
    return {
      ...option,
      fields: option.fields || matched.length,
      members: matched,
    };
  });
});

const isConfirmedGroup = computed(
  () => members.value.length > 0 && members.value.every((member) => member.status.toLowerCase() === "confirmed"),
);

const confirmedChoice = computed<MeaningChoice>(() => {
  if (!isConfirmedGroup.value) return null;
  const wording = manualNote.value.trim();
  if (!wording) return null;
  const index = meaningOptions.value.findIndex((option) =>
    option.forms.some((form) => form.trim() === wording),
  );
  return index >= 0 ? index : "custom";
});

const activeChoice = computed<MeaningChoice>(() =>
  isConfirmedGroup.value ? confirmedChoice.value : choice.value,
);

const customFieldValue = computed(() => {
  if (isConfirmedGroup.value) {
    return confirmedChoice.value === "custom" ? manualNote.value.trim() : "";
  }
  return customMeaning.value;
});

const chosenMeaning = computed(() => {
  const current = activeChoice.value;
  if (current === "custom") return customFieldValue.value.trim();
  if (typeof current === "number") return (meaningOptions.value[current]?.forms[0] ?? "").trim();
  return "";
});

function isPresetDisabled(index: number): boolean {
  if (isConfirmedGroup.value) return true;
  return choice.value !== null && choice.value !== index;
}

function isCustomDisabled(): boolean {
  if (isConfirmedGroup.value) return true;
  return choice.value !== null && choice.value !== "custom";
}

function pickPreset(index: number): void {
  if (isPresetDisabled(index)) return;
  choice.value = index;
}

function pickCustom(): void {
  if (isCustomDisabled()) return;
  choice.value = "custom";
}

function onCustomInput(event: Event): void {
  if (isConfirmedGroup.value) return;
  customMeaning.value = (event.target as HTMLInputElement).value;
}

function uniqueTables(list: Member[]): string[] {
  return [...new Set(list.map((member) => member.table).filter(Boolean))].sort();
}

function optionTables(option: { members: Member[] }): string[] {
  return uniqueTables(option.members);
}

const groupTables = computed(() => uniqueTables(members.value));

function tablesExpanded(key: string): boolean {
  return Boolean(expandedTables.value[key]);
}

function visibleTables(tables: string[], key: string): string[] {
  return tablesExpanded(key) ? tables : tables.slice(0, TABLE_CHIP_LIMIT);
}

function toggleTables(key: string): void {
  expandedTables.value = { ...expandedTables.value, [key]: !expandedTables.value[key] };
}

function rememberActor(): void {
  localStorage.setItem("dbcanon.v3.actor", actor.value.trim());
}

async function applyDecision(): Promise<void> {
  const root = projectRoot.value;
  const row = selected.value;
  const text = chosenMeaning.value;
  if (!root || !row || isConfirmedGroup.value) return;
  if (!text) {
    toast(t("evidenceEmpty"));
    return;
  }
  rememberActor();
  try {
    summary.value = await confirmGroup(root, row.name ?? "", text, actor.value.trim());
    undoTarget.value = true;
    if (undoTimer.value !== null) window.clearTimeout(undoTimer.value);
    undoTimer.value = window.setTimeout(() => {
      undoTarget.value = false;
    }, 10000);
    selected.value = null;
    await loadSummary();
    await loadPage(true);
    void loadOverview();
    toast(t("queueFresh"));
  } catch (reason) {
    error.value = String(reason);
  }
}

async function runBatch(): Promise<void> {
  const root = projectRoot.value;
  if (!root || batchRunning.value) return;
  const target = facet.value === "suggest" ? "suggest" : "prefill";
  rememberActor();
  batchRunning.value = true;
  batchTotal.value = facetCount(target, "groups");
  batchDone.value = 0;
  let fields = 0;
  try {
    for (let round = 0; round < 200; round += 1) {
      const outcome = await confirmPrefillBatch(root, target, actor.value.trim(), 200);
      batchDone.value += outcome.groups_done;
      fields += outcome.fields_done;
      batchUndoable.value = true;
      if (outcome.remaining === 0 || outcome.groups_done === 0) break;
    }
    batchOpen.value = false;
    selected.value = null;
    await loadSummary();
    await loadPage(true);
    void loadOverview();
    toast(t("batchDone", batchDone.value, fields));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    batchRunning.value = false;
  }
}

async function revertBatch(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    summary.value = await undoBatch(root);
    batchUndoable.value = false;
    selected.value = null;
    await loadSummary();
    await loadPage(true);
    void loadOverview();
    toast(t("undo"));
  } catch (reason) {
    error.value = String(reason);
  }
}

async function undo(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const result = await registryUndo(root);
  if (result.ok) {
    if (result.summary) summary.value = result.summary;
    undoTarget.value = false;
    selected.value = null;
    await loadSummary();
    await loadPage(true);
    void loadOverview();
    toast(t("undo"));
  } else {
    error.value = result.reason ?? "";
  }
}

function statusKey(value: string): Facet {
  if (value === "conflict") return "conflict";
  if (value === "prefill") return "prefill";
  if (value === "suggest") return "suggest";
  if (value === "confirmed") return "confirmed";
  return "none";
}

function statusLabel(value: string): string {
  const key = statusKey(value);
  return t(key === "none" ? "statusNone" : key === "prefill" ? "statusPrefill" : key === "suggest" ? "statusSuggest" : key === "conflict" ? "statusConflict" : "statusConfirmed");
}

function selectNextPending(): void {
  const list = rows.value;
  if (!list.length) return;
  const index = selected.value ? list.indexOf(selected.value) : -1;
  for (let step = 1; step <= list.length; step += 1) {
    const row = list[(index + step) % list.length];
    if ((row.status ?? "none").toLowerCase() !== "confirmed") {
      void select(row);
      return;
    }
  }
  toast(t("issueAllConfirmed"));
}

function onKey(event: KeyboardEvent): void {
  const list = rows.value;
  if (tab.value !== "open" || !list.length) return;
  const target = event.target as HTMLElement | null;
  if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA")) return;
  const index = selected.value ? list.indexOf(selected.value) : -1;
  if (event.key === "j") {
    const next = list[Math.min(list.length - 1, index + 1)];
    if (next) void select(next);
  } else if (event.key === "k") {
    const previous = list[Math.max(0, index - 1)];
    if (previous) void select(previous);
  } else if (event.key === "Enter" && selected.value && !isConfirmedGroup.value && chosenMeaning.value) {
    void applyDecision();
  }
}

watch(facet, () => {
  selected.value = null;
  void loadPage(true);
});

let searchTimer: number | undefined;
watch(search, () => {
  if (searchTimer !== undefined) window.clearTimeout(searchTimer);
  searchTimer = window.setTimeout(() => {
    selected.value = null;
    void loadPage(true);
  }, 220);
});

onMounted(() => {
  window.addEventListener("keydown", onKey);
  void loadSummary();
  void loadPage(true);
});
</script>

<template>
  <div class="canvas-container fluid-wide">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("issueTitle") }}</h1>
        <p class="page-subtitle">{{ t("issueDesc") }}</p>
      </div>
      <div class="title-actions">
        <button
          v-if="tab === 'open'"
          class="btn btn-sm"
          :disabled="!rows.length"
          :title="t('issueNextPending')"
          :aria-label="t('issueNextPending')"
          @click="selectNextPending()"
        >
          {{ t("issueNextPending") }}
        </button>
        <button v-if="batchUndoable" class="btn btn-sm" @click="revertBatch()">{{ t("batchUndo") }}</button>
        <button v-if="undoTarget" class="btn btn-sm" @click="undo()">{{ t("undo") }}</button>
        <span v-if="undoTarget" class="section-note">{{ t("undoHint") }}</span>
      </div>
    </div>

    <div class="tabs-line" role="tablist">
      <button class="tab-line" :class="{ active: tab === 'open' }" @click="tab = 'open'">{{ t("issueTabOpen") }}</button>
      <button class="tab-line" :class="{ active: tab === 'semantic' }" @click="tab = 'semantic'">{{ t("issueTabSemantic") }}</button>
      <button class="tab-line" :class="{ active: tab === 'remediation' }" @click="tab = 'remediation'">{{ t("issueTabRemediation") }}</button>
      <button class="tab-line" :class="{ active: tab === 'resolved' }" @click="tab = 'resolved'">{{ t("issueTabResolved") }}</button>
    </div>

    <template v-if="tab === 'open'">
      <div class="query-toolbar" style="margin: 14px 0 10px">
        <div class="seg-tabs" style="padding: 2px; flex-wrap: wrap">
          <button
            v-for="item in FACETS"
            :key="item.key"
            class="seg-tab"
            :class="{ active: facet === item.key }"
            style="padding: 4px 9px; font-size: 11.5px"
            @click="facet = item.key"
          >
            {{ t(item.label) }}
            <span class="mono tabular" style="color: var(--ink-3)">{{ facetCount(item.key, "groups") }}</span>
          </button>
        </div>
        <div style="display: flex; align-items: center; gap: 8px">
          <button
            v-if="facet === 'prefill' || facet === 'suggest'"
            class="btn btn-sm btn-teal"
            :disabled="batchRunning || facetCount(facet, 'groups') === 0"
            @click="batchOpen = true"
          >
            {{ t("facetBatch") }} · {{ t("facetBatchHint", facetCount(facet, "groups"), facetCount(facet, "fields")) }}
          </button>
          <input v-model="search" class="input" style="width: 180px" type="text" :placeholder="t('searchShortcut')" />
          <span class="mono tabular" style="font-size: 12px; color: var(--ink-3)">
            {{ t("issueQueue") }} {{ matched }} {{ t("issueGroups") }}
          </span>
        </div>
      </div>
      <div class="facet-guide">
        <div class="facet-guide-head">
          <button type="button" class="btn btn-sm btn-quiet" :aria-expanded="facetGuideOpen" @click="facetGuideOpen = !facetGuideOpen">
            {{ facetGuideOpen ? t("facetGuideCollapse") : t("facetGuideExpand") }}
          </button>
        </div>
        <div v-if="facetGuideOpen" class="facet-guide-body">
          <div class="facet-guide-item">
            <span class="status-mark issue">{{ t("facetConflict") }}</span>
            <span>{{ t("facetGuideConflict") }}</span>
          </div>
          <div class="facet-guide-item">
            <span class="status-mark confirmed">{{ t("facetPrefill") }}</span>
            <span>{{ t("facetGuidePrefill") }}</span>
          </div>
          <div class="facet-guide-item">
            <span class="status-mark pending">{{ t("facetSuggest") }}</span>
            <span>{{ t("facetGuideSuggest") }}</span>
          </div>
          <div class="facet-guide-item">
            <span class="status-mark missing">{{ t("facetNone") }}</span>
            <span>{{ t("facetGuideNone") }}</span>
          </div>
          <div class="facet-guide-item">
            <span class="status-mark confirmed">{{ t("facetConfirmed") }}</span>
            <span>{{ t("facetGuideConfirmed") }}</span>
          </div>
          <p class="facet-guide-note">{{ t("facetGuidePriority") }} {{ t("facetCountHint") }}</p>
        </div>
      </div>

      <div class="triage-split" style="grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr)">
        <div class="triage-list">
          <button
            v-for="row in rows"
            :key="row.key ?? row.name"
            class="triage-item"
            :class="{ active: selected?.key === row.key }"
            @click="select(row)"
          >
            <span style="display: flex; align-items: center; gap: 8px; min-width: 0">
              <span class="status-mark" :class="statusKey(row.status ?? 'none')">{{ statusLabel(row.status ?? "none") }}</span>
              <span class="mono" style="font-weight: 600">{{ row.name }}</span>
            </span>
            <span style="display: flex; align-items: center; gap: 10px; color: var(--ink-3); font-size: 11.5px">
              <span class="mono">{{ row.table_count ?? 0 }} {{ t("ledgerTables") }}</span>
              <span class="mono">{{ row.field_count ?? 0 }} {{ t("ledgerFields") }}</span>
              <span :title="`${row.comment_forms ?? 0}`">{{ t("colGroupForms", row.meanings ?? 0) }}</span>
            </span>
          </button>
          <div v-if="loading" class="section-note" style="padding: 10px">{{ t("loading") }}</div>
          <button v-if="rows.length < matched" class="btn btn-sm" style="margin: 8px" @click="loadPage(false)">
            {{ t("loadMore") }} · {{ t("loadedOf", rows.length, matched) }}
          </button>
          <p v-if="error" class="section-note" style="color: var(--issue)">{{ error }}</p>
        </div>

        <div class="triage-detail" ref="detailEl">
          <h2 class="section-title" style="margin-bottom: 8px">{{ t("evidenceTitle") }}</h2>
          <template v-if="selected">
            <div class="section-note" style="margin-bottom: 10px">
              <span class="mono">{{ selected.name }}</span> · {{ selected.caliber || t("statusNone") }}
            </div>
            <div v-if="manualNote" class="well" style="padding: 10px; margin-bottom: 8px">
              <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px">
                <span class="badge teal">{{ t("manualBadge") }}</span>
                <span class="section-note">{{ manualStamp }}</span>
              </div>
              <div style="font-size: 12.5px; margin-top: 4px">{{ manualNote }}</div>
            </div>
            <div class="well business-note-panel">
              <div class="business-note-head">
                <strong>{{ t("businessSectionTitle") }}</strong>
                <span class="section-note">{{ t("businessSectionHint") }}</span>
              </div>
              <div class="business-group-list">
                <div v-for="group in businessGroups" :key="group.key" class="business-group">
                  <button
                    type="button"
                    class="business-group-head"
                    :aria-expanded="businessGroupOpen(group)"
                    @click="toggleBusinessGroup(group)"
                  >
                    <span class="business-group-title">
                      <span class="business-group-comment">{{ group.comment }}</span>
                      <span class="section-note">
                        {{ t("businessGroupMeta", group.members.length, group.tables.length) }}
                      </span>
                    </span>
                    <span class="business-group-toggle">
                      {{ businessGroupOpen(group) ? t("businessCollapse") : t("businessExpand") }}
                    </span>
                  </button>
                  <div v-if="businessGroupOpen(group)" class="business-note-rows">
                    <div
                      v-for="member in group.members"
                      :key="memberKey(member)"
                      class="business-note-row"
                    >
                      <span class="mono business-note-field">{{ member.table }}.{{ member.column }}</span>
                      <input
                        v-model="member.businessNote"
                        class="input business-note-input"
                        type="text"
                        :placeholder="t('businessPlaceholder')"
                        :aria-label="`${t('colMeaning')} ${member.table}.${member.column}`"
                      />
                      <button
                        class="btn btn-sm btn-teal"
                        :disabled="businessSaving[memberKey(member)]"
                        @click="saveBusinessNote(member)"
                      >
                        {{ t("businessSave") }}
                      </button>
                    </div>
                  </div>
                </div>
              </div>
              <p v-if="businessError" class="section-note business-note-error">{{ businessError }}</p>
            </div>
            <p class="section-note" style="margin: 0 0 8px">{{ t("meaningChoiceHint") }}</p>
            <div v-if="membersBusy" class="section-note">{{ t("loading") }}</div>
            <div class="meaning-choice-list" role="radiogroup" :aria-label="t('meaningChoices')">
              <label
                v-for="(option, index) in meaningOptions"
                :key="index"
                class="well meaning-option"
                :class="{
                  selected: activeChoice === index,
                  muted: activeChoice !== null && activeChoice !== index,
                  locked: isConfirmedGroup,
                }"
              >
                <input
                  class="meaning-radio"
                  type="radio"
                  name="dbcanon-meaning-choice"
                  :value="index"
                  :checked="activeChoice === index"
                  :disabled="isPresetDisabled(index)"
                  @change="pickPreset(index)"
                  @click="pickPreset(index)"
                />
                <span class="meaning-option-main">
                  <span class="meaning-option-head">
                    <span style="font-size: 12.5px; font-weight: 600">{{ option.forms[0] }}</span>
                    <span v-if="isConfirmedGroup && activeChoice === index" class="badge teal">{{ t("statusConfirmed") }}</span>
                  </span>
                  <span class="section-note">{{ t("meaningFields", option.fields) }}</span>
                  <span v-if="option.forms.length > 1" class="section-note">{{ option.forms.join(" · ") }}</span>
                  <span v-if="optionTables(option).length" class="meaning-tables">
                    <span class="meaning-tables-label">{{ t("meaningFromTables") }}</span>
                    <span
                      v-for="table in visibleTables(optionTables(option), `option:${index}`)"
                      :key="table"
                      class="table-chip mono"
                    >{{ table }}</span>
                    <button
                      v-if="optionTables(option).length > TABLE_CHIP_LIMIT"
                      type="button"
                      class="meaning-tables-toggle"
                      :aria-expanded="tablesExpanded(`option:${index}`)"
                      @click.stop.prevent="toggleTables(`option:${index}`)"
                    >
                      {{
                        tablesExpanded(`option:${index}`)
                          ? t("meaningTablesCollapse")
                          : t("meaningTablesExpand", optionTables(option).length - TABLE_CHIP_LIMIT)
                      }}
                    </button>
                  </span>
                </span>
              </label>

              <label
                class="well meaning-option meaning-custom"
                :class="{
                  selected: activeChoice === 'custom',
                  muted: activeChoice !== null && activeChoice !== 'custom',
                  locked: isConfirmedGroup,
                }"
              >
                <input
                  class="meaning-radio"
                  type="radio"
                  name="dbcanon-meaning-choice"
                  value="custom"
                  :checked="activeChoice === 'custom'"
                  :disabled="isCustomDisabled()"
                  @change="pickCustom()"
                  @click="pickCustom()"
                />
                <span class="meaning-option-main">
                  <span class="meaning-option-head">
                    <span style="font-size: 12.5px; font-weight: 600">{{ t("customMeaning") }}</span>
                    <span v-if="isConfirmedGroup && activeChoice === 'custom'" class="badge teal">{{ t("statusConfirmed") }}</span>
                  </span>
                  <input
                    class="input"
                    style="width: 100%; margin-top: 8px"
                    type="text"
                    :placeholder="t('customMeaningHint')"
                    :value="customFieldValue"
                    :disabled="isConfirmedGroup || activeChoice !== 'custom'"
                    @input="onCustomInput"
                  />
                  <span v-if="groupTables.length" class="meaning-tables">
                    <span class="meaning-tables-label">{{ t("meaningAppliesTables") }}</span>
                    <span
                      v-for="table in visibleTables(groupTables, 'custom')"
                      :key="table"
                      class="table-chip mono"
                    >{{ table }}</span>
                    <button
                      v-if="groupTables.length > TABLE_CHIP_LIMIT"
                      type="button"
                      class="meaning-tables-toggle"
                      :aria-expanded="tablesExpanded('custom')"
                      @click.stop.prevent="toggleTables('custom')"
                    >
                      {{
                        tablesExpanded("custom")
                          ? t("meaningTablesCollapse")
                          : t("meaningTablesExpand", groupTables.length - TABLE_CHIP_LIMIT)
                      }}
                    </button>
                  </span>
                </span>
              </label>
            </div>

            <div v-if="!isConfirmedGroup" class="well meaning-confirm-bar">
              <input v-model="actor" class="input" style="width: 140px" type="text" :placeholder="t('actorLabel')" />
              <button class="btn btn-sm btn-teal" :disabled="!chosenMeaning" @click="applyDecision()">
                {{ t("confirmChoice") }}
              </button>
            </div>

          </template>
          <p v-else class="section-note">{{ t("evidenceEmpty") }}</p>
          <div class="well" style="margin-top: 12px; padding: 12px">
            <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px">
              <span class="section-note">{{ t("aiExplainEmpty") }}</span>
              <button class="btn btn-sm" :disabled="explainBusy || !selected" @click="explainIssue()">
                <span>{{ explainBusy ? t("aiExplainBusy") : t("issueExplain") }}</span>
              </button>
            </div>
            <p v-if="explainView" style="font-size: 12.5px; margin-top: 8px">{{ explainView.explanation }}</p>
            <p v-if="explainView" class="section-note" style="margin-top: 6px">
              <strong>{{ t("aiSuggestedAction") }}：</strong>{{ explainView.suggested_action }}
            </p>
            <p v-if="explainView?.confidence !== null && explainView" class="mono section-note" style="margin-top: 4px">
              {{ t("aiConfidence", explainView.confidence) }} · {{ explainView.provider }} · {{ explainView.model }}
            </p>
            <p v-if="explainError" class="section-note" style="margin-top: 6px; color: var(--issue)">{{ explainError }}</p>
          </div>
        </div>
      </div>
    </template>

    <div v-else-if="tab === 'semantic'" class="well semantic-issue-panel" style="padding: 18px; margin-top: 18px">
      <div style="display: flex; align-items: center; justify-content: space-between; gap: 10px">
        <div>
          <h2 class="section-title">{{ t("issueTabSemantic") }}</h2>
          <p class="section-note">{{ t("issueSemanticHint") }}</p>
        </div>
        <div style="display: flex; gap: 8px">
          <button class="btn btn-sm" :disabled="semanticBusy" @click="loadSemantic()">{{ t("remedRefresh") }}</button>
          <button class="btn btn-sm btn-teal" @click="go('semantic')">{{ t("issueSemanticRun") }}</button>
        </div>
      </div>
      <p v-if="semanticError" class="section-note" style="color: var(--issue)">{{ semanticError }}</p>
      <p v-else-if="!semanticFindings.length" class="section-note">{{ t("issueSemanticEmpty") }}</p>
      <div v-else class="semantic-rows" style="margin-top: 12px">
        <div
          v-for="row in semanticFindings"
          :key="`${row.table}.${row.column}`"
          class="well semantic-row"
          :class="[`status-${row.status}`, { 'is-resolved': row.resolved }]"
        >
          <div class="semantic-row-head">
            <span class="mono" style="font-weight: 600">{{ row.table }}.{{ row.column }}</span>
            <span class="section-note">{{ row.comment }}</span>
            <span v-if="row.resolved" class="badge">
              {{ row.resolved === "confirmed" ? t("semanticResolvedConfirmed") : t("semanticResolvedIgnored") }}
            </span>
            <span class="semantic-row-actions">
              <button
                type="button"
                class="btn btn-sm btn-quiet"
                :title="t('issueSemanticOpenTable')"
                :aria-label="`${t('issueSemanticOpenTable')} ${row.table}`"
                @click="openTable(row.table)"
              >
                <Icon name="table" :size="12" />
              </button>
            </span>
          </div>
          <div v-for="issue in row.rule_issues ?? []" :key="issue" class="semantic-row-line">
            <span class="badge issue">{{ issue }}</span>
          </div>
          <div v-if="(row.unexpected ?? []).length" class="semantic-row-line">
            <span class="badge issue">{{ t("semanticUnexpected", (row.unexpected ?? []).join("、")) }}</span>
          </div>
          <div v-if="(row.unexpected ?? []).length" class="semantic-row-line">
            <span class="semantic-label">{{ t("semanticObserved") }}</span>
            <span class="mono">{{ (row.observed ?? []).map((item) => `${item.value} (${item.count})`).join(" · ") }}</span>
          </div>
          <div v-if="row.status === 'mismatch'" class="semantic-row-resolve">
            <template v-if="!row.resolved">
              <button type="button" class="btn btn-sm" :disabled="semanticBusy" @click="resolveSemantic(row, 'confirmed')">
                {{ t("semanticMarkConfirmed") }}
              </button>
              <button type="button" class="btn btn-sm" :disabled="semanticBusy" @click="resolveSemantic(row, 'ignored')">
                {{ t("semanticMarkIgnored") }}
              </button>
            </template>
            <button v-else type="button" class="btn btn-sm" :disabled="semanticBusy" @click="reopenSemantic(row)">
              {{ t("semanticReopen") }}
            </button>
          </div>
        </div>
      </div>
    </div>

    <div v-else-if="tab === 'remediation'" class="well" style="padding: 18px; margin-top: 18px">
      <div style="display: flex; align-items: center; justify-content: space-between; gap: 10px">
        <h2 class="section-title">{{ t("issueTabRemediation") }}</h2>
        <div style="display: flex; gap: 8px">
          <button class="btn btn-sm" :disabled="remediationBusy" @click="loadRemediation()">{{ t("remedRefresh") }}</button>
          <button class="btn btn-sm" :disabled="!remediation" @click="copyDraftSql()">{{ t("remedCopySql") }}</button>
          <button class="btn btn-sm btn-teal" :disabled="remediationBusy" @click="exportRemediation()">{{ t("remedExport") }}</button>
        </div>
      </div>
      <p v-if="remediation" class="section-note" style="margin: 8px 0">
        {{ t("remedSummary", remediation.total, remediation.supplement, remediation.resolutions, remediation.cleanup) }}
      </p>
      <p v-if="remediationBusy" class="section-note">{{ t("loading") }}</p>
      <p v-if="!remediation && !remediationBusy" class="section-note">
        <button class="btn btn-sm" @click="loadRemediation()">{{ t("remedGenerate") }}</button>
      </p>
      <div v-if="remediation && remediation.items.length" class="triage-list" style="margin-top: 10px">
        <div v-for="item in remediation.items" :key="item.id" class="triage-item" style="cursor: default">
          <span style="display: flex; align-items: center; gap: 8px; min-width: 0">
            <span class="status-mark pending">{{ kindLabel(item.kind) }}</span>
            <span class="mono" style="font-weight: 600">{{ item.table }}<span v-if="item.column">.{{ item.column }}</span></span>
          </span>
          <span style="display: flex; align-items: center; gap: 10px; color: var(--ink-3); font-size: 11.5px">
            <span>{{ actionLabel(item.suggestion) }}</span>
            <span v-if="item.local_text" class="mono">{{ item.local_text }}</span>
          </span>
        </div>
      </div>
      <p v-else-if="remediation" class="section-note">{{ t("remedNoItems") }}</p>
      <div v-if="remediation" class="code-well" style="margin-top: 12px">
        <div class="code-well-head">
          <span class="mono" style="font-weight: 600">{{ t("remedMarkdown") }}</span>
          <span class="mono tabular" style="font-size: 11.5px; color: var(--ink-3)">{{ formatStamp(remediation.generated_at, state.lang) }}</span>
        </div>
        <VimViewer :text="remediation.markdown" filename="remediation.md" max-height="260px" />
      </div>
      <div v-if="remediation" class="code-well" style="margin-top: 10px">
        <div class="code-well-head">
          <span class="mono" style="font-weight: 600">{{ t("remedDraftSql") }}</span>
          <span class="mono section-note">{{ t("remedTarget") }}: {{ projectRoot || "—" }}</span>
        </div>
        <VimViewer :text="remediation.sql_draft" filename="draft.sql" max-height="220px" />
      </div>
    </div>

    <div v-else class="well" style="padding: 18px; margin-top: 18px">
      <div style="display: flex; align-items: center; justify-content: space-between; gap: 10px">
        <h2 class="section-title">{{ t("issueTabResolved") }}</h2>
        <button class="btn btn-sm" :disabled="resolvedBusy" @click="loadResolved()">{{ t("remedRefresh") }}</button>
      </div>
      <p v-if="resolvedBusy" class="section-note">{{ t("loading") }}</p>
      <p v-if="resolved && !resolved.has_previous" class="section-note">{{ resolved.note }}</p>
      <p v-else-if="resolved" class="section-note" style="margin: 8px 0">
        {{ t("remedResolvedHint", resolved.items.length) }}
      </p>
      <div v-if="resolved && resolved.items.length" class="triage-list" style="margin-top: 10px">
        <div v-for="item in resolved.items" :key="item.id" class="triage-item" style="cursor: default">
          <span style="display: flex; align-items: center; gap: 8px; min-width: 0">
            <span class="status-mark confirmed"><Icon name="check" :size="11" /><span>{{ t("statusConfirmed") }}</span></span>
            <span class="mono" style="font-weight: 600">{{ item.table }}<span v-if="item.column">.{{ item.column }}</span></span>
          </span>
          <span style="display: flex; align-items: center; gap: 10px; color: var(--ink-3); font-size: 11.5px">
            <span>{{ reasonLabel(item.reason) }}</span>
            <span v-if="item.verified_at" class="mono">{{ t("remedVerifiedAt", item.verified_at) }}</span>
          </span>
        </div>
      </div>
      <p v-else-if="resolved" class="section-note">{{ t("remedResolvedEmpty") }}</p>
      <p v-if="remediationError" class="section-note" style="color: var(--issue)">{{ remediationError }}</p>
      <div v-if="resolved && resolved.markdown" class="code-well" style="margin-top: 12px">
        <div class="code-well-head">
          <span class="mono" style="font-weight: 600">{{ t("remedMarkdown") }}</span>
        </div>
        <VimViewer :text="resolved.markdown" filename="resolved.md" max-height="260px" />
      </div>
    </div>

    <div v-if="batchOpen" class="backdrop" @click.self="batchRunning || (batchOpen = false)">
      <div class="modal-sheet batch-sheet" role="dialog" aria-modal="true" aria-labelledby="batch-confirm-title">
        <div class="modal-head">
          <div>
            <h2 id="batch-confirm-title" class="modal-title">{{ t("batchConfirmTitle") }}</h2>
          </div>
          <button class="btn btn-sm modal-close" :disabled="batchRunning" :aria-label="t('cancel')" @click="batchOpen = false">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p class="batch-lead">
            {{ t("batchConfirmBody", facetCount(facet, "groups"), facetCount(facet, "fields")) }}
          </p>
          <div v-if="batchRunning" class="batch-progress">
            <span>{{ t("batchWorking", batchDone, batchTotal) }}</span>
            <div class="batch-progress-track">
              <span
                class="batch-progress-fill"
                :style="{ width: `${batchTotal ? Math.min(100, Math.round((batchDone / batchTotal) * 100)) : 0}%` }"
              ></span>
            </div>
          </div>
        </div>
        <div class="modal-foot">
          <button class="btn" :disabled="batchRunning" @click="batchOpen = false">{{ t("cancel") }}</button>
          <button class="btn btn-teal" :disabled="batchRunning" @click="runBatch()">{{ t("batchRun") }}</button>
        </div>
      </div>
    </div>
  </div>
</template>
