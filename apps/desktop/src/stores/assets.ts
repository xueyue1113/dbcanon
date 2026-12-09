import { computed, reactive, ref } from "vue";
import * as api from "../api";
import { describeError } from "../api";
import { AssetsTimeoutError, defaultAssetsOutDir, fieldCommentCoverage, knowledgeTree, splitGaps, withTimeout } from "../lib/assets";
import type { AssetsGenerateResult, AssetsImportResult, AssetsSection, AssetsStatus } from "../types";
import type { ConnectionForm } from "../ipc";

const ASSETS_TIMEOUT_MS = 120000;

export function createAssetsStore(getForm: () => ConnectionForm, getConnectionId?: () => string | null) {
  const result = ref<AssetsGenerateResult | null>(null);
  const status = ref<AssetsStatus>("idle");
  const error = ref("");
  const outDir = ref("");
  const section = ref<AssetsSection>("generate");
  const elapsedMs = ref(0);
  let timer: ReturnType<typeof setInterval> | undefined;
  let startedAt = 0;
  let aborted = false;

  const effectiveOutDir = computed(() => outDir.value.trim() || defaultAssetsOutDir(getForm().project_root));
  const running = computed(() => status.value === "running");
  const canGenerate = computed(() => effectiveOutDir.value.length > 0 && status.value !== "running");
  const gapGroups = computed(() => splitGaps(result.value?.gaps ?? null));
  const coverage = computed(() => (result.value ? fieldCommentCoverage(result.value.manifest.counts) : null));
  const tree = computed(() => (result.value ? knowledgeTree(result.value.manifest.files) : null));

const kbDir = ref("");
const importStatus = ref<AssetsStatus>("idle");
const importError = ref("");
const importResult = ref<AssetsImportResult | null>(null);
const importElapsedMs = ref(0);
let importTimer: ReturnType<typeof setInterval> | undefined;
let importStartedAt = 0;
let importAborted = false;

const importRunning = computed(() => importStatus.value === "running");
const canImport = computed(
  () =>
    kbDir.value.trim().length > 0 &&
    effectiveOutDir.value.trim().length > 0 &&
    importStatus.value !== "running",
);

  function stopTimer(): void {
    if (timer !== undefined) {
      clearInterval(timer);
      timer = undefined;
    }
  }

  function startTimer(): void {
    stopTimer();
    startedAt = Date.now();
    elapsedMs.value = 0;
    timer = setInterval(() => {
      elapsedMs.value = Date.now() - startedAt;
    }, 200);
  }

  function reset(): void {
    stopTimer();
    result.value = null;
    status.value = "idle";
    error.value = "";
    elapsedMs.value = 0;
    aborted = false;
  }

  async function run(): Promise<void> {
    const target = effectiveOutDir.value.trim();
    if (!target) {
      status.value = "error";
      error.value = "请先选择项目目录或填写输出目录";
      return;
    }
    aborted = false;
    result.value = null;
    error.value = "";
    status.value = "running";
    startTimer();
    try {
      const value = await withTimeout(api.assetsGenerate(getForm(), target, getConnectionId ? getConnectionId() : null), ASSETS_TIMEOUT_MS);
      if (aborted) return;
      result.value = value;
      status.value = "success";
      section.value = "generate";
    } catch (reason) {
      if (aborted) return;
      if (reason instanceof AssetsTimeoutError) {
        status.value = "timeout";
        error.value = `生成超过 ${Math.round(ASSETS_TIMEOUT_MS / 1000)} 秒仍未完成，请稍后重试或缩小数据量。`;
      } else {
        status.value = "error";
        error.value = describeError(reason);
      }
    } finally {
      stopTimer();
    }
  }

  function cancel(): void {
    if (status.value !== "running") return;
    aborted = true;
    stopTimer();
    status.value = "cancelled";
    error.value = "已取消等待；后端可能仍在写入目标目录，稍后可重新生成。";
  }

function stopImportTimer(): void {
  if (importTimer !== undefined) {
    clearInterval(importTimer);
    importTimer = undefined;
  }
}

function startImportTimer(): void {
  stopImportTimer();
  importStartedAt = Date.now();
  importElapsedMs.value = 0;
  importTimer = setInterval(() => {
    importElapsedMs.value = Date.now() - importStartedAt;
  }, 200);
}

function resetImport(): void {
  importAborted = true;
  stopImportTimer();
  importResult.value = null;
  importStatus.value = "idle";
  importError.value = "";
  importElapsedMs.value = 0;
}

async function runImport(): Promise<void> {
  const kb = kbDir.value.trim();
  const target = effectiveOutDir.value.trim();
  if (!kb) {
    importStatus.value = "error";
    importError.value = "请先填写知识库目录";
    return;
  }
  if (!target) {
    importStatus.value = "error";
    importError.value = "请先选择或填写输出目录";
    return;
  }
  importAborted = false;
  importResult.value = null;
  importError.value = "";
  importStatus.value = "running";
  startImportTimer();
  try {
    const value = await withTimeout(api.assetsImportKb(getForm(), kb, target), ASSETS_TIMEOUT_MS);
    if (importAborted) return;
    importResult.value = value;
    importStatus.value = "success";
  } catch (reason) {
    if (importAborted) return;
    if (reason instanceof AssetsTimeoutError) {
      importStatus.value = "timeout";
      importError.value = `导入超过 ${Math.round(ASSETS_TIMEOUT_MS / 1000)} 秒仍未完成，请稍后重试或减小数据量。`;
    } else {
      importStatus.value = "error";
      importError.value = describeError(reason);
    }
  } finally {
    stopImportTimer();
  }
}

  const restoring = ref(false);

  async function restore(): Promise<void> {
    if (result.value || restoring.value) return;
    const target = effectiveOutDir.value.trim();
    if (!target) return;
    restoring.value = true;
    try {
      const value = await api.assetsLoad(target);
      if (!result.value) {
        result.value = value;
        status.value = "success";
        section.value = "generate";
      }
    } catch {
      restoring.value = false;
      return;
    }
    restoring.value = false;
  }

  function show(next: AssetsSection): void {
    section.value = next;
  }

  return reactive({
    result,
    status,
    error,
    outDir,
    section,
    elapsedMs,
    effectiveOutDir,
    running,
    canGenerate,
    kbDir,
    importStatus,
    importError,
    importResult,
    importElapsedMs,
    importRunning,
    canImport,
    runImport,
    resetImport,
    gapGroups,
    coverage,
    tree,
    restore,
    restoring,
    run,
    cancel,
    reset,
    show,
  });
}

export type AssetsStore = ReturnType<typeof createAssetsStore>;
