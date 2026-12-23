<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import ErrorBanner from "./ErrorBanner.vue";
import Icon from "./Icon.vue";
import { fieldStandardsAudit, type FieldStandardReport } from "./api/ai";
import { copyText } from "./clipboard";
import { openTable, projectRoot, t, toast } from "./state";

const report = ref<FieldStandardReport | null>(null);
const selectedRule = ref<string>("all");
const loading = ref(false);
const errorText = ref("");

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
  if (selectedRule.value === "all") return list;
  return list.filter((item) => item.rule_code === selectedRule.value);
});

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

async function runAudit(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    report.value = null;
    return;
  }
  loading.value = true;
  errorText.value = "";
  try {
    report.value = await fieldStandardsAudit({
      project_root: root,
      rule_code: null,
      limit: 500,
    });
    if (selectedRule.value !== "all" && !(selectedRule.value in (report.value?.by_rule ?? {}))) {
      selectedRule.value = "all";
    }
  } catch (reason) {
    errorText.value = String(reason);
  } finally {
    loading.value = false;
  }
}

async function copySuggestion(value: string): Promise<void> {
  try {
    await copyText(value);
    toast(t("toastCopied"));
  } catch (reason) {
    toast(String(reason));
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
  </div>
</template>
