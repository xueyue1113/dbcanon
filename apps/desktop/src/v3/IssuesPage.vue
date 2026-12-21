<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import VimViewer from "./VimViewer.vue";
import {
  confirmGroup,
  confirmPrefillBatch,
  registryGroupMembers,
  registryIgnore,
  registryPage,
  registrySimilarClusters,
  registrySimilarRefs,
  registrySummary,
  registryUndo,
  undoBatch,
  type RegistryRow,
  type RegistrySimilarCluster,
  type RegistrySimilarReference,
  type RegistrySummary,
} from "../data/registry";
import {
  activeConnection,
  ensureRegistry,
  go,
  loadOverview,
  openTable,
  prefs,
  projectRoot,
  savePrefs,
  state,
  t,
  toast,
} from "./state";
import { formatStamp } from "./time";
import { handleHorizontalResizeKey, startHorizontalResize } from "./resize";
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
import {
  semanticReopen,
  semanticReport,
  semanticResolve,
  semanticSampleFields,
  type SemanticAuditView,
  type SemanticCheckRow,
  type SemanticFieldStats,
} from "../api";

type Facet = "all" | "prefill" | "suggest" | "none" | "ignored" | "confirmed";

interface Member {
  table: string;
  column: string;
  conceptId: string | null;
  comment: string;
  state: string;
  status: string;
  prefill: boolean;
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

function semanticMappingText(row: SemanticCheckRow): string {
  return row.declared.map((item) => `${item.value}=${item.label}`).join(" · ");
}

function semanticObservedText(row: SemanticCheckRow): string {
  if (!row.observed.length) return "—";
  return row.observed.map((item) => `${item.value} (${item.count})`).join(" · ");
}

function semanticRuleLabels(rules: string[]): string {
  return rules
    .map((rule) => {
      const key = `semanticRule_${rule}`;
      const label = t(key);
      return label === key ? rule.replace(/_/g, " ") : label;
    })
    .join(" · ");
}

function semanticStatsText(stats?: SemanticFieldStats): string {
  if (!stats) return "";
  const parts = [
    t("semanticStatRows", stats.sampled),
    t("semanticStatNulls", stats.nulls),
  ];
  if (stats.empty > 0) parts.push(t("semanticStatEmpty", stats.empty));
  parts.push(t("semanticStatDistinct", stats.distinct));
  if (stats.min_length !== null && stats.max_length !== null) {
    parts.push(t("semanticStatLength", stats.min_length, stats.max_length));
  }
  if (stats.min_value !== null && stats.max_value !== null) {
    parts.push(t("semanticStatRange", stats.min_value, stats.max_value));
  }
  return parts.join(" · ");
}

function semanticStatusLabel(status: string): string {
  return t(`semanticStatus_${status}`);
}

function semanticMarkClass(status: string): string {
  if (status === "mismatch" || status === "error") return "issue";
  if (status === "empty" || status === "partial") return "pending";
  if (status === "ok") return "confirmed";
  if (status === "info") return "source";
  return "missing";
}

const facet = ref<Facet>("prefill");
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
const samples = ref<Record<string, SemanticCheckRow>>({});
const sampleBusy = ref(false);
const sampleError = ref("");
const memberQuery = ref("");
let groupSeq = 0;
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
const ignoreBusy = ref(false);
const ignoreConfirmOpen = ref(false);
const clustersMode = ref(false);
const clustersLoading = ref(false);
const clustersError = ref("");
const clusters = ref<RegistrySimilarCluster[]>([]);
const similarRefs = ref<RegistrySimilarReference[]>([]);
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
  { key: "prefill", label: "facetPrefill" },
  { key: "suggest", label: "facetSuggest" },
  { key: "none", label: "facetNone" },
  { key: "ignored", label: "facetIgnored" },
  { key: "confirmed", label: "facetConfirmed" },
];

function facetCount(key: Facet, kind: "groups" | "fields"): number {
  const value = facets.value;
  if (!value) return 0;
  if (key === "all") return kind === "groups" ? value.all_groups : value.all_fields;
  const record = value as unknown as Record<string, number>;
  if (key === "prefill") {
    return (record[`prefill_${kind}`] ?? 0) + (record[`conflict_${kind}`] ?? 0);
  }
  return record[`${key}_${kind}`] ?? 0;
}

function batchFacetCount(kind: "groups" | "fields"): number {
  const value = facets.value;
  if (!value) return 0;
  if (facet.value !== "prefill") return facetCount(facet.value, kind);
  const record = value as unknown as Record<string, number>;
  return record[`prefill_${kind}`] ?? 0;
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
  const seq = ++groupSeq;
  selected.value = row;
  explainView.value = null;
  explainError.value = "";
  members.value = [];
  samples.value = {};
  sampleBusy.value = false;
  sampleError.value = "";
  memberQuery.value = "";
  similarRefs.value = [];
  membersBusy.value = true;
  choice.value = null;
  customMeaning.value = "";
  expandedTables.value = {};
  void nextTick(() => {
    if (detailEl.value) detailEl.value.scrollTop = 0;
  });
  const root = projectRoot.value;
  if (!root) {
    membersBusy.value = false;
    return;
  }
  let loaded: Member[] = [];
  try {
    const page = await registryGroupMembers(root, row.name ?? "");
    loaded = page.rows.map((item) => {
      const evidence = (item.evidence ?? []).map((entry) => ({
        kind: entry.kind,
        summary: entry.summary,
      }));
      return {
        table: item.table ?? "",
        column: item.column ?? "",
        conceptId: item.concept_id ?? null,
        comment: item.draft?.comment ?? "",
        state: item.draft?.state ?? "none",
        status: item.status ?? "",
        prefill: Boolean(item.draft?.prefill),
        evidence,
      };
    });
    if (seq === groupSeq) members.value = loaded;
  } catch (reason) {
    if (seq === groupSeq) error.value = String(reason);
  } finally {
    if (seq === groupSeq) membersBusy.value = false;
  }
  if (seq === groupSeq && row.name) void loadSimilarRefs(row.name, seq);
}

async function loadSimilarRefs(column: string, seq: number): Promise<void> {
  const root = projectRoot.value;
  if (!root || !column) return;
  try {
    const refs = await registrySimilarRefs(root, column);
    if (seq === groupSeq) similarRefs.value = refs ?? [];
  } catch {
    if (seq === groupSeq) similarRefs.value = [];
  }
}

function useSimilarRef(ref: RegistrySimilarReference): void {
  customMeaning.value = ref.meaning;
  choice.value = "custom";
  toast(t("similarRefApplied", ref.name));
}

const hasSamples = computed(() => Object.keys(samples.value).length > 0);

function startGroupSamples(): void {
  if (sampleBusy.value || !members.value.length) return;
  void loadGroupSamples(members.value, groupSeq);
}

async function loadGroupSamples(list: Member[], seq: number): Promise<void> {
  const connection = activeConnection.value;
  if (!connection || !list.length) return;
  samples.value = {};
  sampleBusy.value = true;
  sampleError.value = "";
  try {
    const form = {
      project_root: connection.project_root,
      driver: connection.type_key,
      sqlite_path: connection.sqlite_path ?? "",
      host: connection.host ?? "",
      port: connection.port ?? "",
      database: connection.database ?? "",
      username: connection.username ?? "",
      sql_directory: connection.sql_directory ?? "",
      with_profile: false,
    };
    const fields = list.slice(0, 160).map((member) => ({
      table: member.table,
      column: member.column,
    }));
    const rows = await semanticSampleFields(form, connection.id, fields, 200);
    if (seq !== groupSeq) return;
    const map: Record<string, SemanticCheckRow> = {};
    for (const item of rows ?? []) map[`${item.table}.${item.column}`] = item;
    samples.value = map;
  } catch (reason) {
    if (seq === groupSeq) sampleError.value = String(reason);
  } finally {
    if (seq === groupSeq) sampleBusy.value = false;
  }
}

function sampleOf(member: Member): SemanticCheckRow | null {
  return samples.value[memberKey(member)] ?? null;
}

function sampleObserved(member: Member): string {
  const row = sampleOf(member);
  if (!row || !row.observed.length) return "";
  return row.observed.map((item) => `${item.value} (${item.count})`).join(" · ");
}

function sampleStats(member: Member): string {
  const row = sampleOf(member);
  if (!row) return "";
  const stats = row.stats;
  if (!stats || stats.sampled === 0) return "—";
  const parts = [
    t("semanticStatRows", stats.sampled),
    t("semanticStatNulls", stats.nulls),
    t("semanticStatDistinct", stats.distinct),
  ];
  if (stats.min_length !== null && stats.max_length !== null) {
    parts.push(t("semanticStatLength", stats.min_length, stats.max_length));
  }
  if (stats.min_value !== null && stats.max_value !== null) {
    parts.push(t("semanticStatRange", stats.min_value, stats.max_value));
  }
  return parts.join(" · ");
}

function sampleNote(member: Member): string {
  const row = sampleOf(member);
  if (!row) return "";
  if (row.status === "error" || row.status === "no_sample") {
    return row.note ?? t(`semanticStatus_${row.status}`);
  }
  return "";
}

const visibleMembers = computed(() => {
  const q = memberQuery.value.trim().toLowerCase();
  if (!q) return members.value;
  return members.value.filter((member) =>
    `${member.table}.${member.column} ${memberComment(member)}`.toLowerCase().includes(q),
  );
});

const detailEl = ref<HTMLElement | null>(null);
const triageLeft = ref(prefs.triageLeft);
const TRIAGE_MIN = 260;
const TRIAGE_MAX_LIMIT = 900;
const TRIAGE_DEFAULT = 520;

watch(
  () => prefs.triageLeft,
  (value) => {
    triageLeft.value = value;
  },
);

function triageMax(): number {
  return Math.max(TRIAGE_MIN, Math.min(TRIAGE_MAX_LIMIT, Math.round(window.innerWidth * 0.6)));
}

function beginTriageResize(event: PointerEvent): void {
  startHorizontalResize(event, {
    start: triageLeft.value,
    min: TRIAGE_MIN,
    max: triageMax(),
    onMove: (value) => {
      triageLeft.value = value;
    },
    onEnd: (value) => {
      triageLeft.value = value;
      savePrefs({ triageLeft: value });
    },
  });
}

function keyTriageResize(event: KeyboardEvent): void {
  handleHorizontalResizeKey(event, {
    value: triageLeft.value,
    min: TRIAGE_MIN,
    max: triageMax(),
    reset: TRIAGE_DEFAULT,
    onMove: (value) => {
      triageLeft.value = value;
    },
    onCommit: (value) => {
      triageLeft.value = value;
      savePrefs({ triageLeft: value });
    },
  });
}

function resetTriageResize(): void {
  triageLeft.value = TRIAGE_DEFAULT;
  savePrefs({ triageLeft: TRIAGE_DEFAULT });
}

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
      const key = memberComment(member);
      if (!key) continue;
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

const isIgnoredGroup = computed(() => selected.value?.status === "ignored");

const canIgnoreSelected = computed(
  () => Boolean(selected.value) && !isConfirmedGroup.value && !isIgnoredGroup.value,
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

const activeChoice = computed<MeaningChoice>(() => {
  if (isConfirmedGroup.value) return confirmedChoice.value;
  if (choice.value === null && meaningOptions.value.length === 0) return "custom";
  return choice.value;
});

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

async function refreshAfterIgnore(): Promise<void> {
  await loadSummary();
  selected.value = null;
  await loadPage(true);
  void loadOverview();
  if (clustersMode.value && facet.value === "none") void loadClusters();
}

async function ignoreGroups(payload: {
  columns?: string[];
  facet?: string;
  ignored: boolean;
}): Promise<void> {
  const root = projectRoot.value;
  if (!root || ignoreBusy.value) return;
  ignoreBusy.value = true;
  error.value = "";
  try {
    summary.value = await registryIgnore({ project_root: root, ...payload });
    await refreshAfterIgnore();
  } catch (reason) {
    error.value = String(reason);
  } finally {
    ignoreBusy.value = false;
  }
}

async function ignoreSelectedGroup(ignored: boolean): Promise<void> {
  const name = selected.value?.name;
  if (!name) return;
  await ignoreGroups({ columns: [name], ignored });
  toast(t(ignored ? "ignoreGroupDone" : "ignoreGroupRestored", name));
}

async function confirmIgnoreMissing(): Promise<void> {
  const groups = facetCount("none", "groups");
  const fields = facetCount("none", "fields");
  ignoreConfirmOpen.value = false;
  await ignoreGroups({ facet: "none", ignored: true });
  toast(t("ignoreMissingDone", groups, fields));
}

async function restoreAllIgnored(): Promise<void> {
  const groups = facetCount("ignored", "groups");
  await ignoreGroups({ facet: "ignored", ignored: false });
  toast(t("ignoreRestoredAll", groups));
}

async function loadClusters(): Promise<void> {
  const root = projectRoot.value;
  if (!root || clustersLoading.value) return;
  clustersLoading.value = true;
  clustersError.value = "";
  try {
    clusters.value = await registrySimilarClusters(root, "none");
  } catch (reason) {
    clustersError.value = String(reason);
  } finally {
    clustersLoading.value = false;
  }
}

function toggleClusters(): void {
  clustersMode.value = !clustersMode.value;
  if (clustersMode.value) void loadClusters();
}

async function ignoreCluster(cluster: RegistrySimilarCluster): Promise<void> {
  const names = cluster.groups.map((group) => group.name);
  const fields = cluster.fields;
  await ignoreGroups({ columns: names, ignored: true });
  toast(t("clusterIgnored", names.length, fields));
}

function openGroupFromCluster(name: string): void {
  clustersMode.value = false;
  search.value = name;
}

function statusKey(value: string): Facet {
  if (value === "conflict") return "prefill";
  if (value === "prefill") return "prefill";
  if (value === "suggest") return "suggest";
  if (value === "ignored") return "ignored";
  if (value === "confirmed") return "confirmed";
  return "none";
}

function statusLabel(value: string): string {
  const key = statusKey(value);
  if (key === "ignored") return t("statusIgnored");
  return t(key === "none" ? "statusNone" : key === "prefill" ? "statusPrefill" : key === "suggest" ? "statusSuggest" : "statusConfirmed");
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

const KEY_GUARD_TAGS = ["INPUT", "TEXTAREA", "SELECT", "BUTTON", "A"];
const confirmKeyUsesMeta = /Mac|iPhone|iPad|iPod/i.test(navigator.platform);

function isKeyGuardedTarget(target: EventTarget | null): boolean {
  const node = target as HTMLElement | null;
  if (!node) return false;
  if (node.isContentEditable || node.closest?.("[contenteditable]")) return true;
  return KEY_GUARD_TAGS.includes(node.tagName);
}

function onKey(event: KeyboardEvent): void {
  if (event.defaultPrevented || event.isComposing) return;
  if (batchOpen.value || ignoreConfirmOpen.value) return;
  if (isKeyGuardedTarget(event.target)) return;
  const list = rows.value;
  if (tab.value !== "open" || !list.length) return;
  const index = selected.value ? list.indexOf(selected.value) : -1;
  if (event.key === "j") {
    const next = list[Math.min(list.length - 1, index + 1)];
    if (next) void select(next);
  } else if (event.key === "k") {
    const previous = list[Math.max(0, index - 1)];
    if (previous) void select(previous);
  } else if (
    event.key === "Enter" &&
    (confirmKeyUsesMeta ? event.metaKey : event.ctrlKey) &&
    selected.value &&
    !isConfirmedGroup.value &&
    chosenMeaning.value
  ) {
    void applyDecision();
  }
}

watch(facet, () => {
  selected.value = null;
  if (facet.value !== "none") clustersMode.value = false;
  void loadPage(true);
  if (clustersMode.value && facet.value === "none") void loadClusters();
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

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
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
        <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap">
          <button
            v-if="(facet === 'prefill' && batchFacetCount('groups') > 0) || facet === 'suggest'"
            class="btn btn-sm btn-teal"
            :disabled="batchRunning || batchFacetCount('groups') === 0"
            @click="batchOpen = true"
          >
            {{ t("facetBatch") }} · {{ t("facetBatchHint", batchFacetCount("groups"), batchFacetCount("fields")) }}
          </button>
          <button
            v-if="facet === 'none' && facetCount('none', 'groups') > 0"
            class="btn btn-sm"
            :disabled="ignoreBusy"
            @click="ignoreConfirmOpen = true"
          >
            {{ t("facetIgnoreAll") }} · {{ t("facetBatchHint", facetCount("none", "groups"), facetCount("none", "fields")) }}
          </button>
          <button
            v-if="facet === 'none'"
            class="btn btn-sm"
            :class="{ 'btn-teal': clustersMode }"
            :aria-pressed="clustersMode"
            @click="toggleClusters()"
          >
            {{ clustersMode ? t("clusterToggleOff") : t("clusterToggle") }}
          </button>
          <button
            v-if="facet === 'ignored' && facetCount('ignored', 'groups') > 0"
            class="btn btn-sm"
            :disabled="ignoreBusy"
            @click="restoreAllIgnored()"
          >
            {{ t("facetRestoreAll") }} · {{ t("facetBatchHint", facetCount("ignored", "groups"), facetCount("ignored", "fields")) }}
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
            <span class="status-mark ignored">{{ t("facetIgnored") }}</span>
            <span>{{ t("facetGuideIgnored") }}</span>
          </div>
          <div class="facet-guide-item">
            <span class="status-mark confirmed">{{ t("facetConfirmed") }}</span>
            <span>{{ t("facetGuideConfirmed") }}</span>
          </div>
          <p class="facet-guide-note">{{ t("facetGuidePriority") }} {{ t("facetCountHint") }}</p>
        </div>
      </div>

      <div v-if="clustersMode && facet === 'none'" class="cluster-panel">
        <div class="cluster-panel-head">
          <div>
            <strong>{{ t("clusterTitle") }}</strong>
            <p class="section-note">{{ t("clusterHint") }}</p>
          </div>
          <button class="btn btn-sm" :disabled="clustersLoading" @click="loadClusters()">
            {{ t("remedRefresh") }}
          </button>
        </div>
        <p v-if="clustersLoading" class="section-note">{{ t("loading") }}</p>
        <p v-else-if="clustersError" class="section-note" style="color: var(--issue)">{{ clustersError }}</p>
        <p v-else-if="!clusters.length" class="section-note">{{ t("clusterEmpty") }}</p>
        <div v-else class="cluster-list">
          <div v-for="cluster in clusters" :key="cluster.key" class="well cluster-card">
            <div class="cluster-card-head">
              <div class="cluster-card-title">
                <span class="mono cluster-key">{{ cluster.key }}</span>
                <span class="section-note">{{ t("clusterMeta", cluster.groups.length, cluster.fields) }}</span>
              </div>
              <button
                type="button"
                class="btn btn-sm"
                :disabled="ignoreBusy"
                @click="ignoreCluster(cluster)"
              >
                {{ t("clusterIgnore") }}
              </button>
            </div>
            <div class="cluster-members">
              <button
                v-for="member in cluster.groups"
                :key="member.name"
                type="button"
                class="table-chip mono cluster-member"
                :title="t('clusterOpenGroup', member.name)"
                @click="openGroupFromCluster(member.name)"
              >
                <span>{{ member.name }}</span>
                <span class="cluster-member-count">{{ member.field_count }}</span>
              </button>
            </div>
          </div>
        </div>
      </div>

      <div
        v-else
        class="triage-split"
        :style="{ gridTemplateColumns: `${triageLeft}px 8px minmax(0, 1fr)` }"
      >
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
          <p v-if="error" class="section-note" role="alert" style="color: var(--issue)">{{ error }}</p>
        </div>

        <div
          class="split-resizer"
          role="separator"
          tabindex="0"
          aria-orientation="vertical"
          :aria-label="t('layoutResizeSplit')"
          :aria-valuenow="triageLeft"
          :aria-valuemin="TRIAGE_MIN"
          :aria-valuemax="triageMax()"
          :title="t('layoutResizeHint')"
          @pointerdown="beginTriageResize"
          @keydown="keyTriageResize"
          @dblclick="resetTriageResize"
        ></div>

        <div class="triage-detail" ref="detailEl">
          <h2 class="section-title" style="margin-bottom: 8px">{{ t("evidenceTitle") }}</h2>
          <template v-if="selected">
            <div class="group-detail-head">
              <div class="section-note">
                <span class="mono">{{ selected.name }}</span> ·
                {{ selected.caliber || (isIgnoredGroup ? t("statusIgnored") : t("statusNone")) }}
              </div>
              <div class="group-detail-actions">
                <button
                  v-if="canIgnoreSelected"
                  type="button"
                  class="btn btn-sm"
                  :disabled="ignoreBusy"
                  @click="ignoreSelectedGroup(true)"
                >
                  {{ t("groupIgnore") }}
                </button>
                <button
                  v-if="isIgnoredGroup"
                  type="button"
                  class="btn btn-sm btn-teal"
                  :disabled="ignoreBusy"
                  @click="ignoreSelectedGroup(false)"
                >
                  {{ t("groupRestore") }}
                </button>
              </div>
            </div>
            <p v-if="isIgnoredGroup" class="section-note group-ignored-note">{{ t("ignoredNote") }}</p>
            <div class="well issue-evidence">
              <div class="issue-evidence-head">
                <div>
                  <strong class="issue-evidence-title">
                    {{ t("memberEvidenceTitle", visibleMembers.length, members.length) }}
                  </strong>
                  <div class="section-note">{{ t("memberEvidenceHint") }}</div>
                </div>
                <div class="issue-evidence-actions">
                  <input
                    v-if="members.length > 6"
                    v-model="memberQuery"
                    class="input issue-evidence-search"
                    type="text"
                    :placeholder="t('memberEvidenceSearch')"
                    :aria-label="t('memberEvidenceSearch')"
                  />
                  <button
                    v-if="visibleMembers.length"
                    type="button"
                    class="btn btn-sm btn-teal issue-evidence-load"
                    :disabled="sampleBusy || membersBusy"
                    @click="startGroupSamples"
                  >
                    {{ sampleBusy ? t("memberEvidenceSamplingShort") : hasSamples ? t("memberEvidenceReload") : t("memberEvidenceLoad") }}
                  </button>
                </div>
              </div>
              <p v-if="sampleBusy" class="section-note">{{ t("memberEvidenceSampling") }}</p>
              <p v-else-if="sampleError" class="section-note issue-evidence-error">
                {{ t("memberEvidenceFailed", sampleError) }}
              </p>
              <p v-else-if="!hasSamples && visibleMembers.length" class="section-note">
                {{ t("memberEvidenceIdle") }}
              </p>
              <p v-if="membersBusy" class="section-note">{{ t("loading") }}</p>
              <div v-else-if="visibleMembers.length" class="table-wrap issue-evidence-wrap">
                <table class="precision-table issue-evidence-table">
                  <thead>
                    <tr>
                      <th>{{ t("semanticColField") }}</th>
                      <th>{{ t("colType") }}</th>
                      <th>{{ t("semanticComment") }}</th>
                      <th>{{ t("semanticObserved") }}</th>
                      <th>{{ t("semanticStatsLabel") }}</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="member in visibleMembers" :key="memberKey(member)" class="issue-member-row">
                      <td>
                        <span class="mono issue-member-field">{{ member.table }}.{{ member.column }}</span>
                      </td>
                      <td class="mono issue-member-type">{{ sampleOf(member)?.data_type ?? "—" }}</td>
                      <td>
                        <span v-if="memberComment(member)">{{ memberComment(member) }}</span>
                        <span v-else class="issue-member-missing">{{ t("statusNone") }}</span>
                      </td>
                      <td class="issue-member-samples">
                        <template v-if="sampleOf(member)">
                          <span v-if="sampleObserved(member)">{{ sampleObserved(member) }}</span>
                          <span v-else class="section-note">{{ sampleNote(member) || "—" }}</span>
                        </template>
                        <span v-else class="section-note">{{ sampleBusy ? t("memberEvidenceSamplingShort") : "—" }}</span>
                      </td>
                      <td class="issue-member-stats">{{ sampleStats(member) || "—" }}</td>
                    </tr>
                  </tbody>
                </table>
              </div>
              <p v-else-if="!membersBusy" class="section-note">{{ t("evidenceEmpty") }}</p>
            </div>
            <div
              v-if="!isIgnoredGroup && !isConfirmedGroup && similarRefs.length"
              class="well similar-refs"
            >
              <div class="similar-refs-head">
                <strong>{{ t("similarRefsTitle") }}</strong>
                <span class="section-note">{{ t("similarRefsHint") }}</span>
              </div>
              <div class="similar-refs-list">
                <button
                  v-for="item in similarRefs"
                  :key="item.name"
                  type="button"
                  class="table-chip mono similar-ref"
                  :title="t('similarRefUse', item.name)"
                  @click="useSimilarRef(item)"
                >
                  <span class="similar-ref-name">{{ item.name }}</span>
                  <span class="similar-ref-status">{{ statusLabel(item.status) }}</span>
                  <span class="similar-ref-meaning">{{ item.meaning }}</span>
                </button>
              </div>
            </div>
            <div v-if="manualNote" class="well" style="padding: 10px; margin-bottom: 8px">
              <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px">
                <span class="badge teal">{{ t("manualBadge") }}</span>
                <span class="section-note">{{ manualStamp }}</span>
              </div>
              <div style="font-size: 12.5px; margin-top: 4px">{{ manualNote }}</div>
            </div>
            <template v-if="!isIgnoredGroup">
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
      <div v-else class="table-wrap semantic-table-wrap">
        <table class="precision-table semantic-table">
          <thead>
            <tr>
              <th>{{ t("semanticColField") }}</th>
              <th>{{ t("colType") }}</th>
              <th>{{ t("semanticComment") }}</th>
              <th>{{ t("semanticHintRulesLabel") }}</th>
              <th>{{ t("semanticDeclared") }}</th>
              <th>{{ t("semanticObserved") }}</th>
              <th>{{ t("semanticStatsLabel") }}</th>
              <th>{{ t("colStatus") }}</th>
              <th>{{ t("semanticRowActions") }}</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="row in semanticFindings"
              :key="`${row.table}.${row.column}`"
              class="semantic-row"
              :class="[`status-${row.status}`, { 'is-resolved': Boolean(row.resolved) }]"
            >
              <td class="semantic-cell-field">
                <span class="mono semantic-field-name">{{ row.table }}.{{ row.column }}</span>
                <span v-if="row.resolved" class="badge semantic-resolved-badge">
                  {{ row.resolved === "confirmed" ? t("semanticResolvedConfirmed") : t("semanticResolvedIgnored") }}
                </span>
              </td>
              <td class="mono semantic-cell-type">{{ row.data_type }}</td>
              <td class="semantic-cell-comment">{{ row.comment }}</td>
              <td class="semantic-cell-rules">{{ row.rules?.length ? semanticRuleLabels(row.rules) : "—" }}</td>
              <td class="mono semantic-cell-declared">{{ row.declared.length ? semanticMappingText(row) : "—" }}</td>
              <td class="mono semantic-cell-observed">
                <span>{{ semanticObservedText(row) }}</span>
                <div
                  v-if="row.unexpected.length || row.missing.length || row.rule_issues?.length || row.note"
                  class="semantic-row-foot"
                >
                  <span v-for="issue in row.rule_issues ?? []" :key="issue" class="badge issue">
                    {{ issue }}
                  </span>
                  <span v-if="row.unexpected.length" class="badge issue">
                    {{ t("semanticUnexpected", row.unexpected.join("、")) }}
                  </span>
                  <span v-if="row.missing.length" class="badge">
                    {{ t("semanticMissing", row.missing.join("、")) }}
                  </span>
                  <span v-if="row.note" class="section-note">{{ row.note }}</span>
                </div>
              </td>
              <td class="section-note semantic-cell-stats">{{ row.stats ? semanticStatsText(row.stats) : "—" }}</td>
              <td class="semantic-cell-status">
                <span class="status-mark" :class="semanticMarkClass(row.status)">{{ semanticStatusLabel(row.status) }}</span>
              </td>
              <td class="semantic-cell-actions">
                <div class="semantic-row-actions">
                  <button
                    type="button"
                    class="btn btn-sm btn-quiet"
                    :title="t('issueSemanticOpenTable')"
                    :aria-label="`${t('issueSemanticOpenTable')} ${row.table}`"
                    @click="openTable(row.table)"
                  >
                    <Icon name="table" :size="12" />
                  </button>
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
              </td>
            </tr>
          </tbody>
        </table>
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

    <div v-if="ignoreConfirmOpen" class="backdrop" @click.self="ignoreConfirmOpen = false">
      <div class="modal-sheet ignore-sheet" role="dialog" aria-modal="true" aria-labelledby="ignore-confirm-title">
        <div class="modal-head">
          <div>
            <h2 id="ignore-confirm-title" class="modal-title">{{ t("ignoreConfirmTitle") }}</h2>
          </div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="ignoreConfirmOpen = false">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p class="batch-lead">
            {{ t("ignoreConfirmBody", facetCount("none", "groups"), facetCount("none", "fields")) }}
          </p>
          <p class="section-note">{{ t("ignoreConfirmHint") }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" @click="ignoreConfirmOpen = false">{{ t("cancel") }}</button>
          <button class="btn btn-teal" :disabled="ignoreBusy" @click="confirmIgnoreMissing()">{{ t("ignoreConfirmRun") }}</button>
        </div>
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
            {{ t("batchConfirmBody", batchFacetCount("groups"), batchFacetCount("fields")) }}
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
