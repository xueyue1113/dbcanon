<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import {
  lineageAiRepairScript,
  lineageFeedbackApply,
  lineageFeedbackPreview,
  type EvidenceRef,
  type LineageAiRepairCandidate,
  type LineageEdge,
  type LineageFeedbackPlan,
  type LineageGraph,
} from "./api";
import {
  buildLineageAdjacency, computeLineageLayout, mountLineageViewer,
  traceConnectedChainFromAdj, type LineageNodeMeta, type LineageViewerHandle,
} from "./lineageViewer";
import { copyText } from "./clipboard";
import { useQueryPreset } from "./queryBus";
import { activeConnection, go, lineageEnabled, lineageFocusTable, loadOverview, openTable, overview, showToast, state, t, toast } from "./state";
import LineageSourcePanel from "./lineage/LineageSourcePanel.vue";
import LineageBranchTable from "./lineage/LineageBranchTable.vue";
import LineageGraphCanvas from "./lineage/LineageGraphCanvas.vue";
import LineageDetailDrawer from "./lineage/LineageDetailDrawer.vue";
import LineageModals from "./lineage/LineageModals.vue";
import {
  FALLBACK_LIMIT, computeBatchConfirmableEdges, createLineageLabels,
  formatEdgeEndLabel, formatEvidenceRefLabel, formatIssueWhere,
} from "./lineage/lineageHelpers";
import {
  GRAPH_NODE_CAP, inspectCsvFileData, isCsvLikeFile,
  traceColumnFormulaChain, useLineageGraph,
} from "./lineage/useLineageGraph";
import { useLineageWorkbench } from "./lineage/useLineageWorkbench";
import { registerDismissable } from "./useModal";

const {
  relationLabel, transformLabel, evidenceLabel, confidenceLabel,
  statusLabel, kindLabel, originLabel, severityLabel, statusIcon,
} = createLineageLabels(t);

const graph = ref<LineageGraph | null>(null);
const selectedEdgeId = ref("");
const selectedNodeId = ref("");
const selectedFieldId = ref("");
const qualityOpen = ref(false);
const moreOpen = ref(false);
const emptyDragOver = ref(false);
const sideTab = ref<"sources" | "saved" | "catalog">("sources");
const canvasMode = ref<"table" | "viewer" | "flow" | "swimlane">("flow");
const lastGraphLayout = ref<"flow" | "swimlane">("flow");
const zoomLevel = ref(1);
const legendOpen = ref(false);
const hoveredNodeId = ref<string | null>(null);
const nodeRiskFilter = ref<"all" | "pii" | "risk">("all");
const aiPanelOpen = ref(false);
const sideCollapsed = ref(typeof window !== "undefined" && window.innerWidth <= 1360);
const detailCollapsed = ref(true);
const repairBusy = ref(false);
const repairError = ref("");
const repairCandidates = ref<LineageAiRepairCandidate[]>([]);
const repairQuarantined = ref(0);
const repairCompleted = ref(false);
const feedbackOpen = ref(false);
const feedbackPlan = ref<LineageFeedbackPlan | null>(null);
const feedbackLoading = ref(false);
const feedbackBusy = ref(false);
const feedbackError = ref("");
const applyComments = ref(true);
const applySensitivity = ref(true);

async function openFeedbackPreview(): Promise<void> {
  moreOpen.value = false;
  if (!root.value) {
    showToast(t("lineageFeedbackNoRoot"), { tone: "warn" });
    return;
  }
  feedbackOpen.value = true;
  feedbackLoading.value = true;
  feedbackError.value = "";
  feedbackPlan.value = null;
  try {
    const plan = await lineageFeedbackPreview({ project_root: root.value });
    feedbackPlan.value = plan;
    applyComments.value = plan.comment_suggestions.length > 0;
    applySensitivity.value = plan.sensitivity_suggestions.length > 0;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    feedbackError.value = t("lineageFeedbackFailed", msg);
    showToast(feedbackError.value, { tone: "error" });
  } finally {
    feedbackLoading.value = false;
  }
}

async function confirmFeedback(): Promise<void> {
  if (!root.value || feedbackBusy.value || (!applyComments.value && !applySensitivity.value)) return;
  feedbackBusy.value = true;
  feedbackError.value = "";
  try {
    const actorName = localStorage.getItem("dbcanon.v3.actor")?.trim() || undefined;
    const res = await lineageFeedbackApply({
      project_root: root.value,
      apply_comments: applyComments.value,
      apply_sensitivity: applySensitivity.value,
      actor: actorName,
    });
    feedbackOpen.value = false;
    toast(
      t(
        "lineageFeedbackDone",
        res.applied_comments,
        res.skipped_comments,
        res.applied_sensitivity,
        res.skipped_sensitivity,
      ),
    );
    await Promise.allSettled([loadOverview(), refreshCatalogOverview()]);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    feedbackError.value = t("lineageFeedbackApplyFailed", msg);
    showToast(feedbackError.value, { tone: "error" });
  } finally {
    feedbackBusy.value = false;
  }
}

async function requestRepair(edge: LineageEdge): Promise<void> {
  repairError.value = "";
  repairCandidates.value = [];
  repairQuarantined.value = 0;
  repairCompleted.value = false;
  const refFileId = edge.evidence_refs[0]?.file_id ?? "";
  const fileMeta = graph.value?.files.find((f) => f.file_id === refFileId) ?? graph.value?.files[0];
  const matchedInput =
    files.value.find((f) => f.name === fileMeta?.name) ??
    files.value.find((f) => fileMeta?.name && f.name.endsWith(fileMeta.name)) ??
    files.value[0];
  const sqlText = matchedInput?.content ?? "";
  if (!sqlText.trim()) {
    repairError.value = t("lineageRepairNoSql");
    return;
  }
  repairBusy.value = true;
  try {
    const result = await lineageAiRepairScript({
      project_root: root.value,
      graph_id: graph.value?.id ?? "",
      file_id: fileMeta?.name ?? matchedInput?.name ?? refFileId,
      sql_text: sqlText,
    });
    repairCandidates.value = result.candidates;
    repairQuarantined.value = result.quarantined_count;
    repairCompleted.value = true;
  } catch (err) {
    repairError.value = err instanceof Error ? err.message : String(err);
  } finally {
    repairBusy.value = false;
  }
}

function acceptRepair(candidate: LineageAiRepairCandidate): void {
  if (graph.value) {
    const nextEdges = graph.value.edges.slice();
    const idx = nextEdges.findIndex((item) => item.id === candidate.edge.id);
    if (idx >= 0) {
      nextEdges[idx] = candidate.edge;
    } else {
      nextEdges.push(candidate.edge);
    }
    graph.value = { ...graph.value, edges: nextEdges };
  }
  repairCandidates.value = repairCandidates.value.filter(
    (item) => item.edge.id !== candidate.edge.id,
  );
  toast(t("lineageRepairAccepted"));
}

function rejectRepair(candidate: LineageAiRepairCandidate): void {
  repairCandidates.value = repairCandidates.value.filter(
    (item) => item.edge.id !== candidate.edge.id,
  );
  toast(t("lineageRepairRejected"));
}

const viewerFailed = ref(false);
const canvasRef = ref<InstanceType<typeof LineageGraphCanvas> | null>(null);
const searchInputRef = ref<HTMLInputElement | null>(null);

let viewerHandle: LineageViewerHandle | null = null;
let viewerMounting = false;
let viewerClosed = false;

const quality = computed(() => graph.value?.quality ?? null);
const edges = computed(() => graph.value?.edges ?? []);
const catalogTables = computed(() => overview.value?.tables ?? []);
const fileNameById = computed(() => new Map((graph.value?.files ?? []).map((f) => [f.file_id, f.name])));
const nodeNames = computed(() => new Map((graph.value?.nodes ?? []).map((n) => [n.id, n.name])));

const lg = useLineageGraph({
  graph, catalogTables, fileNameById, t,
  onFocusNodeSelected: (nodeId, switchToFlow) => {
    selectedNodeId.value = nodeId; selectedEdgeId.value = "";
    if (switchToFlow && canvasMode.value === "table") canvasMode.value = lastGraphLayout.value;
  },
  onFocusStepBack: (nodeId) => { selectedNodeId.value = nodeId; selectedEdgeId.value = ""; },
});

const {
  hideScriptNodes, issueFilter, includeInfoIssues, graphSearch, selectedBranchKey,
  focusNodeId, focusHistory, showAllLargeGraph, tablePage, hasScriptNodes, hasCatalog,
  workingGraph, workingNodeMap, catalogMatchMap, visibleIssues, branchCatalog,
  filterCounts, filteredTableRows, totalTablePages, pagedTableRows, focusedStats,
  graphViewportInfo, displayGraph, focusNodeInGraph, stepBackFocus, clearLocalFocus, resetForGraph,
} = lg;

const selectedEdge = computed(() =>
  (workingGraph.value?.edges ?? edges.value).find((e) => e.id === selectedEdgeId.value)
  ?? edges.value.find((e) => e.id === selectedEdgeId.value) ?? null,
);
const selectedNode = computed(() => graph.value?.nodes.find((n) => n.id === selectedNodeId.value) ?? null);
const selectedField = computed(() => selectedNode.value?.fields.find((f) => f.id === selectedFieldId.value) ?? null);
const selectedNodeMatch = computed(() => selectedNode.value && hasCatalog.value ? (catalogMatchMap.value.get(selectedNode.value.id) ?? null) : null);
const upstreamFormula = computed(() => selectedNode.value && selectedField.value ? traceColumnFormulaChain(graph.value, selectedNode.value.id, selectedField.value.id, "upstream", 10) : []);
const downstreamFormula = computed(() => selectedNode.value && selectedField.value ? traceColumnFormulaChain(graph.value, selectedNode.value.id, selectedField.value.id, "downstream", 10) : []);

const selectedNodeImpact = computed(() => {
  const node = selectedNode.value;
  const g = graph.value;
  if (!node || !g) return null;
  const upAdj = new Map<string, Set<string>>();
  const downAdj = new Map<string, Set<string>>();
  for (const edge of g.edges) {
    if (edge.source_node_id === edge.target_node_id) continue;
    let u = upAdj.get(edge.target_node_id);
    if (!u) { u = new Set(); upAdj.set(edge.target_node_id, u); }
    u.add(edge.source_node_id);
    let d = downAdj.get(edge.source_node_id);
    if (!d) { d = new Set(); downAdj.set(edge.source_node_id, d); }
    d.add(edge.target_node_id);
  }
  const bfs = (adj: Map<string, Set<string>>, start: string) => {
    const visited = new Set<string>();
    const queue: { id: string; depth: number }[] = [{ id: start, depth: 0 }];
    let direct = 0;
    let maxDepth = 0;
    while (queue.length) {
      const cur = queue.shift()!;
      const neighbors = adj.get(cur.id);
      if (!neighbors) continue;
      for (const nxt of neighbors) {
        if (nxt === start || visited.has(nxt)) continue;
        visited.add(nxt);
        const nextDepth = cur.depth + 1;
        if (nextDepth === 1) direct += 1;
        if (nextDepth > maxDepth) maxDepth = nextDepth;
        queue.push({ id: nxt, depth: nextDepth });
      }
    }
    return { direct, total: visited.size, maxDepth };
  };
  const up = bfs(upAdj, node.id);
  const down = bfs(downAdj, node.id);
  return {
    directUp: up.direct,
    transitiveUp: up.total,
    directDown: down.direct,
    transitiveDown: down.total,
    maxUpDepth: up.maxDepth,
    maxDownDepth: down.maxDepth,
  };
});
const fallbackEdges = computed(() => edges.value.slice(0, FALLBACK_LIMIT));
const edgeEndLabel = (edge: LineageEdge, side: "source" | "target") => formatEdgeEndLabel(edge, side, nodeNames.value);
const evidenceRefLabel = (ref: EvidenceRef) => formatEvidenceRefLabel(ref, fileNameById.value, t);
const issueWhere = (fileId: string | null, line: number | null) => formatIssueWhere(fileId, line, fileNameById.value, t);
const reviewEdgeLabel = computed(() => selectedEdge.value ? `${edgeEndLabel(selectedEdge.value, "source")} → ${edgeEndLabel(selectedEdge.value, "target")}` : "");
const fieldFlows = computed(() => {
  const node = selectedNode.value; const field = selectedField.value;
  if (!node || !field) return { upstream: 0, downstream: 0 };
  let upstream = 0; let downstream = 0;
  for (const e of edges.value) {
    if (e.target_node_id === node.id && e.target_field_id === field.id) upstream += 1;
    if (e.source_node_id === node.id && e.source_field_id === field.id) downstream += 1;
  }
  return { upstream, downstream };
});
const batchConfirmableEdges = computed(() => computeBatchConfirmableEdges(graph.value, canvasMode.value, filteredTableRows.value));

const wb = useLineageWorkbench({
  graph, displayGraph, filteredTableRows, batchConfirmableEdges, selectedEdge,
  selectedEdgeId, selectedNodeId, selectedFieldId, focusNodeId, workingNodeMap,
  nodeMetaMap: computed(() => nodeMetaMap.value), canvasMode, applyGraph,
  onAnalyzed: () => { sideCollapsed.value = true; },
});

const nodeMetaMap = computed(() => {
  const map = new Map<string, LineageNodeMeta>();
  for (const h of wb.catalogOverview.value?.hub_tables ?? []) map.set(h.table.toLowerCase(), { riskTier: h.risk_tier, hasPii: h.has_pii_risk });
  for (const pa of [...(wb.catalogOverview.value?.pii_propagation_alerts ?? []), ...(wb.activeEgo.value?.pii_alerts ?? [])]) {
    map.set(pa.target_table.toLowerCase(), { riskTier: map.get(pa.target_table.toLowerCase())?.riskTier, hasPii: true });
  }
  return map;
});
const swimlane = computed(() => {
  if (!displayGraph.value) return null;
  const focusName = focusNodeId.value ? (workingNodeMap.value.get(focusNodeId.value)?.name ?? "") : (wb.activeEgo.value?.focus_table ?? "");
  return computeLineageLayout(displayGraph.value, canvasMode.value === "swimlane" ? "swimlane" : "flow", nodeMetaMap.value, focusName);
});
const graphAdjacency = computed(() => displayGraph.value ? buildLineageAdjacency(displayGraph.value) : null);
const activeChain = computed(() => {
  const anchor = hoveredNodeId.value || selectedNodeId.value;
  if (!graphAdjacency.value || !anchor) return null;
  return traceConnectedChainFromAdj(graphAdjacency.value, anchor);
});
const isGraphView = computed(() => canvasMode.value === "flow" || canvasMode.value === "swimlane");
const focusBreadcrumbs = computed(() => {
  if (!focusNodeId.value) return [];
  return [...focusHistory.value, focusNodeId.value].map((id) => ({
    id,
    name: workingNodeMap.value.get(id)?.name ?? id,
  }));
});

const {
  files, csvMappings, busy, error, useAi, currentId, saveName, saved, staleInfo, savedQuery,
  actor, catalogOverview, catalogBusy, egoFocusQuery, egoHistory, egoDirection, egoDepth,
  egoMaxNodes, activeDomainFilter, activeEgo, aiQuestion, mermaidCopied, aiPromptCopied,
  briefCopied, pasteName, pasteContent, clearOpen, saveOpen, deleteOpen, deleteTarget,
  reviewOpen, reviewAction, reviewNote, reviewBusy, batchReviewBusy, root, providerReady,
  canReview, currentStale, visibleSaved, runHint, aiNotice, egoTableOptions, filteredHubTables,
  aiPromptText, copyMermaid, copyAiPrompt, copyEgoBrief, downloadSvg, downloadTableCsv,
  updateCsvMapping, onPick, addDroppedFiles, addPasted, analyze, refreshSaved, autoLoadLatestSaved,
  refreshStale, refreshCatalogOverview, runSearch, requestSave, confirmSave, openSaved,
  confirmDelete, requestReview, quickReviewEdge, confirmReview, batchConfirmCleanEdges, openEgoGraph,
} = wb;

function zoomIn(): void { zoomLevel.value = Math.min(2.2, Math.round((zoomLevel.value + 0.15) * 100) / 100); }
function zoomOut(): void { zoomLevel.value = Math.max(0.35, Math.round((zoomLevel.value - 0.15) * 100) / 100); }
function zoomFit(): void {
  const host = canvasRef.value?.swimlaneWrap; const lay = swimlane.value;
  zoomLevel.value = (!host || !lay || lay.width <= 0) ? 1 : Math.max(0.35, Math.round(Math.min(1, Math.max(320, host.clientWidth - 20) / lay.width) * 100) / 100);
}
function destroyViewer(): void { if (viewerHandle) { viewerHandle.destroy(); viewerHandle = null; } viewerFailed.value = false; }
async function syncViewer(forceRemount = false): Promise<void> {
  const next = displayGraph.value;
  if (!next || canvasMode.value !== "viewer") { if (!next) destroyViewer(); return; }
  if (forceRemount && viewerHandle) destroyViewer();
  if (viewerHandle) { viewerHandle.update(next); return; }
  if (viewerMounting) return;
  viewerMounting = true;
  await nextTick(); await new Promise<void>((r) => window.requestAnimationFrame(() => r()));
  const host = canvasRef.value?.viewerHost ?? null;
  if (!host || viewerClosed || canvasMode.value !== "viewer") { viewerMounting = false; return; }
  try {
    const handle = await mountLineageViewer(host, next, {
      onEdgeClick: (d) => { selectedEdgeId.value = d.edge.id ?? ""; selectedNodeId.value = ""; selectedFieldId.value = ""; },
      onNodeClick: (d) => { selectedNodeId.value = d.nodeId; selectedFieldId.value = ""; selectedEdgeId.value = ""; },
      onFieldClick: (d) => { selectedNodeId.value = d.nodeId; selectedFieldId.value = d.fieldId; selectedEdgeId.value = ""; },
    });
    viewerMounting = false;
    if (viewerClosed || !displayGraph.value || canvasMode.value !== "viewer") { handle.destroy(); return; }
    viewerHandle = handle; viewerFailed.value = handle.viewer === null;
    if (displayGraph.value !== next) handle.update(displayGraph.value);
  } catch { viewerMounting = false; viewerFailed.value = true; }
}
function applyGraph(next: LineageGraph): void {
  graph.value = next; resetForGraph();
  if (selectedEdgeId.value && !next.edges.some((e) => e.id === selectedEdgeId.value)) selectedEdgeId.value = "";
  if (selectedNodeId.value && !next.nodes.some((n) => n.id === selectedNodeId.value)) { selectedNodeId.value = ""; selectedFieldId.value = ""; }
  if (next.nodes.length > GRAPH_NODE_CAP && !wb.activeEgo.value) canvasMode.value = "table";
  void syncViewer(true);
}
function selectNode(nodeId: string): void {
  selectedNodeId.value = nodeId;
  selectedEdgeId.value = "";
  selectedFieldId.value = "";
}
function clearSelection(): void {
  selectedNodeId.value = "";
  selectedEdgeId.value = "";
  selectedFieldId.value = "";
}
function selectEdge(id: string): void { selectedEdgeId.value = id; selectedNodeId.value = ""; selectedFieldId.value = ""; }
function jumpBreadcrumb(idx: number): void {
  const crumbs = focusBreadcrumbs.value;
  if (idx < 0 || idx >= crumbs.length) return;
  const target = crumbs[idx].id;
  focusHistory.value = crumbs.slice(0, idx).map((c) => c.id);
  focusNodeId.value = target;
  selectedNodeId.value = target;
  selectedEdgeId.value = "";
}
function onSwitchSavedGraph(event: Event): void {
  const id = (event.target as HTMLSelectElement).value;
  if (!id) return;
  const entry = saved.value.find((s) => s.id === id);
  if (entry) void openSaved(entry);
}
async function onDropOnEmpty(event: DragEvent): Promise<void> {
  emptyDragOver.value = false;
  const list = event.dataTransfer?.files;
  if (!list || !list.length) return;
  const count = await addDroppedFiles(list);
  if (count <= 0) return;
  const hasCsv = files.value.some((f) => isCsvLikeFile(f.name));
  if (!hasCsv) {
    await analyze();
  } else {
    sideTab.value = "sources";
    sideCollapsed.value = false;
  }
}
async function onDropFilesFromSide(list: FileList): Promise<void> {
  await addDroppedFiles(list);
}
async function consumeFocusRequest(): Promise<void> {
  const target = lineageFocusTable.value.trim(); if (!target || !root.value) return;
  lineageFocusTable.value = ""; sideTab.value = "catalog"; canvasMode.value = lastGraphLayout.value; await openEgoGraph(target);
}
async function initProjectLineage(): Promise<void> {
  await refreshSaved();
  void refreshStale();
  void refreshCatalogOverview();
  if (lineageFocusTable.value.trim()) {
    await consumeFocusRequest();
  } else {
    await autoLoadLatestSaved();
  }
}
function onDocClick(): void {
  if (moreOpen.value) moreOpen.value = false;
}

function isEditableEl(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el || typeof el.tagName !== "string") return false;
  const tag = el.tagName.toLowerCase();
  return tag === "input" || tag === "textarea" || tag === "select" || el.isContentEditable === true;
}

function onLineageKey(event: KeyboardEvent): void {
  const meta = event.ctrlKey || event.metaKey;
  if (meta && event.key.toLowerCase() === "f" && graph.value) {
    event.preventDefault();
    searchInputRef.value?.focus();
    searchInputRef.value?.select();
    return;
  }

  if (meta || event.altKey || isEditableEl(event.target) || !isGraphView.value || !graph.value) return;
  if (event.key === "=" || event.key === "+") { event.preventDefault(); zoomIn(); }
  else if (event.key === "-") { event.preventDefault(); zoomOut(); }
  else if (event.key === "0") { event.preventDefault(); zoomFit(); }
}

watch([selectedNodeId, selectedEdgeId, selectedFieldId], ([n, e, f]) => { if (n || e || f) detailCollapsed.value = false; });
watch(canvasMode, (mode) => {
  if (mode === "flow" || mode === "swimlane") lastGraphLayout.value = mode;
});
watch([canvasMode, () => displayGraph.value?.nodes.length], () => {
  if (canvasMode.value === "flow" || canvasMode.value === "swimlane") void nextTick(() => zoomFit());
  else if (canvasMode.value === "viewer") void syncViewer(true);
});
watch(files, (list) => {
  for (const f of list) {
    if (isCsvLikeFile(f.name) && !csvMappings.value[f.id]) {
      const cfg = inspectCsvFileData(f.content);
      if (cfg) csvMappings.value = { ...csvMappings.value, [f.id]: cfg };
    }
  }
}, { deep: true });
watch(root, () => { void initProjectLineage(); });
watch(lineageFocusTable, () => { void consumeFocusRequest(); });
const dismissStops = [
  registerDismissable({ active: () => moreOpen.value, priority: 120, onDismiss: () => { moreOpen.value = false; } }),
  registerDismissable({ active: () => aiPanelOpen.value, priority: 110, onDismiss: () => { aiPanelOpen.value = false; } }),
  registerDismissable({ active: () => qualityOpen.value, priority: 105, onDismiss: () => { qualityOpen.value = false; } }),
  registerDismissable({ active: () => Boolean(focusNodeId.value), priority: 90, onDismiss: () => { stepBackFocus(); } }),
  registerDismissable({ active: () => !detailCollapsed.value, priority: 80, onDismiss: () => { detailCollapsed.value = true; } }),
];

function quoteLineageIdent(name: string): string {
  const driver = (activeConnection.value?.type_key ?? "").toLowerCase();
  if (driver === "mysql" || driver === "doris") return `\`${name.replace(/\`/g, "\`\`")}\``;
  if (driver === "sqlserver" || driver === "mssql") return `[${name.replace(/]/g, "]]")}]`;
  return `"${name.replace(/"/g, '""')}"`;
}

function verifyNodeInQuery(tableName: string): void {
  const trimmed = tableName.trim();
  if (!trimmed) return;
  const quoted = trimmed.split(".").map((part) => quoteLineageIdent(part)).join(".");
  useQueryPreset(`SELECT * FROM ${quoted} LIMIT 50;`);
  go("query");
}

async function copyNodeLineageContext(): Promise<void> {
  const node = selectedNode.value;
  const g = graph.value;
  if (!node || !g) return;
  const nodeById = new Map(g.nodes.map((n) => [n.id, n]));
  const upstreamNames = new Set<string>();
  const downstreamNames = new Set<string>();
  for (const edge of g.edges) {
    if (edge.target_node_id === node.id && edge.source_node_id !== node.id) {
      const src = nodeById.get(edge.source_node_id);
      if (src) upstreamNames.add(src.name);
    }
    if (edge.source_node_id === node.id && edge.target_node_id !== node.id) {
      const dst = nodeById.get(edge.target_node_id);
      if (dst) downstreamNames.add(dst.name);
    }
  }
  const lines: string[] = [
    `## ${node.schema ? `${node.schema}.${node.name}` : node.name} (${kindLabel(node.kind)})`,
  ];
  if (node.description) lines.push(node.description);
  const imp = selectedNodeImpact.value;
  const upSummary = imp ? `${imp.directUp} direct / ${imp.transitiveUp} transitive` : String(upstreamNames.size);
  const downSummary = imp ? `${imp.directDown} direct / ${imp.transitiveDown} transitive` : String(downstreamNames.size);
  lines.push(`- Upstream (${upSummary}): ${upstreamNames.size ? Array.from(upstreamNames).join(", ") : "—"}`);
  lines.push(`- Downstream (${downSummary}): ${downstreamNames.size ? Array.from(downstreamNames).join(", ") : "—"}`);
  if (node.fields.length) {
    lines.push("", `### Columns (${Math.min(node.fields.length, 40)} / ${node.fields.length})`);
    for (const field of node.fields.slice(0, 40)) {
      const dtype = field.data_type ? ` (${field.data_type})` : "";
      const desc = field.description ? ` — ${field.description}` : "";
      lines.push(`- ${field.name}${dtype}${desc}`);
    }
  }
  try {
    await copyText(lines.join("\n"));
    toast(t("lineageNodeContextCopied", node.name));
  } catch {
    toast(t("lineageNodeContextCopyFailed"));
  }
}

onMounted(() => {
  window.addEventListener("click", onDocClick);
  window.addEventListener("keydown", onLineageKey);
  void initProjectLineage();
});
onBeforeUnmount(() => {
  for (const stop of dismissStops) stop();
  window.removeEventListener("click", onDocClick);
  window.removeEventListener("keydown", onLineageKey);
  viewerClosed = true;
  destroyViewer();
});
</script>

<template>
  <div class="canvas-container fluid-wide lineage-page">
    <section v-if="!lineageEnabled" class="lineage-notice">
      <div><strong>{{ t("lineageDisabledTitle") }}</strong><p class="section-note">{{ t("lineageDisabledDesc") }}</p></div>
      <button class="btn btn-sm" type="button" @click="state.settingsOpen = true">{{ t("lineageOpenSettings") }}</button>
    </section>

    <template v-else>
      <header class="lineage-topbar">
        <div class="lineage-topbar-left">
          <button
            class="btn btn-sm"
            :class="{ active: !sideCollapsed }"
            type="button"
            :aria-pressed="!sideCollapsed"
            @click="sideCollapsed = !sideCollapsed"
          >
            <Icon name="file" :size="13" />
            <span>{{ t("lineageImportBtn") }}</span>
          </button>
          <select
            v-if="saved.length"
            class="select lineage-graph-switcher"
            :value="currentId"
            :aria-label="t('lineageSwitchGraph')"
            @change="onSwitchSavedGraph"
          >
            <option v-if="!currentId" value="">{{ graph ? graph.name : t("lineageSwitchGraph") }}</option>
            <option v-for="item in saved" :key="item.id" :value="item.id">
              {{ item.name }} ({{ item.node_count }} / {{ item.edge_count }})
            </option>
          </select>
          <span v-else class="lineage-topbar-title">{{ graph ? graph.name : t("lineageTitle") }}</span>
          <span v-if="graph" class="section-note tabular lineage-topbar-meta">
            {{ t("lineageGraphMeta", graph.nodes.length, graph.edges.length) }}
          </span>
        </div>

        <div v-if="graph" class="lineage-mode-pills">
          <button
            type="button"
            class="export-aikb-pill"
            :class="{ active: isGraphView }"
            @click="canvasMode = lastGraphLayout"
          >
            <Icon name="lineage" :size="12" />
            <span>{{ t("lineageModeGraph") }}</span>
          </button>
          <button
            type="button"
            class="export-aikb-pill"
            :class="{ active: canvasMode === 'table' }"
            @click="canvasMode = 'table'"
          >
            <Icon name="table" :size="12" />
            <span>{{ t("lineageModeTable") }}</span>
          </button>
        </div>

        <div class="lineage-topbar-right">
          <button
            v-if="quality"
            type="button"
            class="lineage-health-pill tabular"
            :class="{ active: qualityOpen, 'has-warn': quality.issues_count > 0 || quality.conflicts > 0 }"
            @click="qualityOpen = !qualityOpen"
          >
            <Icon :name="quality.issues_count > 0 ? 'alert' : 'check'" :size="12" />
            <span>{{ t("lineageQualitySummary", quality.edges_parsed, quality.edges_review_required) }}</span>
          </button>
          <button class="btn btn-sm btn-quiet" type="button" :disabled="!graph" @click="copyMermaid()">
            <Icon :name="mermaidCopied ? 'check' : 'copy'" :size="12" />
            <span>{{ mermaidCopied ? t("lineageExportCopied") : t("lineageExportMermaid") }}</span>
          </button>
          <button class="btn btn-sm btn-primary" type="button" :disabled="!graph || busy" @click="requestSave">
            <Icon name="download" :size="12" />
            <span>{{ t("lineageSave") }}</span>
          </button>
          <button
            class="btn btn-sm btn-quiet"
            type="button"
            :aria-pressed="!detailCollapsed"
            @click="detailCollapsed = !detailCollapsed"
          >
            <Icon name="search" :size="12" />
            <span>{{ t("lineageDetailToggleShort") }}</span>
          </button>
          <div class="lineage-more-wrap" @click.stop>
            <button class="btn btn-sm btn-quiet" type="button" :aria-expanded="moreOpen" @click="moreOpen = !moreOpen">
              <span>{{ t("lineageMoreActions") }} ⋯</span>
            </button>
            <div v-if="moreOpen" class="lineage-more-menu">
              <button
                v-if="isGraphView"
                type="button"
                class="lineage-more-item"
                :disabled="!graph || !graph.id || !batchConfirmableEdges.length || batchReviewBusy"
                @click="moreOpen = false; batchConfirmCleanEdges()"
              >
                <Icon name="check" :size="13" />
                <span>{{ t("lineageBatchConfirmBtn", batchConfirmableEdges.length) }}</span>
              </button>
              <button type="button" class="lineage-more-item" :disabled="feedbackLoading" @click="openFeedbackPreview">
                <Icon name="sparkles" :size="13" />
                <span>{{ t("lineageFeedbackBtn") }}</span>
              </button>
              <button type="button" class="lineage-more-item" :disabled="!graph" @click="moreOpen = false; copyMermaid()">
                <Icon name="copy" :size="13" />
                <span>{{ mermaidCopied ? t("lineageExportCopied") : t("lineageExportMermaid") }}</span>
              </button>
              <button type="button" class="lineage-more-item" :disabled="!graph" @click="moreOpen = false; downloadSvg()">
                <Icon name="download" :size="13" />
                <span>{{ t("lineageExportSvg") }}</span>
              </button>
              <button type="button" class="lineage-more-item" :disabled="!graph" @click="moreOpen = false; aiPanelOpen = !aiPanelOpen">
                <Icon name="sparkles" :size="13" />
                <span>{{ t("lineageAiOpen") }}</span>
              </button>
              <button type="button" class="lineage-more-item" :disabled="!graph" @click="moreOpen = false; canvasMode = 'viewer'">
                <Icon name="grid" :size="13" />
                <span>{{ t("lineageModeViewer") }}</span>
              </button>
            </div>
          </div>
        </div>
      </header>

      <section v-if="quality && qualityOpen" class="lineage-report lineage-report-compact">
        <div class="lineage-report-chips">
          <span class="badge lineage-chip"><Icon name="file" :size="12" /><span>{{ t("lineageQualityFiles", quality.files_parsed, quality.files_total) }}</span></span>
          <span v-if="quality.files_unparsed > 0" class="badge lineage-chip lineage-chip-warn"><Icon name="alert" :size="12" /><span>{{ t("lineageQualityUnparsed", quality.files_unparsed) }}</span></span>
          <span class="badge lineage-chip lineage-chip-parsed"><Icon name="check" :size="12" /><span>{{ t("lineageQualityParsed", quality.edges_parsed) }}</span></span>
          <span class="badge lineage-chip lineage-chip-inferred"><Icon name="sparkles" :size="12" /><span>{{ t("lineageQualityInferred", quality.edges_inferred) }}</span></span>
          <span class="badge lineage-chip lineage-chip-review"><Icon name="issue" :size="12" /><span>{{ t("lineageQualityReview", quality.edges_review_required) }}</span></span>
          <span v-if="quality.conflicts > 0" class="badge lineage-chip lineage-chip-warn"><Icon name="alert" :size="12" /><span>{{ t("lineageQualityConflicts", quality.conflicts) }}</span></span>
          <span v-if="quality.ambiguities > 0" class="badge lineage-chip lineage-chip-warn"><Icon name="alert" :size="12" /><span>{{ t("lineageQualityAmbiguities", quality.ambiguities) }}</span></span>
          <span v-if="quality.issues_count > 0" class="badge lineage-chip lineage-chip-warn"><Icon name="issue" :size="12" /><span>{{ t("lineageQualityIssues", quality.issues_count) }}</span></span>
        </div>
        <p v-if="aiNotice" class="lineage-ai-notice" role="status"><Icon name="alert" :size="12" /><span>{{ aiNotice }}</span></p>
      </section>

      <ErrorBanner v-if="error" :summary="error" />

      <section v-if="currentStale" class="lineage-stale" role="status">
        <div class="lineage-stale-main">
          <strong class="lineage-stale-title"><Icon name="alert" :size="13" /><span>{{ t("lineageStaleTitle") }}</span></strong>
          <p class="section-note">{{ t("lineageStaleBody", currentStale.changed_files.length) }}</p>
        </div>
        <button class="btn btn-sm" type="button" :disabled="busy || !files.length" @click="analyze(currentId)">
          <Icon name="scan" :size="12" />
          <span>{{ t("lineageStaleReanalyze") }}</span>
        </button>
      </section>

      <div class="lineage-work" :class="{ 'side-collapsed': sideCollapsed, 'detail-collapsed': detailCollapsed }">
        <LineageSourcePanel
          v-show="!sideCollapsed"
          v-model:side-tab="sideTab" v-model:paste-name="pasteName" v-model:paste-content="pasteContent"
          v-model:use-ai="useAi" v-model:saved-query="savedQuery" v-model:ego-focus-query="egoFocusQuery"
          v-model:ego-direction="egoDirection" v-model:ego-depth="egoDepth" v-model:ego-max-nodes="egoMaxNodes"
          v-model:active-domain-filter="activeDomainFilter"
          :busy="busy" :error="error" :files="files" :csv-mappings="csvMappings" :provider-ready="providerReady"
          :run-hint="runHint" :saved="saved" :visible-saved="visibleSaved" :current-id="currentId" :stale-info="staleInfo"
          :catalog-overview="catalogOverview" :catalog-busy="catalogBusy" :ego-table-options="egoTableOptions"
          :ego-history="egoHistory" :active-ego="activeEgo" :filtered-hub-tables="filteredHubTables" :lang="state.lang"
          @pick-files="onPick" @drop-files="onDropFilesFromSide" @clear-files="files.length && (clearOpen = true)"
          @remove-file="files = files.filter((f) => f.id !== $event)"
          @add-pasted="addPasted" @analyze="analyze()" @search-saved="runSearch" @open-saved="openSaved"
          @delete-saved="(entry) => { deleteTarget = entry; deleteOpen = true; }" @refresh-catalog="refreshCatalogOverview"
          @open-ego="openEgoGraph" @update-csv-mapping="updateCsvMapping"
        />

        <section class="lineage-main">
          <div
            v-if="!graph"
            class="lineage-empty lineage-empty-dropzone"
            :class="{ 'is-drag-over': emptyDragOver }"
            @dragover.prevent="emptyDragOver = true"
            @dragleave.self="emptyDragOver = false"
            @drop.prevent="onDropOnEmpty"
          >
            <Icon name="link" :size="24" />
            <strong>{{ emptyDragOver ? t("lineageDropActive") : t("lineageEmptyTitle") }}</strong>
            <p class="section-note">{{ t("lineageDropTitle") }}</p>
            <div class="lineage-empty-actions">
              <button v-if="files.length" type="button" class="btn btn-sm btn-primary" :disabled="busy" @click="analyze()">
                <Icon name="play" :size="12" />
                <span>{{ busy ? t("loading") : t("lineageAnalyze") }} ({{ files.length }})</span>
              </button>
              <button type="button" class="btn btn-sm" :class="{ 'btn-primary': !files.length }" @click="sideCollapsed = false; sideTab = 'sources'">
                <Icon name="file" :size="12" />
                <span>{{ t("lineagePickFiles") }}</span>
              </button>
            </div>
          </div>

          <template v-else>
            <div v-if="activeEgo" class="lineage-ego-banner tabular" role="status">
              <div class="lineage-ego-banner-text">
                <Icon :name="activeEgo.truncated_nodes > 0 ? 'alert' : 'link'" :size="13" />
                <span>{{ t("lineageEgoBanner", activeEgo.focus_table, activeEgo.rendered_nodes, activeEgo.matched_nodes, activeEgo.max_depth, activeEgo.truncated_nodes) }}</span>
                <span v-if="activeEgo.focus_layer" class="badge lineage-chip mono">{{ activeEgo.focus_layer }}</span>
                <span v-if="activeEgo.risk_tier" class="badge lineage-chip mono">{{ activeEgo.risk_tier }}</span>
                <span v-if="activeEgo.pii_alerts?.length" class="badge lineage-chip lineage-chip-warn">{{ t("lineageHealthPiiAlerts", activeEgo.pii_alerts.length) }}</span>
              </div>
              <button v-if="activeEgo.impact_brief_markdown" type="button" class="btn btn-sm" @click="copyEgoBrief()"><Icon name="copy" :size="12" /><span>{{ briefCopied ? t("lineageEgoBriefCopied") : t("lineageEgoCopyBrief") }}</span></button>
            </div>

            <div v-if="aiPanelOpen" class="lineage-ai-panel">
              <div class="lineage-ai-head">
                <strong>{{ t("lineageAiTitle") }}</strong>
                <div class="lineage-head-actions">
                  <button v-if="activeEgo?.focus_table" class="btn btn-sm" type="button" @click="openTable(activeEgo.focus_table)">{{ t("lineageOpenFocusTable") }}</button>
                  <button class="btn btn-sm btn-primary" type="button" @click="copyAiPrompt"><span>{{ aiPromptCopied ? t("lineageAiCopied") : t("lineageAiCopy") }}</span></button>
                  <button class="btn btn-sm btn-quiet" type="button" @click="aiPanelOpen = false"><Icon name="close" :size="12" /></button>
                </div>
              </div>
              <div v-if="activeEgo" class="lineage-ai-scope mono">{{ t("lineageAiScopeSummary", activeEgo.focus_table, activeEgo.graph.nodes.length, activeEgo.graph.edges.length, egoDepth, activeEgo.pii_alerts?.length ?? 0) }}</div>
              <div class="lineage-ai-chips">
                <button v-for="k in ['lineageAiPresetImpact', 'lineageAiPresetPii', 'lineageAiPresetCycle', 'lineageAiPresetChecklist']" :key="k" type="button" class="export-aikb-pill" @click="aiQuestion = t(k)">{{ t(k) }}</button>
              </div>
              <input v-model="aiQuestion" class="input" type="text" :placeholder="t('lineageAiPlaceholder')" />
              <pre class="lineage-ai-preview mono">{{ aiPromptText }}</pre>
            </div>

            <div v-if="focusedStats" class="lineage-focus-bar">
              <div class="lineage-focus-bar-left">
                <button type="button" class="btn btn-sm" @click="stepBackFocus">←</button>
                <nav class="lineage-breadcrumbs" aria-label="Lineage focus path">
                  <button type="button" class="lineage-crumb" @click="clearLocalFocus">{{ t("lineageBreadcrumbAll") }}</button>
                  <template v-for="(crumb, idx) in focusBreadcrumbs" :key="`${crumb.id}-${idx}`">
                    <span class="lineage-crumb-sep">›</span>
                    <button
                      type="button"
                      class="lineage-crumb mono"
                      :class="{ active: idx === focusBreadcrumbs.length - 1 }"
                      @click="jumpBreadcrumb(idx)"
                    >
                      {{ crumb.name }}
                    </button>
                  </template>
                </nav>
              </div>
              <span class="section-note tabular">{{ t("lineageFocusFullMeta", focusedStats.upstreamCount, focusedStats.downstreamCount, focusedStats.graph.edges.length) }}</span>
            </div>

            <div class="lineage-unified-toolbar">
              <div class="lineage-filter-group">
                <button type="button" class="lineage-history-chip" :class="{ active: issueFilter === 'all' }" @click="issueFilter = 'all'">{{ t("lineageIssueFilterAll", filterCounts.all) }}</button>
                <button type="button" class="lineage-history-chip" :class="{ active: issueFilter === 'problems', 'is-problem-chip': filterCounts.problems > 0 }" @click="issueFilter = 'problems'">{{ t("lineageIssueFilterProblems", filterCounts.problems) }}</button>
                <label v-if="issueFilter === 'problems'" class="lineage-history-chip lineage-info-toggle" :class="{ active: includeInfoIssues }"><input v-model="includeInfoIssues" type="checkbox" class="lineage-info-checkbox" /><span>{{ t("lineageFilterIncludeInfo") }}</span></label>
                <button type="button" class="lineage-history-chip" :class="{ active: issueFilter === 'review' }" @click="issueFilter = 'review'">{{ t("lineageIssueFilterReview", filterCounts.review) }}</button>
                <button type="button" class="lineage-history-chip" :class="{ active: issueFilter === 'verified' }" @click="issueFilter = 'verified'">{{ t("lineageIssueFilterVerified", filterCounts.verified) }}</button>
                <button v-if="hasCatalog" type="button" class="lineage-history-chip" :class="{ active: issueFilter === 'unmatched', 'is-ghost-chip': filterCounts.unmatched > 0 }" @click="issueFilter = 'unmatched'">{{ t("lineageFilterUnmatched", filterCounts.unmatched) }}</button>
                <button v-if="isGraphView" type="button" class="lineage-history-chip" :class="{ active: nodeRiskFilter === 'risk' }" @click="nodeRiskFilter = nodeRiskFilter === 'risk' ? 'all' : 'risk'">{{ t("lineageQuickFilterRisk") }}</button>
                <button v-if="hasScriptNodes" type="button" class="lineage-history-chip" :class="{ active: hideScriptNodes }" @click="hideScriptNodes = !hideScriptNodes">{{ t("lineageHideScriptNodes") }}</button>
              </div>
              <div class="lineage-search-group">
                <select v-if="branchCatalog.branches.length > 1" v-model="selectedBranchKey" class="select lineage-branch-select" :aria-label="t('lineageBranchSelect')">
                  <option value="all">{{ t("lineageBranchAll", branchCatalog.branches.length) }}</option>
                  <option v-for="b in branchCatalog.branches" :key="b.key" :value="b.key">{{ b.label }} ({{ b.edgeCount }}{{ b.problemCount ? ` · ⚠${b.problemCount}` : "" }})</option>
                </select>
                <input ref="searchInputRef" v-model="graphSearch" type="text" class="input lineage-graph-search" :placeholder="t('lineageGraphSearchPlaceholder')" />
              </div>
            </div>

            <div v-if="issueFilter === 'problems' && visibleIssues.length > 0" class="lineage-issues-strip">
              <div class="lineage-issues-strip-head"><Icon name="alert" :size="13" /><span>{{ t("lineageIssuesStripTitle", visibleIssues.length) }}</span></div>
              <div class="lineage-issues-strip-list">
                <div v-for="iss in visibleIssues.slice(0, 12)" :key="iss.id" class="lineage-issue-pill-row">
                  <span class="badge" :class="iss.severity === 'error' ? 'is-danger' : iss.severity === 'warning' ? 'is-warn' : 'is-muted'">{{ severityLabel(iss.severity) }} · {{ iss.code }}</span>
                  <span v-if="issueWhere(iss.file_id, iss.line)" class="mono">{{ issueWhere(iss.file_id, iss.line) }}</span>
                  <span>{{ iss.message }}</span>
                </div>
              </div>
            </div>

            <div v-if="canvasMode !== 'table' && graphViewportInfo.truncated" class="lineage-cap-banner">
              <span>{{ t("lineageCapNotice", graphViewportInfo.totalNodes, GRAPH_NODE_CAP) }}</span>
              <div class="lineage-cap-actions">
                <button type="button" class="btn btn-sm btn-primary" @click="canvasMode = 'table'">{{ t("lineageSwitchToTable") }}</button>
                <button type="button" class="btn btn-sm" @click="showAllLargeGraph = true">{{ t("lineageShowAllNodes", graphViewportInfo.totalNodes) }}</button>
              </div>
            </div>

            <LineageBranchTable
              v-if="canvasMode === 'table'" v-model:table-page="tablePage"
              :rows="pagedTableRows" :total-rows="filteredTableRows.length" :branch-count="branchCatalog.branches.length"
              :problem-edge-count="filterCounts.problemEdges" :selected-edge-id="selectedEdgeId" :selected-branch-key="selectedBranchKey"
              :total-table-pages="totalTablePages" :can-batch-confirm="Boolean(graph.id)" :can-review="canReview" :review-busy="reviewBusy"
              :batch-confirm-count="batchConfirmableEdges.length"
              :batch-review-busy="batchReviewBusy" :has-catalog="hasCatalog" :match-by-node-id="catalogMatchMap" :status-label="statusLabel"
              @batch-confirm="batchConfirmCleanEdges" @export-csv="downloadTableCsv" @select-edge="selectEdge"
              @quick-review="quickReviewEdge"
              @toggle-branch="selectedBranchKey = $event" @focus-node="focusNodeInGraph($event, true)" @open-table="openTable"
            />

            <LineageGraphCanvas
              ref="canvasRef"
              v-model:canvas-mode="canvasMode"
              v-model:legend-open="legendOpen"
              v-model:zoom-level="zoomLevel"
              v-model:hovered-node-id="hoveredNodeId"
              :swimlane="swimlane"
              :node-risk-filter="nodeRiskFilter"
              :selected-node-id="selectedNodeId"
              :active-chain="activeChain"
              :has-catalog="hasCatalog"
              :match-by-node-id="catalogMatchMap"
              :viewer-failed="viewerFailed"
              :fallback-edges="fallbackEdges"
              :selected-edge-id="selectedEdgeId"
              :edge-end-label="edgeEndLabel"
              :status-icon="statusIcon"
              :status-label="statusLabel"
              @zoom-out="zoomOut"
              @zoom-in="zoomIn"
              @zoom-fit="zoomFit"
              @select-node="selectNode"
              @focus-node="focusNodeInGraph($event, false)"
              @select-edge="selectEdge"
              @clear-selection="clearSelection"
            />
          </template>
        </section>

        <LineageDetailDrawer
          v-show="!detailCollapsed" v-model:actor="actor" v-model:selected-field-id="selectedFieldId"
          :selected-edge="selectedEdge" :selected-node="selectedNode" :selected-field="selectedField"
          :can-review="canReview" :review-busy="reviewBusy" :root="root" :busy="busy" :lang="state.lang"
          :field-flows="fieldFlows" :has-catalog="hasCatalog" :selected-node-match="selectedNodeMatch" :node-impact="selectedNodeImpact"
          :upstream-formula="upstreamFormula" :downstream-formula="downstreamFormula"
          :edge-end-label="edgeEndLabel" :evidence-ref-label="evidenceRefLabel" :relation-label="relationLabel"
          :transform-label="transformLabel" :evidence-label="evidenceLabel" :confidence-label="confidenceLabel"
          :status-label="statusLabel" :status-icon="statusIcon" :kind-label="kindLabel" :origin-label="originLabel"
          :repair-busy="repairBusy" :repair-error="repairError" :repair-candidates="repairCandidates"
          :repair-quarantined="repairQuarantined" :repair-completed="repairCompleted"
          @request-review="requestReview" @open-ego="openEgoGraph" @open-table="openTable"
          @verify-in-query="verifyNodeInQuery" @copy-node-context="copyNodeLineageContext"
          @request-repair="requestRepair" @accept-repair="acceptRepair" @reject-repair="rejectRepair"
        />
      </div>
    </template>

    <LineageModals
      v-model:clear-open="clearOpen" v-model:save-open="saveOpen" v-model:save-name="saveName"
      v-model:delete-open="deleteOpen" v-model:review-open="reviewOpen" v-model:review-note="reviewNote"
      v-model:feedback-open="feedbackOpen" v-model:apply-comments="applyComments" v-model:apply-sensitivity="applySensitivity"
      :files-count="files.length" :node-count="graph?.nodes.length ?? 0" :edge-count="graph?.edges.length ?? 0"
      :root="root" :delete-target="deleteTarget" :review-action="reviewAction"
      :review-edge-label="reviewEdgeLabel" :review-busy="reviewBusy"
      :feedback-plan="feedbackPlan" :feedback-loading="feedbackLoading"
      :feedback-busy="feedbackBusy" :feedback-error="feedbackError"
      @cancel-review="reviewOpen = false; reviewAction = ''"
      @confirm-clear="clearOpen = false; files = []" @confirm-save="confirmSave"
      @confirm-delete="confirmDelete" @confirm-review="confirmReview"
      @confirm-feedback="confirmFeedback"
    />
  </div>
</template>
