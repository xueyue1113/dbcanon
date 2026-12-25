<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import {
  activeConnection,
  autoScanIntervalMs,
  prefs,
  runScan,
  saveScanStatus,
  scanProgress,
  scanStatus,
  state,
  t,
  toast,
} from "./state";

const STAGES = ["connect", "catalog", "routines", "profiles", "analyze", "save"] as const;

let timer: number | null = null;
let elapsedTimer: number | null = null;
let dismissTimer: number | null = null;
let disposed = false;
let ticking = false;
let scanStartedAt = 0;
let scanStartedLastAt = "";

const elapsedSec = ref(0);
const summary = ref<{ ok: boolean; text: string } | null>(null);

const isScanning = computed(() => state.busy === "scan" && Boolean(scanProgress.value));
const currentPhase = computed(() => scanProgress.value?.phase ?? "connect");
const currentPercent = computed(() => scanProgress.value?.percent ?? 0);
const stageIndex = computed(() => {
  const idx = STAGES.indexOf(currentPhase.value as (typeof STAGES)[number]);
  return idx >= 0 ? idx : 0;
});

function clearTimer(): void {
  if (timer !== null) {
    window.clearTimeout(timer);
    timer = null;
  }
}

function stopElapsed(): void {
  if (elapsedTimer !== null) {
    window.clearInterval(elapsedTimer);
    elapsedTimer = null;
  }
}

function clearDismiss(): void {
  if (dismissTimer !== null) {
    window.clearTimeout(dismissTimer);
    dismissTimer = null;
  }
}

function dismissSummary(): void {
  clearDismiss();
  summary.value = null;
}

function nextDelay(): number {
  const last = Date.parse(scanStatus.lastScanAt || "");
  if (!Number.isFinite(last)) return autoScanIntervalMs(prefs.autoScanInterval);
  return Math.max(0, last + autoScanIntervalMs(prefs.autoScanInterval) - Date.now());
}

function schedule(delayOverride?: number): void {
  clearTimer();
  if (disposed) return;
  if (!prefs.autoScan || !activeConnection.value) {
    saveScanStatus({ nextAutoScanAt: "" });
    return;
  }
  const delay = Math.max(0, delayOverride ?? nextDelay());
  saveScanStatus({ nextAutoScanAt: new Date(Date.now() + delay).toISOString() });
  timer = window.setTimeout(() => {
    void tick();
  }, delay);
}

async function tick(): Promise<void> {
  timer = null;
  if (disposed || !prefs.autoScan || !activeConnection.value) return;
  if (state.busy) {
    schedule(30_000);
    return;
  }
  ticking = true;
  const ok = await runScan("auto");
  ticking = false;
  if (disposed) return;
  if (!ok && scanStatus.lastScanTrigger === "auto" && !scanStatus.lastScanOk) {
    toast(t("autoScanFailed", scanStatus.lastScanError));
  }
  schedule();
}

watch(
  () => state.busy === "scan",
  (active, prev) => {
    if (active) {
      clearDismiss();
      summary.value = null;
      scanStartedAt = Date.now();
      scanStartedLastAt = scanStatus.lastScanAt;
      elapsedSec.value = 0;
      stopElapsed();
      elapsedTimer = window.setInterval(() => {
        elapsedSec.value = Math.max(0, Math.floor((Date.now() - scanStartedAt) / 1000));
      }, 250);
    } else if (prev && !active) {
      const totalSec = Math.max(0, Math.round((Date.now() - scanStartedAt) / 1000));
      elapsedSec.value = totalSec;
      stopElapsed();
      if (scanStatus.lastScanAt && scanStatus.lastScanAt !== scanStartedLastAt) {
        summary.value = scanStatus.lastScanOk
          ? { ok: true, text: `${t("scanStageDoneTitle")} · ${t("scanElapsedSec", totalSec)}` }
          : { ok: false, text: `${t("scanStageFailTitle")}: ${scanStatus.lastScanError || "—"}` };
        clearDismiss();
        dismissTimer = window.setTimeout(() => {
          summary.value = null;
        }, scanStatus.lastScanOk ? 4000 : 8000);
      }
    }
  },
);

watch(
  () => [prefs.autoScan, prefs.autoScanInterval, activeConnection.value?.id],
  () => schedule(),
);

watch(
  () => scanStatus.lastScanAt,
  () => {
    if (!ticking) schedule();
  },
);

onMounted(() => schedule());

onBeforeUnmount(() => {
  disposed = true;
  clearTimer();
  stopElapsed();
  clearDismiss();
});
</script>

<template>
  <div v-if="isScanning || summary" class="autoscan-hud" role="status" aria-live="polite">
    <template v-if="isScanning && scanProgress">
      <div class="autoscan-hud-head">
        <span class="autoscan-hud-stage">
          <Icon name="scan" :size="13" />
          <span>{{ t(`scanPhase_${currentPhase}`) }}</span>
        </span>
        <span class="autoscan-hud-meta mono tabular">
          <span>{{ currentPercent }}%</span>
          <span class="autoscan-hud-sep">·</span>
          <span>{{ t("scanElapsedSec", elapsedSec) }}</span>
        </span>
      </div>
      <div class="autoscan-hud-steps" aria-hidden="true">
        <span
          v-for="(stage, idx) in STAGES"
          :key="stage"
          class="autoscan-step-pill"
          :class="{ done: idx < stageIndex, active: idx === stageIndex }"
        ></span>
      </div>
      <div v-if="scanProgress.detail" class="autoscan-hud-detail mono">{{ scanProgress.detail }}</div>
    </template>
    <div v-else-if="summary" class="autoscan-hud-summary" :class="summary.ok ? 'ok' : 'fail'">
      <Icon :name="summary.ok ? 'check' : 'alert'" :size="13" />
      <span class="autoscan-hud-summary-text">{{ summary.text }}</span>
      <button
        type="button"
        class="autoscan-hud-close"
        :aria-label="t('scanStageDismiss')"
        @click="dismissSummary()"
      >
        <Icon name="close" :size="11" />
      </button>
    </div>
  </div>
</template>
