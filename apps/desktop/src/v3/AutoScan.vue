<script lang="ts">
import { defineComponent, onBeforeUnmount, onMounted, watch } from "vue";
import {
  activeConnection,
  autoScanIntervalMs,
  prefs,
  runScan,
  saveScanStatus,
  scanStatus,
  state,
  t,
  toast,
} from "./state";

export default defineComponent({
  name: "AutoScan",
  setup() {
    let timer: number | null = null;
    let disposed = false;
    let ticking = false;

    function clearTimer(): void {
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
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
    });

    return () => null;
  },
});
</script>
