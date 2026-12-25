<script setup lang="ts">
import { computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import VimViewer from "./VimViewer.vue";
import SegmentedTabs, { type SegmentedTabItem } from "./SegmentedTabs.vue";
import GovSwitch from "./GovSwitch.vue";
import AiRequestsPanel from "./AiRequestsPanel.vue";
import FieldStandardsPanel from "./FieldStandardsPanel.vue";
import { aiRequestsList, type AiRequestCounts } from "./api/ai";
import {
  activeWaiverAdd,
  activeWaiverRemove,
  activeWaiversList,
  type WaiverSummaryView,
} from "./api/active";
import { hasOpenModal, useModal } from "./useModal";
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
  overview,
  prefs,
  projectRoot,
  savePrefs,
  showToast,
  state,
  t,
  toast,
} from "./state";
import { formatStamp } from "./time";
import { handleHorizontalResizeKey, startHorizontalResize } from "./resize";
import { tryCopyText } from "./clipboard";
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

type Queue = "conflict" | "prefill" | "suggest" | "none" | "ignored" | "confirmed";
type ConfirmedView = "fields" | "remediation" | "resolved";
type IssueTab = "open" | "semantic" | "ai_requests" | "field_standards";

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

interface QueueEntry {
  key: string;
  name: string;
  row: RegistryRow;
  variants: string[];
}

type MeaningChoice = number | "custom" | null;

const QUEUES: { value: Queue; label: string }[] = [
  { value: "conflict", label: "queueConflict" },
  { value: "prefill", label: "queuePrefill" },
  { value: "suggest", label: "queueSuggest" },
  { value: "none", label: "queueNone" },
  { value: "ignored", label: "queueIgnored" },
  { value: "confirmed", label: "queueConfirmed" },
];

const CONFIRMED_VIEWS: { value: ConfirmedView; label: string }[] = [
  { value: "fields", label: "queueConfirmedFields" },
  { value: "remediation", label: "issueTabRemediation" },
  { value: "resolved", label: "issueTabResolved" },
];

const tab = ref<IssueTab>("open");
const aiRequestsOpenCount = ref(0);
const semanticView = ref<SemanticAuditView | null>(null);

function onAiCountsUpdated(counts: AiRequestCounts): void {
  aiRequestsOpenCount.value = counts?.open ?? 0;
}

async function loadAiRequestCount(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    aiRequestsOpenCount.value = 0;
    return;
  }
  try {
    const view = await aiRequestsList({ project_root: root, status: "open" });
    aiRequestsOpenCount.value = view?.counts?.open ?? 0;
  } catch {
    return;
  }
}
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

const queue = ref<Queue>("conflict");
const confirmedView = ref<ConfirmedView>("fields");
const queueModel = computed({
  get: () => queue.value,
  set: (value: string) => {
    queue.value = value as Queue;
  },
});
const confirmedViewModel = computed({
  get: () => confirmedView.value,
  set: (value: string) => {
    confirmedView.value = value as ConfirmedView;
  },
});
const caseSensitive = ref(false);
const guideSeen = ref(localStorage.getItem("dbcanon.v3.guideSeen") === "1");
const facetGuideOpen = ref(false);
const triageMoreOpen = ref(false);
const triageMoreRef = ref<HTMLElement | null>(null);
const summary = ref<RegistrySummary | null>(null);
const rows = ref<RegistryRow[]>([]);
const matched = ref(0);
const rawLoaded = ref(0);
const loading = ref(false);
const error = ref("");
const selected = ref<RegistryRow | null>(null);
const members = ref<Member[]>([]);
const membersBusy = ref(false);
const MEMBER_PAGE = 50;
const memberLimit = ref(MEMBER_PAGE);
const choice = ref<MeaningChoice>(null);
const expandedTables = ref<Record<string, boolean>>({});
const samples = ref<Record<string, SemanticCheckRow>>({});
const sampleBusy = ref(false);
const sampleError = ref("");
const memberQuery = ref("");
const listEl = ref<HTMLElement | null>(null);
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
const batchError = ref("");
const batchEl = ref<HTMLElement | null>(null);
const waiverOpen = ref(false);
const waiverBusy = ref(false);
const waiverError = ref("");
const waiverTab = ref<"active" | "expiring" | "expired">("active");
const waiverSummary = ref<WaiverSummaryView | null>(null);
const waiverRuleId = ref("");
const waiverTarget = ref("");
const waiverReason = ref("");
const waiverApprovedBy = ref("");
const waiverExpiresAt = ref("");

const waiverVisibleList = computed(() => {
  if (!waiverSummary.value) return [];
  if (waiverTab.value === "expiring") return waiverSummary.value.expiring_within_7d;
  if (waiverTab.value === "expired") return waiverSummary.value.expired;
  return waiverSummary.value.active;
});

const KNOWN_WAIVER_RULES = [
  "not_null",
  "unique",
  "range",
  "enum_check",
  "regex",
  "row_count_band",
  "freshness",
  "missing_comment",
  "naming_convention",
  "pii_unmasked",
  "conflict_meaning",
];

const waiverTargetOptions = computed(() => {
  const names = new Set<string>();
  for (const tbl of overview.value?.tables ?? []) {
    if (tbl.name) names.add(tbl.name);
  }
  return Array.from(names).sort();
});

const waiverRuleOptions = computed(() => {
  const rules = new Set<string>(KNOWN_WAIVER_RULES);
  const sum = waiverSummary.value;
  if (sum) {
    for (const item of [...sum.active, ...sum.expiring_within_7d, ...sum.expired]) {
      if (item.rule_id) rules.add(item.rule_id);
    }
  }
  return Array.from(rules).sort();
});

async function removeWaiver(waiverId: string): Promise<void> {
  const root = projectRoot.value;
  if (!root || !waiverId) return;
  waiverBusy.value = true;
  waiverError.value = "";
  try {
    await activeWaiverRemove(root, waiverId);
    waiverSummary.value = await activeWaiversList(root);
    showToast(t("waiverRemoved"));
  } catch (err) {
    waiverError.value = err instanceof Error ? err.message : t("stdSaveFailed");
  } finally {
    waiverBusy.value = false;
  }
}

async function openWaiverPanel(): Promise<void> {
  waiverOpen.value = true;
  waiverError.value = "";
  const root = projectRoot.value;
  if (!root) return;
  waiverBusy.value = true;
  try {
    waiverSummary.value = await activeWaiversList(root);
  } catch (err) {
    waiverError.value = err instanceof Error ? err.message : t("stdSaveFailed");
  } finally {
    waiverBusy.value = false;
  }
}

async function submitNewWaiver(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  if (!waiverRuleId.value.trim() || !waiverTarget.value.trim()) {
    waiverError.value = t("waiverRequiredHint");
    return;
  }
  waiverBusy.value = true;
  waiverError.value = "";
  try {
    await activeWaiverAdd(root, {
      id: "",
      rule_id: waiverRuleId.value.trim(),
      target: waiverTarget.value.trim(),
      reason: waiverReason.value.trim(),
      approved_by: waiverApprovedBy.value.trim(),
      expires_at: waiverExpiresAt.value.trim(),
      created_at: "",
    });
    waiverRuleId.value = "";
    waiverTarget.value = "";
    waiverReason.value = "";
    waiverApprovedBy.value = "";
    waiverExpiresAt.value = "";
    waiverSummary.value = await activeWaiversList(root);
    showToast(t("waiverAdded"));
  } catch (err) {
    waiverError.value = err instanceof Error ? err.message : t("stdSaveFailed");
  } finally {
    waiverBusy.value = false;
  }
}
const ignoreBusy = ref(false);
const ignoreConfirmOpen = ref(false);
const ignoreEl = ref<HTMLElement | null>(null);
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

const ignoreModal = useModal({
  open: ignoreConfirmOpen,
  container: ignoreEl,
  busy: ignoreBusy,
  onClose: () => {
    ignoreConfirmOpen.value = false;
  },
});

const batchModal = useModal({
  open: batchOpen,
  container: batchEl,
  busy: batchRunning,
  onClose: () => {
    if (batchRunning.value) return;
    batchOpen.value = false;
    batchError.value = "";
  },
});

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
  if (!(await tryCopyText(remediation.value.sql_draft))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

watch([queue, confirmedView], () => {
  if (queue.value !== "confirmed") return;
  if (confirmedView.value === "remediation" && !remediation.value) void loadRemediation();
  if (confirmedView.value === "resolved" && !resolved.value) void loadResolved();
});

watch(tab, (value) => {
  if (value === "semantic") void loadSemantic();
});

const PAGE = 60;
let loadSeq = 0;

const facets = computed(() => summary.value?.group_facets ?? null);

function facetCount(key: Queue): number {
  const value = facets.value;
  if (!value) return 0;
  const record = value as unknown as Record<string, number>;
  return record[`${key}_groups`] ?? 0;
}

function facetFieldCount(key: Queue): number {
  const value = facets.value;
  if (!value) return 0;
  const record = value as unknown as Record<string, number>;
  return record[`${key}_fields`] ?? 0;
}

const queueItems = computed<SegmentedTabItem[]>(() =>
  QUEUES.map((item) => ({
    value: item.value,
    label: t(item.label),
    count: facetCount(item.value),
  })),
);

const confirmedItems = computed<SegmentedTabItem[]>(() =>
  CONFIRMED_VIEWS.map((item) => ({
    value: item.value,
    label: t(item.label),
    count:
      item.value === "fields"
        ? facetCount("confirmed")
        : item.value === "remediation"
          ? remediation.value?.total ?? 0
          : resolved.value?.items.length ?? 0,
  })),
);

const batchTarget = computed<"prefill" | "suggest">(() => (queue.value === "suggest" ? "suggest" : "prefill"));

const batchGroups = computed(() => facetCount(batchTarget.value));

const batchFields = computed(() => facetFieldCount(batchTarget.value));

const canBatch = computed(() => (queue.value === "prefill" || queue.value === "suggest") && batchGroups.value > 0);

const conflictGroups = computed(() => facetCount("conflict"));

const queueTotal = computed(() => {
  if (search.value.trim()) return rows.value.length;
  return facetCount(queue.value);
});

type QuickChip = "all" | "multi_table" | "multi_meaning" | "single_table";
const quickChip = ref<QuickChip>("all");
const searchInputEl = ref<HTMLInputElement | null>(null);

const rawQueueEntries = computed<QueueEntry[]>(() => {
  const out: QueueEntry[] = [];
  const index = new Map<string, number>();
  for (const row of rows.value) {
    const name = row.name ?? "";
    const key = caseSensitive.value ? name : name.toLowerCase();
    const at = index.get(key);
    if (at === undefined) {
      index.set(key, out.length);
      out.push({ key, name, row, variants: [name] });
    } else if (!out[at].variants.includes(name)) {
      out[at].variants.push(name);
    }
  }
  return out;
});

const quickChipCounts = computed(() => {
  let multiTable = 0;
  let multiMeaning = 0;
  let singleTable = 0;
  for (const entry of rawQueueEntries.value) {
    const tc = entry.row.table_count ?? 0;
    const mc = entry.row.meanings ?? 0;
    if (tc >= 2) multiTable += 1;
    else singleTable += 1;
    if (mc >= 2) multiMeaning += 1;
  }
  return {
    all: rawQueueEntries.value.length,
    multiTable,
    multiMeaning,
    singleTable,
  };
});

const queueEntries = computed<QueueEntry[]>(() => {
  if (quickChip.value === "all") return rawQueueEntries.value;
  return rawQueueEntries.value.filter((entry) => {
    if (quickChip.value === "multi_table") return (entry.row.table_count ?? 0) >= 2;
    if (quickChip.value === "multi_meaning") return (entry.row.meanings ?? 0) >= 2;
    return (entry.row.table_count ?? 0) <= 1;
  });
});

const triageProgress = computed(() => {
  const f = summary.value?.group_facets;
  const total = f?.all_groups ?? 0;
  if (!f || total <= 0) return null;
  const confirmed = f.confirmed_groups ?? 0;
  const ignored = f.ignored_groups ?? 0;
  const conflict = f.conflict_groups ?? 0;
  const prefill = f.prefill_groups ?? 0;
  const suggest = f.suggest_groups ?? 0;
  const none = f.none_groups ?? 0;
  const resolved = confirmed + ignored;
  const open = Math.max(0, total - resolved);
  const pct = Math.round((resolved / total) * 100);
  const toPct = (n: number) => `${(n / total) * 100}%`;
  return {
    total,
    resolved,
    open,
    pct,
    confirmed,
    ignored,
    conflict,
    prefill,
    suggest,
    none,
    confirmedPct: toPct(confirmed),
    ignoredPct: toPct(ignored),
    conflictPct: toPct(conflict),
    prefillPct: toPct(prefill),
    suggestPct: toPct(suggest),
    nonePct: toPct(none),
  };
});

function buildTriageDigest(target: QueueEntry[]): string {
  const stamp = new Date().toISOString().slice(0, 16).replace("T", " ");
  const connLabel = activeConnection.value?.name || activeConnection.value?.database || projectRoot.value || "—";
  const lines: string[] = [
    t("issueDigestHeading", statusLabel(queue.value)),
    "",
    `- ${connLabel} · ${stamp} · ${target.length} ${t("issueGroups")}`,
    "",
  ];
  const cap = 60;
  for (const entry of target.slice(0, cap)) {
    const row = entry.row;
    const mark = row.status === "confirmed" ? "[x]" : "[ ]";
    const caliber = row.caliber ? ` — ${row.caliber}` : "";
    lines.push(
      `- ${mark} **[${statusLabel(row.status ?? "none")}]** \`${entry.name}\` (${row.table_count ?? 0} ${t("ledgerTables")} / ${row.field_count ?? 0} ${t("ledgerFields")})${caliber}`,
    );
  }
  if (target.length > cap) {
    lines.push(t("issueDigestMore", target.length - cap));
  }
  return lines.join("\n");
}

async function copyTriageDigest(useChecked = false): Promise<void> {
  const target =
    useChecked && checkedGroups.value.length
      ? queueEntries.value.filter((entry) => checkedGroupSet.value.has(entry.name))
      : queueEntries.value;
  if (!target.length) return;
  if (!(await tryCopyText(buildTriageDigest(target)))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("issueDigestCopied", target.length));
}

type IssueViewMode = "flat" | "table" | "category";
const viewMode = ref<IssueViewMode>("flat");
const collapsedGroups = ref<Record<string, boolean>>({});

function entryGroupKey(entry: QueueEntry, mode: IssueViewMode): string {
  if (mode === "table") {
    const tbl = (entry.row.table ?? "").trim();
    if (tbl) return tbl;
    const raw = (entry.row.group ?? entry.name ?? "").trim();
    const parts = raw.split("_");
    if (parts.length > 1 && parts[0]) return `${parts[0]}_*`;
    return entry.name || "—";
  }
  const kind = (entry.row.kind ?? entry.row.status ?? "none").trim();
  return kind || "none";
}

function entryGroupLabel(key: string, mode: IssueViewMode): string {
  if (mode === "table") return key;
  return statusLabel(key);
}

const groupedQueueEntries = computed(() => {
  if (viewMode.value === "flat") return [];
  const map = new Map<string, QueueEntry[]>();
  for (const entry of queueEntries.value) {
    const key = entryGroupKey(entry, viewMode.value);
    const list = map.get(key) ?? [];
    list.push(entry);
    map.set(key, list);
  }
  return Array.from(map.entries())
    .map(([key, items]) => ({
      key,
      label: entryGroupLabel(key, viewMode.value),
      items,
      allChecked: items.length > 0 && items.every((item) => checkedGroupSet.value.has(item.name)),
    }))
    .sort((a, b) => b.items.length - a.items.length || a.label.localeCompare(b.label));
});

function toggleGroupCollapse(key: string): void {
  collapsedGroups.value = {
    ...collapsedGroups.value,
    [key]: !collapsedGroups.value[key],
  };
}

function toggleSelectGroup(items: QueueEntry[]): void {
  const names = items.map((item) => item.name);
  const allSelected = names.length > 0 && names.every((n) => checkedGroupSet.value.has(n));
  const next = new Set(checkedGroups.value);
  if (allSelected) {
    for (const n of names) next.delete(n);
  } else {
    for (const n of names) next.add(n);
  }
  checkedGroups.value = Array.from(next);
}

function suggestedNextStep(row: RegistryRow): string {
  const st = (row.status ?? "").toLowerCase();
  if (st === "conflict") return state.lang === "zh" ? "统一冲突口径并确认唯一含义" : "Resolve conflicting meanings and pick canonical definition";
  if (st === "prefill") return state.lang === "zh" ? "复核现有依据并批量采纳" : "Review existing basis and adopt draft";
  if (st === "suggest") return state.lang === "zh" ? "核对建议注释并确认" : "Verify suggested comment and confirm";
  if (st === "none") return state.lang === "zh" ? "补充字段业务含义注释" : "Add missing business meaning comment";
  if (st === "ignored") return state.lang === "zh" ? "确认是否继续忽略" : "Confirm ignore status";
  return state.lang === "zh" ? "保持已确认口径并定期复查" : "Maintain confirmed meaning and review periodically";
}

function buildRemediationPlanMarkdown(target: QueueEntry[]): string {
  const stamp = new Date().toISOString().slice(0, 16).replace("T", " ");
  const connLabel = activeConnection.value?.name || activeConnection.value?.database || projectRoot.value || "—";
  const byBucket = new Map<string, QueueEntry[]>();
  for (const entry of target) {
    const key = entryGroupKey(entry, "table");
    const list = byBucket.get(key) ?? [];
    list.push(entry);
    byBucket.set(key, list);
  }
  const lines: string[] = [
    t("issueRemediationPlanHeading"),
    "",
    `- ${connLabel} · ${stamp} · ${target.length} ${t("issueGroups")}`,
    "",
  ];
  const sorted = Array.from(byBucket.entries()).sort((a, b) => b[1].length - a[1].length || a[0].localeCompare(b[0]));
  for (const [bucket, items] of sorted) {
    lines.push(`## \`${bucket}\` (${items.length})`, "");
    for (const entry of items.slice(0, 40)) {
      const row = entry.row;
      const caliber = row.caliber ? ` — ${row.caliber}` : "";
      lines.push(
        `- [ ] **[${statusLabel(row.status ?? "none")}]** \`${entry.name}\` (${row.table_count ?? 0} ${t("ledgerTables")} / ${row.field_count ?? 0} ${t("ledgerFields")})${caliber}`,
        `  - ${t("issueRemediationNextStep")}: ${suggestedNextStep(row)}`,
      );
    }
    if (items.length > 40) {
      lines.push(t("issueDigestMore", items.length - 40));
    }
    lines.push("");
  }
  return lines.join("\n").trim();
}

async function copyRemediationPlan(): Promise<void> {
  const target = checkedGroups.value.length
    ? queueEntries.value.filter((entry) => checkedGroupSet.value.has(entry.name))
    : queueEntries.value;
  if (!target.length) return;
  if (!(await tryCopyText(buildRemediationPlanMarkdown(target)))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("issueRemediationPlanCopied", target.length));
}

const selectedEntry = computed(() =>
  queueEntries.value.find((entry) => entry.row.name === selected.value?.name) ?? null,
);

const selectedEntryIndex = computed(() =>
  queueEntries.value.findIndex((entry) => entry.row.name === selected.value?.name),
);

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

async function loadPage(reset: boolean, preferIndex = -1): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const seq = ++loadSeq;
  loading.value = true;
  try {
    await ensureRegistry(root);
    const offset = reset ? 0 : rawLoaded.value;
    const page = await registryPage({
      project_root: root,
      view: "groups",
      q: search.value.trim(),
      facet: queue.value,
      offset,
      limit: PAGE,
      lang: state.lang,
    });
    if (seq !== loadSeq) return;
    const incoming = page.rows ?? [];
    rawLoaded.value = reset ? incoming.length : rawLoaded.value + incoming.length;
    matched.value = page.matched;
    const kept =
      queue.value === "prefill"
        ? incoming.filter((row) => (row.status ?? "").toLowerCase() === "prefill")
        : incoming;
    rows.value = reset ? kept : rows.value.concat(kept);
    if (reset) selected.value = null;
    if (!selected.value && rows.value.length) {
      const index = preferIndex >= 0 ? Math.min(preferIndex, rows.value.length - 1) : 0;
      void select(rows.value[index]);
    }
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
  memberLimit.value = MEMBER_PAGE;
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

const shownMembers = computed(() => visibleMembers.value.slice(0, memberLimit.value));

const restMembers = computed(() => Math.max(0, visibleMembers.value.length - memberLimit.value));

function showRestMembers(): void {
  memberLimit.value += MEMBER_PAGE;
}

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
  const split = document.querySelector(".issues-page .triage-split") as HTMLElement | null;
  const basis = split && split.clientWidth > 0 ? split.clientWidth - 320 : window.innerWidth - 360;
  return Math.max(TRIAGE_MIN, Math.min(TRIAGE_MAX_LIMIT, Math.round(basis)));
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

const manualStampText = computed(() => {
  const raw = manualStamp.value.trim();
  if (!raw) return "";
  return raw
    .split("·")
    .map((part) => formatStamp(part.trim(), state.lang))
    .filter(Boolean)
    .join(" · ");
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

const confirmReason = computed(() => {
  if (!selected.value || isConfirmedGroup.value || isIgnoredGroup.value) return "";
  return chosenMeaning.value ? "" : t("confirmNeedChoice");
});

function isPresetDisabled(_index: number): boolean {
  return isConfirmedGroup.value;
}

function isCustomDisabled(): boolean {
  return isConfirmedGroup.value;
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
const syncExcludedTables = ref<Set<string>>(new Set());
const selectedSyncCount = computed(
  () => groupTables.value.filter((table) => !syncExcludedTables.value.has(table)).length,
);

function isTableSyncChecked(table: string): boolean {
  return !syncExcludedTables.value.has(table);
}

function toggleTableSync(table: string): void {
  const next = new Set(syncExcludedTables.value);
  if (next.has(table)) next.delete(table);
  else next.add(table);
  syncExcludedTables.value = next;
}

watch(
  () => selected.value?.name,
  () => {
    syncExcludedTables.value = new Set();
  },
);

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
  try {
    localStorage.setItem("dbcanon.v3.actor", actor.value.trim());
  } catch {
    return;
  }
}

function undoToast(name: string, fields: number): void {
  showToast(t("confirmDoneToast", name, fields), {
    tone: "success",
    action: {
      label: t("undo"),
      onClick: () => {
        void undo();
      },
    },
  });
}

const confirmBusy = ref(false);

async function applyDecision(): Promise<void> {
  const root = projectRoot.value;
  const row = selected.value;
  const text = chosenMeaning.value;
  if (!root || !row || isConfirmedGroup.value || confirmBusy.value) return;
  if (!text) {
    toast(t("confirmNeedChoice"));
    return;
  }
  const index = selectedEntryIndex.value;
  const fields = members.value.length;
  const name = row.name ?? "";
  rememberActor();
  confirmBusy.value = true;
  try {
    summary.value = await confirmGroup(root, name, text, actor.value.trim());
    undoTarget.value = true;
    if (undoTimer.value !== null) window.clearTimeout(undoTimer.value);
    undoTimer.value = window.setTimeout(() => {
      undoTarget.value = false;
    }, 10000);
    selected.value = null;
    await loadSummary();
    await loadPage(true, index);
    void loadOverview();
    undoToast(name, fields);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    confirmBusy.value = false;
  }
}

const batchCancelRequested = ref(false);

function openBatch(): void {
  batchError.value = "";
  batchDone.value = 0;
  batchTotal.value = batchGroups.value;
  batchCancelRequested.value = false;
  batchOpen.value = true;
}

function requestBatchCancel(): void {
  if (batchRunning.value) {
    batchCancelRequested.value = true;
  }
}

async function runBatch(): Promise<void> {
  const root = projectRoot.value;
  if (!root || batchRunning.value) return;
  const target = batchTarget.value;
  rememberActor();
  batchRunning.value = true;
  batchCancelRequested.value = false;
  batchError.value = "";
  batchTotal.value = facetCount(target);
  batchDone.value = 0;
  let fields = 0;
  try {
    for (let round = 0; round < 200; round += 1) {
      if (batchCancelRequested.value) break;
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
    batchError.value = String(reason);
    await loadSummary();
    await loadPage(true);
    void loadOverview();
  } finally {
    batchRunning.value = false;
    batchCancelRequested.value = false;
  }
}

async function revertBatch(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    summary.value = await undoBatch(root);
    batchUndoable.value = false;
    batchError.value = "";
    batchOpen.value = false;
    selected.value = null;
    await loadSummary();
    await loadPage(true);
    void loadOverview();
    toast(t("undoDone"));
  } catch (reason) {
    error.value = String(reason);
  }
}

async function undo(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    const result = await registryUndo(root);
    if (result.ok) {
      if (result.summary) summary.value = result.summary;
      undoTarget.value = false;
      selected.value = null;
      await loadSummary();
      await loadPage(true);
      void loadOverview();
      toast(t("undoDone"));
    } else {
      error.value = result.reason ?? "";
      toast(t("undoFailed", result.reason ?? ""));
    }
  } catch (reason) {
    error.value = String(reason);
    toast(t("undoFailed", String(reason)));
  }
}

async function refreshAfterIgnore(): Promise<void> {
  await loadSummary();
  selected.value = null;
  await loadPage(true);
  void loadOverview();
  if (clustersMode.value && queue.value === "none") void loadClusters();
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

const checkedGroups = ref<string[]>([]);
const batchSelectMode = ref(false);
const lastCheckedIndex = ref<number | null>(null);

const checkedGroupSet = computed(() => new Set(checkedGroups.value));

function clearCheckedGroups(): void {
  checkedGroups.value = [];
  lastCheckedIndex.value = null;
}

function toggleBatchSelectMode(): void {
  batchSelectMode.value = !batchSelectMode.value;
  if (!batchSelectMode.value) clearCheckedGroups();
}

function toggleGroupCheck(name: string, index: number, event: MouseEvent): void {
  const next = new Set(checkedGroups.value);
  if (event.shiftKey && lastCheckedIndex.value !== null) {
    const lo = Math.min(lastCheckedIndex.value, index);
    const hi = Math.max(lastCheckedIndex.value, index);
    for (let i = lo; i <= hi; i += 1) {
      const item = queueEntries.value[i];
      if (item) next.add(item.name);
    }
  } else if (next.has(name)) {
    next.delete(name);
  } else {
    next.add(name);
  }
  checkedGroups.value = Array.from(next);
  lastCheckedIndex.value = index;
}

const batchConfirmBusy = ref(false);

function clearRecommendedMeaning(row: RegistryRow): string {
  const forms = row.meaning_forms ?? [];
  if (forms.length === 1) {
    const val = forms[0]?.forms?.[0]?.trim() ?? "";
    if (val) return val;
  }
  if (forms.length > 1) return "";
  return (row.draft?.comment ?? row.recommendation ?? row.suggestion ?? "").trim();
}

const checkedConfirmableEntries = computed(() => {
  if (queue.value !== "prefill" && queue.value !== "suggest") return [];
  const selectedSet = checkedGroupSet.value;
  const result: { name: string; meaning: string }[] = [];
  for (const entry of queueEntries.value) {
    if (!selectedSet.has(entry.name)) continue;
    const meaning = clearRecommendedMeaning(entry.row);
    if (meaning) result.push({ name: entry.name, meaning });
  }
  return result;
});

async function applyBatchConfirmChecked(): Promise<void> {
  const root = projectRoot.value;
  const targets = checkedConfirmableEntries.value.slice();
  if (!root || !targets.length || batchConfirmBusy.value) return;
  const totalChecked = checkedGroups.value.length;
  rememberActor();
  batchConfirmBusy.value = true;
  let done = 0;
  try {
    for (const item of targets) {
      summary.value = await confirmGroup(root, item.name, item.meaning, actor.value.trim());
      done += 1;
    }
    clearCheckedGroups();
    selected.value = null;
    await loadSummary();
    await loadPage(true);
    void loadOverview();
    toast(t("batchConfirmSelectedDone", done, Math.max(0, totalChecked - done)));
  } catch (reason) {
    error.value = String(reason);
    await loadSummary();
    await loadPage(true);
    void loadOverview();
  } finally {
    batchConfirmBusy.value = false;
  }
}

async function applyBatchIgnoreChecked(): Promise<void> {
  const names = checkedGroups.value.slice();
  if (!names.length || ignoreBusy.value) return;
  const ignoreFlag = queue.value !== "ignored";
  await ignoreGroups({ columns: names, ignored: ignoreFlag });
  clearCheckedGroups();
  toast(t(ignoreFlag ? "batchIgnoreSelectedDone" : "batchRestoreSelectedDone", names.length));
}

watch([queue, search], () => {
  clearCheckedGroups();
});

async function ignoreSelectedGroup(ignored: boolean): Promise<void> {
  const name = selected.value?.name;
  if (!name) return;
  await ignoreGroups({ columns: [name], ignored });
  toast(t(ignored ? "ignoreGroupDone" : "ignoreGroupRestored", name));
}

async function confirmIgnoreMissing(): Promise<void> {
  const groups = facetCount("none");
  const fields = facetFieldCount("none");
  ignoreConfirmOpen.value = false;
  await ignoreGroups({ facet: "none", ignored: true });
  toast(t("ignoreMissingDone", groups, fields));
}

async function restoreAllIgnored(): Promise<void> {
  const groups = facetCount("ignored");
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

function statusKey(value: string): string {
  if (value === "conflict") return "conflict";
  if (value === "prefill") return "prefill";
  if (value === "suggest") return "suggest";
  if (value === "ignored") return "ignored";
  if (value === "confirmed") return "confirmed";
  return "none";
}

function statusLabel(value: string): string {
  const key = statusKey(value);
  if (key === "ignored") return t("statusIgnored");
  if (key === "none") return t("statusNone");
  if (key === "prefill") return t("statusPrefill");
  if (key === "suggest") return t("statusSuggest");
  if (key === "conflict") return t("statusConflict");
  return t("statusConfirmed");
}

function statusMarkClass(value: string): string {
  const key = statusKey(value);
  return key === "conflict" ? "issue" : key;
}

function statusIcon(value: string): string {
  const key = statusKey(value);
  if (key === "confirmed") return "check";
  if (key === "conflict") return "alert";
  if (key === "suggest") return "sparkles";
  return "dot";
}

function selectNextPending(): void {
  const list = queueEntries.value;
  if (!list.length) return;
  const index = selectedEntryIndex.value;
  for (let step = 1; step <= list.length; step += 1) {
    const entry = list[(index + step) % list.length];
    if ((entry.row.status ?? "none").toLowerCase() !== "confirmed") {
      void select(entry.row);
      return;
    }
  }
  toast(t("issueAllConfirmed"));
}

function toggleGuide(): void {
  facetGuideOpen.value = !facetGuideOpen.value;
  if (facetGuideOpen.value && !guideSeen.value) {
    guideSeen.value = true;
    try {
    localStorage.setItem("dbcanon.v3.guideSeen", "1");
  } catch {
    undefined;
  }
  }
}

function scrollEntryIntoView(key: string): void {
  void nextTick(() => {
    const escaped =
      typeof CSS !== "undefined" && typeof CSS.escape === "function"
        ? CSS.escape(key)
        : key.replace(/["\\]/g, "\\$&");
    const node = listEl.value?.querySelector<HTMLElement>(`[data-entry="${escaped}"]`);
    if (!node) return;
    if (typeof node.scrollIntoView === "function") node.scrollIntoView({ block: "nearest" });
  });
}

async function pageForward(): Promise<void> {
  const before = rows.value.length;
  await loadPage(false);
  const entry = queueEntries.value[before];
  if (!entry) return;
  await select(entry.row);
  scrollEntryIntoView(entry.key);
}

const KEY_GUARD_TAGS = ["INPUT", "TEXTAREA", "SELECT", "BUTTON", "A"];
const confirmKeyUsesMeta = /Mac|iPhone|iPad|iPod/i.test(navigator.platform);

function isKeyGuardedTarget(target: EventTarget | null): boolean {
  const node = target as HTMLElement | null;
  if (!node) return false;
  if (node.isContentEditable || node.closest?.("[contenteditable]")) return true;
  if (node.closest?.(".triage-item")) return false;
  return KEY_GUARD_TAGS.includes(node.tagName);
}

function skipCurrentIssue(): void {
  const list = queueEntries.value;
  if (!list.length) return;
  const index = selectedEntryIndex.value;
  const nextIndex = index + 1;
  if (nextIndex >= list.length) {
    if (rawLoaded.value < matched.value) void pageForward();
    return;
  }
  const entry = list[nextIndex];
  void select(entry.row);
  scrollEntryIntoView(entry.key);
  toast(t("issueSkippedToast"));
}

function onTriageMoreDocClick(event: MouseEvent): void {
  if (!triageMoreOpen.value) return;
  const target = event.target as Node | null;
  if (triageMoreRef.value && target && !triageMoreRef.value.contains(target)) {
    triageMoreOpen.value = false;
  }
}

function onKey(event: KeyboardEvent): void {
  if (event.key === "Escape" && triageMoreOpen.value) {
    event.preventDefault();
    triageMoreOpen.value = false;
    return;
  }
  if (event.defaultPrevented || event.isComposing) return;
  if (hasOpenModal()) return;
  if (batchOpen.value || ignoreConfirmOpen.value) return;
  if (isKeyGuardedTarget(event.target)) return;
  if (tab.value !== "open") return;
  const lower = event.key.toLowerCase();
  if (event.key === "/" && !event.ctrlKey && !event.metaKey && !event.altKey) {
    event.preventDefault();
    searchInputEl.value?.focus();
    searchInputEl.value?.select();
    return;
  }
  if (lower === "u" && !event.ctrlKey && !event.metaKey && !event.altKey) {
    if (undoTarget.value) void undo();
    return;
  }
  if (lower === "x" && !event.ctrlKey && !event.metaKey && !event.altKey && selected.value && !ignoreBusy.value) {
    if (canIgnoreSelected.value) {
      event.preventDefault();
      void ignoreSelectedGroup(true);
      return;
    }
    if (isIgnoredGroup.value) {
      event.preventDefault();
      void ignoreSelectedGroup(false);
      return;
    }
  }
  if (event.key === "Enter" && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey) {
    const focusTarget = detailEl.value?.querySelector<HTMLElement>(
      ".meaning-option:not(.locked) input:not(:disabled), .meaning-custom-input:not(:disabled), .btn-primary:not(:disabled)",
    );
    if (focusTarget) {
      event.preventDefault();
      focusTarget.focus();
      return;
    }
  }
  const list = queueEntries.value;
  if (!list.length) return;
  const index = selectedEntryIndex.value;
  if ((lower === "j" && !event.ctrlKey && !event.metaKey && !event.altKey) || event.key === "ArrowDown") {
    if (event.key === "ArrowDown") event.preventDefault();
    if (index + 1 >= list.length) {
      if (rawLoaded.value < matched.value) void pageForward();
      return;
    }
    const entry = list[index + 1];
    void select(entry.row);
    scrollEntryIntoView(entry.key);
    return;
  }
  if ((lower === "k" && !event.ctrlKey && !event.metaKey && !event.altKey) || event.key === "ArrowUp") {
    if (event.key === "ArrowUp") event.preventDefault();
    const entry = list[Math.max(0, index - 1)];
    void select(entry.row);
    scrollEntryIntoView(entry.key);
    return;
  }
  if (lower === "s" && !event.ctrlKey && !event.metaKey && !event.altKey) {
    event.preventDefault();
    skipCurrentIssue();
    return;
  }
  if (/^[1-9]$/.test(event.key) && !event.ctrlKey && !event.metaKey && !event.altKey) {
    const slot = Number(event.key) - 1;
    if (slot < meaningOptions.value.length) pickPreset(slot);
    else if (slot === meaningOptions.value.length) pickCustom();
    return;
  }
  const isEnterConfirm =
    event.key === "Enter" && (confirmKeyUsesMeta ? event.metaKey : event.ctrlKey);
  if (
    isEnterConfirm &&
    selected.value &&
    !isConfirmedGroup.value &&
    !isIgnoredGroup.value &&
    chosenMeaning.value
  ) {
    event.preventDefault();
    void applyDecision();
  }
}

watch(queue, () => {
  quickChip.value = "all";
  triageMoreOpen.value = false;
  selected.value = null;
  rawLoaded.value = 0;
  if (queue.value !== "none") clustersMode.value = false;
  void loadPage(true);
  if (clustersMode.value && queue.value === "none") void loadClusters();
});

let searchTimer: number | undefined;
watch(search, () => {
  if (searchTimer !== undefined) window.clearTimeout(searchTimer);
  searchTimer = window.setTimeout(() => {
    selected.value = null;
    rawLoaded.value = 0;
    void loadPage(true);
  }, 220);
});

watch(caseSensitive, () => {
  if (selected.value) return;
  const first = queueEntries.value[0];
  if (first) void select(first.row);
});

watch(projectRoot, () => {
  selected.value = null;
  checkedGroups.value = [];
  batchSelectMode.value = false;
  ignoreConfirmOpen.value = false;
  batchOpen.value = false;
  undoTarget.value = false;
  rawLoaded.value = 0;
  void loadSummary();
  void loadPage(true);
  void loadAiRequestCount();
});

watch(tab, () => {
  triageMoreOpen.value = false;
});

let keydownBound = false;

function bindKeydown(): void {
  if (keydownBound) return;
  window.addEventListener("keydown", onKey);
  window.addEventListener("click", onTriageMoreDocClick);
  keydownBound = true;
}

function unbindKeydown(): void {
  if (!keydownBound) return;
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("click", onTriageMoreDocClick);
  keydownBound = false;
}

onMounted(() => {
  bindKeydown();
  void loadSummary();
  void loadPage(true);
  void loadAiRequestCount();
});

onActivated(() => {
  bindKeydown();
});

onDeactivated(() => {
  unbindKeydown();
});

onBeforeUnmount(() => {
  unbindKeydown();
  if (searchTimer !== undefined) {
    window.clearTimeout(searchTimer);
    searchTimer = undefined;
  }
  if (undoTimer.value !== null) {
    window.clearTimeout(undoTimer.value);
    undoTimer.value = null;
  }
});
</script>

<template>
  <div class="canvas-container fluid-wide issues-page">
    <div class="page-title-row issues-header-row">
      <div class="page-title-main">
        <div class="issues-title-inline">
          <h1 class="page-h1">{{ t("issueTitle") }}</h1>
          <div class="tabs-line issues-inline-tabs" role="tablist">
            <button class="tab-line" :class="{ active: tab === 'open' }" @click="tab = 'open'">{{ t("issueTabOpen") }}</button>
            <button class="tab-line" :class="{ active: tab === 'semantic' }" @click="tab = 'semantic'">{{ t("issueTabSemantic") }}</button>
            <button class="tab-line" :class="{ active: tab === 'ai_requests' }" @click="tab = 'ai_requests'">
              <span>{{ t("issueTabAiRequests") }}</span>
              <span v-if="aiRequestsOpenCount > 0" class="tab-count-badge dc-num">{{ aiRequestsOpenCount }}</span>
            </button>
            <button class="tab-line" :class="{ active: tab === 'field_standards' }" @click="tab = 'field_standards'">{{ t("issueTabFieldStandards") }}</button>
          </div>
        </div>
        <p class="page-subtitle">{{ t("issueDesc") }}</p>
      </div>
      <div class="title-actions">
        <button
          v-if="tab === 'ai_requests'"
          type="button"
          class="btn btn-sm btn-primary"
          @click="go('ai')"
        >
          <Icon name="sparkles" :size="12" />
          <span>{{ t("issueOpenAiStudio") }}</span>
        </button>
        <button class="btn btn-sm" @click="openWaiverPanel()">
          {{ t("waiverBtn") }}
        </button>
        <button
          v-if="tab === 'open'"
          class="btn btn-sm"
          :disabled="!rows.length"
          :title="t('issueNextPending')"
          @click="selectNextPending()"
        >
          {{ t("issueNextPending") }}
        </button>
        <button v-if="batchUndoable" class="btn btn-sm" @click="revertBatch()">{{ t("batchUndo") }}</button>
        <button v-if="undoTarget" class="btn btn-sm" @click="undo()">{{ t("undoLastGroup") }}</button>
        <span v-if="undoTarget" class="section-note">{{ t("undoHint") }}</span>
      </div>
    </div>

    <div v-if="waiverOpen" class="backdrop" @click.self="waiverOpen = false">
      <div class="modal-sheet waiver-sheet" role="dialog" aria-modal="true" :aria-label="t('waiverTitle')">
        <div class="modal-head">
          <div>
            <div class="modal-title">{{ t("waiverTitle") }}</div>
            <div v-if="waiverSummary" class="section-note tabular">
              {{ t("waiverSummary", waiverSummary.active.length, waiverSummary.expiring_within_7d.length, waiverSummary.expired.length) }}
            </div>
          </div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="waiverOpen = false">
            <Icon name="close" :size="14" />
          </button>
        </div>
        <div class="modal-body waiver-body">
          <div v-if="waiverError" class="section-note">{{ waiverError }}</div>
          <div v-if="waiverSummary" class="waiver-tabs">
            <button type="button" class="btn btn-sm" :class="{ 'btn-primary': waiverTab === 'active' }" @click="waiverTab = 'active'">
              {{ t("waiverActiveTab", waiverSummary.active.length) }}
            </button>
            <button type="button" class="btn btn-sm" :class="{ 'btn-primary': waiverTab === 'expiring' }" @click="waiverTab = 'expiring'">
              {{ t("waiverExpiringTab", waiverSummary.expiring_within_7d.length) }}
            </button>
            <button type="button" class="btn btn-sm" :class="{ 'btn-primary': waiverTab === 'expired' }" @click="waiverTab = 'expired'">
              {{ t("waiverExpiredTab", waiverSummary.expired.length) }}
            </button>
          </div>
          <p v-if="!waiverVisibleList.length" class="section-note">{{ t("waiverEmpty") }}</p>
          <div v-else class="waiver-list">
            <div v-for="item in waiverVisibleList" :key="item.id" class="waiver-row">
              <strong class="mono">{{ item.rule_id }}</strong>
              <span class="mono">{{ item.target }}</span>
              <span class="section-note">{{ item.expires_at }}</span>
              <span v-if="item.approved_by" class="section-note">{{ item.approved_by }}</span>
              <button
                type="button"
                class="btn btn-sm btn-ghost"
                :disabled="waiverBusy"
                @click="removeWaiver(item.id)"
              >
                {{ t("waiverRemove") }}
              </button>
            </div>
          </div>
          <div class="waiver-form">
            <div class="waiver-form-title">{{ t("waiverAddTitle") }}</div>
            <div class="waiver-form-grid">
              <input v-model="waiverRuleId" class="input mono" type="text" list="waiver-rules" :placeholder="t('waiverRuleId')" />
              <input v-model="waiverTarget" class="input mono" type="text" list="waiver-targets" :placeholder="t('waiverTarget')" />
              <input v-model="waiverExpiresAt" class="input mono" type="date" :aria-label="t('waiverExpiresAt')" />
              <input v-model="waiverApprovedBy" class="input" type="text" :placeholder="t('waiverApprovedBy')" />
              <input v-model="waiverReason" class="input" type="text" :placeholder="t('waiverReason')" />
            </div>
            <datalist id="waiver-rules">
              <option v-for="rule in waiverRuleOptions" :key="rule" :value="rule" />
            </datalist>
            <datalist id="waiver-targets">
              <option v-for="tbl in waiverTargetOptions" :key="tbl" :value="tbl" />
            </datalist>
            <button type="button" class="btn btn-sm btn-primary" :disabled="waiverBusy" @click="submitNewWaiver()">
              {{ t("waiverSubmit") }}
            </button>
          </div>
        </div>
      </div>
    </div>

    <template v-if="tab === 'open'">
      <div class="query-toolbar triage-toolbar">
        <div class="triage-toolbar-row triage-toolbar-primary">
          <div class="triage-toolbar-group">
            <SegmentedTabs v-model="queueModel" :items="queueItems" :aria-label="t('issueTitle')" />
          </div>
          <div class="triage-toolbar-group triage-toolbar-right">
            <div v-if="triageProgress" class="triage-progress-inline" :title="t('issueProgressOpen', triageProgress.open)">
              <span class="triage-progress-stat tabular">{{ t("issueProgressLabel", triageProgress.resolved, triageProgress.total, triageProgress.pct) }}</span>
              <div class="triage-progress-track">
                <button v-if="triageProgress.confirmed" type="button" class="triage-progress-seg seg-confirmed" :style="{ width: triageProgress.confirmedPct }" :title="t('queueConfirmed')" @click="queue = 'confirmed'" />
                <button v-if="triageProgress.ignored" type="button" class="triage-progress-seg seg-ignored" :style="{ width: triageProgress.ignoredPct }" :title="t('queueIgnored')" @click="queue = 'ignored'" />
                <button v-if="triageProgress.conflict" type="button" class="triage-progress-seg seg-conflict" :style="{ width: triageProgress.conflictPct }" :title="t('queueConflict')" @click="queue = 'conflict'" />
                <button v-if="triageProgress.prefill" type="button" class="triage-progress-seg seg-prefill" :style="{ width: triageProgress.prefillPct }" :title="t('queuePrefill')" @click="queue = 'prefill'" />
                <button v-if="triageProgress.suggest" type="button" class="triage-progress-seg seg-suggest" :style="{ width: triageProgress.suggestPct }" :title="t('queueSuggest')" @click="queue = 'suggest'" />
                <button v-if="triageProgress.none" type="button" class="triage-progress-seg seg-none" :style="{ width: triageProgress.nonePct }" :title="t('queueNone')" @click="queue = 'none'" />
              </div>
            </div>
            <div class="dc-search triage-search">
              <span class="dc-search__icon"><Icon name="search" :size="13" /></span>
              <input ref="searchInputEl" v-model="search" class="input" type="text" :placeholder="t('searchShortcut')" @keydown.esc="searchInputEl?.blur()" />
            </div>
            <GovSwitch v-model="caseSensitive" :label="t('queueCaseToggle')" />
          </div>
        </div>
        <div class="triage-toolbar-row triage-toolbar-secondary">
          <div class="triage-toolbar-group">
            <button
              v-if="canBatch"
              class="btn btn-sm"
              :disabled="batchRunning"
              @click="openBatch()"
            >
              {{ t("facetBatch") }}
            </button>
            <div class="triage-quick-chips">
              <button type="button" class="triage-chip" :class="{ active: quickChip === 'all' }" @click="quickChip = 'all'">
                {{ t("issueChipAll") }} <span class="tabular">{{ quickChipCounts.all }}</span>
              </button>
              <button type="button" class="triage-chip" :class="{ active: quickChip === 'multi_table' }" @click="quickChip = 'multi_table'">
                {{ t("issueChipMultiTable") }} <span class="tabular">{{ quickChipCounts.multiTable }}</span>
              </button>
              <button type="button" class="triage-chip" :class="{ active: quickChip === 'multi_meaning' }" @click="quickChip = 'multi_meaning'">
                {{ t("issueChipMultiMeaning") }} <span class="tabular">{{ quickChipCounts.multiMeaning }}</span>
              </button>
              <button type="button" class="triage-chip" :class="{ active: quickChip === 'single_table' }" @click="quickChip = 'single_table'">
                {{ t("issueChipSingleTable") }} <span class="tabular">{{ quickChipCounts.singleTable }}</span>
              </button>
            </div>
            <div class="triage-view-toggle" role="group">
              <button type="button" class="triage-chip" :class="{ active: viewMode === 'flat' }" @click="viewMode = 'flat'">
                {{ t("issueViewFlat") }}
              </button>
              <button type="button" class="triage-chip" :class="{ active: viewMode === 'table' }" @click="viewMode = 'table'">
                {{ t("issueViewByTable") }}
              </button>
              <button type="button" class="triage-chip" :class="{ active: viewMode === 'category' }" @click="viewMode = 'category'">
                {{ t("issueViewByCategory") }}
              </button>
            </div>
          </div>
          <div class="triage-toolbar-meta">
            <span class="mono tabular triage-count">
              {{ t("issueQueue") }} {{ queueTotal }} {{ t("issueGroups") }}
            </span>
            <div ref="triageMoreRef" class="triage-more-wrap">
              <button
                type="button"
                class="btn btn-sm"
                :aria-expanded="triageMoreOpen"
                @click.stop="triageMoreOpen = !triageMoreOpen"
              >
                <span>⋯ {{ t("issueMoreActions") }}</span>
              </button>
              <div v-if="triageMoreOpen" class="row-more-menu triage-more-pop" role="menu">
                <button
                  type="button"
                  class="row-more-item"
                  role="menuitem"
                  :disabled="!queueEntries.length && !batchSelectMode"
                  @click="triageMoreOpen = false; toggleBatchSelectMode()"
                >
                  <Icon name="check" :size="12" />
                  <span>{{ batchSelectMode ? t("batchSelectModeOff") : t("batchSelectModeOn") }}</span>
                </button>
                <button
                  v-if="queue === 'none'"
                  type="button"
                  class="row-more-item"
                  role="menuitem"
                  @click="triageMoreOpen = false; toggleClusters()"
                >
                  <Icon name="layers" :size="12" />
                  <span>{{ clustersMode ? t("clusterToggleOff") : t("clusterToggle") }}</span>
                </button>
                <button
                  type="button"
                  class="row-more-item"
                  role="menuitem"
                  :disabled="!queueEntries.length"
                  @click="triageMoreOpen = false; copyRemediationPlan()"
                >
                  <Icon name="export" :size="12" />
                  <span>{{ t("issueCopyRemediationPlan") }}</span>
                </button>
                <button
                  type="button"
                  class="row-more-item"
                  role="menuitem"
                  :disabled="!queueEntries.length"
                  @click="triageMoreOpen = false; copyTriageDigest(false)"
                >
                  <Icon name="copy" :size="12" />
                  <span>{{ t("issueCopyDigest") }}</span>
                </button>
                <button
                  v-if="queue === 'none' && facetCount('none') > 0"
                  type="button"
                  class="row-more-item danger"
                  role="menuitem"
                  :disabled="ignoreBusy"
                  @click="triageMoreOpen = false; ignoreConfirmOpen = true"
                >
                  <Icon name="close" :size="12" />
                  <span>{{ t("facetIgnoreAll") }}</span>
                </button>
                <button
                  v-if="queue === 'ignored' && facetCount('ignored') > 0"
                  type="button"
                  class="row-more-item"
                  role="menuitem"
                  :disabled="ignoreBusy"
                  @click="triageMoreOpen = false; restoreAllIgnored()"
                >
                  <Icon name="check" :size="12" />
                  <span>{{ t("facetRestoreAll") }}</span>
                </button>
              </div>
            </div>
            <button
              type="button"
              class="btn btn-sm btn-quiet facet-guide-trigger"
              :aria-expanded="facetGuideOpen"
              :title="t('facetGuideExpand')"
              @click="toggleGuide()"
            >
              ? {{ facetGuideOpen ? t("facetGuideCollapse") : t("facetGuideExpand") }}
            </button>
          </div>
        </div>
      </div>

      <div v-if="facetGuideOpen" class="facet-guide">
        <div class="triage-shortcut-strip">
          <span class="triage-kbd-item"><kbd class="triage-kbd">J</kbd><kbd class="triage-kbd">K</kbd> {{ t("issueKbdNav") }}</span>
          <span class="triage-kbd-item"><kbd class="triage-kbd">Enter</kbd> {{ t("issueKbdFocus") }}</span>
          <span class="triage-kbd-item"><kbd class="triage-kbd">1-9</kbd> {{ t("issueKbdPick") }}</span>
          <span class="triage-kbd-item"><kbd class="triage-kbd">{{ confirmKeyUsesMeta ? "⌘" : "Ctrl" }}+↵</kbd> {{ t("issueKbdConfirm") }}</span>
          <span class="triage-kbd-item"><kbd class="triage-kbd">S</kbd> {{ t("issueKbdSkip") }}</span>
          <span class="triage-kbd-item"><kbd class="triage-kbd">X</kbd> {{ t("issueKbdIgnore") }}</span>
          <span class="triage-kbd-item"><kbd class="triage-kbd">/</kbd> {{ t("issueKbdSearch") }}</span>
        </div>
        <div class="facet-guide-body">
          <div class="facet-guide-item">
            <span class="status-mark issue">{{ t("queueConflict") }}</span>
            <span>{{ t("facetGuideConflict") }}</span>
          </div>
          <div class="facet-guide-item">
            <span class="status-mark confirmed">{{ t("queuePrefill") }}</span>
            <span>{{ t("facetGuidePrefill") }}</span>
          </div>
          <div class="facet-guide-item">
            <span class="status-mark pending">{{ t("queueSuggest") }}</span>
            <span>{{ t("facetGuideSuggest") }}</span>
          </div>
          <div class="facet-guide-item">
            <span class="status-mark missing">{{ t("queueNone") }}</span>
            <span>{{ t("facetGuideNone") }}</span>
          </div>
          <div class="facet-guide-item">
            <span class="status-mark ignored">{{ t("queueIgnored") }}</span>
            <span>{{ t("facetGuideIgnored") }}</span>
          </div>
          <div class="facet-guide-item">
            <span class="status-mark confirmed">{{ t("queueConfirmed") }}</span>
            <span>{{ t("facetGuideConfirmed") }}</span>
          </div>
          <p class="facet-guide-note">{{ t("facetGuidePriority") }}</p>
        </div>
      </div>

      <template v-if="queue === 'confirmed'">
        <div class="section-gap">
          <SegmentedTabs v-model="confirmedViewModel" :items="confirmedItems" mode="filter" size="sm" :aria-label="t('queueConfirmed')" />
        </div>
      </template>

      <div v-if="queue === 'confirmed' && confirmedView === 'remediation'" class="well panel-pad panel-gap">
        <div class="panel-head">
          <h2 class="section-title">{{ t("issueTabRemediation") }}</h2>
          <div class="panel-head-actions">
            <button class="btn btn-sm" :disabled="remediationBusy" @click="loadRemediation()">{{ t("remedRefresh") }}</button>
            <button class="btn btn-sm" :disabled="!remediation" @click="copyDraftSql()">{{ t("remedCopySql") }}</button>
            <button class="btn btn-sm" :disabled="remediationBusy" @click="exportRemediation()">{{ t("remedExport") }}</button>
          </div>
        </div>
        <p v-if="remediation" class="section-note section-gap">
          {{ t("remedSummary", remediation.total, remediation.supplement, remediation.resolutions, remediation.cleanup) }}
        </p>
        <p v-if="remediationBusy" class="section-note">{{ t("loading") }}</p>
        <p v-if="!remediation && !remediationBusy" class="section-note">
          <button class="btn btn-sm" @click="loadRemediation()">{{ t("remedGenerate") }}</button>
        </p>
        <div v-if="remediation && remediation.items.length" class="triage-list scroll-list section-gap">
          <div v-for="item in remediation.items" :key="item.id" class="triage-item">
            <div class="queue-item-main">
              <span class="status-mark pending">{{ kindLabel(item.kind) }}</span>
              <span class="mono queue-item-name">{{ item.table }}<span v-if="item.column">.{{ item.column }}</span></span>
            </div>
            <div class="queue-item-meta">
              <span>{{ actionLabel(item.suggestion) }}</span>
              <span v-if="item.local_text" class="mono">{{ item.local_text }}</span>
            </div>
          </div>
        </div>
        <p v-else-if="remediation" class="section-note">{{ t("remedNoItems") }}</p>
        <div v-if="remediation" class="code-well section-gap">
          <div class="code-well-head export-preview-head">
            <span class="mono export-preview-title">{{ t("remedMarkdown") }}</span>
            <span class="mono tabular export-file-size">{{ formatStamp(remediation.generated_at, state.lang) }}</span>
          </div>
          <VimViewer :text="remediation.markdown" filename="remediation.md" max-height="260px" />
        </div>
        <div v-if="remediation" class="code-well section-gap">
          <div class="code-well-head export-preview-head">
            <span class="mono export-preview-title">{{ t("remedDraftSql") }}</span>
            <span class="mono section-note">{{ t("remedTarget") }}: {{ projectRoot || "—" }}</span>
          </div>
          <VimViewer :text="remediation.sql_draft" filename="draft.sql" max-height="220px" />
        </div>
      </div>

      <div v-else-if="queue === 'confirmed' && confirmedView === 'resolved'" class="well panel-pad panel-gap">
        <div class="panel-head">
          <h2 class="section-title">{{ t("issueTabResolved") }}</h2>
          <div class="panel-head-actions">
            <button class="btn btn-sm" :disabled="resolvedBusy" @click="loadResolved()">{{ t("remedRefresh") }}</button>
          </div>
        </div>
        <p v-if="resolvedBusy" class="section-note">{{ t("loading") }}</p>
        <p v-if="resolved && !resolved.has_previous" class="section-note">{{ resolved.note }}</p>
        <p v-else-if="resolved" class="section-note section-gap">
          {{ t("remedResolvedHint", resolved.items.length) }}
        </p>
        <div v-if="resolved && resolved.items.length" class="triage-list scroll-list section-gap">
          <div v-for="item in resolved.items" :key="item.id" class="triage-item">
            <div class="queue-item-main">
              <span class="status-mark confirmed"><Icon name="check" :size="11" /><span>{{ t("statusConfirmed") }}</span></span>
              <span class="mono queue-item-name">{{ item.table }}<span v-if="item.column">.{{ item.column }}</span></span>
            </div>
            <div class="queue-item-meta">
              <span>{{ reasonLabel(item.reason) }}</span>
              <span v-if="item.verified_at" class="mono">{{ t("remedVerifiedAt", item.verified_at) }}</span>
            </div>
          </div>
        </div>
        <p v-else-if="resolved" class="section-note">{{ t("remedResolvedEmpty") }}</p>
        <p v-if="remediationError" class="section-note issue-error-text">{{ remediationError }}</p>
        <div v-if="resolved && resolved.markdown" class="code-well section-gap">
          <div class="code-well-head export-preview-head">
            <span class="mono export-preview-title">{{ t("remedMarkdown") }}</span>
          </div>
          <VimViewer :text="resolved.markdown" filename="resolved.md" max-height="260px" />
        </div>
      </div>

      <div v-else-if="clustersMode && queue === 'none'" class="cluster-panel">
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
        <p v-else-if="clustersError" class="section-note issue-error-text">{{ clustersError }}</p>
        <p v-else-if="!clusters.length" class="section-note">{{ t("clusterEmpty") }}</p>
        <div v-else class="cluster-list scroll-list">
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
        :style="{ '--triage-left-w': `${triageLeft}px` }"
      >
        <div class="triage-list" ref="listEl">
          <template v-if="viewMode === 'flat'">
            <button
              v-for="(entry, entryIndex) in queueEntries"
              :key="entry.key"
              :data-entry="entry.key"
              :data-status="entry.row.status ?? 'none'"
              class="triage-item"
              :class="{ active: selectedEntry?.key === entry.key, 'is-checked': batchSelectMode && checkedGroupSet.has(entry.name) }"
              @click="select(entry.row)"
            >
              <span class="queue-item-main">
                <input
                  v-if="batchSelectMode"
                  type="checkbox"
                  class="triage-item-check"
                  :checked="checkedGroupSet.has(entry.name)"
                  :aria-label="entry.name"
                  @click.stop="toggleGroupCheck(entry.name, entryIndex, $event)"
                />
                <span class="status-mark" :class="statusMarkClass(entry.row.status ?? 'none')">
                  <Icon :name="statusIcon(entry.row.status ?? 'none')" :size="11" />
                  <span>{{ statusLabel(entry.row.status ?? "none") }}</span>
                </span>
                <span class="mono queue-item-name">{{ entry.name }}</span>
              </span>
              <span class="queue-item-meta">
                <span class="mono">{{ entry.row.table_count ?? 0 }} {{ t("ledgerTables") }}</span>
                <span class="mono">{{ entry.row.field_count ?? 0 }} {{ t("ledgerFields") }}</span>
                <span :title="`${entry.row.comment_forms ?? 0}`">{{ t("colGroupForms", entry.row.meanings ?? 0) }}</span>
                <span v-if="entry.variants.length > 1" class="queue-item-variants">
                  <span v-for="variant in entry.variants" :key="variant" class="variant-chip mono">{{ variant }}</span>
                </span>
              </span>
            </button>
          </template>
          <template v-else>
            <div v-for="grp in groupedQueueEntries" :key="grp.key" class="triage-group-block">
              <div class="triage-group-head" role="button" tabindex="0" :aria-expanded="!collapsedGroups[grp.key]" @click="toggleGroupCollapse(grp.key)" @keydown.enter.prevent="toggleGroupCollapse(grp.key)" @keydown.space.prevent="toggleGroupCollapse(grp.key)">
                <Icon :name="collapsedGroups[grp.key] ? 'chevronRight' : 'chevronDown'" :size="12" />
                <span class="mono triage-group-title">{{ grp.label }}</span>
                <span class="badge mono tabular triage-group-count">{{ grp.items.length }}</span>
                <button
                  v-if="batchSelectMode"
                  type="button"
                  class="btn btn-sm btn-quiet triage-group-select"
                  @click.stop="toggleSelectGroup(grp.items)"
                >
                  {{ grp.allChecked ? t("issueGroupDeselect") : t("issueGroupSelect") }}
                </button>
              </div>
              <div v-if="!collapsedGroups[grp.key]" class="triage-group-body">
                <button
                  v-for="(entry, entryIndex) in grp.items"
                  :key="entry.key"
                  :data-entry="entry.key"
                  :data-status="entry.row.status ?? 'none'"
                  class="triage-item"
                  :class="{ active: selectedEntry?.key === entry.key, 'is-checked': batchSelectMode && checkedGroupSet.has(entry.name) }"
                  @click="select(entry.row)"
                >
                  <span class="queue-item-main">
                    <input
                      v-if="batchSelectMode"
                      type="checkbox"
                      class="triage-item-check"
                      :checked="checkedGroupSet.has(entry.name)"
                      :aria-label="entry.name"
                      @click.stop="toggleGroupCheck(entry.name, entryIndex, $event)"
                    />
                    <span class="status-mark" :class="statusMarkClass(entry.row.status ?? 'none')">
                      <Icon :name="statusIcon(entry.row.status ?? 'none')" :size="11" />
                      <span>{{ statusLabel(entry.row.status ?? "none") }}</span>
                    </span>
                    <span class="mono queue-item-name">{{ entry.name }}</span>
                  </span>
                  <span class="queue-item-meta">
                    <span class="mono">{{ entry.row.table_count ?? 0 }} {{ t("ledgerTables") }}</span>
                    <span class="mono">{{ entry.row.field_count ?? 0 }} {{ t("ledgerFields") }}</span>
                    <span :title="`${entry.row.comment_forms ?? 0}`">{{ t("colGroupForms", entry.row.meanings ?? 0) }}</span>
                  </span>
                </button>
              </div>
            </div>
          </template>
          <div v-if="loading && !rows.length" class="queue-skeleton">
            <span class="queue-skeleton-row"></span>
            <span class="queue-skeleton-row is-short"></span>
            <span class="queue-skeleton-row"></span>
          </div>
          <p v-else-if="loading" class="section-note queue-empty">{{ t("loading") }}</p>
          <p v-else-if="!queueEntries.length" class="queue-empty">{{ t("queueEmpty") }}</p>
          <button
            v-if="rows.length < matched"
            class="btn btn-sm queue-foot"
            @click="loadPage(false)"
          >
            {{ t("loadMore") }} · {{ t("loadedOf", rows.length, matched) }}
          </button>
          <p v-if="error" class="section-note queue-empty issue-error-text" role="alert">{{ error }}</p>
          <div v-if="batchSelectMode || checkedGroups.length" class="triage-batch-bar" role="region" :aria-label="t('batchSelectedCount', checkedGroups.length)">
            <span class="mono tabular triage-batch-count">{{ t("batchSelectedCount", checkedGroups.length) }}</span>
            <div class="triage-batch-actions">
              <button
                v-if="(queue === 'prefill' || queue === 'suggest') && checkedConfirmableEntries.length"
                type="button"
                class="btn btn-sm btn-primary"
                :disabled="batchConfirmBusy || ignoreBusy"
                @click="applyBatchConfirmChecked()"
              >
                {{ t("batchConfirmSelected", checkedConfirmableEntries.length) }}
              </button>
              <button type="button" class="btn btn-sm" :disabled="!checkedGroups.length || ignoreBusy || batchConfirmBusy" @click="copyTriageDigest(true)">
                <Icon name="copy" :size="12" />
                <span>{{ t("issueCopySelectedDigest") }}</span>
              </button>
              <button type="button" class="btn btn-sm" :class="{ 'btn-primary': checkedGroups.length > 0 && (!(queue === 'prefill' || queue === 'suggest') || !checkedConfirmableEntries.length) }" :disabled="!checkedGroups.length || ignoreBusy || batchConfirmBusy" @click="applyBatchIgnoreChecked()">
                {{ queue === "ignored" ? t("batchRestoreSelected") : t("batchIgnoreSelected") }}
              </button>
              <button v-if="checkedGroups.length" type="button" class="btn btn-sm btn-quiet" :disabled="ignoreBusy || batchConfirmBusy" @click="clearCheckedGroups()">
                {{ t("batchClearSelection") }}
              </button>
              <button type="button" class="btn btn-sm" :disabled="ignoreBusy || batchConfirmBusy" @click="batchSelectMode = false; clearCheckedGroups()">
                {{ t("batchSelectDone") }}
              </button>
            </div>
          </div>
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
          <h2 class="section-title section-gap">{{ t("evidenceTitle") }}</h2>
          <template v-if="selected">
            <div class="group-detail-head gov-decision-banner">
              <div class="gov-decision-main">
                <span class="status-mark" :class="statusMarkClass(selected.status ?? 'none')">
                  <Icon :name="statusIcon(selected.status ?? 'none')" :size="11" />
                  <span>{{ statusLabel(selected.status ?? "none") }}</span>
                </span>
                <strong class="mono gov-decision-name">{{ selected.name }}</strong>
                <span class="gov-decision-caliber">{{ selected.caliber || (isIgnoredGroup ? t("statusIgnored") : t("statusNone")) }}</span>
              </div>
              <div class="gov-decision-stats mono tabular">
                <span>{{ t("issueImpactTables", selected.table_count ?? 0) }}</span>
                <span>·</span>
                <span>{{ t("issueImpactFields", selected.field_count ?? 0) }}</span>
                <span>·</span>
                <span>{{ t("issueImpactForms", selected.meanings ?? 0) }}</span>
              </div>
            </div>
            <div v-if="selectedEntry && selectedEntry.variants.length > 1" class="group-detail-variants">
              <span class="section-note">{{ t("queueCaseVariants", selectedEntry.variants.length) }}</span>
              <button
                v-for="variant in selectedEntry.variants"
                :key="variant"
                type="button"
                class="variant-chip mono"
                @click="select(queueEntries.find((item) => item.name === variant)?.row ?? selected)"
              >
                {{ variant }}
              </button>
            </div>
            <p v-if="isIgnoredGroup" class="section-note group-ignored-note">{{ t("ignoredNote") }}</p>
            <div class="well issue-evidence">
              <div class="issue-evidence-head">
                <div>
                  <strong class="issue-evidence-title">
                    {{ t("memberEvidenceTitle", shownMembers.length, members.length) }}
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
                    class="btn btn-sm issue-evidence-load"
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
              <div v-else-if="shownMembers.length" class="table-wrap issue-evidence-wrap">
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
                    <tr v-for="member in shownMembers" :key="memberKey(member)" class="issue-member-row">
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
              <button v-if="restMembers > 0" type="button" class="btn btn-sm section-gap" @click="showRestMembers()">
                {{ t("memberShowRest", restMembers) }}
              </button>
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
            <div v-if="manualNote" class="group-manual-line">
              <span class="badge teal">{{ t("manualBadge") }}</span>
              <span v-if="manualStampText" class="section-note">{{ t("manualConfirmedAt", manualStampText) }}</span>
            </div>
            <template v-if="!isIgnoredGroup">
              <p class="section-note meaning-hint">{{ t("meaningChoiceHint") }}</p>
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
                    @click="pickPreset(index)"
                  />
                  <span class="meaning-option-main">
                    <span class="meaning-option-head">
                      <span class="meaning-option-name">{{ option.forms[0] }}</span>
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
                    @click="pickCustom()"
                  />
                  <span class="meaning-option-main">
                    <span class="meaning-option-head">
                      <span class="meaning-option-name">{{ t("customMeaning") }}</span>
                      <span v-if="isConfirmedGroup && activeChoice === 'custom'" class="badge teal">{{ t("statusConfirmed") }}</span>
                    </span>
                    <input
                      class="input meaning-custom-input"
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
            </template>
          </template>
          <p v-else class="section-note">{{ t("evidenceEmpty") }}</p>

          <div class="well ai-explain-panel">
            <div class="ai-explain-head">
              <span class="section-note">{{ t("aiExplainEmpty") }}</span>
              <button class="btn btn-sm" :disabled="explainBusy || !selected" @click="explainIssue()">
                <span>{{ explainBusy ? t("aiExplainBusy") : t("issueExplain") }}</span>
              </button>
            </div>
            <p v-if="explainView" class="ai-explain-text">{{ explainView.explanation }}</p>
            <p v-if="explainView" class="section-note ai-explain-action">
              <strong>{{ t("aiSuggestedAction") }}：</strong>{{ explainView.suggested_action }}
            </p>
            <p v-if="explainView?.confidence !== null && explainView" class="mono section-note ai-explain-meta">
              {{ t("aiConfidence", explainView.confidence) }} · {{ explainView.provider }} · {{ explainView.model }}
            </p>
            <p v-if="explainError" class="section-note ai-explain-error">{{ explainError }}</p>
          </div>

          <div v-if="selected && !isConfirmedGroup && groupTables.length" class="well sync-preview-panel">
            <div class="sync-preview-head">
              <strong>{{ t("issueSyncTablesTitle", groupTables.length) }}</strong>
              <span class="mono section-note">{{ t("issueSyncSelectedCount", selectedSyncCount, groupTables.length) }}</span>
            </div>
            <p class="section-note sync-preview-hint">{{ t("issueSyncTablesHint") }}</p>
            <div class="sync-preview-list">
              <label v-for="table in groupTables" :key="table" class="sync-preview-item mono">
                <input
                  type="checkbox"
                  :checked="isTableSyncChecked(table)"
                  @change="toggleTableSync(table)"
                />
                <span>{{ table }}</span>
              </label>
            </div>
          </div>

          <div v-if="selected && !isConfirmedGroup" class="well meaning-confirm-bar triage-sticky">
            <div class="triage-sticky-left">
              <span v-if="confirmReason" class="triage-sticky-reason">{{ confirmReason }}</span>
              <label class="triage-sticky-label" for="triage-actor">{{ t("actorLabel") }}</label>
              <input
                id="triage-actor"
                v-model="actor"
                class="input triage-sticky-actor"
                type="text"
                :placeholder="t('actorLabel')"
              />
              <span class="section-note triage-kbd-hint">{{ t("issueKeyboardHint") }}</span>
            </div>
            <div class="triage-sticky-actions group-detail-actions">
              <button
                v-if="!isIgnoredGroup"
                class="btn btn-primary"
                :disabled="!chosenMeaning || confirmBusy"
                @click="applyDecision()"
              >
                {{ t("confirmAndNext") }}
              </button>
              <button
                v-if="canIgnoreSelected"
                type="button"
                class="btn btn-sm btn-danger-quiet"
                :disabled="ignoreBusy"
                @click="ignoreSelectedGroup(true)"
              >
                {{ t("groupIgnore") }}
              </button>
              <button
                v-if="isIgnoredGroup"
                type="button"
                class="btn btn-sm"
                :disabled="ignoreBusy"
                @click="ignoreSelectedGroup(false)"
              >
                {{ t("groupRestore") }}
              </button>
            </div>
          </div>
        </div>
      </div>
    </template>

    <div v-else-if="tab === 'semantic'" class="well semantic-issue-panel panel-pad panel-gap">
      <div class="panel-head">
        <div>
          <h2 class="section-title">{{ t("issueTabSemantic") }}</h2>
          <p class="section-note">{{ t("issueSemanticHint") }}</p>
        </div>
        <div class="panel-head-actions">
          <button class="btn btn-sm" :disabled="semanticBusy" @click="loadSemantic()">{{ t("remedRefresh") }}</button>
          <button class="btn btn-sm" @click="go('semantic')">{{ t("issueSemanticRun") }}</button>
        </div>
      </div>
      <p v-if="semanticError" class="section-note issue-error-text">{{ semanticError }}</p>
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

    <AiRequestsPanel v-else-if="tab === 'ai_requests'" @counts-updated="onAiCountsUpdated" />

    <FieldStandardsPanel v-else-if="tab === 'field_standards'" />

    <div v-if="ignoreConfirmOpen" class="backdrop" @click.self="ignoreModal.closeFromOverlay()">
      <div
        ref="ignoreEl"
        class="modal-sheet ignore-sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby="ignore-confirm-title"
      >
        <div class="modal-head">
          <h2 id="ignore-confirm-title" class="modal-title">{{ t("ignoreConfirmTitle") }}</h2>
          <button class="btn btn-sm modal-close" :disabled="ignoreBusy" :aria-label="t('cancel')" @click="ignoreModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p class="batch-lead">
            {{ t("ignoreConfirmBody", facetCount("none"), facetFieldCount("none")) }}
          </p>
          <p class="section-note">{{ t("ignoreConfirmHint") }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" :disabled="ignoreBusy" @click="ignoreModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-danger" :disabled="ignoreBusy" @click="confirmIgnoreMissing()">{{ t("ignoreConfirmRun") }}</button>
        </div>
      </div>
    </div>

    <div v-if="batchOpen" class="backdrop" @click.self="batchModal.closeFromOverlay()">
      <div
        ref="batchEl"
        class="modal-sheet batch-sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby="batch-confirm-title"
      >
        <div class="modal-head">
          <h2 id="batch-confirm-title" class="modal-title">{{ t("batchConfirmTitle") }}</h2>
          <button class="btn btn-sm modal-close" :disabled="batchRunning" :aria-label="t('cancel')" @click="batchModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p class="batch-lead">
            {{ t("batchConfirmBody", batchGroups, batchFields) }}
          </p>
          <p v-if="conflictGroups > 0" class="batch-note">
            {{ t("batchConflictNote", conflictGroups) }}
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
          <div v-if="batchError" class="batch-error" role="alert">
            <span>{{ t("batchStopped", batchDone, batchTotal, batchError) }}</span>
            <div class="batch-error-actions">
              <button class="btn btn-sm" :disabled="batchRunning" @click="runBatch()">{{ t("batchRetry") }}</button>
              <button v-if="batchUndoable" class="btn btn-sm" :disabled="batchRunning" @click="revertBatch()">
                {{ t("batchUndo") }}
              </button>
            </div>
          </div>
        </div>
        <div class="modal-foot">
          <button
            v-if="batchRunning"
            class="btn"
            :disabled="batchCancelRequested"
            @click="requestBatchCancel()"
          >
            {{ t("cancel") }}
          </button>
          <button v-else class="btn" @click="batchModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-primary" :disabled="batchRunning" @click="runBatch()">{{ t("batchRun") }}</button>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.sync-preview-panel {
  margin-top: 10px;
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.sync-preview-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: var(--dc-fs-sm);
}
.sync-preview-hint {
  margin: 0;
}
.sync-preview-list {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 10px;
  max-height: 120px;
  overflow: auto;
}
.sync-preview-item {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: var(--dc-fs-xs);
  color: var(--dc-text);
  cursor: pointer;
}
.triage-kbd-hint {
  font-size: var(--dc-fs-xs);
  white-space: normal;
  line-height: 1.3;
}
.waiver-sheet {
  max-width: 640px;
}
.waiver-body,
.waiver-list,
.waiver-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.waiver-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.waiver-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  border: 1px solid var(--dc-line-subtle);
  border-radius: 6px;
  background: var(--dc-inset);
  font-size: var(--dc-fs-xs);
}
.waiver-form-title {
  font-size: var(--dc-fs-sm);
  font-weight: 600;
}
.waiver-form-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
  gap: 6px;
}
.triage-more-wrap {
  position: relative;
}
.triage-more-pop {
  position: absolute;
  top: calc(100% + 4px);
  right: 0;
  min-width: 190px;
}
</style>
