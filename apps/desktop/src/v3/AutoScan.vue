<script setup lang="ts">
import { onBeforeUnmount, onMounted, watch } from "vue";
import { activeConnection, autoScanIntervalMs, prefs, runScan, state } from "./state";

let timer: number | null = null;
let disposed = false;

function clearTimer(): void {
  if (timer !== null) {
    window.clearTimeout(timer);
    timer = null;
  }
}

async function tick(): Promise<void> {
  timer = null;
  if (disposed || !prefs.autoScan) return;
  if (activeConnection.value && !state.busy) {
    await runScan();
  }
  schedule();
}

function schedule(): void {
  clearTimer();
  if (disposed || !prefs.autoScan) return;
  timer = window.setTimeout(() => {
    void tick();
  }, autoScanIntervalMs(prefs.autoScanInterval));
}

watch(
  () => [prefs.autoScan, prefs.autoScanInterval, activeConnection.value?.id],
  () => schedule(),
);

onMounted(() => schedule());

onBeforeUnmount(() => {
  disposed = true;
  clearTimer();
});
</script>

<template>
  <span v-if="false"></span>
</template>
