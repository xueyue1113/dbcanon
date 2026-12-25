<script setup lang="ts">
import { computed, nextTick } from "vue";
import Icon from "./Icon.vue";
import { CONNECTION_COLOR_SWATCH } from "./connUrl";
import {
  activeConnection,
  canGoBack,
  canGoForward,
  connectionMeta,
  connections,
  goBack,
  goForward,
  overview,
  projectStatus,
  resolvedTheme,
  runScan,
  scanProgress,
  setTheme,
  state,
  toggleRailCollapsed,
  t,
  toast,
} from "./state";
import { formatStamp } from "./time";

const crumb = computed(() => {
  if (state.surface === "table") return state.table;
  if (state.surface === "query") return t("navQuery");
  if (state.surface === "issues") return t("navIssues");
  if (state.surface === "semantic") return t("navSemantic");
  if (state.surface === "lineage") return t("navLineage");
  if (state.surface === "ai") return t("navAiStudio");
  if (state.surface === "patrol") return t("navPatrol");
  return t("navOverview");
});

function connDotColor(id: string): string {
  const key = connectionMeta.value[id]?.color ?? "teal";
  return CONNECTION_COLOR_SWATCH[key] ?? "var(--dc-accent)";
}

function onConnectionCrumbClick(): void {
  if (!connections.value.length) {
    state.connEditId = "";
    state.connOpen = true;
    return;
  }
  if (state.railCollapsed) {
    toggleRailCollapsed();
  }
  state.railOpen = true;
  void nextTick(() => {
    const railConn = document.querySelector<HTMLElement>(".rail .conn-btn");
    railConn?.focus();
  });
}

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

const scanTitle = computed(() => {
  const stamp = projectStatus.value?.scanned_at;
  if (!stamp) return undefined;
  if (scanStale.value) return t("lastScanStaleTip");
  return formatStamp(stamp, state.lang);
});

const scannedAt = computed(() => {
  const stamp = projectStatus.value?.scanned_at;
  const date = scanStamp.value;
  if (!stamp || !date) return "";
  return `${formatStamp(stamp, state.lang)} · ${relativeAge(Date.now() - date.getTime())}`;
});

async function scan(): Promise<void> {
  if (!activeConnection.value) {
    toast(t("emptyTitle"));
    return;
  }
  await runScan();
}

function toggleTheme(): void {
  setTheme(resolvedTheme.value === "dark" ? "light" : "dark");
}

const scanning = computed(() => state.busy === "scan");
const scanPercent = computed(() => scanProgress.value?.percent ?? 0);
</script>

<template>
  <header class="top-header">
    <div class="header-left">
      <button class="mobile-menu-btn" :aria-label="t('railToggle')" @click="state.railOpen = !state.railOpen">
        <Icon name="menu" :size="15" />
      </button>
      <button
        class="history-btn desktop-rail-toggle"
        :title="t('railCollapse')"
        :aria-label="t('railCollapse')"
        :aria-pressed="state.railCollapsed"
        @click="toggleRailCollapsed()"
      >
        <Icon name="menu" :size="14" />
      </button>
      <div class="history-nav" role="group">
        <button
          class="history-btn"
          :disabled="!canGoBack"
          :title="`${t('navBack')} (Alt+←)`"
          :aria-label="t('navBack')"
          @click="goBack()"
        >
          <Icon name="arrowLeft" :size="14" />
        </button>
        <button
          class="history-btn"
          :disabled="!canGoForward"
          :title="`${t('navForward')} (Alt+→)`"
          :aria-label="t('navForward')"
          @click="goForward()"
        >
          <Icon name="arrowRight" :size="14" />
        </button>
      </div>
      <nav class="breadcrumb topbar-crumb-pill" aria-label="Breadcrumb">
        <button
          type="button"
          class="topbar-crumb-conn mono"
          :title="activeConnection ? activeConnection.name : t('emptyTitle')"
          @click="onConnectionCrumbClick()"
        >
          <span
            v-if="activeConnection"
            class="topbar-env-dot"
            :style="{ background: connDotColor(activeConnection.id) }"
          ></span>
          <span>{{ activeConnection?.name ?? t("emptyTitle") }}</span>
        </button>
        <span class="breadcrumb-sep topbar-crumb-sep" aria-hidden="true">
          <Icon name="chevronRight" :size="11" />
        </span>
        <span class="breadcrumb-current" :class="{ mono: state.surface === 'table' }">{{ crumb }}</span>
      </nav>
      <span
        v-if="scanStamp"
        class="scan-meta scan-chip"
        :class="{ stale: scanStale, 'is-scanning': scanning }"
        :title="scanTitle"
      >
        <span class="scan-chip-dot"></span>
        <span>{{ t("lastScan") }} {{ scannedAt }}</span>
        <span v-if="scanning" class="mono scan-chip-pct">{{ scanPercent }}%</span>
      </span>
      <span v-else class="scan-meta scan-chip" :class="{ 'is-scanning': scanning }">
        <span class="scan-chip-dot"></span>
        <span>{{ t("scanUnscanned") }}</span>
        <span v-if="scanning" class="mono scan-chip-pct">{{ scanPercent }}%</span>
      </span>
    </div>

    <div class="header-actions">
      <button
        type="button"
        class="btn btn-ghost topbar-shortcuts-btn"
        :title="t('shortcutsOpen')"
        :aria-label="t('shortcutsOpen')"
        @click="state.shortcutsOpen = true"
      >
        <span class="mono">?</span>
      </button>
      <button
        class="btn btn-ghost"
        :title="resolvedTheme === 'dark' ? t('themeLight') : t('themeDark')"
        :aria-label="resolvedTheme === 'dark' ? t('themeLight') : t('themeDark')"
        @click="toggleTheme()"
      >
        <Icon :name="resolvedTheme === 'dark' ? 'sun' : 'moon'" :size="14" />
      </button>
      <button
        type="button"
        class="btn btn-ghost"
        :title="t('settings')"
        :aria-label="t('settings')"
        @click="state.settingsOpen = true"
      >
        <Icon name="settings" :size="14" />
      </button>
      <button
        class="btn topbar-scan-btn"
        :disabled="state.busy !== ''"
        :title="t('scan')"
        :aria-label="t('scan')"
        @click="scan()"
      >
        <Icon name="scan" :size="14" />
        <span>{{ state.busy === "scan" ? `${t("scan")} ${scanProgress?.percent ?? 0}%` : t("scan") }}</span>
      </button>
      <button
        class="btn"
        :disabled="!overview?.ready"
        :title="t('export')"
        :aria-label="t('export')"
        @click="state.exportOpen = true"
      >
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

<style scoped>
.topbar-crumb-pill {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  height: 28px;
  padding: 0 10px 0 4px;
  border: 1px solid var(--dc-line-subtle);
  border-radius: var(--dc-r-pill);
  background: var(--dc-inset);
  max-width: min(440px, 46vw);
  min-width: 0;
}

.topbar-crumb-conn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  max-width: 210px;
  height: 22px;
  padding: 0 8px;
  border: 0;
  border-radius: var(--dc-r-pill);
  background: transparent;
  color: var(--dc-text-2);
  font-size: var(--dc-fs-sm);
  cursor: pointer;
  transition: background var(--dc-dur-fast) var(--dc-ease), color var(--dc-dur-fast) var(--dc-ease);
}

.topbar-crumb-conn > span:last-child {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.topbar-crumb-conn:hover {
  background: var(--dc-hover);
  color: var(--dc-text);
}

.topbar-crumb-sep {
  display: inline-flex;
  align-items: center;
  color: var(--dc-text-3);
  flex-shrink: 0;
}

.topbar-env-dot {
  width: 7px;
  height: 7px;
  border-radius: var(--dc-r-pill);
  flex-shrink: 0;
}
</style>
