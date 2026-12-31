import { computed, onBeforeUnmount, ref, watch } from "vue";
import { tryCopyText } from "../clipboard";
import {
  lineageAnalyze,
  lineageAutoFromCatalog,
  lineageBatchReview,
  lineageCatalogOverview,
  lineageCatalogSqlCount,
  lineageCleaningRulesGet,
  lineageCleaningRulesSave,
  lineageDelete,
  lineageEgoGraph,
  lineageExportFile,
  lineageGet,
  lineageList,
  lineageReview,
  lineageSave,
  lineageSearch,
  lineageStaleness,
  type CatalogLineageOverview,
  type EgoLineageResult,
  type LineageCatalogSqlSummary,
  type LineageCleaningRuleItem,
  type LineageEdge,
  type LineageGraph,
  type LineageIndexEntry,
  type LineageProgressEvent,
  type LineageReviewAction,
  type LineageStaleInfo,
  type NormalizedLineageTaskView,
} from "../api";
import {
  buildAiLineagePrompt,
  exportLineageMermaid,
  exportLineageSvgString,
  type LineageNodeMeta,
} from "../lineageViewer";
import { activeConnection, aiConfig, describe, loadOverview, loadProjectStatus, projectRoot, showToast, state, t } from "../state";
import type { LineageInputFile } from "./LineageSourcePanel.vue";
import {
  MAX_FILES,
  REVIEW_DONE_KEYS,
  buildBranchesCsv,
  readPickedFiles,
  triggerBrowserDownload,
} from "./lineageHelpers";
import { GRAPH_NODE_CAP, prepareFilePayload, type CsvMappingConfig, type LineageTableRow } from "./useLineageGraph";

interface PreEgoSnapshot {
  graph: LineageGraph;
  currentId: string;
  saveName: string;
  aiUsed: boolean;
  aiError: string;
}

interface LineageSessionSnapshot {
  files: LineageInputFile[];
  csvMappings: Record<number, CsvMappingConfig>;
  graph: LineageGraph | null;
  currentId: string;
  saveName: string;
  activeEgo: EgoLineageResult | null;
  preEgoSnapshot: PreEgoSnapshot | null;
  aiUsed: boolean;
  aiError: string;
  customFormatHint: string;
  detectedFormat: string | null;
  aiCleaningSummary: string | null;
  normalizedTasks: NormalizedLineageTaskView[];
  focusNodeId: string;
  focusHistory: string[];
}

const lineageSessionStore = new Map<string, LineageSessionSnapshot>();

export interface UseLineageWorkbenchOptions {
  graph: ReturnType<typeof ref<LineageGraph | null>>;
  displayGraph: { value: LineageGraph | null };
  filteredTableRows: { value: LineageTableRow[] };
  batchConfirmableEdges: { value: LineageEdge[] };
  selectedEdge: { value: LineageEdge | null };
  selectedEdgeId: ReturnType<typeof ref<string>>;
  selectedNodeId: ReturnType<typeof ref<string>>;
  selectedFieldId: ReturnType<typeof ref<string>>;
  focusNodeId: ReturnType<typeof ref<string>>;
  workingNodeMap: { value: Map<string, { name: string }> };
  nodeMetaMap: { value: Map<string, LineageNodeMeta> };
  canvasMode: ReturnType<typeof ref<"table" | "viewer" | "flow" | "swimlane">>;
  applyGraph: (next: LineageGraph) => void;
  onAnalyzed?: () => void;
}

export function useLineageWorkbench(options: UseLineageWorkbenchOptions) {
  const {
    graph,
    displayGraph,
    filteredTableRows,
    batchConfirmableEdges,
    selectedEdge,
    selectedEdgeId,
    selectedNodeId,
    selectedFieldId,
    focusNodeId,
    workingNodeMap,
    nodeMetaMap,
    canvasMode,
    applyGraph,
    onAnalyzed,
  } = options;

  const files = ref<LineageInputFile[]>([]);
  const csvMappings = ref<Record<number, CsvMappingConfig>>({});
  const busy = ref(false);
  const error = ref("");
  const aiUsed = ref(false);
  const aiError = ref("");
  const useAi = ref(true);
  const customFormatHint = ref("");
  const analyzeProgress = ref<LineageProgressEvent | null>(null);
  const analyzeElapsedSec = ref(0);
  const savedCleaningRules = ref<LineageCleaningRuleItem[]>([]);
  const activeCleaningRuleId = ref<string | null>(null);
  const cleaningRulesLoading = ref(false);
  const detectedFormat = ref<string | null>(null);
  const aiCleaningSummary = ref<string | null>(null);
  const normalizedTasks = ref<NormalizedLineageTaskView[]>([]);
  const aiBatchTotal = ref<number | null>(null);
  const aiBatchSucceeded = ref<number | null>(null);
  const aiBatchFallback = ref<number | null>(null);
  const aiDroppedSegments = ref<number | null>(null);
  const normalizedJsonCopied = ref(false);
  const normalizedSqlCopied = ref(false);
  const currentId = ref("");
  const saveName = ref("");
  const saved = ref<LineageIndexEntry[]>([]);
  const staleInfo = ref<LineageStaleInfo[]>([]);
  const savedQuery = ref("");
  const searchHits = ref<LineageIndexEntry[] | null>(null);
  const actor = ref(localStorage.getItem("dbcanon.v3.actor") ?? "");
  const catalogOverview = ref<CatalogLineageOverview | null>(null);
  const catalogBusy = ref(false);
  const catalogSqlSummary = ref<LineageCatalogSqlSummary | null>(null);
  const catalogExtractBusy = ref(false);
  const egoFocusQuery = ref("");
  const egoHistory = ref<string[]>([]);
  const egoDirection = ref<"both" | "upstream" | "downstream">("both");
  const egoDepth = ref<1 | 2 | 3>(2);
  const egoMaxNodes = ref<40 | 60 | 100>(60);
  const activeDomainFilter = ref("");
  const activeEgo = ref<EgoLineageResult | null>(null);
  const preEgoSnapshot = ref<PreEgoSnapshot | null>(null);
  const aiQuestion = ref("");
  const mermaidCopied = ref(false);
  const aiPromptCopied = ref(false);
  const briefCopied = ref(false);
  const pasteName = ref("");
  const pasteContent = ref("");
  const clearOpen = ref(false);
  const saveOpen = ref(false);
  const deleteOpen = ref(false);
  const deleteTarget = ref<LineageIndexEntry | null>(null);
  const reviewOpen = ref(false);
  const reviewAction = ref<LineageReviewAction | "">("");
  const reviewNote = ref("");
  const reviewBusy = ref(false);
  const batchReviewBusy = ref(false);

  let nextId = 1;
  let searchToken = 0;
  let rulesLoadToken = 0;
  let progressUnlisten: (() => void) | null = null;
  let progressTimer: number | null = null;
  let progressStartedAt = 0;
  let lastProgressEventAt = 0;
  let progressRunToken = 0;

  function isTauriRuntime(): boolean {
    return typeof window !== "undefined" && Boolean((window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__);
  }

  function stopProgressTracking(): void {
    progressRunToken += 1;
    if (progressTimer !== null) {
      window.clearInterval(progressTimer);
      progressTimer = null;
    }
    if (progressUnlisten) {
      try {
        progressUnlisten();
      } catch {
        undefined;
      }
      progressUnlisten = null;
    }
  }

  async function startProgressTracking(initial: LineageProgressEvent): Promise<void> {
    stopProgressTracking();
    const token = progressRunToken;
    analyzeProgress.value = initial;
    analyzeElapsedSec.value = 0;
    progressStartedAt = Date.now();
    lastProgressEventAt = progressStartedAt;
    progressTimer = window.setInterval(() => {
      const elapsedSec = Math.max(0, Math.floor((Date.now() - progressStartedAt) / 1000));
      analyzeElapsedSec.value = elapsedSec;
      const cur = analyzeProgress.value;
      if (!cur) return;
      if (Date.now() - lastProgressEventAt > 2000 && (cur.phase === "preparing" || cur.phase === "ai_cleaning")) {
        const ceiling = cur.total_batches > 0
          ? Math.min(88, Math.round((Math.max(1, cur.current_batch) / cur.total_batches) * 80) + 12)
          : 34;
        if (cur.percent < ceiling) {
          analyzeProgress.value = {
            ...cur,
            percent: Math.min(ceiling, cur.percent + 1),
            elapsed_ms: Date.now() - progressStartedAt,
          };
        }
      }
    }, 500);
    if (!isTauriRuntime()) return;
    type TauriEventInternals = {
      invoke?: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
      transformCallback?: (
        callback: (event: { payload?: LineageProgressEvent }) => void,
        once?: boolean,
      ) => number;
      unregisterCallback?: (id: number) => void;
    };
    const internals = (window as unknown as { __TAURI_INTERNALS__?: TauriEventInternals }).__TAURI_INTERNALS__;
    if (!internals?.invoke || !internals.transformCallback) return;
    let handlerId: number | null = null;
    try {
      handlerId = internals.transformCallback((event) => {
        if (token !== progressRunToken || !event?.payload) return;
        lastProgressEventAt = Date.now();
        analyzeProgress.value = event.payload;
        if (typeof event.payload.elapsed_ms === "number" && event.payload.elapsed_ms >= 0) {
          analyzeElapsedSec.value = Math.max(
            analyzeElapsedSec.value,
            Math.floor(event.payload.elapsed_ms / 1000),
          );
        }
      });
      const eventId = await internals.invoke<number>("plugin:event|listen", {
        event: "lineage:progress",
        target: { kind: "Any" },
        handler: handlerId,
      });
      const registeredHandlerId = handlerId;
      const unlisten = () => {
        try {
          void internals
            .invoke?.("plugin:event|unlisten", {
              event: "lineage:progress",
              eventId,
            })
            .catch(() => undefined);
        } catch {
          undefined;
        }
        try {
          internals.unregisterCallback?.(registeredHandlerId);
        } catch {
          undefined;
        }
      };
      if (token !== progressRunToken) {
        unlisten();
      } else {
        progressUnlisten = unlisten;
      }
    } catch {
      if (handlerId !== null) {
        try {
          internals.unregisterCallback?.(handlerId);
        } catch {
          undefined;
        }
      }
    }
  }

  async function loadCleaningRules(): Promise<void> {
    const targetRoot = root.value;
    if (!targetRoot) {
      savedCleaningRules.value = [];
      activeCleaningRuleId.value = null;
      return;
    }
    const token = ++rulesLoadToken;
    cleaningRulesLoading.value = true;
    try {
      const store = await lineageCleaningRulesGet(targetRoot).catch(() => null);
      if (token !== rulesLoadToken || !store) return;
      savedCleaningRules.value = Array.isArray(store.rules) ? store.rules : [];
      activeCleaningRuleId.value = store.active_rule_id ?? null;
      if (!customFormatHint.value.trim() && typeof store.last_hint === "string" && store.last_hint.trim()) {
        customFormatHint.value = store.last_hint;
      }
    } finally {
      if (token === rulesLoadToken) cleaningRulesLoading.value = false;
    }
  }

  async function persistCleaningRulesBestEffort(
    nextActiveId: string | null,
    nextLastHint: string,
    nextRules: LineageCleaningRuleItem[],
  ): Promise<void> {
    if (!root.value) return;
    try {
      const savedStore = await lineageCleaningRulesSave({
        project_root: root.value,
        active_rule_id: nextActiveId,
        last_hint: nextLastHint,
        rules: nextRules,
      });
      if (savedStore && Array.isArray(savedStore.rules)) {
        savedCleaningRules.value = savedStore.rules;
        activeCleaningRuleId.value = savedStore.active_rule_id ?? null;
      }
    } catch {
      undefined;
    }
  }

  async function selectCleaningRule(rule: LineageCleaningRuleItem): Promise<void> {
    activeCleaningRuleId.value = rule.id;
    customFormatHint.value = rule.hint;
    await persistCleaningRulesBestEffort(rule.id, rule.hint, savedCleaningRules.value);
  }

  async function saveCleaningRule(name: string): Promise<boolean> {
    const cleanName = name.trim();
    const cleanHint = customFormatHint.value.trim();
    if (!cleanName || !cleanHint || !root.value) return false;
    const nowIso = new Date().toISOString();
    const existingIndex = savedCleaningRules.value.findIndex(
      (item) => item.name.toLowerCase() === cleanName.toLowerCase(),
    );
    let targetId = "";
    let nextRules: LineageCleaningRuleItem[];
    if (existingIndex >= 0) {
      targetId = savedCleaningRules.value[existingIndex].id;
      nextRules = savedCleaningRules.value.map((item, idx) =>
        idx === existingIndex ? { ...item, name: cleanName, hint: cleanHint, updated_at: nowIso } : item,
      );
    } else {
      targetId = `rule_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`;
      nextRules = [
        ...savedCleaningRules.value,
        { id: targetId, name: cleanName, hint: cleanHint, updated_at: nowIso },
      ];
    }
    savedCleaningRules.value = nextRules;
    activeCleaningRuleId.value = targetId;
    try {
      const savedStore = await lineageCleaningRulesSave({
        project_root: root.value,
        active_rule_id: targetId,
        last_hint: cleanHint,
        rules: nextRules,
      });
      if (savedStore && Array.isArray(savedStore.rules)) {
        savedCleaningRules.value = savedStore.rules;
        activeCleaningRuleId.value = savedStore.active_rule_id ?? targetId;
      }
      showToast(
        state.lang === "zh"
          ? "已保存到项目 .dbcanon/lineage-cleaning-rules.json"
          : "Saved to project .dbcanon/lineage-cleaning-rules.json",
        { tone: "success" },
      );
      return true;
    } catch (reason) {
      showToast(describe(reason), { tone: "error" });
      return false;
    }
  }

  async function deleteCleaningRule(id: string): Promise<void> {
    const nextRules = savedCleaningRules.value.filter((item) => item.id !== id);
    const nextActiveId = activeCleaningRuleId.value === id ? null : activeCleaningRuleId.value;
    savedCleaningRules.value = nextRules;
    activeCleaningRuleId.value = nextActiveId;
    await persistCleaningRulesBestEffort(nextActiveId, customFormatHint.value.trim(), nextRules);
  }

  const root = computed(() => projectRoot.value);
  const providerReady = computed(() =>
    Boolean(aiConfig.value && aiConfig.value.feature_enabled && aiConfig.value.kind !== "disabled"),
  );
  const aiModelLabel = computed(() =>
    providerReady.value ? [aiConfig.value?.kind, aiConfig.value?.model].filter(Boolean).join(" / ") : "",
  );
  const canReview = computed(() => Boolean(graph.value && graph.value.status === "saved" && graph.value.id));
  const currentStale = computed(() => staleInfo.value.find((item) => item.id === currentId.value && item.stale) ?? null);
  const visibleSaved = computed(() => searchHits.value ?? saved.value);
  const runHint = computed(() =>
    files.value.length
      ? t("lineageRunHint", files.value.length, (files.value.reduce((s, f) => s + f.content.length, 0) / 1024).toFixed(1))
      : "",
  );
  const aiNotice = computed(() => (graph.value && !aiUsed.value && aiError.value ? t("lineageAiSkipped", aiError.value) : ""));
  const egoTableOptions = computed(() => [
    ...new Set([
      ...(catalogOverview.value?.hub_tables ?? []).map((h) => h.table),
      ...(activeEgo.value?.graph?.nodes ?? []).map((n) => n.name || n.id),
    ].filter(Boolean)),
  ]);
  const filteredHubTables = computed(() => {
    const q = egoFocusQuery.value.trim().toLowerCase();
    return (catalogOverview.value?.hub_tables ?? []).filter(
      (h) =>
        (!activeDomainFilter.value || h.domain === activeDomainFilter.value) &&
        (!q || h.table.toLowerCase().includes(q) || (h.comment ?? "").toLowerCase().includes(q)),
    );
  });
  const aiPromptText = computed(() =>
    graph.value
      ? buildAiLineagePrompt(
          graph.value,
          activeEgo.value?.focus_table ?? "",
          aiQuestion.value,
          activeEgo.value?.pii_alerts ?? [],
          activeEgo.value?.impact_brief_markdown ?? "",
        )
      : "",
  );

  function flashCopied(flag: { value: boolean }, ms = 1600): void {
    flag.value = true;
    window.setTimeout(() => {
      flag.value = false;
    }, ms);
  }

  async function exportWithFallback(fileName: string, content: string, mime: string): Promise<void> {
    try {
      const savedPath = await lineageExportFile({ project_root: root.value || "", file_name: fileName, content });
      showToast(t("lineageExportSaved", savedPath), { tone: "success" });
    } catch {
      triggerBrowserDownload(fileName, content, mime);
      showToast(t("lineageExportDownloaded", fileName), { tone: "success" });
    }
  }

  async function copyMermaid(): Promise<void> {
    const target = displayGraph.value ?? graph.value;
    if (!target) return;
    if (await tryCopyText(exportLineageMermaid(target))) flashCopied(mermaidCopied);
    else showToast(t("copyFailed"), { tone: "error" });
  }

  async function copyAiPrompt(): Promise<void> {
    if (!aiPromptText.value) return;
    if (await tryCopyText(aiPromptText.value)) flashCopied(aiPromptCopied);
    else showToast(t("copyFailed"), { tone: "error" });
  }

  async function copyEgoBrief(): Promise<void> {
    const md = activeEgo.value?.impact_brief_markdown;
    if (!md) return;
    if (await tryCopyText(md)) flashCopied(briefCopied);
    else showToast(t("copyFailed"), { tone: "error" });
  }

  function resetAiCleaningState(): void {
    detectedFormat.value = null;
    aiCleaningSummary.value = null;
    normalizedTasks.value = [];
    aiBatchTotal.value = null;
    aiBatchSucceeded.value = null;
    aiBatchFallback.value = null;
    aiDroppedSegments.value = null;
  }

  async function copyNormalizedJson(): Promise<void> {
    if (!normalizedTasks.value.length) return;
    const payload = JSON.stringify(
      {
        detected_format: detectedFormat.value,
        ai_cleaning_summary: aiCleaningSummary.value,
        normalized_tasks: normalizedTasks.value,
      },
      null,
      2,
    );
    if (await tryCopyText(payload)) {
      flashCopied(normalizedJsonCopied);
      showToast(state.lang === "zh" ? "已复制标准 JSON" : "Copied normalized JSON", { tone: "success" });
    } else {
      showToast(t("copyFailed"), { tone: "error" });
    }
  }

  async function copyNormalizedSql(): Promise<void> {
    const blocks = normalizedTasks.value
      .filter((task) => task.cleaned_sql && task.cleaned_sql.trim())
      .map((task) => `-- ${task.task_name || task.target_table} -> ${task.target_table}\n${task.cleaned_sql!.trim()}`);
    if (!blocks.length) {
      showToast(state.lang === "zh" ? "当前没有可复制的清洗 SQL" : "No cleaned SQL available", { tone: "info" });
      return;
    }
    if (await tryCopyText(blocks.join("\n\n"))) {
      flashCopied(normalizedSqlCopied);
      showToast(state.lang === "zh" ? "已复制标准 SQL" : "Copied normalized SQL", { tone: "success" });
    } else {
      showToast(t("copyFailed"), { tone: "error" });
    }
  }

  async function downloadSvg(): Promise<void> {
    const target = displayGraph.value ?? graph.value;
    if (!target) return;
    const focusName = focusNodeId.value
      ? (workingNodeMap.value.get(focusNodeId.value)?.name ?? "")
      : (activeEgo.value?.focus_table ?? "");
    const svg = exportLineageSvgString(
      target,
      nodeMetaMap.value,
      focusName,
      canvasMode.value === "swimlane" ? "swimlane" : "flow",
    );
    await exportWithFallback(
      `${(target.name || "lineage").replace(/[^a-zA-Z0-9_-]/g, "_")}.svg`,
      svg,
      "image/svg+xml;charset=utf-8",
    );
  }

  async function downloadTableCsv(): Promise<void> {
    if (!filteredTableRows.value.length) return;
    await exportWithFallback(
      `${(graph.value?.name || "lineage").replace(/[^a-zA-Z0-9_-]/g, "_")}_branches.csv`,
      buildBranchesCsv(filteredTableRows.value),
      "text/csv;charset=utf-8",
    );
  }

  function updateCsvMapping(fileId: number, patch: Partial<CsvMappingConfig>): void {
    const prev = csvMappings.value[fileId];
    if (prev) csvMappings.value = { ...csvMappings.value, [fileId]: { ...prev, ...patch } };
  }

  function lastGraphKey(): string {
    return root.value ? `dbcanon.v3.lastLineageId:${root.value}` : "";
  }

  function rememberGraphId(id: string): void {
    const key = lastGraphKey();
    if (key && id) { try { localStorage.setItem(key, id); } catch { undefined; } }
  }

  async function addDroppedFiles(fileList: FileList | File[]): Promise<number> {
    const picked = [...fileList];
    if (!picked.length) return 0;
    const { added, errorMessage } = await readPickedFiles(picked, files.value.length, t);
    for (const item of added) files.value.push({ id: nextId++, ...item });
    error.value = errorMessage;
    return added.length;
  }

  async function onPick(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const picked = [...(input.files ?? [])];
    input.value = "";
    await addDroppedFiles(picked);
  }

  function addPasted(): void {
    const content = pasteContent.value.trim();
    if (!content) {
      error.value = t("lineagePasteEmpty");
      return;
    }
    if (files.value.length >= MAX_FILES) {
      error.value = t("lineageTooManyFiles", MAX_FILES);
      return;
    }
    error.value = "";
    files.value.push({ id: nextId++, name: pasteName.value.trim() || t("lineagePasteDefaultName"), content });
    pasteName.value = "";
    pasteContent.value = "";
  }

  async function analyze(reuseId = ""): Promise<void> {
    if (busy.value || !files.value.length) return;
    error.value = "";
    busy.value = true;
    state.busy = "lineage";
    const aiFirst = useAi.value && providerReady.value;
    const hint = customFormatHint.value.trim();
    if (root.value && aiFirst) {
      void persistCleaningRulesBestEffort(activeCleaningRuleId.value, hint, savedCleaningRules.value);
    }
    await startProgressTracking({
      phase: "preparing",
      current_batch: 0,
      total_batches: 0,
      total_files: files.value.length,
      processed_files: 0,
      cleaned_tasks: 0,
      percent: 6,
      elapsed_ms: 0,
      message: state.lang === "zh" ? "正在准备文件与解析任务..." : "Preparing files and analysis pipeline...",
    });
    try {
      const view = await lineageAnalyze({
        project_root: root.value,
        files: files.value.map((f) => prepareFilePayload(f, csvMappings.value[f.id])),
        use_ai: aiFirst,
        custom_format_hint: hint || undefined,
        ai_first: aiFirst,
      });
      aiUsed.value = view.ai_used;
      aiError.value = view.ai_error ?? "";
      detectedFormat.value = view.detected_format ?? null;
      aiCleaningSummary.value = view.ai_cleaning_summary ?? null;
      normalizedTasks.value = Array.isArray(view.normalized_tasks) ? view.normalized_tasks : [];
      aiBatchTotal.value = view.ai_batch_total ?? null;
      aiBatchSucceeded.value = view.ai_batch_succeeded ?? null;
      aiBatchFallback.value = view.ai_batch_fallback ?? null;
      aiDroppedSegments.value = view.ai_dropped_segments ?? null;
      activeEgo.value = null;
      preEgoSnapshot.value = null;
      const next = reuseId ? { ...view.graph, id: reuseId } : view.graph;
      currentId.value = next.id;
      saveName.value = next.name || files.value[0]?.name || t("lineageDefaultName");
      applyGraph(next);
      onAnalyzed?.();
      showToast(t("lineageDone", next.edges.length), { tone: "success" });
    } catch (reason) {
      error.value = describe(reason);
    } finally {
      stopProgressTracking();
      analyzeProgress.value = null;
      analyzeElapsedSec.value = 0;
      busy.value = false;
      if (state.busy === "lineage") state.busy = "";
    }
  }

  async function refreshSaved(): Promise<void> {
    saved.value = root.value ? await lineageList({ project_root: root.value }).catch(() => []) : [];
  }

  async function autoLoadLatestSaved(): Promise<void> {
    if (!root.value || graph.value || !saved.value.length) return;
    const key = lastGraphKey();
    const preferredId = key ? localStorage.getItem(key) ?? "" : "";
    const target = saved.value.find((item) => item.id === preferredId) ?? saved.value[0];
    if (!target) return;
    try {
      const loaded = await lineageGet({ project_root: root.value, id: target.id });
      currentId.value = loaded.id;
      saveName.value = loaded.name;
      aiUsed.value = false;
      aiError.value = "";
      resetAiCleaningState();
      applyGraph(loaded);
      onAnalyzed?.();
    } catch {
      return;
    }
  }

  async function refreshStale(): Promise<void> {
    staleInfo.value = root.value ? await lineageStaleness({ project_root: root.value }).catch(() => []) : [];
  }

  async function refreshCatalogOverview(): Promise<void> {
    if (!root.value) {
      catalogOverview.value = null;
      return;
    }
    catalogBusy.value = true;
    catalogOverview.value = await lineageCatalogOverview(root.value).catch(() => null);
    catalogBusy.value = false;
  }

  async function refreshCatalogSqlSummary(): Promise<void> {
    if (!root.value) {
      catalogSqlSummary.value = null;
      return;
    }
    const summary = await lineageCatalogSqlCount(root.value).catch(() => null);
    if (summary && typeof summary.total === "number") {
      catalogSqlSummary.value = summary;
    } else {
      catalogSqlSummary.value = null;
    }
  }

  async function runAutoCatalogLineage(): Promise<void> {
    if (busy.value || catalogExtractBusy.value || !root.value) return;
    error.value = "";
    busy.value = true;
    catalogExtractBusy.value = true;
    state.busy = "lineage";
    await startProgressTracking({
      phase: "preparing",
      current_batch: 0,
      total_batches: 0,
      total_files: catalogSqlSummary.value?.total ?? 0,
      processed_files: 0,
      cleaned_tasks: 0,
      percent: 6,
      elapsed_ms: 0,
      message: state.lang === "zh" ? "正在读取项目目录中的 SQL 资产..." : "Reading SQL assets from project catalog...",
    });
    try {
      const dialect = activeConnection.value?.type_key || null;
      const view = await lineageAutoFromCatalog(root.value, dialect, useAi.value && providerReady.value);
      aiUsed.value = view.ai_used;
      aiError.value = view.ai_error ?? "";
      detectedFormat.value = view.detected_format ?? null;
      aiCleaningSummary.value = view.ai_cleaning_summary ?? null;
      normalizedTasks.value = Array.isArray(view.normalized_tasks) ? view.normalized_tasks : [];
      aiBatchTotal.value = view.ai_batch_total ?? null;
      aiBatchSucceeded.value = view.ai_batch_succeeded ?? null;
      aiBatchFallback.value = view.ai_batch_fallback ?? null;
      aiDroppedSegments.value = view.ai_dropped_segments ?? null;
      activeEgo.value = null;
      preEgoSnapshot.value = null;
      graphDirty.value = false;
      currentId.value = view.graph.id;
      saveName.value = view.graph.name || t("lineageDefaultName");
      selectedEdgeId.value = "";
      selectedNodeId.value = "";
      selectedFieldId.value = "";
      if (view.graph.nodes.length <= GRAPH_NODE_CAP && canvasMode.value === "table") {
        canvasMode.value = "flow";
      }
      applyGraph(view.graph);
      onAnalyzed?.();
      showToast(t("lineageAutoExtractDone", view.graph.edges.length, view.graph.nodes.length), { tone: "success" });
    } catch (reason) {
      error.value = describe(reason);
    } finally {
      stopProgressTracking();
      analyzeProgress.value = null;
      analyzeElapsedSec.value = 0;
      busy.value = false;
      catalogExtractBusy.value = false;
      if (state.busy === "lineage") state.busy = "";
    }
  }

  async function runSearch(): Promise<void> {
    const q = savedQuery.value.trim();
    if (!q) {
      searchHits.value = null;
      return;
    }
    if (!root.value) return;
    const tok = ++searchToken;
    const hits = await lineageSearch({ project_root: root.value, query: q }).catch(() => []);
    if (tok === searchToken) searchHits.value = hits;
  }

  function requestSave(): void {
    if (!graph.value) return;
    if (!root.value) {
      error.value = t("lineageNeedProject");
      return;
    }
    saveName.value = saveName.value.trim() || graph.value.name || files.value[0]?.name || t("lineageDefaultName");
    saveOpen.value = true;
  }

  let saveBusy = false;

  async function confirmSave(): Promise<void> {
    if (!graph.value || !root.value || saveBusy) return;
    saveBusy = true;
    try {
      const entry = await lineageSave({ project_root: root.value, name: saveName.value.trim(), graph: graph.value });
      currentId.value = entry.id;
      rememberGraphId(entry.id);
      graph.value = { ...graph.value, id: entry.id, name: entry.name, status: "saved" };
      graphDirty.value = false;
      saveOpen.value = false;
      showToast(t("lineageSaved", entry.name), { tone: "success" });
      await refreshSaved();
      await refreshStale();
      void refreshCatalogOverview();
      void loadOverview();
      void loadProjectStatus();
    } catch (reason) {
      const msg = describe(reason);
      error.value = msg;
      showToast(msg, { tone: "error" });
    } finally {
      saveBusy = false;
    }
  }

  async function openSaved(entry: LineageIndexEntry): Promise<void> {
    if (!root.value) return;
    error.value = "";
    try {
      const loaded = await lineageGet({ project_root: root.value, id: entry.id });
      activeEgo.value = null;
      preEgoSnapshot.value = null;
      graphDirty.value = false;
      currentId.value = loaded.id;
      saveName.value = loaded.name;
      aiUsed.value = false;
      aiError.value = "";
      resetAiCleaningState();
      selectedEdgeId.value = "";
      selectedNodeId.value = "";
      selectedFieldId.value = "";
      rememberGraphId(loaded.id);
      applyGraph(loaded);
      onAnalyzed?.();
      await refreshStale();
      showToast(t("lineageOpened", loaded.name), { tone: "success" });
    } catch (reason) {
      error.value = describe(reason);
    }
  }

  let deleteBusy = false;

  async function confirmDelete(): Promise<void> {
    const target = deleteTarget.value;
    if (!target || !root.value || deleteBusy) return;
    deleteBusy = true;
    try {
      await lineageDelete({ project_root: root.value, id: target.id });
      if (currentId.value === target.id) currentId.value = "";
      deleteOpen.value = false;
      deleteTarget.value = null;
      await refreshSaved();
      await refreshStale();
      void loadOverview();
      void loadProjectStatus();
      showToast(t("lineageDeleted", target.name), { tone: "success" });
    } catch (reason) {
      const msg = describe(reason);
      error.value = msg;
      showToast(msg, { tone: "error" });
    } finally {
      deleteBusy = false;
    }
  }

  function requestReview(edge: LineageEdge, action: LineageReviewAction): void {
    if (!canReview.value) return;
    selectedEdgeId.value = edge.id;
    reviewAction.value = action;
    reviewNote.value = "";
    reviewOpen.value = true;
  }

  async function quickReviewEdge(edge: LineageEdge, action: "accept" | "reject"): Promise<void> {
    const cur = graph.value;
    if (!cur || !cur.id || !root.value || reviewBusy.value) return;
    reviewBusy.value = true;
    const name = actor.value.trim();
    try {
      const next = await lineageReview({
        project_root: root.value,
        id: cur.id,
        edge_id: edge.id,
        action,
        actor: name || t("lineageReviewActorDefault"),
        note: null,
      });
      if (name) {
        try {
          localStorage.setItem("dbcanon.v3.actor", name);
        } catch {
          undefined;
        }
      }
      applyGraph(next);
      await refreshSaved();
      showToast(t(action === "accept" ? "lineageQuickReviewDone" : "lineageQuickRejectDone"), { tone: "success" });
    } catch (reason) {
      error.value = describe(reason);
    } finally {
      reviewBusy.value = false;
    }
  }

  async function confirmReview(): Promise<void> {
    const edge = selectedEdge.value;
    const action = reviewAction.value;
    const cur = graph.value;
    if (!edge || !action || !cur || !cur.id || !root.value) return;
    reviewBusy.value = true;
    const name = actor.value.trim();
    try {
      const next = await lineageReview({
        project_root: root.value,
        id: cur.id,
        edge_id: edge.id,
        action,
        actor: name || t("lineageReviewActorDefault"),
        note: reviewNote.value.trim() || null,
      });
      if (name) { try { localStorage.setItem("dbcanon.v3.actor", name); } catch { undefined; } }
      reviewBusy.value = false;
      reviewOpen.value = false;
      reviewAction.value = "";
      applyGraph(next);
      await refreshSaved();
      showToast(t(REVIEW_DONE_KEYS[action]), { tone: "success" });
    } catch (reason) {
      reviewBusy.value = false;
      reviewOpen.value = false;
      reviewAction.value = "";
      error.value = describe(reason);
    }
  }

  async function batchConfirmCleanEdges(): Promise<void> {
    const cur = graph.value;
    if (!cur || !root.value) return;
    if (!cur.id) {
      showToast(t("lineageBatchConfirmNeedSave"), { tone: "error" });
      return;
    }
    const edgeIds = batchConfirmableEdges.value.map((e) => e.id);
    if (!edgeIds.length) {
      showToast(t("lineageBatchConfirmEmpty"), { tone: "error" });
      return;
    }
    batchReviewBusy.value = true;
    error.value = "";
    try {
      const result = await lineageBatchReview({
        project_root: root.value,
        graph_id: cur.id,
        edge_ids: edgeIds,
        decision: "accept",
      });
      applyGraph(result.graph);
      await refreshSaved();
      showToast(t("lineageBatchConfirmDone", result.updated_count), { tone: "success" });
    } catch (reason) {
      error.value = describe(reason);
    } finally {
      batchReviewBusy.value = false;
    }
  }

  let egoRequestSeq = 0;

  async function openEgoGraph(tableName: string): Promise<void> {
    const target = tableName.trim();
    if (!root.value || !target) return;
    const seq = ++egoRequestSeq;
    busy.value = true;
    error.value = "";
    try {
      if (!activeEgo.value && graph.value) {
        preEgoSnapshot.value = {
          graph: graph.value,
          currentId: currentId.value,
          saveName: saveName.value,
          aiUsed: aiUsed.value,
          aiError: aiError.value,
        };
      }
      const res = await lineageEgoGraph({
        project_root: root.value,
        focus_table: target,
        direction: egoDirection.value,
        max_depth: egoDepth.value,
        max_nodes: egoMaxNodes.value,
      });
      if (seq !== egoRequestSeq) return;
      activeEgo.value = res;
      egoFocusQuery.value = res.focus_table;
      if (res.focus_table) {
        egoHistory.value = [res.focus_table, ...egoHistory.value.filter((i) => i !== res.focus_table)].slice(0, 6);
      }
      currentId.value = "";
      aiUsed.value = false;
      aiError.value = "";
      resetAiCleaningState();
      selectedEdgeId.value = "";
      selectedNodeId.value = "";
      selectedFieldId.value = "";
      applyGraph(res.graph);
    } catch (reason) {
      error.value = describe(reason);
    } finally {
      busy.value = false;
    }
  }

  const graphDirty = ref(false);

  const isUnsavedAnalysis = computed(() => {
    if (!graph.value || activeEgo.value) return false;
    if (graphDirty.value) return true;
    if (graph.value.status === "saved" && currentId.value && saved.value.some((s) => s.id === currentId.value)) {
      return false;
    }
    return !currentId.value || !saved.value.some((s) => s.id === currentId.value);
  });

  function exitEgoGraph(): void {
    const snap = preEgoSnapshot.value;
    activeEgo.value = null;
    preEgoSnapshot.value = null;
    if (snap) {
      currentId.value = snap.currentId;
      saveName.value = snap.saveName;
      aiUsed.value = snap.aiUsed;
      aiError.value = snap.aiError;
      applyGraph(snap.graph);
      showToast(t("lineageBackToFullDone"), { tone: "info" });
    } else {
      graph.value = null;
      void autoLoadLatestSaved();
    }
  }

  function sessionKey(): string {
    return root.value || "__default__";
  }

  function persistSession(focusId: string, history: string[]): void {
    if (!files.value.length && !graph.value) {
      lineageSessionStore.delete(sessionKey());
      return;
    }
    lineageSessionStore.set(sessionKey(), {
      files: files.value.slice(),
      csvMappings: { ...csvMappings.value },
      graph: graph.value ?? null,
      currentId: currentId.value,
      saveName: saveName.value,
      activeEgo: activeEgo.value,
      preEgoSnapshot: preEgoSnapshot.value,
      aiUsed: aiUsed.value,
      aiError: aiError.value,
      customFormatHint: customFormatHint.value,
      detectedFormat: detectedFormat.value,
      aiCleaningSummary: aiCleaningSummary.value,
      normalizedTasks: normalizedTasks.value.slice(),
      focusNodeId: focusId,
      focusHistory: history.slice(),
    });
  }

  function restoreSession(): { restored: boolean; focusNodeId: string; focusHistory: string[] } {
    const snap = lineageSessionStore.get(sessionKey());
    if (!snap) return { restored: false, focusNodeId: "", focusHistory: [] };
    files.value = snap.files.slice();
    csvMappings.value = { ...snap.csvMappings };
    currentId.value = snap.currentId;
    saveName.value = snap.saveName;
    activeEgo.value = snap.activeEgo;
    preEgoSnapshot.value = snap.preEgoSnapshot;
    aiUsed.value = snap.aiUsed;
    aiError.value = snap.aiError;
    customFormatHint.value = snap.customFormatHint ?? "";
    detectedFormat.value = snap.detectedFormat ?? null;
    aiCleaningSummary.value = snap.aiCleaningSummary ?? null;
    normalizedTasks.value = Array.isArray(snap.normalizedTasks) ? snap.normalizedTasks.slice() : [];
    if (snap.graph) {
      applyGraph(snap.graph);
    }
    return {
      restored: Boolean(snap.graph || snap.files.length),
      focusNodeId: snap.focusNodeId,
      focusHistory: snap.focusHistory.slice(),
    };
  }

  watch(
    root,
    () => {
      void loadCleaningRules();
    },
    { immediate: true },
  );

  onBeforeUnmount(() => {
    stopProgressTracking();
  });

  return {
    files,
    csvMappings,
    busy,
    error,
    useAi,
    customFormatHint,
    analyzeProgress,
    analyzeElapsedSec,
    savedCleaningRules,
    activeCleaningRuleId,
    cleaningRulesLoading,
    detectedFormat,
    aiCleaningSummary,
    normalizedTasks,
    aiBatchTotal,
    aiBatchSucceeded,
    aiBatchFallback,
    aiDroppedSegments,
    normalizedJsonCopied,
    normalizedSqlCopied,
    currentId,
    saveName,
    saved,
    staleInfo,
    savedQuery,
    actor,
    catalogOverview,
    catalogBusy,
    catalogSqlSummary,
    catalogExtractBusy,
    egoFocusQuery,
    egoHistory,
    egoDirection,
    egoDepth,
    egoMaxNodes,
    activeDomainFilter,
    activeEgo,
    aiQuestion,
    mermaidCopied,
    aiPromptCopied,
    briefCopied,
    pasteName,
    pasteContent,
    clearOpen,
    saveOpen,
    deleteOpen,
    deleteTarget,
    reviewOpen,
    reviewAction,
    reviewNote,
    reviewBusy,
    batchReviewBusy,
    root,
    providerReady,
    aiModelLabel,
    aiError,
    canReview,
    currentStale,
    visibleSaved,
    runHint,
    aiNotice,
    egoTableOptions,
    filteredHubTables,
    aiPromptText,
    copyMermaid,
    copyAiPrompt,
    copyEgoBrief,
    copyNormalizedJson,
    copyNormalizedSql,
    resetAiCleaningState,
    downloadSvg,
    downloadTableCsv,
    updateCsvMapping,
    loadCleaningRules,
    selectCleaningRule,
    saveCleaningRule,
    deleteCleaningRule,
    onPick,
    addDroppedFiles,
    addPasted,
    analyze,
    refreshSaved,
    autoLoadLatestSaved,
    refreshStale,
    refreshCatalogOverview,
    refreshCatalogSqlSummary,
    runAutoCatalogLineage,
    runSearch,
    requestSave,
    confirmSave,
    openSaved,
    confirmDelete,
    requestReview,
    quickReviewEdge,
    confirmReview,
    batchConfirmCleanEdges,
    openEgoGraph,
    preEgoSnapshot,
    graphDirty,
    isUnsavedAnalysis,
    exitEgoGraph,
    persistSession,
    restoreSession,
  };
}
