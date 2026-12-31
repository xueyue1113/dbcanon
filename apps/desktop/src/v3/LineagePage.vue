<script setup lang="ts">
import { computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import GovSwitch from "./GovSwitch.vue";
import {
  activeSecurityAudit,
  lineageAiRepairScript,
  lineageFeedbackApply,
  lineageFeedbackPreview,
  type ActiveSecurityAuditPayloadView,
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
import { downloadBlob, tryCopyText } from "./clipboard";
import { hasOpenModal } from "./useModal";
import { useQueryPreset } from "./queryBus";
import { askAiWithContext } from "./aiBus";
import {
  activeConnection,
  consumePendingLineageSql,
  go,
  lineageEnabled,
  lineageFocusTable,
  loadOverview,
  openTable,
  overview,
  pendingLineageSql,
  showToast,
  state,
  t,
  toast,
} from "./state";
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
type LineageInspector = "" | "path" | "bookmarks" | "topology" | "taint" | "prompt";
const activeInspector = ref<LineageInspector>("");
const taintBusy = ref(false);
const taintAudit = ref<ActiveSecurityAuditPayloadView | null>(null);
const taintError = ref("");

async function loadTaintAudit(): Promise<void> {
  if (!root.value) return;
  taintBusy.value = true;
  taintError.value = "";
  try {
    taintAudit.value = await activeSecurityAudit(root.value, null);
  } catch (err) {
    taintError.value = err instanceof Error ? err.message : t("lineageTaintLoadFailed");
  } finally {
    taintBusy.value = false;
  }
}

function toggleInspector(tab: Exclude<LineageInspector, "">): void {
  const next: LineageInspector = activeInspector.value === tab ? "" : tab;
  activeInspector.value = next;
  if (next === "taint") void loadTaintAudit();
}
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
const sideCollapsed = ref(typeof window !== "undefined" && window.innerWidth <= 1360);
const detailCollapsed = ref(true);
const repairBusy = ref(false);
const repairError = ref("");
const repairNeedSql = ref(false);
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

async function requestRepair(edge: LineageEdge, overrideSql?: string): Promise<void> {
  repairError.value = "";
  repairNeedSql.value = false;
  repairCandidates.value = [];
  repairQuarantined.value = 0;
  repairCompleted.value = false;
  const refFileId = edge.evidence_refs[0]?.file_id ?? "";
  const fileMeta = graph.value?.files.find((f) => f.file_id === refFileId) ?? graph.value?.files[0];
  const matchedInput = fileMeta?.name
    ? (files.value.find((f) => f.name === fileMeta.name) ??
      files.value.find((f) => f.name.endsWith(fileMeta.name)))
    : undefined;
  const edgeExtra = edge as unknown as Record<string, unknown>;
  const edgeInlineSql = [
    edgeExtra.sql,
    edgeExtra.snippet,
    edgeExtra.transform,
    edgeExtra.raw_sql,
    edge.source_expression,
  ].find((item): item is string => typeof item === "string" && item.trim().length > 0) ?? "";
  const sqlText = (overrideSql ?? "").trim() || matchedInput?.content || edgeInlineSql;
  if (!sqlText.trim()) {
    repairNeedSql.value = true;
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
  const wasSaved = Boolean(graph.value?.id);
  if (graph.value) {
    const nextEdges = graph.value.edges.slice();
    const idx = nextEdges.findIndex((item) => item.id === candidate.edge.id);
    if (idx >= 0) {
      nextEdges[idx] = candidate.edge;
    } else {
      nextEdges.push(candidate.edge);
    }
    graph.value = { ...graph.value, edges: nextEdges };
    graphDirty.value = true;
  }
  repairCandidates.value = repairCandidates.value.filter(
    (item) => item.edge.id !== candidate.edge.id,
  );
  if (wasSaved) {
    showToast(t("lineageRepairAcceptedUnsaved"), { tone: "warn" });
  } else {
    toast(t("lineageRepairAccepted"));
  }
}

async function saveRepairedGraph(): Promise<void> {
  if (!graph.value) return;
  if (graph.value.id && (saveName.value.trim() || graph.value.name.trim())) {
    if (!saveName.value.trim()) saveName.value = graph.value.name.trim();
    await confirmSave();
    return;
  }
  requestSave();
}

function analyzePasted(): void {
  const before = files.value.length;
  addPasted();
  if (files.value.length > before) {
    void analyze();
  }
}

function rejectRepair(candidate: LineageAiRepairCandidate): void {
  repairCandidates.value = repairCandidates.value.filter(
    (item) => item.edge.id !== candidate.edge.id,
  );
  toast(t("lineageRepairRejected"));
}

const viewerFailed = ref(false);
const aiCleanedOpen = ref(false);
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
  focusNodeId, focusHistory, hopLimit, showAllLargeGraph, tablePage, hasScriptNodes, hasCatalog,
  workingGraph, workingNodeMap, catalogMatchMap, visibleIssues, branchCatalog,
  filterCounts, filteredTableRows, totalTablePages, pagedTableRows, focusedStats,
  graphViewportInfo, displayGraph, focusNodeInGraph, stepBackFocus, clearLocalFocus, resetForGraph,
} = lg;

const HOP_OPTIONS: Array<number | null> = [1, 2, 3, null];

function setHopLimit(hops: number | null): void {
  hopLimit.value = hops;
  if (hops !== null && !focusNodeId.value && selectedNodeId.value) {
    focusNodeInGraph(selectedNodeId.value, false);
  }
}

function handleSetPathEndpoint(nodeId: string): void {
  if (!pathSourceId.value || pathSourceId.value === nodeId) {
    pathSourceId.value = nodeId;
    if (pathTargetId.value === nodeId) pathTargetId.value = "";
  } else {
    pathTargetId.value = nodeId;
  }
  activeInspector.value = "path";
}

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

function inferLayerFromName(name: string): string {
  const lower = name.toLowerCase();
  const bare = lower.includes(".") ? lower.split(".").pop() ?? lower : lower;
  for (const prefix of ["ods", "dwd", "dws", "ads", "dim", "dm", "stg", "raw", "mart"]) {
    if (bare.startsWith(`${prefix}_`) || lower.startsWith(`${prefix}.`)) return prefix.toUpperCase();
  }
  return "OTHER";
}

const selectedNodeImpactDetails = computed(() => {
  const node = selectedNode.value;
  const g = graph.value;
  if (!node || !g) return null;
  const nodeById = new Map(g.nodes.map((n) => [n.id, n]));
  const upDirect = new Set<string>();
  const downAdj = new Map<string, Set<string>>();
  for (const edge of g.edges) {
    if (edge.source_node_id === edge.target_node_id) continue;
    if (edge.target_node_id === node.id) upDirect.add(edge.source_node_id);
    let d = downAdj.get(edge.source_node_id);
    if (!d) { d = new Set(); downAdj.set(edge.source_node_id, d); }
    d.add(edge.target_node_id);
  }
  const directUpNames = Array.from(upDirect).map((id) => nodeById.get(id)?.name ?? id);
  const directDownIds = Array.from(downAdj.get(node.id) ?? []);
  const directDownNames = directDownIds.map((id) => nodeById.get(id)?.name ?? id);
  const visited = new Set<string>();
  const queue: { id: string; depth: number }[] = [{ id: node.id, depth: 0 }];
  const byHop = new Map<number, Array<{ name: string; layer: string }>>();
  const adsDwsAffected: Array<{ name: string; layer: string; depth: number }> = [];
  while (queue.length) {
    const cur = queue.shift()!;
    const neighbors = downAdj.get(cur.id);
    if (!neighbors) continue;
    for (const nxt of neighbors) {
      if (nxt === node.id || visited.has(nxt)) continue;
      visited.add(nxt);
      const depth = cur.depth + 1;
      const targetNode = nodeById.get(nxt);
      const name = targetNode?.name ?? nxt;
      const layer = inferLayerFromName(name);
      let arr = byHop.get(depth);
      if (!arr) { arr = []; byHop.set(depth, arr); }
      arr.push({ name, layer });
      if (layer === "ADS" || layer === "DWS") {
        adsDwsAffected.push({ name, layer, depth });
      }
      queue.push({ id: nxt, depth });
    }
  }
  const downstreamByHop = Array.from(byHop.keys())
    .sort((a, b) => a - b)
    .map((depth) => ({ depth, tables: byHop.get(depth)! }));
  return { directUpNames, directDownNames, downstreamByHop, adsDwsAffected };
});

const pathSourceId = ref("");
const pathTargetId = ref("");

const pathNodeOptions = computed(() => {
  const nodes = graph.value?.nodes ?? [];
  return [...nodes].sort((a, b) => a.name.localeCompare(b.name));
});

function findDirectedPath(edgesList: LineageEdge[], startId: string, endId: string): string[] | null {
  const adj = new Map<string, Set<string>>();
  for (const edge of edgesList) {
    if (edge.source_node_id === edge.target_node_id) continue;
    let s = adj.get(edge.source_node_id);
    if (!s) { s = new Set(); adj.set(edge.source_node_id, s); }
    s.add(edge.target_node_id);
  }
  const prev = new Map<string, string | null>([[startId, null]]);
  const queue: string[] = [startId];
  while (queue.length) {
    const cur = queue.shift()!;
    if (cur === endId) {
      const path: string[] = [];
      let p: string | null = endId;
      while (p !== null) {
        path.push(p);
        p = prev.get(p) ?? null;
      }
      return path.reverse();
    }
    const nexts = adj.get(cur);
    if (!nexts) continue;
    for (const nxt of nexts) {
      if (prev.has(nxt)) continue;
      prev.set(nxt, cur);
      queue.push(nxt);
    }
  }
  return null;
}

const shortestPathResult = computed(() => {
  const g = graph.value;
  const src = pathSourceId.value;
  const dst = pathTargetId.value;
  if (!g || !src || !dst) return null;
  if (src === dst) {
    return {
      sameNode: true,
      notFound: false,
      reversed: false,
      nodeIds: [src],
      nodeIdSet: new Set<string>([src]),
      edgeKeys: new Set<string>(),
      hops: 0,
    };
  }
  const direct = findDirectedPath(g.edges, src, dst);
  const path = direct ?? findDirectedPath(g.edges, dst, src);
  if (!path) {
    return {
      sameNode: false,
      notFound: true,
      reversed: false,
      nodeIds: [] as string[],
      nodeIdSet: new Set<string>(),
      edgeKeys: new Set<string>(),
      hops: 0,
    };
  }
  const edgeKeys = new Set<string>();
  for (let i = 0; i < path.length - 1; i++) {
    edgeKeys.add(`${path[i]}->${path[i + 1]}`);
  }
  return {
    sameNode: false,
    notFound: false,
    reversed: direct === null,
    nodeIds: path,
    nodeIdSet: new Set<string>(path),
    edgeKeys,
    hops: path.length - 1,
  };
});

const pathHighlightNodeIds = computed(() =>
  shortestPathResult.value && !shortestPathResult.value.notFound && shortestPathResult.value.nodeIds.length > 0
    ? shortestPathResult.value.nodeIdSet
    : null,
);
const pathHighlightEdgeKeys = computed(() =>
  shortestPathResult.value && !shortestPathResult.value.notFound && shortestPathResult.value.edgeKeys.size > 0
    ? shortestPathResult.value.edgeKeys
    : null,
);

function swapPathEndpoints(): void {
  const tmp = pathSourceId.value;
  pathSourceId.value = pathTargetId.value;
  pathTargetId.value = tmp;
}

function clearPathFinder(): void {
  pathSourceId.value = "";
  pathTargetId.value = "";
}

function jumpPathNode(nodeId: string): void {
  selectedNodeId.value = nodeId;
  selectedEdgeId.value = "";
  selectedFieldId.value = "";
  if (canvasMode.value === "table") canvasMode.value = lastGraphLayout.value;
}

const topologyDiagnostics = computed(() => {
  const g = graph.value;
  if (!g) return null;
  const nodes = g.nodes;
  const nodeIds = new Set(nodes.map((n) => n.id));
  const nodeById = new Map(nodes.map((n) => [n.id, n]));
  const inDeg = new Map<string, number>();
  const outDeg = new Map<string, number>();
  const adj = new Map<string, Set<string>>();
  for (const n of nodes) {
    inDeg.set(n.id, 0);
    outDeg.set(n.id, 0);
    adj.set(n.id, new Set());
  }
  const cycles: string[][] = [];
  const seenCycleKeys = new Set<string>();
  const selfLoopNodes = new Set<string>();
  for (const edge of g.edges) {
    if (!nodeIds.has(edge.source_node_id) || !nodeIds.has(edge.target_node_id)) continue;
    if (edge.source_node_id === edge.target_node_id) {
      if (!selfLoopNodes.has(edge.source_node_id)) {
        selfLoopNodes.add(edge.source_node_id);
        cycles.push([edge.source_node_id, edge.source_node_id]);
      }
      continue;
    }
    const nbrs = adj.get(edge.source_node_id)!;
    if (!nbrs.has(edge.target_node_id)) {
      nbrs.add(edge.target_node_id);
      outDeg.set(edge.source_node_id, (outDeg.get(edge.source_node_id) ?? 0) + 1);
      inDeg.set(edge.target_node_id, (inDeg.get(edge.target_node_id) ?? 0) + 1);
    }
  }
  const color = new Map<string, number>();
  const stack: string[] = [];
  const MAX_CYCLES = 20;
  function dfs(u: string): void {
    if (cycles.length >= MAX_CYCLES) return;
    color.set(u, 1);
    stack.push(u);
    const nbrs = adj.get(u);
    if (nbrs) {
      for (const v of nbrs) {
        if (cycles.length >= MAX_CYCLES) break;
        const c = color.get(v) ?? 0;
        if (c === 1) {
          const idx = stack.indexOf(v);
          if (idx >= 0) {
            const raw = stack.slice(idx);
            let minIdx = 0;
            for (let i = 1; i < raw.length; i++) {
              if (raw[i] < raw[minIdx]) minIdx = i;
            }
            const norm = [...raw.slice(minIdx), ...raw.slice(0, minIdx)];
            const key = norm.join("->");
            if (!seenCycleKeys.has(key)) {
              seenCycleKeys.add(key);
              cycles.push([...raw, v]);
            }
          }
        } else if (c === 0) {
          dfs(v);
        }
      }
    }
    stack.pop();
    color.set(u, 2);
  }
  for (const n of nodes) {
    if (cycles.length >= MAX_CYCLES) break;
    if ((color.get(n.id) ?? 0) === 0) dfs(n.id);
  }
  const hubs: Array<{ id: string; name: string; inDeg: number; outDeg: number; total: number }> = [];
  const roots: Array<{ id: string; name: string; outDeg: number }> = [];
  const sinks: Array<{ id: string; name: string; inDeg: number }> = [];
  const orphans: Array<{ id: string; name: string }> = [];
  for (const n of nodes) {
    const iDeg = inDeg.get(n.id) ?? 0;
    const oDeg = outDeg.get(n.id) ?? 0;
    const total = iDeg + oDeg;
    const label = nodeById.get(n.id)?.name ?? n.id;
    if (total > 0) hubs.push({ id: n.id, name: label, inDeg: iDeg, outDeg: oDeg, total });
    if (iDeg === 0 && oDeg > 0) roots.push({ id: n.id, name: label, outDeg: oDeg });
    else if (oDeg === 0 && iDeg > 0) sinks.push({ id: n.id, name: label, inDeg: iDeg });
    else if (iDeg === 0 && oDeg === 0) orphans.push({ id: n.id, name: label });
  }
  hubs.sort((a, b) => b.total - a.total || a.name.localeCompare(b.name));
  roots.sort((a, b) => b.outDeg - a.outDeg || a.name.localeCompare(b.name));
  sinks.sort((a, b) => b.inDeg - a.inDeg || a.name.localeCompare(b.name));
  orphans.sort((a, b) => a.name.localeCompare(b.name));
  return {
    totalNodes: nodes.length,
    totalEdges: g.edges.length,
    cycles,
    hubs: hubs.slice(0, 8),
    roots,
    sinks,
    orphans,
  };
});

async function copyTopologyAudit(): Promise<void> {
  const diag = topologyDiagnostics.value;
  if (!diag || !graph.value) return;
  const lines: string[] = [
    `# dbcanon Lineage Topology Audit — ${graph.value.name}`,
    "",
    `- Nodes: ${diag.totalNodes} · Edges: ${diag.totalEdges}`,
    `- Circular Dependencies: ${diag.cycles.length}`,
    `- Source Roots: ${diag.roots.length} · Terminal Sinks: ${diag.sinks.length} · Isolated Nodes: ${diag.orphans.length}`,
  ];
  if (diag.cycles.length) {
    lines.push("", "## Circular Dependencies");
    for (const chain of diag.cycles) {
      lines.push(`- ${chain.map((id) => `\`${nodeNames.value.get(id) ?? id}\``).join(" → ")}`);
    }
  }
  if (diag.hubs.length) {
    lines.push("", "## Top Hub Bottlenecks");
    for (const h of diag.hubs) {
      lines.push(`- \`${h.name}\`: total ${h.total} (in ${h.inDeg} / out ${h.outDeg})`);
    }
  }
  if (diag.roots.length) {
    lines.push("", `## Source Roots (${diag.roots.length})`, diag.roots.slice(0, 30).map((r) => `- \`${r.name}\` (out ${r.outDeg})`).join("\n"));
  }
  if (diag.sinks.length) {
    lines.push("", `## Terminal Sinks (${diag.sinks.length})`, diag.sinks.slice(0, 30).map((s) => `- \`${s.name}\` (in ${s.inDeg})`).join("\n"));
  }
  if (diag.orphans.length) {
    lines.push("", `## Isolated / Orphan Nodes (${diag.orphans.length})`, diag.orphans.slice(0, 30).map((o) => `- \`${o.name}\``).join("\n"));
  }
  try {
    if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    toast(t("lineageDiagCopied"));
  } catch {
    toast(t("lineageDiagCopyFailed"));
  }
}

function exportRenderedCanvasSvg(): void {
  const sourceSvg = canvasRef.value?.svgEl;
  const lay = swimlane.value;
  if (!sourceSvg || !lay) {
    void downloadSvg();
    return;
  }
  const clone = sourceSvg.cloneNode(true) as SVGSVGElement;
  const w = Math.max(1, Math.round(lay.width));
  const h = Math.max(1, Math.round(lay.height));
  clone.setAttribute("xmlns", "http://www.w3.org/2000/svg");
  clone.setAttribute("viewBox", `0 0 ${w} ${h}`);
  clone.setAttribute("width", String(w));
  clone.setAttribute("height", String(h));
  const origEls = [sourceSvg, ...Array.from(sourceSvg.querySelectorAll("*"))];
  const cloneEls = [clone, ...Array.from(clone.querySelectorAll("*"))];
  const styleProps = [
    "fill",
    "stroke",
    "stroke-width",
    "stroke-dasharray",
    "stroke-linecap",
    "stroke-linejoin",
    "opacity",
    "font-family",
    "font-size",
    "font-weight",
    "text-anchor",
    "dominant-baseline",
  ];
  for (let i = 0; i < Math.min(origEls.length, cloneEls.length); i++) {
    const orig = origEls[i] as Element;
    const target = cloneEls[i] as Element;
    const cs = window.getComputedStyle(orig);
    const inlined: string[] = [];
    for (const prop of styleProps) {
      const val = cs.getPropertyValue(prop);
      if (val && val !== "none" && val !== "normal" && val !== "auto") {
        inlined.push(`${prop}:${val}`);
      } else if (prop === "fill" && val === "none") {
        inlined.push("fill:none");
      }
    }
    if (inlined.length) {
      const prev = target.getAttribute("style");
      target.setAttribute("style", prev ? `${prev};${inlined.join(";")}` : inlined.join(";"));
    }
  }
  const wrapEl = canvasRef.value?.swimlaneWrap;
  const bgColor = (wrapEl ? window.getComputedStyle(wrapEl).backgroundColor : "") || "#f8fafc";
  const bgRect = document.createElementNS("http://www.w3.org/2000/svg", "rect");
  bgRect.setAttribute("x", "0");
  bgRect.setAttribute("y", "0");
  bgRect.setAttribute("width", String(w));
  bgRect.setAttribute("height", String(h));
  bgRect.setAttribute("fill", bgColor);
  clone.insertBefore(bgRect, clone.firstChild);
  const xml = new XMLSerializer().serializeToString(clone);
  const fullSvg = `<?xml version="1.0" encoding="UTF-8"?>\n${xml}`;
  const rawName = (graph.value?.name || "lineage").replace(/[^a-zA-Z0-9_-]+/g, "-").slice(0, 40) || "lineage";
  const stamp = new Date().toISOString().slice(0, 10);
  const filename = `dbcanon-lineage-${rawName}-${stamp}.svg`;
  downloadBlob(new Blob([fullSvg], { type: "image/svg+xml;charset=utf-8" }), filename);
  toast(t("lineageDownloadSvgDone", filename));
}

interface LineageBookmark {
  id: string;
  name: string;
  focusNodeId: string;
  graphSearch: string;
  issueFilter: typeof issueFilter.value;
  nodeRiskFilter: "all" | "pii" | "risk";
  hideScriptNodes: boolean;
  canvasMode: "table" | "viewer" | "flow" | "swimlane";
  egoDirection: "both" | "upstream" | "downstream";
  egoDepth: 1 | 2 | 3;
  createdAt: number;
}

const bookmarkName = ref("");
const bookmarks = ref<LineageBookmark[]>([]);

function bookmarkStorageKey(): string {
  const connId = activeConnection.value?.id || "default";
  return `dbcanon.v3.lineage.bookmarks.${connId}`;
}

function loadBookmarks(): void {
  try {
    const raw = localStorage.getItem(bookmarkStorageKey());
    if (!raw) { bookmarks.value = []; return; }
    const parsed = JSON.parse(raw);
    bookmarks.value = Array.isArray(parsed) ? parsed : [];
  } catch {
    bookmarks.value = [];
  }
}

function persistBookmarks(): void {
  try {
    localStorage.setItem(bookmarkStorageKey(), JSON.stringify(bookmarks.value));
  } catch {
    undefined;
  }
}

function saveCurrentBookmark(): void {
  const rawName = bookmarkName.value.trim();
  const focusName = focusNodeId.value ? (workingNodeMap.value.get(focusNodeId.value)?.name ?? "") : "";
  const name = rawName || focusName || (graphSearch.value.trim() || `${graph.value?.name ?? "Lineage"} #${bookmarks.value.length + 1}`);
  const item: LineageBookmark = {
    id: `${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    name,
    focusNodeId: focusNodeId.value,
    graphSearch: graphSearch.value,
    issueFilter: issueFilter.value,
    nodeRiskFilter: nodeRiskFilter.value,
    hideScriptNodes: hideScriptNodes.value,
    canvasMode: canvasMode.value,
    egoDirection: egoDirection.value,
    egoDepth: egoDepth.value,
    createdAt: Date.now(),
  };
  bookmarks.value = [item, ...bookmarks.value].slice(0, 20);
  persistBookmarks();
  bookmarkName.value = "";
  toast(t("lineageBookmarkSaved", name));
}

function recallBookmark(bm: LineageBookmark): void {
  graphSearch.value = bm.graphSearch;
  issueFilter.value = bm.issueFilter;
  nodeRiskFilter.value = bm.nodeRiskFilter;
  hideScriptNodes.value = bm.hideScriptNodes;
  canvasMode.value = bm.canvasMode;
  egoDirection.value = bm.egoDirection;
  egoDepth.value = bm.egoDepth;
  if (bm.focusNodeId && graph.value?.nodes.some((n) => n.id === bm.focusNodeId)) {
    focusNodeId.value = bm.focusNodeId;
    selectedNodeId.value = bm.focusNodeId;
  } else {
    focusNodeId.value = "";
  }
  toast(t("lineageBookmarkRecalled", bm.name));
}

function deleteBookmark(id: string): void {
  bookmarks.value = bookmarks.value.filter((b) => b.id !== id);
  persistBookmarks();
}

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
  files, csvMappings, busy, error, useAi, customFormatHint, analyzeProgress, analyzeElapsedSec,
  savedCleaningRules, activeCleaningRuleId, detectedFormat, aiCleaningSummary, normalizedTasks,
  aiBatchTotal, aiBatchSucceeded, aiBatchFallback, aiDroppedSegments,
  normalizedJsonCopied, normalizedSqlCopied, currentId, saveName, saved, staleInfo, savedQuery,
  actor, catalogOverview, catalogBusy, catalogSqlSummary, catalogExtractBusy, egoFocusQuery, egoHistory, egoDirection, egoDepth,
  egoMaxNodes, activeDomainFilter, activeEgo, aiQuestion, mermaidCopied, aiPromptCopied,
  briefCopied, pasteName, pasteContent, clearOpen, saveOpen, deleteOpen, deleteTarget,
  reviewOpen, reviewAction, reviewNote, reviewBusy, batchReviewBusy, root, providerReady,
  aiModelLabel, aiError,
  canReview, currentStale, visibleSaved, runHint, aiNotice, egoTableOptions, filteredHubTables,
  aiPromptText, copyMermaid, copyAiPrompt, copyEgoBrief, copyNormalizedJson, copyNormalizedSql, resetAiCleaningState, downloadSvg, downloadTableCsv,
  updateCsvMapping, selectCleaningRule, saveCleaningRule, deleteCleaningRule, onPick, addDroppedFiles, addPasted, analyze, refreshSaved, autoLoadLatestSaved,
  refreshStale, refreshCatalogOverview, refreshCatalogSqlSummary, runAutoCatalogLineage, runSearch, requestSave, confirmSave, openSaved,
  confirmDelete, requestReview, quickReviewEdge, confirmReview, batchConfirmCleanEdges, openEgoGraph,
  preEgoSnapshot, graphDirty, isUnsavedAnalysis, exitEgoGraph, persistSession, restoreSession,
} = wb;

const canvasProgressPercent = computed(() => {
  const raw = analyzeProgress.value?.percent ?? 0;
  return Math.max(4, Math.min(100, Math.round(raw)));
});

const canvasProgressPhaseLabel = computed(() => {
  const p = analyzeProgress.value;
  if (!p) return "";
  if (p.phase === "ai_cleaning") {
    if (p.total_batches > 0) {
      return state.lang === "zh"
        ? `AI 分批清洗 ${p.current_batch}/${p.total_batches}`
        : `AI Cleaning ${p.current_batch}/${p.total_batches}`;
    }
    return state.lang === "zh" ? "AI 清洗中" : "AI Cleaning";
  }
  if (p.phase === "ast_merging") {
    return state.lang === "zh" ? "AST 构建中" : "AST Merging";
  }
  if (p.phase === "catalog_align") {
    return state.lang === "zh" ? "Catalog 对齐" : "Catalog Align";
  }
  if (p.phase === "fallback") {
    return state.lang === "zh" ? "规则回退解析" : "Rule Fallback";
  }
  if (p.phase === "done") {
    return state.lang === "zh" ? "完成" : "Done";
  }
  return state.lang === "zh" ? "准备中" : "Preparing";
});

const canvasFocusLabel = computed(() => {
  if (focusedStats.value) return focusedStats.value.name;
  if (activeEgo.value) return activeEgo.value.focus_table;
  return "";
});

function exitAnyFocus(): void {
  if (focusNodeId.value) {
    clearLocalFocus();
    return;
  }
  if (activeEgo.value) {
    exitEgoGraph();
  }
}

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
  if (pathSourceId.value && !next.nodes.some((n) => n.id === pathSourceId.value)) pathSourceId.value = "";
  if (pathTargetId.value && !next.nodes.some((n) => n.id === pathTargetId.value)) pathTargetId.value = "";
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
  sideTab.value = "sources";
  sideCollapsed.value = false;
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
  void refreshCatalogSqlSummary();
  if (lineageFocusTable.value.trim()) {
    await consumeFocusRequest();
  } else {
    const cached = restoreSession();
    if (cached.restored) {
      if (cached.focusNodeId && graph.value?.nodes.some((n) => n.id === cached.focusNodeId)) {
        focusHistory.value = cached.focusHistory;
        focusNodeId.value = cached.focusNodeId;
      }
    } else {
      await autoLoadLatestSaved();
    }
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
  if (meta && event.key.toLowerCase() === "f" && graph.value && !hasOpenModal()) {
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

const columnSearchMatches = computed(() => {
  const g = graph.value;
  const q = graphSearch.value.trim().toLowerCase();
  if (!g || !q) return [] as Array<{ nodeId: string; nodeName: string; fieldId: string; fieldName: string; score: number; exact: boolean }>;
  const dot = q.lastIndexOf(".");
  const hasDot = dot > 0;
  const tablePart = hasDot ? q.slice(0, dot).trim() : "";
  const colPart = hasDot ? q.slice(dot + 1).trim() : q;
  if (!hasDot && colPart.length < 2) return [];
  const matches: Array<{ nodeId: string; nodeName: string; fieldId: string; fieldName: string; score: number; exact: boolean }> = [];
  for (const node of g.nodes) {
    const fullName = (node.schema ? `${node.schema}.${node.name}` : node.name).toLowerCase();
    const bareName = node.name.toLowerCase();
    if (hasDot) {
      const tableExact = bareName === tablePart || fullName === tablePart;
      const tableMatch = tableExact || fullName.endsWith(`.${tablePart}`) || fullName.includes(tablePart) || bareName.includes(tablePart);
      if (!tableMatch) continue;
      for (const field of node.fields) {
        const fName = field.name.toLowerCase();
        if (colPart && !fName.includes(colPart)) continue;
        const colExact = colPart.length > 0 && fName === colPart;
        const score = (tableExact ? 60 : 20) + (colExact ? 60 : colPart && fName.startsWith(colPart) ? 30 : 10);
        matches.push({ nodeId: node.id, nodeName: node.name, fieldId: field.id, fieldName: field.name, score, exact: tableExact && colExact });
      }
    } else {
      for (const field of node.fields) {
        const fName = field.name.toLowerCase();
        if (!fName.includes(colPart)) continue;
        const colExact = fName === colPart;
        const score = colExact ? 80 : fName.startsWith(colPart) ? 40 : 15;
        matches.push({ nodeId: node.id, nodeName: node.name, fieldId: field.id, fieldName: field.name, score, exact: false });
      }
    }
  }
  return matches.sort((a, b) => b.score - a.score || a.nodeName.localeCompare(b.nodeName) || a.fieldName.localeCompare(b.fieldName)).slice(0, 8);
});

let lastAutoColumnKey = "";

function selectColumnMatch(
  match: { nodeId: string; nodeName: string; fieldId: string; fieldName: string },
  notify = true,
): void {
  selectedNodeId.value = match.nodeId;
  selectedFieldId.value = match.fieldId;
  selectedEdgeId.value = "";
  detailCollapsed.value = false;
  if (displayGraph.value && !displayGraph.value.nodes.some((n) => n.id === match.nodeId)) {
    focusNodeInGraph(match.nodeId, false);
  }
  if (notify) {
    showToast(t("lineageColumnMatchJump", match.nodeName, match.fieldName), { tone: "info" });
  }
}

function jumpToTopColumnMatch(): void {
  const top = columnSearchMatches.value[0];
  if (top) selectColumnMatch(top, true);
}

watch(columnSearchMatches, (list) => {
  const top = list[0];
  if (!top || !top.exact) {
    lastAutoColumnKey = "";
    return;
  }
  const key = `${top.nodeId}:${top.fieldId}`;
  if (key === lastAutoColumnKey) return;
  lastAutoColumnKey = key;
  selectColumnMatch(top, false);
});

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
watch(root, () => {
  selectedNodeId.value = "";
  selectedEdgeId.value = "";
  selectedFieldId.value = "";
  pathSourceId.value = "";
  pathTargetId.value = "";
  repairCandidates.value = [];
  repairNeedSql.value = false;
  repairError.value = "";
  feedbackPlan.value = null;
  nodeRiskFilter.value = "all";
  void initProjectLineage();
});
watch(() => activeConnection.value?.id, () => { loadBookmarks(); });
watch(lineageFocusTable, () => { void consumeFocusRequest(); });
const dismissStops = [
  registerDismissable({ active: () => moreOpen.value, priority: 120, onDismiss: () => { moreOpen.value = false; } }),
  registerDismissable({ active: () => activeInspector.value !== "", priority: 115, onDismiss: () => { activeInspector.value = ""; } }),
  registerDismissable({ active: () => qualityOpen.value, priority: 105, onDismiss: () => { qualityOpen.value = false; } }),
  registerDismissable({ active: () => Boolean(focusNodeId.value), priority: 90, onDismiss: () => { stepBackFocus(); } }),
  registerDismissable({ active: () => Boolean(activeEgo.value), priority: 88, onDismiss: () => { exitEgoGraph(); } }),
  registerDismissable({ active: () => !detailCollapsed.value, priority: 80, onDismiss: () => { detailCollapsed.value = true; } }),
];

function quoteLineageIdent(name: string): string {
  const driver = (activeConnection.value?.type_key ?? "").toLowerCase();
  if (driver === "mysql" || driver === "doris" || driver === "starrocks") return `\`${name.replace(/\`/g, "\`\`")}\``;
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

function askLineageAiStudio(): void {
  const focus = activeEgo.value?.focus_table || selectedNode.value?.name || "";
  const defaultQ = state.lang === "zh" ? "请分析这段血缘链路的关键影响与潜在风险。" : "Analyze the key impact and risks of this lineage graph.";
  const imp = selectedNodeImpact.value;
  const snippetLines: string[] = [];
  if (activeEgo.value) {
    snippetLines.push(`Focus: ${activeEgo.value.focus_table} (${activeEgo.value.graph.nodes.length} nodes, ${activeEgo.value.graph.edges.length} edges)`);
  }
  if (imp) {
    snippetLines.push(`Upstream: ${imp.directUp} direct / ${imp.transitiveUp} transitive`);
    snippetLines.push(`Downstream: ${imp.directDown} direct / ${imp.transitiveDown} transitive`);
  }
  askAiWithContext({
    table: focus || undefined,
    mention: focus ? `@lineage:${focus}` : undefined,
    prompt: aiQuestion.value.trim() || defaultQ,
    snippet: snippetLines.join("\n") || aiPromptText.value.slice(0, 1200),
    autoSend: true,
  });
}

function askNodeInAiStudio(): void {
  const node = selectedNode.value;
  if (!node) return;
  const imp = selectedNodeImpact.value;
  const snippet = [
    `Table: ${node.schema ? `${node.schema}.${node.name}` : node.name}`,
    imp ? `Upstream: ${imp.directUp} direct / ${imp.transitiveUp} transitive` : "",
    imp ? `Downstream: ${imp.directDown} direct / ${imp.transitiveDown} transitive` : "",
    node.description ? `Description: ${node.description}` : "",
  ].filter(Boolean).join("\n");
  askAiWithContext({
    table: node.name,
    mention: `@lineage:${node.name}`,
    prompt: aiQuestion.value.trim() || (state.lang === "zh" ? "请解释该节点的上下游血缘影响与字段风险。" : "Explain upstream/downstream impact and field risks for this node."),
    snippet,
    autoSend: true,
  });
}

async function repairIssuesWithAi(): Promise<void> {
  const g = graph.value;
  if (!g || !providerReady.value || repairBusy.value) return;
  const firstIssue = visibleIssues.value[0] ?? g.issues[0];
  const fileMeta = (firstIssue?.file_id ? g.files.find((f) => f.file_id === firstIssue.file_id) : undefined) ?? g.files[0];
  const matchedInput = fileMeta?.name
    ? (files.value.find((f) => f.name === fileMeta.name) ?? files.value.find((f) => f.name.endsWith(fileMeta.name)))
    : files.value[0];
  const sqlText = matchedInput?.content ?? "";
  if (!sqlText.trim()) {
    const targetEdge = (firstIssue?.edge_id ? g.edges.find((e) => e.id === firstIssue.edge_id) : undefined) ?? g.edges[0];
    if (targetEdge) {
      selectedEdgeId.value = targetEdge.id;
      detailCollapsed.value = false;
      repairNeedSql.value = true;
      repairError.value = t("lineageRepairNoSql");
    } else {
      showToast(t("lineageRepairNoSql"), { tone: "warn" });
    }
    return;
  }
  repairBusy.value = true;
  repairError.value = "";
  repairNeedSql.value = false;
  repairCandidates.value = [];
  repairQuarantined.value = 0;
  repairCompleted.value = false;
  try {
    const result = await lineageAiRepairScript({
      project_root: root.value,
      graph_id: g.id ?? "",
      file_id: fileMeta?.name ?? matchedInput?.name ?? firstIssue?.file_id ?? "",
      sql_text: sqlText,
    });
    repairCandidates.value = result.candidates;
    repairQuarantined.value = result.quarantined_count;
    repairCompleted.value = true;
    detailCollapsed.value = false;
    if (result.candidates.length) {
      showToast(state.lang === "zh" ? `AI 已生成 ${result.candidates.length} 条修复候选` : `AI generated ${result.candidates.length} repair candidates`, { tone: "success" });
    } else {
      showToast(t("lineageRepairEmpty"), { tone: "info" });
    }
  } catch (err) {
    repairError.value = err instanceof Error ? err.message : String(err);
    showToast(repairError.value, { tone: "error" });
  } finally {
    repairBusy.value = false;
  }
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
    if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    toast(t("lineageNodeContextCopied", node.name));
  } catch {
    toast(t("lineageNodeContextCopyFailed"));
  }
}

function onBookmarksChanged(): void {
  loadBookmarks();
}

let lineageKeyBound = false;

function bindLineageKey(): void {
  if (lineageKeyBound) return;
  window.addEventListener("keydown", onLineageKey);
  lineageKeyBound = true;
}

function unbindLineageKey(): void {
  if (!lineageKeyBound) return;
  window.removeEventListener("keydown", onLineageKey);
  lineageKeyBound = false;
}

function applyIncomingLineageSql(): void {
  const payload = consumePendingLineageSql();
  if (!payload) return;
  pasteName.value = payload.title;
  pasteContent.value = payload.sql;
  addPasted();
  sideTab.value = "sources";
  showToast(
    state.lang === "zh" ? `已载入 SQL：${payload.title}` : `Loaded SQL: ${payload.title}`,
    { tone: "info" },
  );
}

function addSavedSqlToLineage(name: string, sql: string): void {
  pasteName.value = name;
  pasteContent.value = sql;
  addPasted();
  showToast(
    state.lang === "zh" ? `已添加常用 SQL：${name}` : `Added saved SQL: ${name}`,
    { tone: "success" },
  );
}

function askAiDeepDiveLineage(): void {
  const lines = [
    `AI batches: ${aiBatchSucceeded.value ?? 0}/${aiBatchTotal.value ?? 0}`,
    `Fallback static: ${aiBatchFallback.value ?? 0}`,
    `Dropped segments: ${aiDroppedSegments.value ?? 0}`,
    `Normalized tasks: ${normalizedTasks.value.length}`,
  ];
  if (aiError.value) lines.push(`Error: ${aiError.value}`);
  if (aiCleaningSummary.value) lines.push(aiCleaningSummary.value);
  askAiWithContext({
    prompt:
      state.lang === "zh"
        ? "血缘 AI 清洗存在回退批次或警告，请帮我分析原因并给出自定义清洗规则建议。"
        : "Lineage AI cleaning had fallback batches or warnings. Help diagnose and suggest a custom cleaning rule.",
    snippet: lines.join("\n"),
  });
}

watch(pendingLineageSql, (val) => {
  if (val) applyIncomingLineageSql();
});

onMounted(() => {
  window.addEventListener("click", onDocClick);
  bindLineageKey();
  window.addEventListener("dbcanon:bookmarks-changed", onBookmarksChanged);
  loadBookmarks();
  applyIncomingLineageSql();
  void initProjectLineage();
});

onActivated(() => {
  bindLineageKey();
  applyIncomingLineageSql();
});

onDeactivated(() => {
  unbindLineageKey();
});

watch([files, graph, currentId, activeEgo, focusNodeId], () => {
  persistSession(focusNodeId.value, focusHistory.value);
});

onBeforeUnmount(() => {
  persistSession(focusNodeId.value, focusHistory.value);
  for (const stop of dismissStops) stop();
  window.removeEventListener("click", onDocClick);
  unbindLineageKey();
  window.removeEventListener("dbcanon:bookmarks-changed", onBookmarksChanged);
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
          <button class="btn btn-sm btn-quiet" type="button" :disabled="!graph" @click="exportRenderedCanvasSvg()">
            <Icon name="download" :size="12" />
            <span>{{ t("lineageDownloadSvgBtn") }}</span>
          </button>
          <button
            class="btn btn-sm"
            :class="isUnsavedAnalysis ? 'btn-primary' : 'btn-quiet'"
            type="button"
            :disabled="!graph || busy"
            @click="requestSave"
          >
            <Icon :name="isUnsavedAnalysis ? 'archive' : 'check'" :size="12" />
            <span>{{ isUnsavedAnalysis ? t("lineageSaveResult") : t("lineageSavedAlready") }}</span>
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
          v-model:use-ai="useAi" v-model:custom-format-hint="customFormatHint" v-model:saved-query="savedQuery" v-model:ego-focus-query="egoFocusQuery"
          v-model:ego-direction="egoDirection" v-model:ego-depth="egoDepth" v-model:ego-max-nodes="egoMaxNodes"
          v-model:active-domain-filter="activeDomainFilter"
          :busy="busy" :error="error" :files="files" :csv-mappings="csvMappings" :provider-ready="providerReady"
          :analyze-progress="analyzeProgress" :analyze-elapsed-sec="analyzeElapsedSec"
          :saved-cleaning-rules="savedCleaningRules" :active-cleaning-rule-id="activeCleaningRuleId"
          :has-project-root="Boolean(root)"
          :ai-cleaning-summary="aiCleaningSummary" :normalized-tasks="normalizedTasks"
          :ai-batch-total="aiBatchTotal" :ai-batch-succeeded="aiBatchSucceeded"
          :ai-batch-fallback="aiBatchFallback" :ai-dropped-segments="aiDroppedSegments"
          :ai-model-label="aiModelLabel" :ai-error="aiError"
          :run-hint="runHint" :saved="saved" :visible-saved="visibleSaved" :current-id="currentId" :stale-info="staleInfo"
          :catalog-overview="catalogOverview" :catalog-busy="catalogBusy"
          :catalog-sql-summary="catalogSqlSummary" :catalog-extract-busy="catalogExtractBusy"
          :ego-table-options="egoTableOptions"
          :ego-history="egoHistory" :active-ego="activeEgo" :filtered-hub-tables="filteredHubTables" :lang="state.lang"
          @pick-files="onPick" @drop-files="onDropFilesFromSide" @clear-files="files.length && (clearOpen = true)"
          @remove-file="files = files.filter((f) => f.id !== $event)"
          @add-pasted="addPasted" @analyze-pasted="analyzePasted" @analyze="analyze()" @search-saved="runSearch" @open-saved="openSaved"
          @delete-saved="(entry) => { deleteTarget = entry; deleteOpen = true; }" @refresh-catalog="refreshCatalogOverview"
          @auto-extract-catalog="runAutoCatalogLineage"
          @open-ego="openEgoGraph" @update-csv-mapping="updateCsvMapping"
          @select-cleaning-rule="selectCleaningRule"
          @save-cleaning-rule="(name) => void saveCleaningRule(name)"
          @delete-cleaning-rule="(id) => void deleteCleaningRule(id)"
          @add-saved-sql="addSavedSqlToLineage"
          @ask-ai-deep-dive="askAiDeepDiveLineage"
        />

        <section class="lineage-main">
          <div v-if="busy && analyzeProgress" class="lineage-canvas-progress" role="status" aria-live="polite">
            <div class="lineage-canvas-progress-top">
              <div class="lineage-canvas-progress-title">
                <span class="badge lineage-chip mono">{{ canvasProgressPhaseLabel }}</span>
                <span class="lineage-canvas-progress-msg">{{ analyzeProgress.message }}</span>
              </div>
              <div class="lineage-canvas-progress-metrics tabular">
                <span v-if="analyzeProgress.cleaned_tasks > 0">
                  {{ state.lang === "zh" ? `已清洗 ${analyzeProgress.cleaned_tasks} 条任务` : `${analyzeProgress.cleaned_tasks} tasks cleaned` }}
                </span>
                <strong>{{ canvasProgressPercent }}%</strong>
                <span>{{ analyzeElapsedSec }}s</span>
              </div>
            </div>
            <div class="lineage-canvas-progress-track">
              <div class="lineage-canvas-progress-fill" :style="{ width: `${canvasProgressPercent}%` }"></div>
            </div>
          </div>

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
            <div class="lineage-empty-actions">
              <button
                v-if="catalogSqlSummary && catalogSqlSummary.total > 0"
                type="button"
                class="btn btn-sm btn-primary"
                data-testid="lineageAutoExtractBtn"
                :disabled="busy || catalogExtractBusy"
                @click="runAutoCatalogLineage()"
              >
                <Icon :name="catalogExtractBusy ? 'scan' : 'sparkles'" :size="12" />
                <span>{{ catalogExtractBusy ? t("lineageAnalyzingShort") : t("lineageAutoExtractBtn", catalogSqlSummary.total) }}</span>
              </button>
              <button v-if="files.length" type="button" class="btn btn-sm" :class="{ 'btn-primary': !(catalogSqlSummary && catalogSqlSummary.total > 0) }" :disabled="busy" @click="analyze()">
                <Icon name="play" :size="12" />
                <span>{{ busy ? t("loading") : t("lineageAnalyze") }} ({{ files.length }})</span>
              </button>
              <button type="button" class="btn btn-sm" :class="{ 'btn-primary': !files.length && !(catalogSqlSummary && catalogSqlSummary.total > 0) }" @click="sideCollapsed = false; sideTab = 'sources'">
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
              <div class="lineage-ego-actions">
                <button type="button" class="btn btn-sm btn-primary" @click="exitEgoGraph()">
                  <Icon name="arrowLeft" :size="12" />
                  <span>{{ preEgoSnapshot ? t("lineageBackToFullGraph") : t("lineageExitEgo") }}</span>
                </button>
                <button v-if="activeEgo.impact_brief_markdown" type="button" class="btn btn-sm" @click="copyEgoBrief()"><Icon name="copy" :size="12" /><span>{{ briefCopied ? t("lineageEgoBriefCopied") : t("lineageEgoCopyBrief") }}</span></button>
              </div>
            </div>

            <section
              v-if="normalizedTasks.length > 0 || aiCleaningSummary"
              role="region"
              :aria-label="state.lang === 'zh' ? 'AI 清洗结果' : 'AI Cleaned Data'"
              style="display:flex;flex-direction:column;gap:8px;padding:8px 12px;border-bottom:1px solid var(--border-subtle, #e4e4e7);background:var(--surface-subtle, #fafafa);"
            >
              <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
                <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;min-width:0;flex:1;">
                  <span class="badge lineage-chip lineage-chip-parsed" style="display:inline-flex;align-items:center;gap:4px;">
                    <Icon name="sparkles" :size="12" />
                    <span>{{ state.lang === "zh" ? "AI 清洗标准数据" : "AI Cleaned Data" }}</span>
                  </span>
                  <span v-if="detectedFormat" class="badge lineage-chip mono">{{ detectedFormat }}</span>
                  <span v-if="normalizedTasks.length" class="badge lineage-chip tabular">
                    {{ state.lang === "zh" ? `${normalizedTasks.length} 个标准任务` : `${normalizedTasks.length} tasks` }}
                  </span>
                  <span
                    v-if="aiCleaningSummary"
                    class="section-note"
                    style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;max-width:480px;"
                    :title="aiCleaningSummary"
                  >
                    {{ aiCleaningSummary }}
                  </span>
                </div>
                <div style="display:flex;align-items:center;gap:6px;flex-shrink:0;flex-wrap:wrap;">
                  <button
                    v-if="normalizedTasks.length"
                    type="button"
                    class="btn btn-sm"
                    @click="copyNormalizedJson"
                  >
                    <Icon :name="normalizedJsonCopied ? 'check' : 'copy'" :size="12" />
                    <span>{{ state.lang === "zh" ? "复制标准 JSON" : "Copy JSON" }}</span>
                  </button>
                  <button
                    v-if="normalizedTasks.some((item) => item.cleaned_sql && item.cleaned_sql.trim())"
                    type="button"
                    class="btn btn-sm"
                    @click="copyNormalizedSql"
                  >
                    <Icon :name="normalizedSqlCopied ? 'check' : 'copy'" :size="12" />
                    <span>{{ state.lang === "zh" ? "复制标准 SQL" : "Copy SQL" }}</span>
                  </button>
                  <button
                    v-if="normalizedTasks.length"
                    type="button"
                    class="btn btn-sm btn-quiet"
                    :aria-expanded="aiCleanedOpen"
                    @click="aiCleanedOpen = !aiCleanedOpen"
                  >
                    {{
                      aiCleanedOpen
                        ? (state.lang === "zh" ? "收起" : "Hide")
                        : (state.lang === "zh" ? "查看明细" : "Inspect")
                    }}
                  </button>
                </div>
              </div>
              <div
                v-if="aiCleanedOpen && normalizedTasks.length"
                style="display:flex;flex-direction:column;gap:8px;max-height:280px;overflow:auto;padding-top:4px;"
              >
                <div
                  v-for="(task, idx) in normalizedTasks"
                  :key="`${task.target_table}-${idx}`"
                  style="display:flex;flex-direction:column;gap:4px;padding:8px 10px;border:1px solid var(--border-subtle, #e4e4e7);border-radius:6px;background:var(--surface, #ffffff);"
                >
                  <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
                    <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;min-width:0;">
                      <strong class="mono" style="font-size:12px;">{{ task.target_table }}</strong>
                      <span v-if="task.target_kind" class="badge lineage-chip mono">{{ task.target_kind }}</span>
                      <span v-if="task.task_name && task.task_name !== task.target_table" class="section-note">{{ task.task_name }}</span>
                    </div>
                    <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
                      <span class="badge lineage-chip tabular">
                        {{ state.lang === "zh" ? `源表 ${task.source_tables.length}` : `${task.source_tables.length} sources` }}
                      </span>
                      <span class="badge lineage-chip tabular">
                        {{ state.lang === "zh" ? `字段映射 ${task.column_mappings.length}` : `${task.column_mappings.length} mappings` }}
                      </span>
                      <span v-if="typeof task.confidence === 'number'" class="badge lineage-chip tabular">
                        {{ Math.round(task.confidence * 100) }}%
                      </span>
                    </div>
                  </div>
                  <div v-if="task.source_tables.length" class="section-note mono" style="font-size:11px;word-break:break-all;">
                    {{ state.lang === "zh" ? "源表：" : "Sources: " }}{{ task.source_tables.join(", ") }}
                  </div>
                  <div v-if="task.notes || task.evidence_file" class="section-note" style="font-size:11px;">
                    <span v-if="task.evidence_file" class="mono">[{{ task.evidence_file }}]</span>
                    <span v-if="task.notes"> {{ task.notes }}</span>
                  </div>
                  <pre
                    v-if="task.cleaned_sql && task.cleaned_sql.trim()"
                    class="mono"
                    style="margin:2px 0 0;padding:6px 8px;border-radius:4px;background:var(--surface-subtle, #f4f4f5);border:1px solid var(--border-subtle, #e4e4e7);font-size:11px;white-space:pre-wrap;word-break:break-word;max-height:120px;overflow:auto;"
                  >{{ task.cleaned_sql.trim() }}</pre>
                </div>
              </div>
            </section>

            <div v-if="isUnsavedAnalysis" class="lineage-unsaved-banner" role="status">
              <div class="lineage-unsaved-text">
                <Icon name="info" :size="13" />
                <span>{{ t("lineageUnsavedBanner") }}</span>
              </div>
            </div>

            <div v-if="focusedStats" class="lineage-focus-bar">
              <div class="lineage-focus-bar-left">
                <div class="lineage-focus-actions">
                  <button type="button" class="btn btn-sm btn-primary" @click="clearLocalFocus">
                    <Icon name="arrowLeft" :size="12" />
                    <span>{{ t("lineageBackToFullGraph") }}</span>
                  </button>
                  <button v-if="focusHistory.length > 0" type="button" class="btn btn-sm" @click="stepBackFocus">
                    <span>{{ t("lineageStepBackFocus") }}</span>
                  </button>
                  <div class="lineage-hud-seg" role="group" :aria-label="state.lang === 'zh' ? '跳数范围' : 'Hop limit'">
                    <button
                      v-for="opt in HOP_OPTIONS"
                      :key="opt === null ? 'all' : `fh${opt}`"
                      type="button"
                      class="lineage-history-chip tabular"
                      :class="{ active: hopLimit === opt }"
                      @click="setHopLimit(opt)"
                    >
                      {{ opt === null ? (state.lang === "zh" ? "全部" : "All") : `${opt}H` }}
                    </button>
                  </div>
                </div>
                <nav class="lineage-breadcrumbs" :aria-label="t('lineageFocusPathLabel')">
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
                <GovSwitch
                  v-if="issueFilter === 'problems'"
                  v-model="includeInfoIssues"
                  class="lineage-info-toggle"
                  :label="t('lineageFilterIncludeInfo')"
                  :aria-label="t('lineageFilterIncludeInfo')"
                />
                <button type="button" class="lineage-history-chip" :class="{ active: issueFilter === 'review' }" @click="issueFilter = 'review'">{{ t("lineageIssueFilterReview", filterCounts.review) }}</button>
                <button type="button" class="lineage-history-chip" :class="{ active: issueFilter === 'verified' }" @click="issueFilter = 'verified'">{{ t("lineageIssueFilterVerified", filterCounts.verified) }}</button>
                <button v-if="hasCatalog" type="button" class="lineage-history-chip" :class="{ active: issueFilter === 'unmatched', 'is-ghost-chip': filterCounts.unmatched > 0 }" @click="issueFilter = 'unmatched'">{{ t("lineageFilterUnmatched", filterCounts.unmatched) }}</button>
                <button v-if="isGraphView" type="button" class="lineage-history-chip" :class="{ active: nodeRiskFilter === 'risk' }" @click="nodeRiskFilter = nodeRiskFilter === 'risk' ? 'all' : 'risk'">{{ t("lineageQuickFilterRisk") }}</button>
                <button v-if="hasScriptNodes" type="button" class="lineage-history-chip" :class="{ active: hideScriptNodes }" @click="hideScriptNodes = !hideScriptNodes">{{ t("lineageHideScriptNodes") }}</button>
              </div>
              <div class="lineage-inspector-strip" role="group" :aria-label="t('lineageInspectorGroup')">
                <button
                  type="button"
                  class="lineage-inspector-pill lineage-pf-toggle"
                  :class="{ active: activeInspector === 'path' }"
                  :aria-pressed="activeInspector === 'path'"
                  :title="t('lineagePathToggle')"
                  @click="toggleInspector('path')"
                >
                  <Icon name="link" :size="11" />
                  <span>{{ t("lineageInspectorPath") }}</span>
                </button>
                <button
                  type="button"
                  class="lineage-inspector-pill lineage-bm-toggle"
                  :class="{ active: activeInspector === 'bookmarks' }"
                  :aria-pressed="activeInspector === 'bookmarks'"
                  :title="t('lineageBookmarkToggle')"
                  @click="toggleInspector('bookmarks')"
                >
                  <Icon name="archive" :size="11" />
                  <span>{{ t("lineageInspectorBookmarks") }}<template v-if="bookmarks.length"> ({{ bookmarks.length }})</template></span>
                </button>
                <button
                  type="button"
                  class="lineage-inspector-pill lineage-diag-toggle"
                  :class="{ active: activeInspector === 'topology', 'is-problem-chip': Boolean(topologyDiagnostics && topologyDiagnostics.cycles.length > 0) }"
                  :aria-pressed="activeInspector === 'topology'"
                  :title="t('lineageDiagToggle')"
                  @click="toggleInspector('topology')"
                >
                  <Icon name="shield" :size="11" />
                  <span>{{ t("lineageInspectorTopology") }}<template v-if="topologyDiagnostics && topologyDiagnostics.cycles.length"> ({{ topologyDiagnostics.cycles.length }})</template></span>
                </button>
                <button
                  type="button"
                  class="lineage-inspector-pill lineage-taint-toggle"
                  :class="{ active: activeInspector === 'taint', 'is-problem-chip': Boolean(taintAudit && taintAudit.taint.unsanitized_leaks.length > 0) }"
                  :aria-pressed="activeInspector === 'taint'"
                  :title="t('lineageTaintToggle')"
                  @click="toggleInspector('taint')"
                >
                  <Icon name="alert" :size="11" />
                  <span>{{ t("lineageInspectorTaint") }}<template v-if="taintAudit && taintAudit.taint.unsanitized_leaks.length"> ({{ taintAudit.taint.unsanitized_leaks.length }})</template></span>
                </button>
                <button
                  type="button"
                  class="lineage-inspector-pill lineage-prompt-toggle"
                  :class="{ active: activeInspector === 'prompt' }"
                  :aria-pressed="activeInspector === 'prompt'"
                  :title="t('lineageAiTitle')"
                  @click="toggleInspector('prompt')"
                >
                  <Icon name="sparkles" :size="11" />
                  <span>{{ t("lineageInspectorPrompt") }}</span>
                </button>
              </div>
              <div class="lineage-search-group">
                <select v-if="branchCatalog.branches.length > 1" v-model="selectedBranchKey" class="select lineage-branch-select" :aria-label="t('lineageBranchSelect')">
                  <option value="all">{{ t("lineageBranchAll", branchCatalog.branches.length) }}</option>
                  <option v-for="b in branchCatalog.branches" :key="b.key" :value="b.key">{{ b.label }} ({{ b.edgeCount }}{{ b.problemCount ? ` · ⚠${b.problemCount}` : "" }})</option>
                </select>
                <input
                  ref="searchInputRef"
                  v-model="graphSearch"
                  type="text"
                  class="input lineage-graph-search"
                  :placeholder="t('lineageGraphSearchPlaceholder')"
                  @keydown.enter.prevent="jumpToTopColumnMatch"
                />
              </div>
            </div>

            <div v-if="columnSearchMatches.length > 0" class="lineage-filter-group lineage-column-search-strip" role="listbox" :aria-label="t('lineageColumnMatchesLabel')">
              <span class="section-note">{{ t("lineageColumnMatchesLabel") }}:</span>
              <button
                v-for="m in columnSearchMatches"
                :key="`${m.nodeId}:${m.fieldId}`"
                type="button"
                class="lineage-history-chip mono"
                :class="{ active: selectedNodeId === m.nodeId && selectedFieldId === m.fieldId }"
                @click="selectColumnMatch(m, true)"
              >
                {{ m.nodeName }}.{{ m.fieldName }}
              </button>
            </div>

            <div v-if="activeInspector === 'path'" class="lineage-path-bar" role="region" :aria-label="t('lineagePathToggle')">
              <div class="lineage-path-controls">
                <select v-model="pathSourceId" class="select lineage-path-select" :aria-label="t('lineagePathSource')">
                  <option value="">{{ t("lineagePathSource") }}: {{ t("lineagePathPlaceholder") }}</option>
                  <option v-for="n in pathNodeOptions" :key="`src-${n.id}`" :value="n.id">{{ n.name }}</option>
                </select>
                <button type="button" class="btn btn-sm btn-quiet" :title="t('lineagePathSwap')" :disabled="!pathSourceId && !pathTargetId" @click="swapPathEndpoints()">
                  <Icon name="arrowRight" :size="12" />
                </button>
                <select v-model="pathTargetId" class="select lineage-path-select" :aria-label="t('lineagePathTarget')">
                  <option value="">{{ t("lineagePathTarget") }}: {{ t("lineagePathPlaceholder") }}</option>
                  <option v-for="n in pathNodeOptions" :key="`dst-${n.id}`" :value="n.id">{{ n.name }}</option>
                </select>
                <button type="button" class="btn btn-sm btn-quiet" :disabled="!pathSourceId && !pathTargetId" @click="clearPathFinder()">
                  {{ t("lineagePathClear") }}
                </button>
              </div>
              <div v-if="shortestPathResult" class="lineage-path-result">
                <span v-if="shortestPathResult.notFound" class="badge lineage-chip lineage-chip-warn">{{ t("lineagePathNotFound") }}</span>
                <span v-else-if="shortestPathResult.sameNode" class="badge lineage-chip">{{ t("lineagePathSameNode") }}</span>
                <template v-else>
                  <span class="badge lineage-chip lineage-path-badge tabular">{{ t("lineagePathHops", shortestPathResult.hops) }}</span>
                  <span v-if="shortestPathResult.reversed" class="badge lineage-chip lineage-chip-warn">{{ t("lineagePathReversed") }}</span>
                  <nav class="lineage-breadcrumbs lineage-path-crumbs" :aria-label="t('lineageShortestPathLabel')">
                    <template v-for="(nid, idx) in shortestPathResult.nodeIds" :key="`${nid}-${idx}`">
                      <span v-if="idx > 0" class="lineage-crumb-sep">→</span>
                      <button type="button" class="lineage-crumb mono lineage-path-crumb" @click="jumpPathNode(nid)">
                        {{ nodeNames.get(nid) ?? nid }}
                      </button>
                    </template>
                  </nav>
                </template>
              </div>
            </div>

            <div v-else-if="activeInspector === 'bookmarks'" class="lineage-bookmark-bar" role="region" :aria-label="t('lineageBookmarkToggle')">
              <div class="lineage-bookmark-save-row">
                <input
                  v-model="bookmarkName"
                  type="text"
                  class="input lineage-bookmark-input"
                  :placeholder="t('lineageBookmarkPlaceholder')"
                  @keydown.enter="saveCurrentBookmark()"
                />
                <button type="button" class="btn btn-sm btn-primary" @click="saveCurrentBookmark()">
                  <Icon name="plus" :size="12" />
                  <span>{{ t("lineageBookmarkSave") }}</span>
                </button>
              </div>
              <div v-if="!bookmarks.length" class="section-note lineage-bookmark-empty">{{ t("lineageBookmarkEmpty") }}</div>
              <div v-else class="lineage-bookmark-chips">
                <span v-for="bm in bookmarks" :key="bm.id" class="lineage-bookmark-chip">
                  <button type="button" class="lineage-bookmark-chip-btn" @click="recallBookmark(bm)">
                    <span>{{ bm.name }}</span>
                  </button>
                  <button
                    type="button"
                    class="lineage-bookmark-chip-del"
                    :title="t('lineageBookmarkDelete')"
                    :aria-label="t('lineageBookmarkDelete')"
                    @click="deleteBookmark(bm.id)"
                  >
                    <Icon name="close" :size="10" />
                  </button>
                </span>
              </div>
            </div>

            <div v-else-if="activeInspector === 'topology' && topologyDiagnostics" class="lineage-diag-panel" role="region" :aria-label="t('lineageDiagTitle')">
              <div class="lineage-diag-head">
                <div class="lineage-diag-head-left">
                  <strong class="lineage-diag-title">
                    <Icon name="shield" :size="13" />
                    <span>{{ t("lineageDiagTitle") }}</span>
                  </strong>
                </div>
                <div class="lineage-head-actions">
                  <button type="button" class="btn btn-sm" @click="copyTopologyAudit()">
                    <Icon name="copy" :size="12" />
                    <span>{{ t("lineageDiagCopyMd") }}</span>
                  </button>
                  <button type="button" class="btn btn-sm btn-quiet" :aria-label="t('cancel')" @click="activeInspector = ''">
                    <Icon name="close" :size="12" />
                  </button>
                </div>
              </div>

              <div class="lineage-diag-kpis tabular">
                <span class="lineage-diag-kpi" :class="topologyDiagnostics.cycles.length ? 'is-danger' : 'is-ok'">
                  {{ t("lineageDiagCycles") }}: <strong>{{ topologyDiagnostics.cycles.length }}</strong>
                </span>
                <span class="lineage-diag-kpi">
                  {{ t("lineageDiagHubs") }}: <strong>{{ topologyDiagnostics.hubs.length }}</strong>
                </span>
                <span class="lineage-diag-kpi">
                  {{ t("lineageDiagRoots") }}: <strong>{{ topologyDiagnostics.roots.length }}</strong>
                </span>
                <span class="lineage-diag-kpi">
                  {{ t("lineageDiagSinks") }}: <strong>{{ topologyDiagnostics.sinks.length }}</strong>
                </span>
                <span class="lineage-diag-kpi" :class="{ 'is-warn': topologyDiagnostics.orphans.length > 0 }">
                  {{ t("lineageDiagOrphans") }}: <strong>{{ topologyDiagnostics.orphans.length }}</strong>
                </span>
              </div>

              <div class="lineage-diag-grid">
                <div class="lineage-diag-section">
                  <div class="lineage-diag-section-title">
                    <span>{{ t("lineageDiagCycles") }}</span>
                    <span class="badge mono" :class="topologyDiagnostics.cycles.length ? 'lineage-chip-rejected' : 'lineage-chip-parsed'">
                      {{ topologyDiagnostics.cycles.length }}
                    </span>
                  </div>
                  <div v-if="!topologyDiagnostics.cycles.length" class="section-note">{{ t("lineageDiagCyclesNone") }}</div>
                  <div v-else class="lineage-diag-cycles">
                    <div v-for="(chain, ci) in topologyDiagnostics.cycles" :key="`cyc-${ci}`" class="lineage-diag-cycle-row">
                      <template v-for="(nid, ni) in chain" :key="`cn-${ci}-${ni}`">
                        <span v-if="ni > 0" class="lineage-crumb-sep">→</span>
                        <button type="button" class="lineage-diag-chip is-cycle mono" @click="jumpPathNode(nid)">
                          {{ nodeNames.get(nid) ?? nid }}
                        </button>
                      </template>
                    </div>
                  </div>
                </div>

                <div class="lineage-diag-section">
                  <div class="lineage-diag-section-title">
                    <span>{{ t("lineageDiagHubs") }}</span>
                    <span class="badge mono">{{ topologyDiagnostics.hubs.length }}</span>
                  </div>
                  <div v-if="!topologyDiagnostics.hubs.length" class="section-note">{{ t("lineageDiagHubsNone") }}</div>
                  <div v-else class="lineage-diag-chips">
                    <button
                      v-for="hub in topologyDiagnostics.hubs"
                      :key="`hub-${hub.id}`"
                      type="button"
                      class="lineage-diag-chip mono"
                      @click="jumpPathNode(hub.id)"
                    >
                      <span>{{ hub.name }}</span>
                      <span class="lineage-diag-deg tabular">{{ t("lineageDiagDegree", hub.inDeg, hub.outDeg) }}</span>
                    </button>
                  </div>
                </div>

                <div class="lineage-diag-section">
                  <div class="lineage-diag-section-title">
                    <span>{{ t("lineageDiagRoots") }}</span>
                    <span class="badge mono">{{ topologyDiagnostics.roots.length }}</span>
                  </div>
                  <div v-if="!topologyDiagnostics.roots.length" class="section-note">{{ t("lineageDiagNone") }}</div>
                  <div v-else class="lineage-diag-chips">
                    <button
                      v-for="r in topologyDiagnostics.roots.slice(0, 18)"
                      :key="`rt-${r.id}`"
                      type="button"
                      class="lineage-diag-chip mono"
                      @click="jumpPathNode(r.id)"
                    >
                      <span>{{ r.name }}</span>
                      <span class="lineage-diag-deg tabular">↓{{ r.outDeg }}</span>
                    </button>
                    <span v-if="topologyDiagnostics.roots.length > 18" class="section-note">
                      {{ t("lineageDiagMore", topologyDiagnostics.roots.length - 18) }}
                    </span>
                  </div>
                </div>

                <div class="lineage-diag-section">
                  <div class="lineage-diag-section-title">
                    <span>{{ t("lineageDiagSinks") }}</span>
                    <span class="badge mono">{{ topologyDiagnostics.sinks.length }}</span>
                  </div>
                  <div v-if="!topologyDiagnostics.sinks.length" class="section-note">{{ t("lineageDiagNone") }}</div>
                  <div v-else class="lineage-diag-chips">
                    <button
                      v-for="s in topologyDiagnostics.sinks.slice(0, 18)"
                      :key="`sk-${s.id}`"
                      type="button"
                      class="lineage-diag-chip mono"
                      @click="jumpPathNode(s.id)"
                    >
                      <span>{{ s.name }}</span>
                      <span class="lineage-diag-deg tabular">↑{{ s.inDeg }}</span>
                    </button>
                    <span v-if="topologyDiagnostics.sinks.length > 18" class="section-note">
                      {{ t("lineageDiagMore", topologyDiagnostics.sinks.length - 18) }}
                    </span>
                  </div>
                </div>

                <div class="lineage-diag-section">
                  <div class="lineage-diag-section-title">
                    <span>{{ t("lineageDiagOrphans") }}</span>
                    <span class="badge mono">{{ topologyDiagnostics.orphans.length }}</span>
                  </div>
                  <div v-if="!topologyDiagnostics.orphans.length" class="section-note">{{ t("lineageDiagNone") }}</div>
                  <div v-else class="lineage-diag-chips">
                    <button
                      v-for="o in topologyDiagnostics.orphans.slice(0, 18)"
                      :key="`or-${o.id}`"
                      type="button"
                      class="lineage-diag-chip mono"
                      @click="jumpPathNode(o.id)"
                    >
                      <span>{{ o.name }}</span>
                    </button>
                    <span v-if="topologyDiagnostics.orphans.length > 18" class="section-note">
                      {{ t("lineageDiagMore", topologyDiagnostics.orphans.length - 18) }}
                    </span>
                  </div>
                </div>
              </div>
            </div>

            <section v-else-if="activeInspector === 'taint'" class="lineage-report lineage-report-compact lineage-inspector-taint" role="status">
              <ErrorBanner v-if="taintError" :summary="taintError" />
              <span v-else-if="taintBusy && !taintAudit" class="section-note">{{ t("loading") }}</span>
              <div v-else-if="taintAudit" class="lineage-report-chips">
                <span class="badge lineage-chip lineage-chip-warn">
                  <span>{{ t("lineageTaintHits", taintAudit.extended_hits.length) }}</span>
                </span>
                <span class="badge lineage-chip">
                  <span>{{ t("lineageTaintQuasi", taintAudit.quasi_identifiers.length) }}</span>
                </span>
                <span
                  class="badge lineage-chip"
                  :class="taintAudit.taint.unsanitized_leaks.length ? 'lineage-chip-warn' : 'lineage-chip-parsed'"
                >
                  <span>{{ t("lineageTaintLeaks", taintAudit.taint.unsanitized_leaks.length) }}</span>
                </span>
                <span v-if="!taintAudit.taint.unsanitized_leaks.length" class="section-note">
                  {{ t("lineageTaintClean") }}
                </span>
              </div>
              <button class="btn btn-sm btn-quiet" type="button" :aria-label="t('cancel')" @click="activeInspector = ''"><Icon name="close" :size="12" /></button>
            </section>

            <div v-else-if="activeInspector === 'prompt'" class="lineage-ai-panel">
              <div class="lineage-ai-head">
                <strong>{{ t("lineageAiTitle") }}</strong>
                <div class="lineage-head-actions">
                  <button v-if="activeEgo?.focus_table" class="btn btn-sm" type="button" @click="openTable(activeEgo.focus_table)">{{ t("lineageOpenFocusTable") }}</button>
                  <button class="btn btn-sm btn-primary" type="button" @click="askLineageAiStudio">
                    <Icon name="sparkles" :size="12" />
                    <span>{{ state.lang === "zh" ? "在 AI 工作台提问" : "Ask in AI Studio" }}</span>
                  </button>
                  <button class="btn btn-sm" type="button" @click="copyAiPrompt"><span>{{ aiPromptCopied ? t("lineageAiCopied") : t("lineageAiCopy") }}</span></button>
                  <button class="btn btn-sm btn-quiet" type="button" :aria-label="t('cancel')" @click="activeInspector = ''"><Icon name="close" :size="12" /></button>
                </div>
              </div>
              <div v-if="activeEgo" class="lineage-ai-scope mono">{{ t("lineageAiScopeSummary", activeEgo.focus_table, activeEgo.graph.nodes.length, activeEgo.graph.edges.length, egoDepth, activeEgo.pii_alerts?.length ?? 0) }}</div>
              <div class="lineage-ai-chips">
                <button v-for="k in ['lineageAiPresetImpact', 'lineageAiPresetPii', 'lineageAiPresetCycle', 'lineageAiPresetChecklist']" :key="k" type="button" class="export-aikb-pill" @click="aiQuestion = t(k)">{{ t(k) }}</button>
              </div>
              <input v-model="aiQuestion" class="input" type="text" :placeholder="t('lineageAiPlaceholder')" />
              <pre class="lineage-ai-preview mono">{{ aiPromptText }}</pre>
            </div>

            <div v-if="issueFilter === 'problems' && visibleIssues.length > 0" class="lineage-issues-strip">
              <div class="lineage-issues-strip-head" style="justify-content:space-between;flex-wrap:wrap;gap:8px;">
                <span style="display:inline-flex;align-items:center;gap:6px;"><Icon name="alert" :size="13" /><span>{{ t("lineageIssuesStripTitle", visibleIssues.length) }}</span></span>
                <button
                  v-if="providerReady"
                  type="button"
                  class="btn btn-sm btn-primary"
                  :disabled="repairBusy"
                  @click="repairIssuesWithAi"
                >
                  <Icon name="sparkles" :size="12" />
                  <span>{{ repairBusy ? t("lineageRepairBusy") : (state.lang === "zh" ? "AI 协助补全未解析 SQL" : "AI Repair Unparsed SQL") }}</span>
                </button>
              </div>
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
              :rows="filteredTableRows" :total-rows="filteredTableRows.length" :branch-count="branchCatalog.branches.length"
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
              :path-node-ids="pathHighlightNodeIds"
              :path-edge-keys="pathHighlightEdgeKeys"
              :focus-banner-label="canvasFocusLabel"
              :hop-limit="hopLimit"
              :focused-node-active="Boolean(focusedStats)"
              :lang="state.lang"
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
              @exit-focus="exitAnyFocus"
              @select-edge="selectEdge"
              @clear-selection="clearSelection"
              @set-hop-limit="setHopLimit"
            />
          </template>
        </section>

        <LineageDetailDrawer
          v-show="!detailCollapsed" v-model:actor="actor" v-model:selected-field-id="selectedFieldId"
          :selected-edge="selectedEdge" :selected-node="selectedNode" :selected-field="selectedField"
          :can-review="canReview" :review-busy="reviewBusy" :root="root" :busy="busy" :lang="state.lang"
          :field-flows="fieldFlows" :has-catalog="hasCatalog" :selected-node-match="selectedNodeMatch"
          :node-impact="selectedNodeImpact" :node-impact-details="selectedNodeImpactDetails"
          :upstream-formula="upstreamFormula" :downstream-formula="downstreamFormula"
          :edge-end-label="edgeEndLabel" :evidence-ref-label="evidenceRefLabel" :relation-label="relationLabel"
          :transform-label="transformLabel" :evidence-label="evidenceLabel" :confidence-label="confidenceLabel"
          :status-label="statusLabel" :status-icon="statusIcon" :kind-label="kindLabel" :origin-label="originLabel"
          :repair-busy="repairBusy" :repair-error="repairError" :repair-need-sql="repairNeedSql"
          :repair-dirty="graphDirty && Boolean(graph?.id)" :repair-candidates="repairCandidates"
          :repair-quarantined="repairQuarantined" :repair-completed="repairCompleted"
          :path-source-id="pathSourceId"
          @request-review="requestReview" @open-ego="openEgoGraph" @open-table="openTable"
          @verify-in-query="verifyNodeInQuery" @copy-node-context="copyNodeLineageContext" @ask-ai-with-node="askNodeInAiStudio"
          @request-repair="requestRepair" @accept-repair="acceptRepair" @reject-repair="rejectRepair"
          @request-save="requestSave" @save-repaired="saveRepairedGraph"
          @set-path-endpoint="handleSetPathEndpoint"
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
      @confirm-clear="clearOpen = false; files = []; resetAiCleaningState(); aiCleanedOpen = false" @confirm-save="confirmSave"
      @confirm-delete="confirmDelete" @confirm-review="confirmReview"
      @confirm-feedback="confirmFeedback"
    />
  </div>
</template>

<style scoped>
.lineage-canvas-progress {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin: 0 0 10px;
  padding: 10px 14px;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-sm);
  background: var(--dc-surface);
}

.lineage-canvas-progress-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.lineage-canvas-progress-title {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.lineage-canvas-progress-msg {
  font-size: 12px;
  color: var(--dc-text-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.lineage-canvas-progress-metrics {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  font-size: 11px;
  color: var(--dc-text-3);
}

.lineage-canvas-progress-metrics strong {
  color: var(--dc-text);
  font-weight: 600;
}

.lineage-canvas-progress-track {
  height: 5px;
  width: 100%;
  border-radius: 999px;
  background: var(--dc-line);
  overflow: hidden;
}

.lineage-canvas-progress-fill {
  height: 100%;
  border-radius: 999px;
  background: var(--dc-text);
  transition: width 0.35s ease;
}
</style>
