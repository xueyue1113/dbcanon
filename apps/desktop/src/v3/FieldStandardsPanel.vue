<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import ErrorBanner from "./ErrorBanner.vue";
import GovSwitch from "./GovSwitch.vue";
import Icon from "./Icon.vue";
import SegmentedTabs, { type SegmentedTabItem } from "./SegmentedTabs.vue";
import {
  getStandardsBundle,
  initStandardsPack,
  saveCodesets,
  saveGlossary,
} from "./api/standards";
import {
  filterCodesets,
  filterRoots,
  filterTerms,
  normalizeCodesets,
  normalizeGlossaryTerms,
  normalizeWordRoots,
  serializeCodesetsPayload,
  serializeGlossaryPayload,
  splitCommaList,
  type CodesetItem,
  type GlossaryTermItem,
  type WordRootItem,
} from "./standardsHelpers";
import {
  fieldStandardsAudit,
  governanceMergeApply,
  governanceSplitApply,
  governanceSplitStatus,
  policyCheckRules,
  policyInitRules,
  type FieldStandardReport,
  type GovernanceSplitStatusView,
  type PolicyPreset,
  type PolicyRulesCheckView,
} from "./api/ai";
import { metricCompileSql } from "./api/catalog";
import { useQueryPreset } from "./queryBus";
import { tryCopyText } from "./clipboard";
import { go, loadOverview, loadProjectStatus, openTable, projectRoot, state, t, toast, showToast } from "./state";

const report = ref<FieldStandardReport | null>(null);
const selectedRule = ref<string>("all");
const findingQuery = ref("");
const loading = ref(false);
const errorText = ref("");
const policy = ref<PolicyRulesCheckView | null>(null);
const policyLoading = ref(false);
const policyInitBusy = ref<PolicyPreset | null>(null);
const splitStatus = ref<GovernanceSplitStatusView | null>(null);
const splitLoading = ref(false);
const splitBusy = ref<"split" | "merge" | null>(null);
const splitMessage = ref("");
const POLICY_PRESETS: PolicyPreset[] = ["dw", "finance", "ecommerce", "pii"];
const STANDARDS_PACKS = ["warehouse", "finance", "ecommerce", "saas"] as const;
type StandardsPack = (typeof STANDARDS_PACKS)[number];
const PACK_TO_POLICY: Record<StandardsPack, PolicyPreset> = {
  warehouse: "dw",
  finance: "finance",
  ecommerce: "ecommerce",
  saas: "pii",
};
type PanelTab = "checks" | "glossary" | "codesets" | "metrics";

interface MetricRow {
  name: string;
  display_name: string;
  formula: string;
  grain: string;
  description: string;
}

const panelTab = ref<PanelTab>("checks");
const stdMetrics = ref<MetricRow[]>([]);
const metricBusyName = ref("");

function normalizeMetrics(raw: unknown): MetricRow[] {
  const rec = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  const list = Array.isArray(rec.metrics)
    ? rec.metrics
    : Array.isArray(rec.items)
      ? rec.items
      : Array.isArray(raw)
        ? raw
        : [];
  return list
    .map((item) => {
      const m = (item && typeof item === "object" ? item : {}) as Record<string, unknown>;
      const name = String(m.name ?? m.id ?? m.code ?? "").trim();
      if (!name) return null;
      return {
        name,
        display_name: String(m.display_name ?? m.cn_name ?? m.label ?? name).trim(),
        formula: String(m.formula ?? m.expression ?? m.expr ?? "").trim(),
        grain: String(m.grain ?? m.time_grain ?? "").trim(),
        description: String(m.description ?? m.desc ?? "").trim(),
      };
    })
    .filter((item): item is MetricRow => item !== null);
}

async function handleCompileMetricSql(m: MetricRow): Promise<void> {
  const root = projectRoot.value;
  if (!root || metricBusyName.value) return;
  metricBusyName.value = m.name;
  try {
    const res = await metricCompileSql({ project_root: root, metric: m.name });
    useQueryPreset(res.sql, res.display_name || res.metric_name);
    go("query");
    showToast(
      state.lang === "en"
        ? `Compiled SQL for ${res.display_name || res.metric_name}`
        : `已生成指标「${res.display_name || res.metric_name}」的标准 SQL`,
      { tone: "success" },
    );
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  } finally {
    metricBusyName.value = "";
  }
}
const stdLoading = ref(false);
const stdError = ref("");
const stdSaving = ref(false);
const stdPackBusy = ref<StandardsPack | null>(null);
const stdRoots = ref<WordRootItem[]>([]);
const stdTerms = ref<GlossaryTermItem[]>([]);
const stdCodesets = ref<CodesetItem[]>([]);
const stdGlossaryDirty = ref(false);
const stdCodesetsDirty = ref(false);
const glossaryQuery = ref("");
const codesetQuery = ref("");
const editingRootIdx = ref<number | null>(null);
const editingTermIdx = ref<number | null>(null);
const editingCodesetIdx = ref<number | null>(null);
const SECURITY_LEVEL_OPTS = ["", "L1", "L2", "L3", "L4"] as const;
let stdSeq = 0;

const panelTabItems = computed<SegmentedTabItem[]>(() => [
  { value: "checks", label: t("fsTabChecks") },
  { value: "glossary", label: t("fsTabGlossary"), count: stdTerms.value.length + stdRoots.value.length || undefined },
  { value: "codesets", label: t("fsTabCodesets"), count: stdCodesets.value.length || undefined },
  { value: "metrics", label: state.lang === "en" ? "Metrics" : "指标", count: stdMetrics.value.length || undefined },
]);

const visibleRoots = computed(() => filterRoots(stdRoots.value, glossaryQuery.value));
const visibleTerms = computed(() => filterTerms(stdTerms.value, glossaryQuery.value));
const visibleCodesets = computed(() => filterCodesets(stdCodesets.value, codesetQuery.value));
const showUnifiedStarter = computed(
  () =>
    Boolean(projectRoot.value) &&
    !stdLoading.value &&
    !policyLoading.value &&
    !stdRoots.value.length &&
    !stdTerms.value.length &&
    !stdCodesets.value.length &&
    (!policy.value || !policy.value.found),
);

function packLabel(pack: StandardsPack): string {
  if (pack === "warehouse") return t("stdPackWarehouse");
  if (pack === "finance") return t("stdPackFinance");
  if (pack === "ecommerce") return t("stdPackEcommerce");
  return t("stdPackSaas");
}

async function loadStandardsBundle(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    stdRoots.value = [];
    stdTerms.value = [];
    stdCodesets.value = [];
    stdMetrics.value = [];
    stdGlossaryDirty.value = false;
    stdCodesetsDirty.value = false;
    return;
  }
  const seq = ++stdSeq;
  stdLoading.value = true;
  stdError.value = "";
  try {
    const bundle = await getStandardsBundle(root);
    if (seq !== stdSeq || projectRoot.value !== root) return;
    stdRoots.value = normalizeWordRoots(bundle?.glossary?.roots);
    stdTerms.value = normalizeGlossaryTerms(bundle?.glossary?.terms);
    stdCodesets.value = normalizeCodesets(bundle?.codesets?.codesets);
    stdMetrics.value = normalizeMetrics(bundle?.metrics);
    stdGlossaryDirty.value = false;
    stdCodesetsDirty.value = false;
    editingRootIdx.value = null;
    editingTermIdx.value = null;
    editingCodesetIdx.value = null;
  } catch (reason) {
    if (seq !== stdSeq || projectRoot.value !== root) return;
    stdError.value = String(reason);
  } finally {
    if (seq === stdSeq && projectRoot.value === root) stdLoading.value = false;
  }
}

async function handleInitStandardsPack(pack: StandardsPack): Promise<void> {
  const root = projectRoot.value;
  if (!root || stdPackBusy.value) return;
  stdPackBusy.value = pack;
  stdError.value = "";
  try {
    const files = await initStandardsPack(root, pack);
    toast(t("stdPackInitDone", packLabel(pack), files.length));
    await loadStandardsBundle();
    void runAudit();
    void loadOverview();
    void loadProjectStatus();
  } catch (reason) {
    const msg = String(reason);
    stdError.value = msg;
    showToast(msg, { tone: "error" });
  } finally {
    stdPackBusy.value = null;
  }
}

async function handleUnifiedStarterPack(pack: StandardsPack): Promise<void> {
  const root = projectRoot.value;
  if (!root || stdPackBusy.value || policyInitBusy.value) return;
  const preset = PACK_TO_POLICY[pack];
  stdPackBusy.value = pack;
  policyInitBusy.value = preset;
  stdError.value = "";
  try {
    const [stdFiles, policyRes] = await Promise.all([
      initStandardsPack(root, pack),
      policyInitRules({ project_root: root, preset, overwrite: false }),
    ]);
    const policyCount = (policyRes?.created_files?.length ?? 0) + (policyRes?.overwritten_files?.length ?? 0);
    toast(t("fsStarterDone", packLabel(pack), stdFiles.length + policyCount));
    await Promise.all([loadStandardsBundle(), loadPolicy(), runAudit()]);
    void loadOverview();
    void loadProjectStatus();
  } catch (reason) {
    const msg = String(reason);
    stdError.value = msg;
    showToast(msg, { tone: "error" });
  } finally {
    stdPackBusy.value = null;
    policyInitBusy.value = null;
  }
}

function addRoot(): void {
  stdRoots.value.unshift({ root: "", cn_name: "", en_name: "", forbidden_abbrs: [] });
  editingRootIdx.value = 0;
  stdGlossaryDirty.value = true;
}

function removeRoot(item: WordRootItem): void {
  const idx = stdRoots.value.indexOf(item);
  if (idx < 0) return;
  stdRoots.value.splice(idx, 1);
  editingRootIdx.value = null;
  stdGlossaryDirty.value = true;
}

function isEditingRoot(item: WordRootItem): boolean {
  return editingRootIdx.value !== null && stdRoots.value[editingRootIdx.value] === item;
}

function toggleEditRoot(item: WordRootItem): void {
  const idx = stdRoots.value.indexOf(item);
  editingRootIdx.value = editingRootIdx.value === idx ? null : idx;
}

function updateRootAbbrs(item: WordRootItem, raw: string): void {
  item.forbidden_abbrs = splitCommaList(raw);
  stdGlossaryDirty.value = true;
}

function addTerm(): void {
  stdTerms.value.unshift({
    id: "",
    cn_name: "",
    en_name: "",
    abbr: "",
    roots: [],
    definition: "",
    synonyms: [],
    forbidden_words: [],
    domain: null,
    security_level: null,
    status: "active",
  });
  editingTermIdx.value = 0;
  stdGlossaryDirty.value = true;
}

function removeTerm(item: GlossaryTermItem): void {
  const idx = stdTerms.value.indexOf(item);
  if (idx < 0) return;
  stdTerms.value.splice(idx, 1);
  editingTermIdx.value = null;
  stdGlossaryDirty.value = true;
}

function isEditingTerm(item: GlossaryTermItem): boolean {
  return editingTermIdx.value !== null && stdTerms.value[editingTermIdx.value] === item;
}

function toggleEditTerm(item: GlossaryTermItem): void {
  const idx = stdTerms.value.indexOf(item);
  editingTermIdx.value = editingTermIdx.value === idx ? null : idx;
}

function updateTermList(item: GlossaryTermItem, field: "roots" | "forbidden_words", raw: string): void {
  item[field] = splitCommaList(raw);
  stdGlossaryDirty.value = true;
}

async function handleSaveGlossary(): Promise<void> {
  const root = projectRoot.value;
  if (!root || stdSaving.value) return;
  const hasBlankRoot = stdRoots.value.some((r) => !r.root.trim());
  const hasBlankTerm = stdTerms.value.some((term) => !term.id.trim());
  if (hasBlankRoot || hasBlankTerm) {
    showToast(t("stdUnsavedWarn"), { tone: "error" });
    return;
  }
  stdSaving.value = true;
  stdError.value = "";
  try {
    const payload = serializeGlossaryPayload(stdRoots.value, stdTerms.value);
    const savedPath = await saveGlossary(root, payload);
    stdGlossaryDirty.value = false;
    editingRootIdx.value = null;
    editingTermIdx.value = null;
    toast(t("stdSavedGlossary", savedPath));
    void loadOverview();
    void loadProjectStatus();
  } catch (reason) {
    const msg = String(reason);
    stdError.value = msg;
    showToast(`${t("stdSaveFailed")}: ${msg}`, { tone: "error" });
  } finally {
    stdSaving.value = false;
  }
}

function addCodeset(): void {
  stdCodesets.value.unshift({
    id: "",
    name: "",
    domain: null,
    description: "",
    status: "active",
    values: [{ code: "0", label: "", active: true, deprecated_to: null }],
  });
  editingCodesetIdx.value = 0;
  stdCodesetsDirty.value = true;
}

function removeCodeset(item: CodesetItem): void {
  const idx = stdCodesets.value.indexOf(item);
  if (idx < 0) return;
  stdCodesets.value.splice(idx, 1);
  editingCodesetIdx.value = null;
  stdCodesetsDirty.value = true;
}

function isEditingCodeset(item: CodesetItem): boolean {
  return editingCodesetIdx.value !== null && stdCodesets.value[editingCodesetIdx.value] === item;
}

function toggleEditCodeset(item: CodesetItem): void {
  const idx = stdCodesets.value.indexOf(item);
  editingCodesetIdx.value = editingCodesetIdx.value === idx ? null : idx;
}

function addCodesetValue(item: CodesetItem): void {
  item.values.push({ code: "", label: "", active: true, deprecated_to: null });
  stdCodesetsDirty.value = true;
}

function removeCodesetValue(item: CodesetItem, vIdx: number): void {
  item.values.splice(vIdx, 1);
  stdCodesetsDirty.value = true;
}

async function handleSaveCodesets(): Promise<void> {
  const root = projectRoot.value;
  if (!root || stdSaving.value) return;
  const hasBlank = stdCodesets.value.some((cs) => !cs.id.trim());
  if (hasBlank) {
    showToast(t("stdUnsavedWarn"), { tone: "error" });
    return;
  }
  stdSaving.value = true;
  stdError.value = "";
  try {
    const payload = serializeCodesetsPayload(stdCodesets.value);
    const savedPath = await saveCodesets(root, payload);
    stdCodesetsDirty.value = false;
    editingCodesetIdx.value = null;
    toast(t("stdSavedCodesets", savedPath));
    void loadOverview();
    void loadProjectStatus();
  } catch (reason) {
    const msg = String(reason);
    stdError.value = msg;
    showToast(`${t("stdSaveFailed")}: ${msg}`, { tone: "error" });
  } finally {
    stdSaving.value = false;
  }
}

const ruleKeys = computed<{ code: string; count: number }[]>(() => {
  const byRule = report.value?.by_rule ?? {};
  return Object.entries(byRule)
    .sort((a, b) => b[1] - a[1])
    .map(([code, count]) => ({ code, count }));
});

const totalFindings = computed(() => {
  if (!report.value) return 0;
  if (typeof report.value.finding_count === "number") return report.value.finding_count;
  return Object.values(report.value.by_rule ?? {}).reduce((sum, n) => sum + n, 0);
});

const scorePct = computed(() => {
  const raw = report.value?.score_pct ?? 0;
  return Math.max(0, Math.min(100, Math.round(raw * 10) / 10));
});

const scoreTone = computed(() => {
  if (scorePct.value >= 85) return "tone-ok";
  if (scorePct.value >= 60) return "tone-warn";
  return "tone-danger";
});

const visibleFindings = computed(() => {
  const list = report.value?.findings ?? [];
  const needle = findingQuery.value.trim().toLowerCase();
  return list.filter((item) => {
    if (selectedRule.value !== "all" && item.rule_code !== selectedRule.value) return false;
    if (!needle) return true;
    return `${item.table} ${item.column} ${item.rule_code} ${item.message ?? ""}`.toLowerCase().includes(needle);
  });
});

async function copyStandardsReport(): Promise<void> {
  const list = visibleFindings.value;
  if (!list.length) return;
  const stamp = new Date().toISOString().slice(0, 16).replace("T", " ");
  const lines = [
    `# dbcanon Field Standards Report (${stamp})`,
    "",
    `- Score: ${scorePct.value}% · Findings: ${list.length}`,
    "",
    ...list.slice(0, 80).map((item) => `- **[${item.severity}]** \`${item.table}.${item.column}\` (${ruleLabel(item.rule_code)}) — ${item.message ?? ""}`),
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("fsReportCopied", list.length));
}

const topRuleBars = computed(() => {
  const list = ruleKeys.value.slice(0, 6);
  const max = Math.max(...list.map((r) => r.count), 1);
  return list.map((r) => ({
    code: r.code,
    label: ruleLabel(r.code),
    count: r.count,
    pct: `${Math.max(4, Math.round((r.count / max) * 100))}%`,
  }));
});

async function copyAiFixPrompt(): Promise<void> {
  const list = visibleFindings.value;
  if (!list.length) return;
  const lines = [
    "Please review the following dbcanon field-standard violations and propose concrete SQL/DDL or annotations.yaml fixes:",
    "",
    ...list.slice(0, 50).map((item) => {
      const sug = item.suggestion ? ` -> suggested: \`${item.suggestion}\`` : "";
      return `- [${item.severity}] \`${item.table}.${item.column}\` (${item.data_type}) · ${ruleLabel(item.rule_code)}: ${item.message ?? ""}${sug}`;
    }),
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("fsAiPromptCopied", list.length));
}

function ruleLabel(code: string): string {
  const key = `fsRule_${code}`;
  const value = t(key);
  return value === key ? code : value;
}

function severityLabel(severity: string): string {
  const key = `fsSev_${severity}`;
  const value = t(key);
  return value === key ? severity : value;
}

function policySeverityLabel(severity: string): string {
  const key = `pcSev_${severity}`;
  const value = t(key);
  return value === key ? severity : value;
}

async function loadPolicy(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    policy.value = null;
    return;
  }
  policyLoading.value = true;
  try {
    const res = await policyCheckRules({ project_root: root });
    if (res && typeof res === "object" && typeof res.found === "boolean") {
      policy.value = res;
    } else {
      policy.value = null;
    }
  } catch {
    policy.value = null;
  } finally {
    policyLoading.value = false;
  }
}

async function copyPolicyMarkdown(): Promise<void> {
  const md = policy.value?.markdown ?? "";
  if (!md) return;
  try {
    if (!(await tryCopyText(md))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    toast(t("toastCopied"));
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  }
}

async function initPolicyPreset(preset: PolicyPreset): Promise<void> {
  const root = projectRoot.value;
  if (!root || policyInitBusy.value) return;
  policyInitBusy.value = preset;
  try {
    const res = await policyInitRules({ project_root: root, preset, overwrite: false });
    const count = (res?.created_files?.length ?? 0) + (res?.overwritten_files?.length ?? 0);
    toast(t("pcInitDone", t(`pcPreset_${preset}`), count));
    await loadPolicy();
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  } finally {
    policyInitBusy.value = null;
  }
}

async function loadSplitStatus(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    splitStatus.value = null;
    return;
  }
  splitLoading.value = true;
  try {
    const res = await governanceSplitStatus({ project_root: root });
    if (res && typeof res === "object" && typeof res.split_file_count === "number") {
      splitStatus.value = res;
    } else {
      splitStatus.value = null;
    }
  } catch {
    splitStatus.value = null;
  } finally {
    splitLoading.value = false;
  }
}

async function applySplit(): Promise<void> {
  const root = projectRoot.value;
  if (!root || splitBusy.value) return;
  splitBusy.value = "split";
  splitMessage.value = "";
  try {
    const res = await governanceSplitApply({ project_root: root });
    const msg = res?.message || t("gsSplitDone", res?.written_files ?? 0, res?.tables_exported ?? 0);
    splitMessage.value = msg;
    showToast(msg, { tone: "error" });
    await loadSplitStatus();
  } catch (reason) {
    const msg = String(reason);
    splitMessage.value = msg;
    showToast(msg, { tone: "error" });
  } finally {
    splitBusy.value = null;
  }
}

async function applyMerge(): Promise<void> {
  const root = projectRoot.value;
  if (!root || splitBusy.value) return;
  splitBusy.value = "merge";
  splitMessage.value = "";
  try {
    const res = await governanceMergeApply({ project_root: root });
    const msg = res?.message || t("gsMergeDone", res?.merged_tables ?? 0, res?.source_files ?? 0);
    splitMessage.value = msg;
    showToast(msg, { tone: "error" });
    await loadSplitStatus();
  } catch (reason) {
    const msg = String(reason);
    splitMessage.value = msg;
    showToast(msg, { tone: "error" });
  } finally {
    splitBusy.value = null;
  }
}

async function runAudit(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    report.value = null;
    policy.value = null;
    splitStatus.value = null;
    return;
  }
  loading.value = true;
  errorText.value = "";
  void loadPolicy();
  void loadSplitStatus();
  try {
    const nextReport = await fieldStandardsAudit({
      project_root: root,
      rule_code: null,
      limit: 500,
    });
    if (projectRoot.value !== root) return;
    report.value = nextReport;
    if (selectedRule.value !== "all" && !(selectedRule.value in (report.value?.by_rule ?? {}))) {
      selectedRule.value = "all";
    }
  } catch (reason) {
    if (projectRoot.value !== root) return;
    report.value = null;
    errorText.value = String(reason);
  } finally {
    if (projectRoot.value === root) loading.value = false;
  }
}

async function copySuggestion(value: string): Promise<void> {
  try {
    if (!(await tryCopyText(value))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    toast(t("toastCopied"));
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  }
}

watch(panelTab, (next, prev) => {
  if (prev === "glossary" && stdGlossaryDirty.value) {
    showToast(t("stdUnsavedSwitchWarn"), { tone: "warn" });
  } else if (prev === "codesets" && stdCodesetsDirty.value) {
    showToast(t("stdUnsavedSwitchWarn"), { tone: "warn" });
  }
  if ((next === "glossary" || next === "codesets") && !stdRoots.value.length && !stdTerms.value.length && !stdCodesets.value.length && projectRoot.value) {
    void loadStandardsBundle();
  }
});

watch(projectRoot, () => {
  void runAudit();
  void loadStandardsBundle();
});

onMounted(() => {
  void runAudit();
  void loadStandardsBundle();
});
</script>

<template>
  <div class="fs-panel">
    <div class="std-tabs-bar">
      <SegmentedTabs v-model="panelTab" :items="panelTabItems" size="sm" :aria-label="t('fsTitle')" />
    </div>

    <template v-if="panelTab === 'checks'">
    <section v-if="showUnifiedStarter" class="pc-section" :aria-label="t('fsStarterTitle')">
      <div class="pc-head">
        <div>
          <div class="pc-title">{{ t("fsStarterTitle") }}</div>
          <p class="pc-hint">{{ t("fsStarterHint") }}</p>
        </div>
      </div>
      <div class="std-pack-row">
        <button
          v-for="pack in STANDARDS_PACKS"
          :key="pack"
          type="button"
          class="btn btn-sm"
          :class="{ 'btn-primary': pack === 'warehouse' }"
          :disabled="stdPackBusy !== null || policyInitBusy !== null"
          @click="handleUnifiedStarterPack(pack)"
        >
          {{ packLabel(pack) }}
        </button>
      </div>
    </section>

    <div class="fs-score-card">
      <div class="fs-score-main">
        <div class="fs-score-value dc-num" :class="scoreTone">{{ report ? `${scorePct}%` : "—" }}</div>
        <div class="fs-score-meta">
          <div class="fs-score-title">{{ t("fsScoreLabel") }}</div>
          <div class="fs-score-sub dc-num">
            <span>{{ t("fsTotalColumns") }}: {{ report?.total_columns ?? 0 }}</span>
            <span>{{ t("fsFindingCount") }}: {{ totalFindings }}</span>
          </div>
        </div>
      </div>
      <div class="fs-score-bar-wrap">
        <div class="fs-score-track">
          <div class="fs-score-fill" :class="scoreTone" :style="{ width: `${report ? scorePct : 0}%` }" />
        </div>
      </div>
      <div class="fs-score-actions">
        <button type="button" class="btn btn-sm" :disabled="loading" @click="runAudit()">
          {{ t("fsRefresh") }}
        </button>
      </div>
    </div>

    <div v-if="report && totalFindings > 0" class="fs-search-row">
      <div class="dc-search fs-search-box">
        <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
        <input v-model="findingQuery" class="input" type="text" :placeholder="t('fsSearchPlaceholder')" />
      </div>
      <div class="fs-search-actions">
        <button type="button" class="btn btn-sm" :disabled="!visibleFindings.length" @click="copyAiFixPrompt()">
          <Icon name="sparkle" :size="12" />
          <span>{{ t("fsCopyAiPrompt") }}</span>
        </button>
        <button type="button" class="btn btn-sm" :disabled="!visibleFindings.length" @click="copyStandardsReport()">
          <Icon name="copy" :size="12" />
          <span>{{ t("fsCopyReport") }}</span>
        </button>
      </div>
    </div>

    <div v-if="topRuleBars.length" class="fs-top-bars" :aria-label="t('fsTopRulesTitle')">
      <div class="fs-top-bars-title">{{ t("fsTopRulesTitle") }}</div>
      <button
        v-for="bar in topRuleBars"
        :key="bar.code"
        type="button"
        class="fs-top-bar-row"
        :class="{ active: selectedRule === bar.code }"
        @click="selectedRule = selectedRule === bar.code ? 'all' : bar.code"
      >
        <span class="fs-top-bar-label">{{ bar.label }}</span>
        <span class="fs-top-bar-track">
          <span class="fs-top-bar-fill" :style="{ width: bar.pct }" />
        </span>
        <span class="fs-top-bar-count dc-num">{{ bar.count }}</span>
      </button>
    </div>

    <div v-if="ruleKeys.length" class="fs-rule-pills" role="tablist" :aria-label="t('fsTitle')">
      <button
        type="button"
        class="ai-req-pill"
        :class="{ active: selectedRule === 'all' }"
        role="tab"
        :aria-selected="selectedRule === 'all'"
        @click="selectedRule = 'all'"
      >
        <span>{{ t("fsAllRules") }}</span>
        <span class="ai-req-pill-count dc-num">{{ totalFindings }}</span>
      </button>
      <button
        v-for="entry in ruleKeys"
        :key="entry.code"
        type="button"
        class="ai-req-pill"
        :class="{ active: selectedRule === entry.code }"
        role="tab"
        :aria-selected="selectedRule === entry.code"
        @click="selectedRule = entry.code"
      >
        <span>{{ ruleLabel(entry.code) }}</span>
        <span class="ai-req-pill-count dc-num">{{ entry.count }}</span>
      </button>
    </div>

    <ErrorBanner v-if="errorText" :summary="errorText" />

    <div v-if="!projectRoot" class="ai-req-empty">
      <p class="section-note">{{ t("fsNoProject") }}</p>
    </div>

    <div v-else-if="loading && !report" class="ai-req-empty">
      <p class="section-note">{{ t("fsLoading") }}</p>
    </div>

    <div v-else-if="!visibleFindings.length && totalFindings > 0" class="ai-req-empty">
      <Icon name="filter" :size="20" class="ai-req-empty-icon" />
      <p class="ai-req-empty-text">{{ t("aiReqEmptyFiltered") }}</p>
    </div>

    <div v-else-if="!visibleFindings.length" class="ai-req-empty">
      <Icon name="check" :size="20" class="ai-req-empty-icon" />
      <p class="ai-req-empty-text">{{ t("fsEmpty") }}</p>
    </div>

    <div v-else class="table-wrap fs-table-wrap">
      <table class="precision-table fs-table">
        <thead>
          <tr>
            <th>{{ t("fsColRule") }}</th>
            <th>{{ t("fsColField") }}</th>
            <th>{{ t("fsColType") }}</th>
            <th>{{ t("fsColMessage") }}</th>
            <th>{{ t("fsColSuggestion") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="(item, idx) in visibleFindings" :key="`${item.rule_code}-${item.table}-${item.column}-${idx}`">
            <td class="fs-cell-rule">
              <span class="fs-rule-chip">
                <span class="fs-sev-dot" :class="`sev-${item.severity}`" :title="severityLabel(item.severity)" />
                <span>{{ ruleLabel(item.rule_code) }}</span>
              </span>
            </td>
            <td class="fs-cell-field dc-mono">
              <button
                type="button"
                class="fs-table-link"
                :title="`${t('fsOpenTable')} ${item.table}`"
                @click="openTable(item.table)"
              >
                {{ item.table }}
              </button>
              <span class="fs-col-sep">.</span>
              <span>{{ item.column }}</span>
            </td>
            <td class="dc-mono fs-cell-type">{{ item.data_type }}</td>
            <td class="fs-cell-msg">{{ item.message }}</td>
            <td class="fs-cell-sug">
              <div v-if="item.suggestion" class="fs-sug-wrap">
                <code class="fs-sug-code dc-mono">{{ item.suggestion }}</code>
                <button
                  type="button"
                  class="btn btn-sm btn-quiet"
                  :title="t('fsCopySuggestion')"
                  :aria-label="`${t('fsCopySuggestion')} ${item.suggestion}`"
                  @click="copySuggestion(item.suggestion)"
                >
                  <Icon name="copy" :size="12" />
                </button>
              </div>
              <span v-else class="fs-sug-empty">—</span>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <section v-if="projectRoot" class="pc-section" :aria-label="t('pcTitle')">
      <div class="pc-head">
        <div class="pc-head-text">
          <div class="pc-title-row">
            <h3 class="pc-title">{{ t("pcTitle") }}</h3>
            <span v-if="policy?.found" class="pc-status" :class="policy.passed ? 'is-pass' : 'is-fail'">
              {{ policy.passed ? t("pcPassed") : t("pcFailed") }}
            </span>
            <span v-if="policy?.rules_dir" class="pc-dir dc-mono">{{ policy.rules_dir }}</span>
          </div>
          <p class="pc-hint">{{ t("pcHint") }}</p>
        </div>
        <div class="pc-head-actions">
          <button
            v-if="policy?.found && policy.markdown"
            type="button"
            class="btn btn-sm"
            @click="copyPolicyMarkdown()"
          >
            <Icon name="copy" :size="12" />
            <span>{{ t("pcCopyMarkdown") }}</span>
          </button>
          <button type="button" class="btn btn-sm" :disabled="policyLoading" @click="loadPolicy()">
            {{ t("pcRefresh") }}
          </button>
        </div>
      </div>

      <div class="pc-metrics" style="display:flex;flex-wrap:wrap;align-items:center;gap:6px;">
        <span class="section-note">{{ t("pcInitTitle") }}:</span>
        <button
          v-for="preset in POLICY_PRESETS"
          :key="preset"
          type="button"
          class="pill"
          :disabled="policyInitBusy !== null"
          @click="initPolicyPreset(preset)"
        >
          {{ t(`pcPreset_${preset}`) }}
        </button>
      </div>

      <div v-if="!policy || !policy.found" class="pc-empty">
        <div class="pc-empty-title">{{ t("pcEmptyTitle") }}</div>
        <p class="pc-empty-hint">{{ t("pcEmptyHint") }}</p>
      </div>

      <template v-else>
        <div class="pc-metrics dc-num">
          <span class="pc-badge is-neutral">{{ t("pcRulesCount", policy.evaluated_rules) }}</span>
          <span class="pc-badge is-error">{{ t("pcErrCount", policy.error_count) }}</span>
          <span class="pc-badge is-warning">{{ t("pcWarnCount", policy.warning_count) }}</span>
          <span class="pc-badge is-info">{{ t("pcInfoCount", policy.info_count) }}</span>
        </div>

        <div v-if="!policy.violations.length" class="pc-pass-box">
          <Icon name="check" :size="14" />
          <span>{{ t("pcNoViolations") }}</span>
        </div>

        <div v-else class="table-wrap pc-table-wrap">
          <table class="precision-table pc-table">
            <thead>
              <tr>
                <th>{{ t("pcColSeverity") }}</th>
                <th>{{ t("pcColRule") }}</th>
                <th>{{ t("pcColTarget") }}</th>
                <th>{{ t("pcColMessage") }}</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="(item, idx) in policy.violations"
                :key="`${item.rule_id}-${item.table}-${item.column ?? ''}-${idx}`"
              >
                <td class="pc-cell-sev">
                  <span class="pc-sev-badge" :class="`sev-${item.severity}`">
                    {{ policySeverityLabel(item.severity) }}
                  </span>
                </td>
                <td class="pc-cell-rule">
                  <div class="pc-rule-name">{{ item.rule_name }}</div>
                  <div class="pc-rule-id dc-mono">{{ item.rule_id }}</div>
                </td>
                <td class="pc-cell-target dc-mono">
                  <button
                    type="button"
                    class="fs-table-link"
                    :title="`${t('fsOpenTable')} ${item.table}`"
                    @click="openTable(item.table)"
                  >
                    {{ item.table }}
                  </button>
                  <template v-if="item.column">
                    <span class="fs-col-sep">.</span>
                    <span>{{ item.column }}</span>
                  </template>
                </td>
                <td class="pc-cell-msg">
                  <div class="pc-msg-text">{{ item.message }}</div>
                  <div v-if="item.suggestion" class="pc-msg-sug">{{ item.suggestion }}</div>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>
    </section>

    <section v-if="projectRoot" class="pc-section" :aria-label="t('gsTitle')">
      <div class="pc-head">
        <div class="pc-head-text">
          <div class="pc-title-row">
            <h3 class="pc-title">{{ t("gsTitle") }}</h3>
            <span v-if="splitStatus?.split_dir" class="pc-dir dc-mono">{{ splitStatus.split_dir }}</span>
          </div>
          <p class="pc-hint">{{ t("gsHint") }}</p>
        </div>
        <div class="pc-head-actions">
          <button
            type="button"
            class="btn btn-sm"
            :disabled="splitBusy !== null || splitLoading"
            @click="applySplit()"
          >
            {{ t("gsSplitBtn") }}
          </button>
          <button
            type="button"
            class="btn btn-sm"
            :disabled="splitBusy !== null || splitLoading"
            @click="applyMerge()"
          >
            {{ t("gsMergeBtn") }}
          </button>
          <button type="button" class="btn btn-sm" :disabled="splitLoading" @click="loadSplitStatus()">
            {{ t("gsRefresh") }}
          </button>
        </div>
      </div>

      <div v-if="splitStatus" class="pc-metrics dc-num">
        <span class="pc-badge is-neutral">
          {{ splitStatus.has_single_file ? t("gsSingleCount", splitStatus.single_file_tables) : t("gsNoSingleFile") }}
        </span>
        <span class="pc-badge is-info">{{ t("gsSplitCount", splitStatus.split_file_count) }}</span>
        <span class="pc-badge is-neutral">{{ t("gsSplitTables", splitStatus.split_tables) }}</span>
        <span v-if="splitStatus.conflicts.length" class="pc-badge is-error">
          {{ t("gsConflictsTitle", splitStatus.conflicts.length) }}
        </span>
      </div>

      <div v-if="splitStatus?.conflicts.length" class="well" role="alert">
        <div v-for="(conflict, idx) in splitStatus.conflicts" :key="idx" class="dc-mono section-note">
          {{ conflict }}
        </div>
      </div>

      <div v-if="splitMessage" class="section-note" role="status">{{ splitMessage }}</div>
    </section>
    </template>

    <template v-else-if="panelTab === 'glossary'">
      <ErrorBanner v-if="stdError" :summary="stdError" />
      <section class="pc-section" :aria-label="t('fsTabGlossary')">
        <div class="pc-head">
          <div class="std-toolbar-search">
            <div class="dc-search fs-search-box">
              <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
              <input v-model="glossaryQuery" class="input" type="text" :placeholder="t('stdSearchGlossaryPlaceholder')" />
            </div>
          </div>
          <div class="pc-head-actions">
            <button type="button" class="btn btn-sm" :disabled="stdLoading || !projectRoot" @click="loadStandardsBundle()">
              {{ t("stdReloadBtn") }}
            </button>
            <button type="button" class="btn btn-sm" :disabled="!projectRoot" @click="addRoot()">
              <Icon name="plus" :size="12" />
              <span>{{ t("stdAddRoot") }}</span>
            </button>
            <button type="button" class="btn btn-sm" :disabled="!projectRoot" @click="addTerm()">
              <Icon name="plus" :size="12" />
              <span>{{ t("stdAddTerm") }}</span>
            </button>
            <span v-if="stdGlossaryDirty" class="pc-badge is-warning">{{ t("stdDirtyBadge") }}</span>
            <button
              type="button"
              class="dc-btn dc-btn--sm dc-btn--primary"
              :disabled="!projectRoot || stdSaving || !stdGlossaryDirty"
              @click="handleSaveGlossary()"
            >
              {{ stdSaving ? t("stdSaving") : t("stdSaveBtn") }}
            </button>
          </div>
        </div>

        <div v-if="!projectRoot" class="ai-req-empty">
          <p class="section-note">{{ t("fsNoProject") }}</p>
        </div>
        <div v-else-if="stdLoading && !stdRoots.length && !stdTerms.length" class="ai-req-empty">
          <p class="section-note">{{ t("stdLoading") }}</p>
        </div>
        <template v-else>
          <div v-if="!stdRoots.length && !stdTerms.length" class="pc-empty">
            <div class="pc-empty-title">{{ t("stdGlossaryEmptyTitle") }}</div>
            <p class="pc-empty-hint">{{ t("stdGlossaryEmptyHint") }}</p>
            <div class="std-pack-row">
              <span class="section-note">{{ t("stdInitPackLabel") }}:</span>
              <button
                v-for="pack in STANDARDS_PACKS"
                :key="pack"
                type="button"
                class="pill"
                :disabled="stdPackBusy !== null"
                @click="handleInitStandardsPack(pack)"
              >
                {{ packLabel(pack) }}
              </button>
            </div>
          </div>

          <template v-else>
            <div class="std-pack-row">
              <span class="section-note">{{ t("stdInitPackLabel") }}:</span>
              <button
                v-for="pack in STANDARDS_PACKS"
                :key="pack"
                type="button"
                class="pill"
                :disabled="stdPackBusy !== null"
                @click="handleInitStandardsPack(pack)"
              >
                {{ packLabel(pack) }}
              </button>
            </div>

            <div class="std-subblock">
              <div class="std-subhead">
                <h3 class="pc-title">{{ t("stdRootsTitle") }}</h3>
                <span class="pc-badge is-neutral dc-num">{{ visibleRoots.length }}</span>
              </div>
              <div v-if="!visibleRoots.length" class="section-note">{{ t("stdNoRoots") }}</div>
              <div v-else class="table-wrap pc-table-wrap">
                <table class="precision-table pc-table">
                  <thead>
                    <tr>
                      <th>{{ t("stdColRoot") }}</th>
                      <th>{{ t("stdColCnName") }}</th>
                      <th>{{ t("stdColEnName") }}</th>
                      <th>{{ t("stdColForbiddenAbbrs") }}</th>
                      <th class="std-col-actions">{{ t("stdColActions") }}</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="(item, idx) in visibleRoots" :key="`root-${idx}`">
                      <template v-if="isEditingRoot(item)">
                        <td><input v-model="item.root" class="dc-input dc-input--sm dc-mono" :placeholder="t('stdRootPlaceholder')" @input="stdGlossaryDirty = true" /></td>
                        <td><input v-model="item.cn_name" class="dc-input dc-input--sm" @input="stdGlossaryDirty = true" /></td>
                        <td><input v-model="item.en_name" class="dc-input dc-input--sm" @input="stdGlossaryDirty = true" /></td>
                        <td><input :value="item.forbidden_abbrs.join(', ')" class="dc-input dc-input--sm dc-mono" :placeholder="t('stdCommaHint')" @input="updateRootAbbrs(item, ($event.target as HTMLInputElement).value)" /></td>
                        <td class="std-col-actions">
                          <button type="button" class="btn btn-sm btn-quiet" @click="toggleEditRoot(item)">{{ t("stdDone") }}</button>
                          <button type="button" class="btn btn-sm btn-quiet" @click="removeRoot(item)"><Icon name="trash" :size="12" /></button>
                        </td>
                      </template>
                      <template v-else>
                        <td class="dc-mono std-strong">{{ item.root || "—" }}</td>
                        <td>{{ item.cn_name || "—" }}</td>
                        <td class="dc-mono">{{ item.en_name || "—" }}</td>
                        <td>
                          <div class="std-chip-list">
                            <span v-for="abbr in item.forbidden_abbrs" :key="abbr" class="pc-badge is-error dc-mono">{{ abbr }}</span>
                            <span v-if="!item.forbidden_abbrs.length" class="section-note">—</span>
                          </div>
                        </td>
                        <td class="std-col-actions">
                          <button type="button" class="btn btn-sm btn-quiet" :title="t('stdEdit')" @click="toggleEditRoot(item)"><Icon name="pencil" :size="12" /></button>
                          <button type="button" class="btn btn-sm btn-quiet" :title="t('stdDelete')" @click="removeRoot(item)"><Icon name="trash" :size="12" /></button>
                        </td>
                      </template>
                    </tr>
                  </tbody>
                </table>
              </div>
            </div>

            <div class="std-subblock">
              <div class="std-subhead">
                <h3 class="pc-title">{{ t("stdTermsTitle") }}</h3>
                <span class="pc-badge is-neutral dc-num">{{ visibleTerms.length }}</span>
              </div>
              <div v-if="!visibleTerms.length" class="section-note">{{ t("stdNoTerms") }}</div>
              <div v-else class="table-wrap pc-table-wrap">
                <table class="precision-table pc-table">
                  <thead>
                    <tr>
                      <th>{{ t("stdColId") }}</th>
                      <th>{{ t("stdColCnName") }}</th>
                      <th>{{ t("stdColEnName") }}</th>
                      <th>{{ t("stdColForbiddenAbbrs") }}</th>
                      <th>{{ t("stdColLevel") }}</th>
                      <th>{{ t("stdColDomain") }}</th>
                      <th class="std-col-actions">{{ t("stdColActions") }}</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="(item, idx) in visibleTerms" :key="`term-${idx}`">
                      <template v-if="isEditingTerm(item)">
                        <td><input v-model="item.id" class="dc-input dc-input--sm dc-mono" :placeholder="t('stdTermIdPlaceholder')" @input="stdGlossaryDirty = true" /></td>
                        <td><input v-model="item.cn_name" class="dc-input dc-input--sm" @input="stdGlossaryDirty = true" /></td>
                        <td><input v-model="item.en_name" class="dc-input dc-input--sm" @input="stdGlossaryDirty = true" /></td>
                        <td><input :value="item.forbidden_words.join(', ')" class="dc-input dc-input--sm dc-mono" :placeholder="t('stdCommaHint')" @input="updateTermList(item, 'forbidden_words', ($event.target as HTMLInputElement).value)" /></td>
                        <td>
                          <select :value="item.security_level ?? ''" class="dc-input dc-input--sm" @change="item.security_level = ($event.target as HTMLSelectElement).value || null; stdGlossaryDirty = true">
                            <option v-for="lvl in SECURITY_LEVEL_OPTS" :key="lvl || 'none'" :value="lvl">{{ lvl || t("stdLevelNone") }}</option>
                          </select>
                        </td>
                        <td><input :value="item.domain ?? ''" class="dc-input dc-input--sm dc-mono" @input="item.domain = ($event.target as HTMLInputElement).value || null; stdGlossaryDirty = true" /></td>
                        <td class="std-col-actions">
                          <button type="button" class="btn btn-sm btn-quiet" @click="toggleEditTerm(item)">{{ t("stdDone") }}</button>
                          <button type="button" class="btn btn-sm btn-quiet" @click="removeTerm(item)"><Icon name="trash" :size="12" /></button>
                        </td>
                      </template>
                      <template v-else>
                        <td class="dc-mono std-strong">{{ item.id || "—" }}</td>
                        <td>
                          <div>{{ item.cn_name || "—" }}</div>
                          <div v-if="item.definition" class="pc-rule-id">{{ item.definition }}</div>
                        </td>
                        <td class="dc-mono">{{ item.en_name || "—" }}</td>
                        <td>
                          <div class="std-chip-list">
                            <span v-for="w in item.forbidden_words" :key="w" class="pc-badge is-warning dc-mono">{{ w }}</span>
                            <span v-if="!item.forbidden_words.length" class="section-note">—</span>
                          </div>
                        </td>
                        <td>
                          <span v-if="item.security_level" class="pc-badge is-info dc-mono">{{ item.security_level }}</span>
                          <span v-else class="section-note">—</span>
                        </td>
                        <td class="dc-mono">{{ item.domain || "—" }}</td>
                        <td class="std-col-actions">
                          <button type="button" class="btn btn-sm btn-quiet" :title="t('stdEdit')" @click="toggleEditTerm(item)"><Icon name="pencil" :size="12" /></button>
                          <button type="button" class="btn btn-sm btn-quiet" :title="t('stdDelete')" @click="removeTerm(item)"><Icon name="trash" :size="12" /></button>
                        </td>
                      </template>
                    </tr>
                  </tbody>
                </table>
              </div>
            </div>
          </template>
        </template>
      </section>
    </template>

    <template v-else-if="panelTab === 'codesets'">
      <ErrorBanner v-if="stdError" :summary="stdError" />
      <section class="pc-section" :aria-label="t('fsTabCodesets')">
        <div class="pc-head">
          <div class="std-toolbar-search">
            <div class="dc-search fs-search-box">
              <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
              <input v-model="codesetQuery" class="input" type="text" :placeholder="t('stdSearchCodesetPlaceholder')" />
            </div>
          </div>
          <div class="pc-head-actions">
            <button type="button" class="btn btn-sm" :disabled="stdLoading || !projectRoot" @click="loadStandardsBundle()">
              {{ t("stdReloadBtn") }}
            </button>
            <button type="button" class="btn btn-sm" :disabled="!projectRoot" @click="addCodeset()">
              <Icon name="plus" :size="12" />
              <span>{{ t("stdAddCodeset") }}</span>
            </button>
            <span v-if="stdCodesetsDirty" class="pc-badge is-warning">{{ t("stdDirtyBadge") }}</span>
            <button
              type="button"
              class="dc-btn dc-btn--sm dc-btn--primary"
              :disabled="!projectRoot || stdSaving || !stdCodesetsDirty"
              @click="handleSaveCodesets()"
            >
              {{ stdSaving ? t("stdSaving") : t("stdSaveBtn") }}
            </button>
          </div>
        </div>

        <div v-if="!projectRoot" class="ai-req-empty">
          <p class="section-note">{{ t("fsNoProject") }}</p>
        </div>
        <div v-else-if="stdLoading && !stdCodesets.length" class="ai-req-empty">
          <p class="section-note">{{ t("stdLoading") }}</p>
        </div>
        <div v-else-if="!stdCodesets.length" class="pc-empty">
          <div class="pc-empty-title">{{ t("stdCodesetsEmptyTitle") }}</div>
          <p class="pc-empty-hint">{{ t("stdCodesetsEmptyHint") }}</p>
          <div class="std-pack-row">
            <span class="section-note">{{ t("stdInitPackLabel") }}:</span>
            <button
              v-for="pack in STANDARDS_PACKS"
              :key="pack"
              type="button"
              class="pill"
              :disabled="stdPackBusy !== null"
              @click="handleInitStandardsPack(pack)"
            >
              {{ packLabel(pack) }}
            </button>
          </div>
        </div>
        <div v-else-if="!visibleCodesets.length" class="section-note">{{ t("stdNoCodesets") }}</div>
        <div v-else class="std-codeset-list">
          <article v-for="(cs, idx) in visibleCodesets" :key="`cs-${idx}`" class="std-codeset-card">
            <div class="std-codeset-head">
              <template v-if="isEditingCodeset(cs)">
                <input v-model="cs.id" class="dc-input dc-input--sm dc-mono" :placeholder="t('stdCodesetIdPlaceholder')" @input="stdCodesetsDirty = true" />
                <input v-model="cs.name" class="dc-input dc-input--sm" :placeholder="t('stdColCnName')" @input="stdCodesetsDirty = true" />
                <input :value="cs.domain ?? ''" class="dc-input dc-input--sm dc-mono" :placeholder="t('stdColDomain')" @input="cs.domain = ($event.target as HTMLInputElement).value || null; stdCodesetsDirty = true" />
                <button type="button" class="btn btn-sm" @click="addCodesetValue(cs)">
                  <Icon name="plus" :size="12" />
                  <span>{{ t("stdAddValue") }}</span>
                </button>
                <button type="button" class="btn btn-sm btn-quiet" @click="toggleEditCodeset(cs)">{{ t("stdDone") }}</button>
                <button type="button" class="btn btn-sm btn-quiet" @click="removeCodeset(cs)"><Icon name="trash" :size="12" /></button>
              </template>
              <template v-else>
                <div class="std-codeset-title">
                  <strong class="dc-mono">{{ cs.id }}</strong>
                  <span>{{ cs.name }}</span>
                  <span v-if="cs.domain" class="pc-badge is-info dc-mono">{{ cs.domain }}</span>
                </div>
                <div class="pc-head-actions">
                  <button type="button" class="btn btn-sm btn-quiet" :title="t('stdEdit')" @click="toggleEditCodeset(cs)"><Icon name="pencil" :size="12" /></button>
                  <button type="button" class="btn btn-sm btn-quiet" :title="t('stdDelete')" @click="removeCodeset(cs)"><Icon name="trash" :size="12" /></button>
                </div>
              </template>
            </div>
            <p v-if="cs.description && !isEditingCodeset(cs)" class="pc-hint">{{ cs.description }}</p>
            <div class="table-wrap pc-table-wrap">
              <table class="precision-table pc-table">
                <thead>
                  <tr>
                    <th>{{ t("stdColCode") }}</th>
                    <th>{{ t("stdColLabel") }}</th>
                    <th>{{ t("stdColActive") }}</th>
                    <th v-if="isEditingCodeset(cs)" class="std-col-actions">{{ t("stdColActions") }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="(val, vIdx) in cs.values" :key="`val-${vIdx}`">
                    <template v-if="isEditingCodeset(cs)">
                      <td><input v-model="val.code" class="dc-input dc-input--sm dc-mono" @input="stdCodesetsDirty = true" /></td>
                      <td><input v-model="val.label" class="dc-input dc-input--sm" @input="stdCodesetsDirty = true" /></td>
                      <td>
                        <GovSwitch
                          :model-value="val.active"
                          :label="val.active ? t('stdActiveYes') : t('stdActiveNo')"
                          @update:model-value="val.active = $event; stdCodesetsDirty = true"
                        />
                      </td>
                      <td class="std-col-actions">
                        <button type="button" class="btn btn-sm btn-quiet" @click="removeCodesetValue(cs, vIdx)"><Icon name="trash" :size="12" /></button>
                      </td>
                    </template>
                    <template v-else>
                      <td class="dc-mono std-strong">{{ val.code }}</td>
                      <td>{{ val.label }}</td>
                      <td>
                        <span class="pc-badge" :class="val.active ? 'is-neutral' : 'is-warning'">
                          {{ val.active ? t("stdActiveYes") : t("stdActiveNo") }}
                        </span>
                      </td>
                    </template>
                  </tr>
                </tbody>
              </table>
            </div>
          </article>
        </div>
      </section>
    </template>

    <template v-else-if="panelTab === 'metrics'">
      <section class="pc-section" :aria-label="state.lang === 'en' ? 'Metrics' : '指标'">
        <div class="pc-head">
          <div class="pc-head-text">
            <h3 class="pc-title">{{ state.lang === "en" ? "Semantic Metrics" : "语义指标定义" }}</h3>
          </div>
          <div class="pc-head-actions">
            <button type="button" class="btn btn-sm" :disabled="stdLoading || !projectRoot" @click="loadStandardsBundle()">
              {{ t("stdReloadBtn") }}
            </button>
          </div>
        </div>
        <div v-if="!projectRoot" class="ai-req-empty">
          <p class="section-note">{{ t("fsNoProject") }}</p>
        </div>
        <div v-else-if="!stdMetrics.length" class="pc-empty">
          <div class="pc-empty-title">{{ state.lang === "en" ? "No metrics defined yet" : "暂未定义指标" }}</div>
          <p class="pc-empty-hint">{{ state.lang === "en" ? "Initialize a standards pack or define metrics in standards/metrics.yaml." : "可初始化行业标准包或在 standards/metrics.yaml 中维护指标。" }}</p>
        </div>
        <div v-else class="table-wrap pc-table-wrap">
          <table class="precision-table pc-table">
            <thead>
              <tr>
                <th>{{ state.lang === "en" ? "Metric" : "指标名" }}</th>
                <th>{{ state.lang === "en" ? "Display Name" : "中文名" }}</th>
                <th>{{ state.lang === "en" ? "Formula" : "口径公式" }}</th>
                <th>{{ state.lang === "en" ? "Grain" : "粒度" }}</th>
                <th class="std-col-actions">{{ t("stdColActions") }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="m in stdMetrics" :key="m.name">
                <td class="dc-mono std-strong">{{ m.name }}</td>
                <td>{{ m.display_name || "—" }}</td>
                <td class="dc-mono">{{ m.formula || "—" }}</td>
                <td>{{ m.grain || "—" }}</td>
                <td class="std-col-actions">
                  <button
                    type="button"
                    class="btn btn-sm btn-primary"
                    :disabled="metricBusyName !== '' || !projectRoot"
                    @click="handleCompileMetricSql(m)"
                  >
                    <Icon name="play" :size="12" />
                    <span>{{ metricBusyName === m.name ? (state.lang === "en" ? "Compiling..." : "生成中...") : (state.lang === "en" ? "Compile SQL" : "生成标准 SQL") }}</span>
                  </button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </template>
  </div>
</template>

<style scoped>
.pc-section {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  margin-top: 4px;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-lg);
  background: var(--dc-surface);
}

.pc-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.pc-head-text {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.pc-title-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.pc-title {
  margin: 0;
  font-size: var(--dc-fs-14);
  font-weight: 600;
  color: var(--dc-text);
}

.pc-hint {
  margin: 0;
  font-size: var(--dc-fs-sm);
  color: var(--dc-text-3);
}

.pc-dir {
  min-width: 0;
  max-width: 100%;
  overflow-wrap: anywhere;
  font-size: var(--dc-fs-xs);
  color: var(--dc-text-3);
  padding: 1px 6px;
  border-radius: var(--dc-r-xs);
  background: var(--dc-inset);
}

.pc-head-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.pc-status {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: var(--dc-r-pill);
  font-size: var(--dc-fs-xs);
  font-weight: 600;
}

.pc-status.is-pass {
  background: var(--dc-ok-soft);
  color: var(--dc-ok-ink);
  border: 1px solid var(--dc-ok-line);
}

.pc-status.is-fail {
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
  border: 1px solid var(--dc-danger-line);
}

.pc-empty {
  padding: 12px 14px;
  border: 1px dashed var(--dc-line-strong);
  border-radius: var(--dc-r-md);
  background: var(--dc-inset);
}

.pc-empty-title {
  font-size: var(--dc-fs-sm);
  font-weight: 600;
  color: var(--dc-text-2);
}

.pc-empty-hint {
  margin: 4px 0 0;
  font-size: var(--dc-fs-sm);
  color: var(--dc-text-3);
}

.pc-metrics {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.pc-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: var(--dc-r-pill);
  font-size: var(--dc-fs-xs);
  font-weight: 600;
}

.pc-badge.is-neutral {
  background: var(--dc-inset);
  color: var(--dc-text-2);
  border: 1px solid var(--dc-line);
}

.pc-badge.is-error {
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
  border: 1px solid var(--dc-danger-line);
}

.pc-badge.is-warning {
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
  border: 1px solid var(--dc-warn-line);
}

.pc-badge.is-info {
  background: var(--dc-info-soft);
  color: var(--dc-info-ink);
  border: 1px solid var(--dc-info-line);
}

.pc-pass-box {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 10px 12px;
  border-radius: var(--dc-r-md);
  background: var(--dc-ok-soft);
  color: var(--dc-ok-ink);
  font-size: var(--dc-fs-sm);
}

.pc-sev-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 7px;
  border-radius: var(--dc-r-xs);
  font-size: var(--dc-fs-xs);
  font-weight: 600;
}

.pc-sev-badge.sev-error {
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
}

.pc-sev-badge.sev-warning {
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
}

.pc-sev-badge.sev-info {
  background: var(--dc-info-soft);
  color: var(--dc-info-ink);
}

.pc-rule-name {
  font-size: var(--dc-fs-sm);
  font-weight: 600;
  color: var(--dc-text);
}

.pc-rule-id {
  font-size: var(--dc-fs-xs);
  color: var(--dc-text-3);
}

.pc-msg-text {
  font-size: var(--dc-fs-sm);
  color: var(--dc-text);
}

.pc-msg-sug {
  margin-top: 2px;
  font-size: var(--dc-fs-xs);
  color: var(--dc-text-3);
}

.std-tabs-bar {
  margin-bottom: 10px;
}

.std-toolbar-search {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  flex: 1 1 240px;
  min-width: 0;
}

.std-pack-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.std-subblock {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.std-subhead {
  display: flex;
  align-items: center;
  gap: 8px;
}

.std-col-actions {
  width: 96px;
  text-align: right;
  white-space: nowrap;
}

.std-strong {
  font-weight: 600;
  color: var(--dc-text);
}

.std-chip-list {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.std-codeset-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.std-codeset-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 12px;
  border: 1px solid var(--dc-line);
  border-radius: 8px;
  background: var(--dc-surface);
}

.std-codeset-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.std-codeset-title {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  font-size: var(--dc-fs-sm);
  color: var(--dc-text);
}

.std-active-toggle {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: var(--dc-fs-xs);
  color: var(--dc-text-2);
}
</style>
