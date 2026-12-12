<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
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
import { ensureRegistry, projectRoot, state, t, toast } from "./state";
import { copyText } from "./clipboard";
import {
  aiExplainIssue,
  exportArtifact,
  remediationPreview,
  remediationResolved,
  type AiExplainView,
  type RemediationPreview,
  type RemediationResolved,
} from "./api";

type Facet = "all" | "conflict" | "prefill" | "suggest" | "none" | "confirmed";

interface Member {
  table: string;
  column: string;
  conceptId: string | null;
  comment: string;
  state: string;
  prefill: boolean;
  evidence: { kind: string; summary: string }[];
}

const tab = ref<"open" | "remediation" | "resolved">("open");
const facet = ref<Facet>("conflict");
const summary = ref<RegistrySummary | null>(null);
const rows = ref<RegistryRow[]>([]);
const matched = ref(0);
const loading = ref(false);
const error = ref("");
const selected = ref<RegistryRow | null>(null);
const members = ref<Member[]>([]);
const membersBusy = ref(false);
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
  customMeaning.value = row.caliber ?? "";
  const root = projectRoot.value;
  if (!root) {
    membersBusy.value = false;
    return;
  }
  try {
    const page = await registryGroupMembers(root, row.name ?? "");
    members.value = page.rows.map((item) => ({
      table: item.table ?? "",
      column: item.column ?? "",
      conceptId: item.concept_id ?? null,
      comment: item.draft?.comment ?? "",
      state: item.draft?.state ?? "none",
      prefill: Boolean(item.draft?.prefill),
      evidence: (item.evidence ?? []).map((entry) => ({ kind: entry.kind, summary: entry.summary })),
    }));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    membersBusy.value = false;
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
      const key = member.comment || member.evidence.find((entry) => entry.kind === "comment")?.summary || t("statusNone");
      grouped.set(key, [...(grouped.get(key) ?? []), member]);
    }
    return [...grouped.entries()].map(([key, list]) => ({ forms: [key], fields: list.length, members: list }));
  }
  return options.map((option) => ({
    ...option,
    members: members.value.filter((member) =>
      option.forms.some((form) => form === member.comment || form === member.evidence.find((entry) => entry.kind.includes("comment"))?.summary),
    ),
  }));
});

function rememberActor(): void {
  localStorage.setItem("dbcanon.v3.actor", actor.value.trim());
}

async function applyDecision(meaning: string): Promise<void> {
  const root = projectRoot.value;
  const row = selected.value;
  const text = meaning.trim();
  if (!root || !row) return;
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
  } else if (event.key === "Enter" && selected.value) {
    const option = meaningOptions.value[0];
    if (option) void applyDecision(option.forms[0]);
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
        <button v-if="batchUndoable" class="btn btn-sm" @click="revertBatch()">{{ t("batchUndo") }}</button>
        <button v-if="undoTarget" class="btn btn-sm" @click="undo()">{{ t("undo") }}</button>
        <span v-if="undoTarget" class="section-note">{{ t("undoHint") }}</span>
      </div>
    </div>

    <div class="seg-tabs" role="tablist" style="max-width: 620px">
      <button class="seg-tab" :class="{ active: tab === 'open' }" @click="tab = 'open'">{{ t("issueTabOpen") }}</button>
      <button class="seg-tab" :class="{ active: tab === 'remediation' }" @click="tab = 'remediation'">{{ t("issueTabRemediation") }}</button>
      <button class="seg-tab" :class="{ active: tab === 'resolved' }" @click="tab = 'resolved'">{{ t("issueTabResolved") }}</button>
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
      <p class="section-note" style="margin: -4px 0 10px">{{ t("facetCountHint") }}</p>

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

        <div class="triage-detail">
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
            <div v-if="membersBusy" class="section-note">{{ t("loading") }}</div>
            <div v-for="(option, index) in meaningOptions" :key="index" class="well" style="padding: 10px; margin-bottom: 8px">
              <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px">
                <div>
                  <div style="font-size: 12.5px; font-weight: 600">{{ option.forms[0] }}</div>
                  <div class="section-note">{{ t("meaningFields", option.fields) }}</div>
                </div>
                <div style="display: flex; gap: 6px">
                  <button class="btn btn-sm" @click="customMeaning = option.forms[0]">{{ t("useWording") }}</button>
                  <button class="btn btn-sm btn-teal" @click="applyDecision(option.forms[0])">{{ t("confirmChoice") }}</button>
                </div>
              </div>
              <div v-if="option.forms.length > 1" class="section-note" style="margin-top: 6px">
                {{ option.forms.join(" · ") }}
              </div>
            </div>

            <div class="well" style="padding: 10px; margin-bottom: 8px">
              <div style="font-size: 12.5px; font-weight: 600">{{ t("customMeaning") }}</div>
              <input v-model="customMeaning" class="input" style="width: 100%; margin-top: 8px" type="text" :placeholder="t('customMeaningHint')" />
              <div style="display: flex; align-items: center; gap: 8px; margin-top: 8px">
                <input v-model="actor" class="input" style="width: 140px" type="text" :placeholder="t('actorLabel')" />
                <button class="btn btn-sm btn-teal" :disabled="!customMeaning.trim()" @click="applyDecision(customMeaning)">
                  {{ t("customSave") }}
                </button>
              </div>
            </div>
          </template>
          <p v-else class="section-note">{{ t("evidenceEmpty") }}</p>
          <div class="well" style="margin-top: 12px; padding: 12px">
            <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px">
              <strong style="font-size: 12.5px">{{ t("issueExplain") }}</strong>
              <button class="btn btn-sm btn-teal" :disabled="explainBusy || !selected" @click="explainIssue()">
                <Icon name="sparkles" :size="13" />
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
            <p v-if="!explainView && !explainBusy && !explainError" class="section-note" style="margin-top: 6px">
              {{ t("aiExplainEmpty") }}
            </p>
            <p v-if="explainError" class="section-note" style="margin-top: 6px; color: var(--issue)">{{ explainError }}</p>
          </div>
        </div>
      </div>
    </template>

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
          <span class="mono tabular" style="font-size: 11.5px; color: var(--ink-3)">{{ remediation.generated_at }}</span>
        </div>
        <pre class="code-pre" style="max-height: 260px">{{ remediation.markdown }}</pre>
      </div>
      <div v-if="remediation" class="code-well" style="margin-top: 10px">
        <div class="code-well-head">
          <span class="mono" style="font-weight: 600">{{ t("remedDraftSql") }}</span>
          <span class="mono section-note">{{ t("remedTarget") }}: {{ projectRoot || "—" }}</span>
        </div>
        <pre class="code-pre" style="max-height: 220px">{{ remediation.sql_draft }}</pre>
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
        <pre class="code-pre" style="max-height: 260px">{{ resolved.markdown }}</pre>
      </div>
    </div>

    <div v-if="batchOpen" class="backdrop" @click.self="batchRunning || (batchOpen = false)">
      <div class="modal-sheet" style="max-width: 520px">
        <div class="modal-head">
          <h2 class="section-title">{{ t("batchConfirmTitle") }}</h2>
          <button class="btn btn-sm" :disabled="batchRunning" @click="batchOpen = false">×</button>
        </div>
        <p class="section-note" style="margin-top: 10px">
          {{ t("batchConfirmBody", facetCount(facet, "groups"), facetCount(facet, "fields")) }}
        </p>
        <div v-if="batchRunning" class="section-note" style="margin-top: 10px">
          {{ t("batchWorking", batchDone, batchTotal) }}
        </div>
        <div style="display: flex; gap: 8px; margin-top: 14px">
          <button class="btn btn-teal" :disabled="batchRunning" @click="runBatch()">{{ t("batchRun") }}</button>
          <button class="btn" :disabled="batchRunning" @click="batchOpen = false">{{ t("cancel") }}</button>
        </div>
      </div>
    </div>
  </div>
</template>
