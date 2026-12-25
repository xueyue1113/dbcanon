<script setup lang="ts">
import Icon from "../Icon.vue";
import type { ColumnQualityMetric, TableProbeSqlPlan, TableQualityProbeReport } from "../api";
import { t } from "../state";

defineProps<{
  open: boolean;
  loading: boolean;
  error: string;
  plan: TableProbeSqlPlan | null;
  copied: boolean;
  canRun: boolean;
  hasConnection: boolean;
  runLoading: boolean;
  runError: string;
  report: TableQualityProbeReport | null;
}>();

const emit = defineEmits<{
  close: [];
  run: [];
  copy: [];
}>();

function probeHealthLabel(health: ColumnQualityMetric["health"]): string {
  if (health === "critical") return t("tableProbeHealthCritical");
  if (health === "warning") return t("tableProbeHealthWarning");
  return t("tableProbeHealthHealthy");
}

function formatProbePct(ratio: number): string {
  if (!Number.isFinite(ratio)) return t("tableProbeNotAvailable");
  return `${(ratio * 100).toFixed(1)}%`;
}
</script>

<template>
  <section v-if="open" class="well probe-card" aria-live="polite">
    <div class="probe-head">
      <div class="probe-title-row">
        <strong>{{ t("tableProbeTitle") }}</strong>
        <span class="section-note">{{ t("tableProbeReadOnly") }}</span>
      </div>
      <div class="probe-actions">
        <button
          type="button"
          class="dc-btn dc-btn--sm"
          :disabled="runLoading || !canRun"
          :title="!hasConnection ? t('tableProbeRunNeedConn') : undefined"
          @click="emit('run')"
        >
          <Icon name="play" :size="12" />
          <span>{{ runLoading ? t("tableProbeRunning") : t("tableProbeRunBtn") }}</span>
        </button>
        <button
          v-if="plan?.sql"
          type="button"
          class="dc-btn dc-btn--sm dc-btn--primary"
          @click="emit('copy')"
        >
          <Icon :name="copied ? 'check' : 'copy'" :size="12" />
          <span>{{ copied ? t("tableProbeCopied") : t("tableProbeCopySql") }}</span>
        </button>
        <button type="button" class="dc-btn dc-btn--sm dc-btn--ghost" @click="emit('close')">
          {{ t("tableProbeClose") }}
        </button>
      </div>
    </div>
    <div v-if="loading" class="section-note">{{ t("tableProbeLoading") }}</div>
    <div v-else-if="error" class="probe-error" role="alert">{{ error }}</div>
    <template v-else-if="plan">
      <div class="probe-chips">
        <span class="dc-badge mono">{{ t("tableProbeDialect", plan.dialect) }}</span>
        <span class="dc-badge tabular">{{ t("tableProbeSampleLimit", plan.sample_limit) }}</span>
        <span class="dc-badge mono">
          {{ plan.freshness_column ? t("tableProbeFreshness", plan.freshness_column) : t("tableProbeFreshnessNone") }}
        </span>
        <span class="dc-badge mono">
          {{ plan.pk_columns.length ? t("tableProbePk", plan.pk_columns.join(", ")) : t("tableProbePkNone") }}
        </span>
      </div>
      <pre class="probe-sql mono">{{ plan.sql }}</pre>
    </template>
    <div v-if="runLoading" class="section-note">{{ t("tableProbeRunning") }}</div>
    <div v-else-if="runError" class="probe-error" role="alert">{{ runError }}</div>
    <div v-else-if="report" class="probe-report">
      <div class="probe-report-summary">
        <div class="probe-summary-item">
          <span class="probe-health-badge" :class="`is-${report.health}`">
            {{ probeHealthLabel(report.health) }}
          </span>
        </div>
        <div class="probe-summary-item">
          <span class="probe-summary-label">{{ t("tableProbeSampledRows") }}</span>
          <strong class="probe-summary-value tabular">{{ report.sampled_rows }}</strong>
        </div>
        <div class="probe-summary-item">
          <span class="probe-summary-label">{{ t("tableProbeLatestFreshness") }}</span>
          <strong class="probe-summary-value mono">
            {{ report.latest_freshness ?? t("tableProbeNotAvailable") }}
          </strong>
          <span v-if="report.freshness_column" class="probe-summary-sub mono">
            {{ report.freshness_column }}
          </span>
        </div>
        <div
          class="probe-summary-item"
          :class="{ 'is-danger': (report.pk_duplicate_count ?? 0) > 0 }"
        >
          <span class="probe-summary-label">{{ t("tableProbePkDuplicates") }}</span>
          <strong class="probe-summary-value tabular">
            {{ report.pk_duplicate_count ?? t("tableProbeNotAvailable") }}
          </strong>
        </div>
      </div>
      <div v-if="report.warnings.length" class="probe-warnings" role="status">
        <div class="probe-warnings-title">{{ t("tableProbeWarningsTitle") }}</div>
        <ul class="probe-warnings-list">
          <li v-for="(warn, idx) in report.warnings" :key="`pw:${idx}`">{{ warn }}</li>
        </ul>
      </div>
      <p v-if="!report.columns.length" class="section-note">{{ t("tableProbeEmptyColumns") }}</p>
      <div v-else class="probe-table-wrap">
        <table class="probe-table">
          <thead>
            <tr>
              <th>{{ t("tableProbeColName") }}</th>
              <th class="is-num">{{ t("tableProbeColNullRate") }}</th>
              <th class="is-num">{{ t("tableProbeColDistinctRatio") }}</th>
              <th>{{ t("tableProbeColHealth") }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="col in report.columns" :key="col.column">
              <td class="mono">{{ col.column }}</td>
              <td class="is-num tabular">{{ formatProbePct(col.null_rate) }}</td>
              <td class="is-num tabular">{{ formatProbePct(col.distinct_ratio) }}</td>
              <td>
                <span class="probe-health-badge is-sm" :class="`is-${col.health}`">
                  {{ probeHealthLabel(col.health) }}
                </span>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>
  </section>
</template>

<style scoped>
.probe-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.probe-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}

.probe-title-row {
  display: flex;
  align-items: baseline;
  gap: 10px;
  flex-wrap: wrap;
}

.probe-actions {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.probe-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.probe-error {
  padding: 8px 12px;
  border-radius: 8px;
  border: 1px solid var(--dc-danger-line);
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
  font-size: 12.5px;
}

.probe-sql {
  margin: 0;
  padding: 10px 12px;
  border-radius: 8px;
  border: 1px solid var(--dc-code-border);
  background: var(--dc-code-bg);
  color: var(--dc-text);
  font-size: 12px;
  line-height: 1.5;
  overflow-x: auto;
  white-space: pre;
}

.probe-report {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-top: 8px;
  border-top: 1px solid var(--dc-line-subtle);
}

.probe-report-summary {
  display: flex;
  flex-wrap: wrap;
  align-items: stretch;
  gap: 8px;
}

.probe-summary-item {
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 2px;
  min-width: 112px;
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid var(--dc-line);
  background: var(--dc-surface);
}

.probe-summary-item.is-danger {
  border-color: var(--dc-danger-line);
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
}

.probe-summary-label {
  font-size: 11.5px;
  color: var(--dc-text-3);
}

.probe-summary-item.is-danger .probe-summary-label {
  color: var(--dc-danger-ink);
}

.probe-summary-value {
  font-size: 13px;
  color: var(--dc-text);
}

.probe-summary-item.is-danger .probe-summary-value {
  color: var(--dc-danger-ink);
}

.probe-summary-sub {
  font-size: 11px;
  color: var(--dc-text-2);
}

.probe-health-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 3px 9px;
  border-radius: 999px;
  border: 1px solid var(--dc-line);
  background: var(--dc-surface);
  color: var(--dc-text-2);
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
}

.probe-health-badge.is-sm {
  padding: 2px 7px;
  font-size: 11px;
}

.probe-health-badge.is-healthy {
  border-color: var(--dc-ok-line);
  background: var(--dc-ok-soft);
  color: var(--dc-ok-ink);
}

.probe-health-badge.is-warning {
  border-color: var(--dc-warn-line);
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
}

.probe-health-badge.is-critical {
  border-color: var(--dc-danger-line);
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
}

.probe-warnings {
  padding: 8px 12px;
  border-radius: 8px;
  border: 1px solid var(--dc-warn-line);
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
  font-size: 12px;
}

.probe-warnings-title {
  font-weight: 600;
  margin-bottom: 4px;
}

.probe-warnings-list {
  margin: 0;
  padding-left: 16px;
}

.probe-table-wrap {
  overflow-x: auto;
  border: 1px solid var(--dc-line);
  border-radius: 8px;
  background: var(--dc-surface);
}

.probe-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}

.probe-table th,
.probe-table td {
  padding: 6px 10px;
  text-align: left;
  border-bottom: 1px solid var(--dc-line-subtle);
}

.probe-table th {
  font-weight: 600;
  color: var(--dc-text-2);
  background: var(--dc-surface);
}

.probe-table tbody tr:last-child td {
  border-bottom: none;
}

.probe-table .is-num {
  text-align: right;
}
</style>
