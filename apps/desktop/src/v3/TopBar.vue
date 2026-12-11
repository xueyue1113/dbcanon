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
  runScan,
  state,
  t,
  toast,
} from "./state";

const crumb = computed(() => {
  if (state.surface === "table") return state.table;
  if (state.surface === "query") return t("navQuery");
  if (state.surface === "issues") return t("navIssues");
  if (state.surface === "patrol") return t("navPatrol");
  return t("navOverview");
});

const scannedAt = computed(() => {
  const stamp = activeConnection.value?.updated_at;
  if (!stamp) return "—";
  const date = new Date(stamp);
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleString(state.lang === "zh" ? "zh-CN" : "en-US", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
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
          @click="goBack()"
        >
          <Icon name="arrowLeft" :size="14" />
        </button>
        <button
          class="history-btn"
          :disabled="!canGoForward"
          :title="state.lang === 'zh' ? '前进' : 'Forward'"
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
      <span class="scan-meta">{{ t("lastScan") }} {{ scannedAt }}</span>
    </div>
    <div class="header-actions">
      <button class="btn" @click="scan()">
        <Icon name="scan" :size="14" />
        <span>{{ t("scan") }}</span>
      </button>
      <button class="btn btn-primary" @click="state.exportOpen = true">
        <Icon name="export" :size="14" />
        <span>{{ t("export") }}</span>
      </button>
    </div>
  </header>
</template>
