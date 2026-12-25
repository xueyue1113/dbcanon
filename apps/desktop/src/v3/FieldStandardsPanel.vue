<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import ErrorBanner from "./ErrorBanner.vue";
import Icon from "./Icon.vue";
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
import { tryCopyText } from "./clipboard";
import { openTable, projectRoot, t, toast, showToast } from "./state";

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

watch(projectRoot, () => {
  void runAudit();
});

onMounted(() => {
  void runAudit();
});
</script>

<template>
  <div class="fs-panel">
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
</style>
