<script setup lang="ts">
import { computed } from "vue";
import Icon from "./Icon.vue";
import {
  activeConnection,
  canGoBack,
  canGoForward,
  goBack,
  goForward,
  overview,
  projectStatus,
  runScan,
  scanProgress,
  state,
  t,
  toast,
} from "./state";

const crumb = computed(() => {
  if (state.surface === "table") return state.table;
  if (state.surface === "query") return t("navQuery");
  if (state.surface === "issues") return t("navIssues");
  if (state.surface === "semantic") return t("navSemantic");
  if (state.surface === "patrol") return t("navPatrol");
  return t("navOverview");
});

const SCAN_STALE_MS = 7 * 24 * 60 * 60 * 1000;

function relativeAge(ageMs: number): string {
  const minutes = Math.max(1, Math.round(ageMs / 60000));
  if (minutes < 60) return t("lastScanMinutes", minutes);
  const hours = Math.round(minutes / 60);
  if (hours < 24) return t("lastScanHours", hours);
  return t("lastScanDays", Math.round(hours / 24));
}

const scanStamp = computed(() => {
  const stamp = projectStatus.value?.scanned_at;
  if (!stamp) return null;
  const date = new Date(stamp);
  return Number.isNaN(date.getTime()) ? null : date;
});

const scanStale = computed(() => {
  const date = scanStamp.value;
  return date !== null && Date.now() - date.getTime() > SCAN_STALE_MS;
});

const scannedAt = computed(() => {
  const date = scanStamp.value;
  if (!date) return t("lastScanNone");
  const absolute = date.toLocaleString(state.lang === "zh" ? "zh-CN" : "en-US", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
  return `${absolute} · ${relativeAge(Date.now() - date.getTime())}`;
});

async function scan(): Promise<void> {
  if (!activeConnection.value) {
    toast(t("emptyTitle"));
    return;
  }
  await runScan();
}
</script>

<template>
  <header class="top-header">
    <div class="header-left">
      <button class="mobile-menu-btn" aria-label="Menu" @click="state.railOpen = !state.railOpen">
        <Icon name="menu" :size="15" />
      </button>
      <div class="history-nav" role="group">
        <button
          class="history-btn"
          :disabled="!canGoBack"
          :title="state.lang === 'zh' ? '后退' : 'Back'"
          :aria-label="state.lang === 'zh' ? '后退' : 'Back'"
          @click="goBack()"
        >
          <Icon name="arrowLeft" :size="14" />
        </button>
        <button
          class="history-btn"
          :disabled="!canGoForward"
          :title="state.lang === 'zh' ? '前进' : 'Forward'"
          :aria-label="state.lang === 'zh' ? '前进' : 'Forward'"
          @click="goForward()"
        >
          <Icon name="arrowRight" :size="14" />
        </button>
      </div>
      <div class="breadcrumb">
        <span class="mono">{{ activeConnection?.name ?? t("emptyTitle") }}</span>
        <span class="breadcrumb-sep">/</span>
        <span class="breadcrumb-current" :class="{ mono: state.surface === 'table' }">{{ crumb }}</span>
      </div>
      <span class="readonly-pill">
        <span class="nav-pill-dot"></span>
        <span>{{ t("readonly") }}</span>
      </span>
      <span
        class="scan-meta"
        :class="{ stale: scanStale }"
        :title="scanStale ? t('lastScanStaleTip') : undefined"
      >
        {{ t("lastScan") }} {{ scannedAt }}
      </span>
    </div>
    <div class="header-actions">
      <button
        class="btn"
        :disabled="state.busy !== ''"
        :title="t('scan')"
        :aria-label="t('scan')"
        @click="scan()"
      >
        <Icon name="scan" :size="14" />
        <span>{{ state.busy === "scan" ? `${t("scan")} ${scanProgress?.percent ?? 0}%` : t("scan") }}</span>
      </button>
      <button class="btn btn-primary" :title="t('export')" :aria-label="t('export')" @click="state.exportOpen = true">
        <Icon name="export" :size="14" />
        <span>{{ t("export") }}</span>
      </button>
    </div>
  </header>
  <div
    v-if="state.busy === 'scan' && scanProgress"
    class="scan-progress"
    role="progressbar"
    :aria-valuenow="scanProgress.percent"
    aria-valuemin="0"
    aria-valuemax="100"
    :aria-label="t('scanProgressLabel')"
  >
    <span class="scan-progress-phase">
      {{ t(`scanPhase_${scanProgress.phase}`) }}
      <span v-if="scanProgress.detail" class="mono scan-progress-detail">{{ scanProgress.detail }}</span>
    </span>
    <div class="scan-progress-track">
      <span class="scan-progress-fill" :style="{ width: `${scanProgress.percent}%` }"></span>
    </div>
    <span class="mono tabular scan-progress-percent">{{ scanProgress.percent }}%</span>
  </div>
</template>
