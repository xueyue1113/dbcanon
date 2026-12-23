<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import GovSwitch from "./GovSwitch.vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import {
  lineageAnalyze,
  lineageBatchReview,
  lineageCatalogOverview,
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
  type EvidenceRef,
  type LineageEdge,
  type LineageGraph,
  type LineageIndexEntry,
  type LineageReviewAction,
  type LineageStaleInfo,
  type LineageVerificationStatus,
} from "./api";
import {
  buildAiLineagePrompt,
  buildLineageAdjacency,
  computeLineageLayout,
  exportLineageMermaid,
  exportLineageSvgString,
  mountLineageViewer,
  traceConnectedChainFromAdj,
  type LineageNodeMeta,
  type LineageViewerHandle,
} from "./lineageViewer";
import { aiConfig, describe, lineageEnabled, lineageFocusTable, openTable, projectRoot, showToast, state, t } from "./state";
import { formatStamp } from "./time";
import { useModal } from "./useModal";

interface InputFile {
  id: number;
  name: string;
  content: string;
}

const MAX_FILES = 50;
const MAX_FILE_BYTES = 10 * 1024 * 1024;
const FALLBACK_LIMIT = 80;
const REVIEWABLE: LineageVerificationStatus[] = ["inferred", "review_required", "accepted"];
const STATUS_ICONS: Record<LineageVerificationStatus, string> = {
  parsed: "check",
  inferred: "sparkles",
  review_required: "issue",
  accepted: "check",
  rejected: "close",
  superseded: "close",
};
const REVIEW_TITLE_KEYS: Record<LineageReviewAction, string> = {
  accept: "lineageReviewAcceptTitle",
  reject: "lineageReviewRejectTitle",
  reopen: "lineageReviewReopenTitle",
};
const REVIEW_CONFIRM_KEYS: Record<LineageReviewAction, string> = {
  accept: "lineageReviewConfirmAccept",
  reject: "lineageReviewConfirmReject",
  reopen: "lineageReviewConfirmReopen",
};
const REVIEW_DONE_KEYS: Record<LineageReviewAction, string> = {
  accept: "lineageReviewAccepted",
  reject: "lineageReviewRejected",
  reopen: "lineageReviewReopened",
};
const REVIEW_BODY_KEYS: Record<LineageReviewAction, string> = {
  accept: "lineageReviewAcceptBody",
  reject: "lineageReviewRejectBody",
  reopen: "lineageReviewReopenBody",
};

const files = ref<InputFile[]>([]);
const busy = ref(false);
const error = ref("");
const graph = ref<LineageGraph | null>(null);
const aiUsed = ref(false);
const aiError = ref("");
const useAi = ref(true);
const currentId = ref("");
const saveName = ref("");
const saved = ref<LineageIndexEntry[]>([]);
const staleInfo = ref<LineageStaleInfo[]>([]);
const savedQuery = ref("");
const searchHits = ref<LineageIndexEntry[] | null>(null);
const actor = ref(localStorage.getItem("dbcanon.v3.actor") ?? "");
const selectedEdgeId = ref("");
const selectedNodeId = ref("");
const selectedFieldId = ref("");
const issuesOpen = ref(false);
const sideTab = ref<"sources" | "saved" | "catalog">("sources");
const catalogOverview = ref<CatalogLineageOverview | null>(null);
const catalogBusy = ref(false);
const egoFocusQuery = ref("");
const egoHistory = ref<string[]>([]);
const egoTableOptions = computed(() => {
  const seen = new Set<string>();
  const list: string[] = [];
  for (const hub of catalogOverview.value?.hub_tables ?? []) {
    if (hub.table && !seen.has(hub.table)) {
      seen.add(hub.table);
      list.push(hub.table);
    }
  }
  for (const node of activeEgo.value?.graph?.nodes ?? []) {
    const label = node.name || node.id;
    if (label && !seen.has(label)) {
      seen.add(label);
      list.push(label);
    }
  }
  return list.slice(0, 80);
});
const egoDirection = ref<"both" | "upstream" | "downstream">("both");
const egoDepth = ref<1 | 2 | 3>(2);
const egoMaxNodes = ref<40 | 60 | 100>(60);
function flashCopied(flag: { value: boolean }, ms = 1600): void {
  flag.value = true;
  window.setTimeout(() => {
    flag.value = false;
  }, ms);
}
const briefCopied = ref(false);
async function copyEgoBrief(): Promise<void> {
  if (!activeEgo.value?.impact_brief_markdown) return;
  await copyText(activeEgo.value.impact_brief_markdown);
  flashCopied(briefCopied, 1800);
}
const canvasMode = ref<"table" | "viewer" | "flow" | "swimlane">("flow");
const zoomLevel = ref(1);
const legendOpen = ref(false);
const swimlaneWrap = ref<HTMLElement | null>(null);
const hideScriptNodes = ref(true);
const issueFilter = ref<"all" | "problems" | "review" | "verified">("all");
const includeInfoIssues = ref(false);
const graphSearch = ref("");
const selectedBranchKey = ref("all");
const focusNodeId = ref("");
const focusHistory = ref<string[]>([]);
const showAllLargeGraph = ref(false);
const tablePage = ref(1);
const TABLE_PAGE_SIZE = 50;
const GRAPH_NODE_CAP = 48;

const LAYER_ORDER: Record<string, number> = {
  ODS: 0,
  DWD: 1,
  DIM: 2,
  DWS: 3,
  ADS: 4,
  OTHER: 5,
};

function inferTableLayer(name: string): string {
  const low = name.toLowerCase();
  if (low.startsWith("ods_") || low.includes(".ods_")) return "ODS";
  if (low.startsWith("dwd_") || low.includes(".dwd_")) return "DWD";
  if (low.startsWith("dim_") || low.includes(".dim_")) return "DIM";
  if (low.startsWith("dws_") || low.includes(".dws_")) return "DWS";
  if (low.startsWith("ads_") || low.includes(".ads_") || low.startsWith("dm_") || low.startsWith("rpt_")) return "ADS";
  return "OTHER";
}

function isReverseFlow(srcLayer: string, dstLayer: string): boolean {
  const a = LAYER_ORDER[srcLayer] ?? 5;
  const b = LAYER_ORDER[dstLayer] ?? 5;
  return a < 5 && b < 5 && a > b;
}

const hasScriptNodes = computed(() =>
  (graph.value?.nodes ?? []).some((node) => node.kind === "file" || node.kind === "job"),
);

const collapsedModel = computed(() => {
  const raw = graph.value;
  const scriptByEdge = new Map<string, string>();
  if (!raw) return { graph: null as LineageGraph | null, scriptByEdge };
  if (!hideScriptNodes.value || !hasScriptNodes.value) {
    return { graph: raw, scriptByEdge };
  }
  const wrapperIds = new Set(
    raw.nodes.filter((node) => node.kind === "file" || node.kind === "job").map((node) => node.id),
  );
  const nodeById = new Map(raw.nodes.map((node) => [node.id, node]));
  const incoming = new Map<string, LineageEdge[]>();
  const outgoing = new Map<string, LineageEdge[]>();
  for (const edge of raw.edges) {
    const inList = incoming.get(edge.target_node_id) ?? [];
    inList.push(edge);
    incoming.set(edge.target_node_id, inList);
    const outList = outgoing.get(edge.source_node_id) ?? [];
    outList.push(edge);
    outgoing.set(edge.source_node_id, outList);
  }
  const nextEdges: LineageEdge[] = [];
  const seenPairs = new Set<string>();
  const keptWrapperIds = new Set<string>();
  for (const edge of raw.edges) {
    if (!wrapperIds.has(edge.source_node_id) && !wrapperIds.has(edge.target_node_id)) {
      const pairKey = `${edge.source_node_id}=>${edge.target_node_id}`;
      if (!seenPairs.has(pairKey)) {
        seenPairs.add(pairKey);
        nextEdges.push(edge);
      }
    }
  }
  for (const wid of wrapperIds) {
    const ins = incoming.get(wid) ?? [];
    const outs = outgoing.get(wid) ?? [];
    const wNode = nodeById.get(wid);
    const scriptName = wNode?.name ?? wid;
    if (ins.length > 0 && outs.length > 0) {
      for (const inEdge of ins) {
        if (wrapperIds.has(inEdge.source_node_id)) continue;
        for (const outEdge of outs) {
          if (wrapperIds.has(outEdge.target_node_id)) continue;
          if (inEdge.source_node_id === outEdge.target_node_id) continue;
          const pairKey = `${inEdge.source_node_id}=>${outEdge.target_node_id}`;
          if (seenPairs.has(pairKey)) continue;
          seenPairs.add(pairKey);
          const mergedId = `${inEdge.id}__${outEdge.id}`;
          scriptByEdge.set(mergedId, scriptName);
          nextEdges.push({
            ...outEdge,
            id: mergedId,
            source_node_id: inEdge.source_node_id,
            target_node_id: outEdge.target_node_id,
            evidence_refs: outEdge.evidence_refs.length ? outEdge.evidence_refs : inEdge.evidence_refs,
          });
        }
      }
    } else if (ins.length > 0 || outs.length > 0) {
      keptWrapperIds.add(wid);
      for (const e of [...ins, ...outs]) {
        const pairKey = `${e.source_node_id}=>${e.target_node_id}`;
        if (!seenPairs.has(pairKey)) {
          seenPairs.add(pairKey);
          scriptByEdge.set(e.id, scriptName);
          nextEdges.push(e);
        }
      }
    }
  }
  const usedNodeIds = new Set<string>();
  for (const e of nextEdges) {
    usedNodeIds.add(e.source_node_id);
    usedNodeIds.add(e.target_node_id);
  }
  const nextNodes = raw.nodes.filter(
    (node) => (!wrapperIds.has(node.id) || keptWrapperIds.has(node.id)) && (usedNodeIds.has(node.id) || raw.edges.length === 0),
  );
  return {
    graph: {
      ...raw,
      nodes: nextNodes.length ? nextNodes : raw.nodes,
      edges: nextEdges,
    },
    scriptByEdge,
  };
});

const workingGraph = computed(() => collapsedModel.value.graph);

const workingNodeMap = computed(() => {
  const map = new Map<string, LineageGraph["nodes"][number]>();
  for (const node of workingGraph.value?.nodes ?? []) {
    map.set(node.id, node);
  }
  return map;
});


const visibleIssues = computed(() => {
  const list = graph.value?.issues ?? [];
  if (includeInfoIssues.value) return list;
  return list.filter((i) => i.severity === "error" || i.severity === "warning");
});

const edgeProblemMap = computed(() => {
  const map = new Map<string, string[]>();
  const g = workingGraph.value;
  if (!g) return map;
  const issueByEdge = new Map<string, string[]>();
  for (const iss of g.issues) {
    if (!includeInfoIssues.value && iss.severity !== "error" && iss.severity !== "warning") continue;
    if (iss.edge_id) {
      const list = issueByEdge.get(iss.edge_id) ?? [];
      list.push(iss.message || iss.code);
      issueByEdge.set(iss.edge_id, list);
    }
  }
  for (const edge of g.edges) {
    const reasons: string[] = [];
    const directIssues = issueByEdge.get(edge.id) ?? [];
    for (const msg of directIssues) reasons.push(msg);
    if (edge.verification_status === "review_required") reasons.push(t("lineageProblemReview"));
    if (edge.verification_status === "rejected") reasons.push(t("lineageProblemRejected"));
    if (edge.confidence_level === "low") reasons.push(t("lineageProblemLowConf"));
    const srcName = workingNodeMap.value.get(edge.source_node_id)?.name ?? "";
    const dstName = workingNodeMap.value.get(edge.target_node_id)?.name ?? "";
    if (srcName && dstName && isReverseFlow(inferTableLayer(srcName), inferTableLayer(dstName))) {
      reasons.push(t("lineageProblemReverse"));
    }
    if (reasons.length) map.set(edge.id, reasons);
  }
  return map;
});

const branchCatalog = computed(() => {
  const g = workingGraph.value;
  const edgeToBranch = new Map<string, string>();
  const branches: { key: string; label: string; edgeCount: number; nodeCount: number; problemCount: number }[] = [];
  if (!g) return { edgeToBranch, branches };
  const adj = new Map<string, Set<string>>();
  const outDeg = new Map<string, number>();
  for (const node of g.nodes) {
    adj.set(node.id, new Set());
    outDeg.set(node.id, 0);
  }
  for (const edge of g.edges) {
    adj.get(edge.source_node_id)?.add(edge.target_node_id);
    adj.get(edge.target_node_id)?.add(edge.source_node_id);
    outDeg.set(edge.source_node_id, (outDeg.get(edge.source_node_id) ?? 0) + 1);
  }
  const visited = new Set<string>();
  const nodeToBranch = new Map<string, string>();
  const rawComponents: { key: string; nodes: Set<string>; sinkName: string }[] = [];
  let idx = 1;
  for (const node of g.nodes) {
    if (visited.has(node.id)) continue;
    const comp = new Set<string>();
    const queue = [node.id];
    visited.add(node.id);
    while (queue.length) {
      const cur = queue.shift()!;
      comp.add(cur);
      for (const next of adj.get(cur) ?? []) {
        if (!visited.has(next)) {
          visited.add(next);
          queue.push(next);
        }
      }
    }
    const compNodes = [...comp].map((id) => workingNodeMap.value.get(id)).filter(Boolean);
    const sinks = compNodes.filter((n) => (outDeg.get(n!.id) ?? 0) === 0);
    const rep = (sinks[0] ?? compNodes[0])?.name ?? node.name;
    const key = `b${idx++}`;
    for (const id of comp) nodeToBranch.set(id, key);
    rawComponents.push({ key, nodes: comp, sinkName: rep });
  }
  const edgeCounts = new Map<string, number>();
  const problemCounts = new Map<string, number>();
  for (const edge of g.edges) {
    const bKey = nodeToBranch.get(edge.target_node_id) ?? nodeToBranch.get(edge.source_node_id) ?? "b1";
    edgeToBranch.set(edge.id, bKey);
    edgeCounts.set(bKey, (edgeCounts.get(bKey) ?? 0) + 1);
    if (edgeProblemMap.value.has(edge.id)) {
      problemCounts.set(bKey, (problemCounts.get(bKey) ?? 0) + 1);
    }
  }
  for (const comp of rawComponents) {
    const eCount = edgeCounts.get(comp.key) ?? 0;
    if (eCount === 0 && rawComponents.length > 1) continue;
    branches.push({
      key: comp.key,
      label: comp.sinkName,
      edgeCount: eCount,
      nodeCount: comp.nodes.size,
      problemCount: problemCounts.get(comp.key) ?? 0,
    });
  }
  branches.sort((a, b) => b.edgeCount - a.edgeCount || a.label.localeCompare(b.label));
  return { edgeToBranch, branches };
});

const filterCounts = computed(() => {
  const edgesList = workingGraph.value?.edges ?? [];
  let problems = 0;
  let review = 0;
  let verified = 0;
  for (const edge of edgesList) {
    if (edgeProblemMap.value.has(edge.id)) problems += 1;
    if (edge.verification_status === "review_required" || edge.verification_status === "inferred") review += 1;
    if (edge.verification_status === "parsed" || edge.verification_status === "accepted") verified += 1;
  }
  return {
    all: edgesList.length,
    problems: problems + visibleIssues.value.filter((i) => !i.edge_id).length,
    problemEdges: problems,
    review,
    verified,
  };
});

interface LineageTableRow {
  edge: LineageEdge;
  branchKey: string;
  branchLabel: string;
  sourceName: string;
  sourceLayer: string;
  targetName: string;
  targetLayer: string;
  scriptLabel: string;
  problems: string[];
}

const filteredTableRows = computed<LineageTableRow[]>(() => {
  const g = workingGraph.value;
  if (!g) return [];
  const q = graphSearch.value.trim().toLowerCase();
  const branchLabelMap = new Map(branchCatalog.value.branches.map((b) => [b.key, b.label]));
  const rows: LineageTableRow[] = [];
  for (const edge of g.edges) {
    const bKey = branchCatalog.value.edgeToBranch.get(edge.id) ?? "b1";
    if (selectedBranchKey.value !== "all" && bKey !== selectedBranchKey.value) continue;
    const problems = edgeProblemMap.value.get(edge.id) ?? [];
    if (issueFilter.value === "problems" && problems.length === 0) continue;
    if (
      issueFilter.value === "review" &&
      edge.verification_status !== "review_required" &&
      edge.verification_status !== "inferred"
    ) {
      continue;
    }
    if (
      issueFilter.value === "verified" &&
      edge.verification_status !== "parsed" &&
      edge.verification_status !== "accepted"
    ) {
      continue;
    }
    const srcName = workingNodeMap.value.get(edge.source_node_id)?.name ?? edge.source_node_id;
    const dstName = workingNodeMap.value.get(edge.target_node_id)?.name ?? edge.target_node_id;
    const refFile = edge.evidence_refs[0]?.file_id ? fileNameById.value.get(edge.evidence_refs[0].file_id) ?? "" : "";
    const scriptLabel = collapsedModel.value.scriptByEdge.get(edge.id) || refFile || edge.parser_name || "—";
    const branchLabel = branchLabelMap.get(bKey) ?? dstName;
    if (q) {
      const hay = `${srcName} ${dstName} ${scriptLabel} ${branchLabel} ${problems.join(" ")}`.toLowerCase();
      if (!hay.includes(q)) continue;
    }
    rows.push({
      edge,
      branchKey: bKey,
      branchLabel,
      sourceName: srcName,
      sourceLayer: inferTableLayer(srcName),
      targetName: dstName,
      targetLayer: inferTableLayer(dstName),
      scriptLabel,
      problems,
    });
  }
  return rows;
});

const totalTablePages = computed(() => Math.max(1, Math.ceil(filteredTableRows.value.length / TABLE_PAGE_SIZE)));

const pagedTableRows = computed(() => {
  const safePage = Math.min(Math.max(1, tablePage.value), totalTablePages.value);
  const start = (safePage - 1) * TABLE_PAGE_SIZE;
  return filteredTableRows.value.slice(start, start + TABLE_PAGE_SIZE);
});

watch([issueFilter, includeInfoIssues, graphSearch, selectedBranchKey, hideScriptNodes], () => {
  tablePage.value = 1;
});

function extractFullTableLineage(g: LineageGraph, centerId: string): {
  graph: LineageGraph;
  upstreamCount: number;
  downstreamCount: number;
} {
  const up = new Map<string, LineageEdge[]>();
  const down = new Map<string, LineageEdge[]>();
  for (const e of g.edges) {
    const d = down.get(e.source_node_id) ?? [];
    d.push(e);
    down.set(e.source_node_id, d);
    const u = up.get(e.target_node_id) ?? [];
    u.push(e);
    up.set(e.target_node_id, u);
  }
  const upNodes = new Set<string>();
  const downNodes = new Set<string>();
  const keepEdges = new Set<string>();
  const walk = (
    adj: Map<string, LineageEdge[]>,
    pickNext: (e: LineageEdge) => string,
    bucket: Set<string>,
  ) => {
    const seen = new Set<string>([centerId]);
    const queue = [centerId];
    while (queue.length) {
      const cur = queue.shift()!;
      for (const e of adj.get(cur) ?? []) {
        keepEdges.add(e.id);
        const nxt = pickNext(e);
        if (!seen.has(nxt)) {
          seen.add(nxt);
          bucket.add(nxt);
          queue.push(nxt);
        }
      }
    }
  };
  walk(up, (e) => e.source_node_id, upNodes);
  walk(down, (e) => e.target_node_id, downNodes);
  const keepNodes = new Set<string>([centerId, ...upNodes, ...downNodes]);
  return {
    graph: {
      ...g,
      nodes: g.nodes.filter((n) => keepNodes.has(n.id)),
      edges: g.edges.filter((e) => keepEdges.has(e.id)),
    },
    upstreamCount: upNodes.size,
    downstreamCount: downNodes.size,
  };
}

const focusedStats = computed(() => {
  const g = workingGraph.value;
  if (!g || !focusNodeId.value || !g.nodes.some((n) => n.id === focusNodeId.value)) return null;
  const res = extractFullTableLineage(g, focusNodeId.value);
  return {
    ...res,
    name: workingNodeMap.value.get(focusNodeId.value)?.name ?? focusNodeId.value,
  };
});

const graphViewportInfo = computed(() => {
  const g = workingGraph.value;
  if (!g) return { graph: null as LineageGraph | null, truncated: false, totalNodes: 0 };
  if (focusedStats.value) {
    return { graph: focusedStats.value.graph, truncated: false, totalNodes: g.nodes.length };
  }
  const allowedEdgeIds = new Set(filteredTableRows.value.map((r) => r.edge.id));
  const filteredEdgesList = g.edges.filter((e) => allowedEdgeIds.has(e.id));
  const usedIds = new Set<string>();
  for (const e of filteredEdgesList) {
    usedIds.add(e.source_node_id);
    usedIds.add(e.target_node_id);
  }
  const q = graphSearch.value.trim().toLowerCase();
  const baseNodes = g.nodes.filter((n) => {
    if (filteredEdgesList.length > 0) return usedIds.has(n.id);
    if (q) return n.name.toLowerCase().includes(q);
    return true;
  });
  if (!showAllLargeGraph.value && baseNodes.length > GRAPH_NODE_CAP) {
    const degree = new Map<string, number>();
    for (const e of filteredEdgesList) {
      const weight = edgeProblemMap.value.has(e.id) ? 3 : 1;
      degree.set(e.source_node_id, (degree.get(e.source_node_id) ?? 0) + weight);
      degree.set(e.target_node_id, (degree.get(e.target_node_id) ?? 0) + weight);
    }
    const topIds = new Set(
      [...baseNodes]
        .sort((a, b) => (degree.get(b.id) ?? 0) - (degree.get(a.id) ?? 0) || a.name.localeCompare(b.name))
        .slice(0, GRAPH_NODE_CAP)
        .map((n) => n.id),
    );
    return {
      graph: {
        ...g,
        nodes: baseNodes.filter((n) => topIds.has(n.id)),
        edges: filteredEdgesList.filter((e) => topIds.has(e.source_node_id) && topIds.has(e.target_node_id)),
      },
      truncated: true,
      totalNodes: baseNodes.length,
    };
  }
  return {
    graph: {
      ...g,
      nodes: baseNodes,
      edges: filteredEdgesList,
    },
    truncated: false,
    totalNodes: baseNodes.length,
  };
});

const displayGraph = computed(() => graphViewportInfo.value.graph);

function focusNodeInGraph(nodeId: string, switchToFlow = true): void {
  if (focusNodeId.value && focusNodeId.value !== nodeId) {
    focusHistory.value = [...focusHistory.value, focusNodeId.value];
  }
  focusNodeId.value = nodeId;
  selectedNodeId.value = nodeId;
  selectedEdgeId.value = "";
  if (switchToFlow && canvasMode.value === "table") {
    canvasMode.value = "flow";
  }
}

function stepBackFocus(): void {
  if (focusHistory.value.length > 0) {
    const prev = focusHistory.value[focusHistory.value.length - 1];
    focusHistory.value = focusHistory.value.slice(0, -1);
    focusNodeId.value = prev;
    selectedNodeId.value = prev;
    selectedEdgeId.value = "";
  } else {
    focusNodeId.value = "";
    selectedNodeId.value = "";
  }
}

function clearLocalFocus(): void {
  focusHistory.value = [];
  focusNodeId.value = "";
}

function zoomIn(): void {
  zoomLevel.value = Math.min(2, Math.round((zoomLevel.value + 0.15) * 100) / 100);
}

function zoomOut(): void {
  zoomLevel.value = Math.max(0.45, Math.round((zoomLevel.value - 0.15) * 100) / 100);
}

watch([canvasMode, () => displayGraph.value?.nodes.length], () => {
  if (canvasMode.value === "flow" || canvasMode.value === "swimlane") {
    void nextTick(() => zoomFit());
  } else if (canvasMode.value === "viewer") {
    void syncViewer(true);
  }
});

function zoomFit(): void {
  const host = swimlaneWrap.value;
  const lay = swimlane.value;
  if (!host || !lay || lay.width <= 0) {
    zoomLevel.value = 1;
    return;
  }
  const available = Math.max(320, host.clientWidth - 20);
  const ratio = Math.min(1, available / lay.width);
  zoomLevel.value = Math.max(0.45, Math.round(ratio * 100) / 100);
}
const hoveredNodeId = ref<string | null>(null);
const nodeRiskFilter = ref<"all" | "pii" | "risk">("all");

function matchesRiskFilter(node: { hasPii: boolean; riskTier?: string; isFocus: boolean }): boolean {
  if (nodeRiskFilter.value === "pii") return node.hasPii || node.isFocus;
  if (nodeRiskFilter.value === "risk") return node.hasPii || Boolean(node.riskTier) || node.isFocus;
  return true;
}

const riskFilterMatchedCount = computed(() => {
  const nodes = swimlane.value?.nodes ?? [];
  if (!nodes.length) return 0;
  return nodes.filter((node) => matchesRiskFilter(node)).length;
});

function isNodeDimmed(node: { id: string; hasPii: boolean; riskTier?: string; isFocus: boolean }): boolean {
  if (hoverChain.value && !hoverChain.value.nodes.has(node.id)) return true;
  return !matchesRiskFilter(node);
}
const aiPanelOpen = ref(false);
const aiQuestion = ref("");
const mermaidCopied = ref(false);
const aiPromptCopied = ref(false);

const nodeMetaMap = computed(() => {
  const map = new Map<string, LineageNodeMeta>();
  for (const hub of catalogOverview.value?.hub_tables ?? []) {
    map.set(hub.table.toLowerCase(), { riskTier: hub.risk_tier, hasPii: hub.has_pii_risk });
  }
  for (const pa of catalogOverview.value?.pii_propagation_alerts ?? []) {
    const prev = map.get(pa.target_table.toLowerCase());
    map.set(pa.target_table.toLowerCase(), { riskTier: prev?.riskTier, hasPii: true });
  }
  for (const pa of activeEgo.value?.pii_alerts ?? []) {
    const prev = map.get(pa.target_table.toLowerCase());
    map.set(pa.target_table.toLowerCase(), { riskTier: prev?.riskTier, hasPii: true });
  }
  return map;
});

const swimlane = computed(() => {
  const target = displayGraph.value;
  if (!target) return null;
  const mode = canvasMode.value === "swimlane" ? "swimlane" : "flow";
  const focusName = focusNodeId.value
    ? (workingNodeMap.value.get(focusNodeId.value)?.name ?? "")
    : (activeEgo.value?.focus_table ?? "");
  return computeLineageLayout(
    target,
    mode,
    nodeMetaMap.value,
    focusName,
  );
});

const lineageAdjacency = computed(() => {
  const target = displayGraph.value;
  if (!target) return null;
  return buildLineageAdjacency(target);
});

const hoverChain = computed(() => {
  if (!lineageAdjacency.value || !hoveredNodeId.value) return null;
  return traceConnectedChainFromAdj(lineageAdjacency.value, hoveredNodeId.value);
});

const aiPromptText = computed(() => {
  if (!graph.value) return "";
  return buildAiLineagePrompt(
    graph.value,
    activeEgo.value?.focus_table ?? "",
    aiQuestion.value,
    activeEgo.value?.pii_alerts ?? [],
    activeEgo.value?.impact_brief_markdown ?? "",
  );
});

async function copyMermaid(): Promise<void> {
  const target = displayGraph.value ?? graph.value;
  if (!target) return;
  await copyText(exportLineageMermaid(target));
  flashCopied(mermaidCopied);
}

function triggerBrowserDownload(fileName: string, content: string, mime: string): void {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = fileName;
  document.body.appendChild(link);
  link.click();
  document.body.removeChild(link);
  window.setTimeout(() => URL.revokeObjectURL(url), 4000);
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
  const fileName = `${(target.name || "lineage").replace(/[^a-zA-Z0-9_-]/g, "_")}.svg`;
  try {
    const savedPath = await lineageExportFile({
      project_root: root.value || "",
      file_name: fileName,
      content: svg,
    });
    showToast(t("lineageExportSaved", savedPath), { tone: "success" });
  } catch {
    triggerBrowserDownload(fileName, svg, "image/svg+xml;charset=utf-8");
    showToast(t("lineageExportDownloaded", fileName), { tone: "success" });
  }
}

async function downloadTableCsv(): Promise<void> {
  const rows = filteredTableRows.value;
  if (!rows.length) return;
  const esc = (v: string) => `"${v.replace(/"/g, '""')}"`;
  const header = ["branch", "source_table", "source_layer", "relation", "script", "target_table", "target_layer", "status", "problems"];
  const lines = [
    header.join(","),
    ...rows.map((r) =>
      [
        r.branchLabel,
        r.sourceName,
        r.sourceLayer,
        r.edge.relation_type,
        r.scriptLabel,
        r.targetName,
        r.targetLayer,
        r.edge.verification_status,
        r.problems.join(" | "),
      ]
        .map(esc)
        .join(","),
    ),
  ];
  const csv = "﻿" + lines.join("\n");
  const fileName = `${(graph.value?.name || "lineage").replace(/[^a-zA-Z0-9_-]/g, "_")}_branches.csv`;
  try {
    const savedPath = await lineageExportFile({
      project_root: root.value || "",
      file_name: fileName,
      content: csv,
    });
    showToast(t("lineageExportSaved", savedPath), { tone: "success" });
  } catch {
    triggerBrowserDownload(fileName, csv, "text/csv;charset=utf-8");
    showToast(t("lineageExportDownloaded", fileName), { tone: "success" });
  }
}

async function copyAiPrompt(): Promise<void> {
  if (!aiPromptText.value) return;
  await copyText(aiPromptText.value);
  flashCopied(aiPromptCopied);
}

function setQuickAiPrompt(text: string): void {
  aiQuestion.value = text;
}
const activeDomainFilter = ref("");
const activeEgo = ref<EgoLineageResult | null>(null);
const sideCollapsed = ref(false);
const detailCollapsed = ref(true);

watch([selectedNodeId, selectedEdgeId, selectedFieldId], ([node, edge, field]) => {
  if (node || edge || field) detailCollapsed.value = false;
});
const pasteName = ref("");
const pasteContent = ref("");
const reviewAction = ref<LineageReviewAction | "">("");
const reviewNote = ref("");
const reviewBusy = ref(false);
const viewerHost = ref<HTMLElement | null>(null);
const viewerFailed = ref(false);
const picker = ref<HTMLInputElement | null>(null);

const clearEl = ref<HTMLElement | null>(null);
const clearOpen = ref(false);
const saveEl = ref<HTMLElement | null>(null);
const saveOpen = ref(false);
const deleteEl = ref<HTMLElement | null>(null);
const deleteOpen = ref(false);
const deleteTarget = ref<LineageIndexEntry | null>(null);
const reviewEl = ref<HTMLElement | null>(null);
const reviewOpen = ref(false);

let nextId = 1;
let searchToken = 0;
let viewerHandle: LineageViewerHandle | null = null;
let viewerMounting = false;
let viewerClosed = false;

const clearModal = useModal({
  open: clearOpen,
  container: clearEl,
  onClose: () => {
    clearOpen.value = false;
  },
});

const saveModal = useModal({
  open: saveOpen,
  container: saveEl,
  onClose: () => {
    saveOpen.value = false;
  },
});

const deleteModal = useModal({
  open: deleteOpen,
  container: deleteEl,
  onClose: () => {
    deleteOpen.value = false;
  },
});

const reviewModal = useModal({
  open: reviewOpen,
  container: reviewEl,
  busy: reviewBusy,
  onClose: () => {
    if (reviewBusy.value) return;
    reviewOpen.value = false;
    reviewAction.value = "";
  },
});

const providerReady = computed(() => Boolean(aiConfig.value && aiConfig.value.kind !== "disabled"));
const root = computed(() => projectRoot.value);
const quality = computed(() => graph.value?.quality ?? null);
const edges = computed(() => graph.value?.edges ?? []);
const issues = computed(() => graph.value?.issues ?? []);
const selectedEdge = computed(() => (workingGraph.value?.edges ?? edges.value).find((edge) => edge.id === selectedEdgeId.value) ?? edges.value.find((edge) => edge.id === selectedEdgeId.value) ?? null);
const selectedNode = computed(() => graph.value?.nodes.find((node) => node.id === selectedNodeId.value) ?? null);
const selectedField = computed(() => selectedNode.value?.fields.find((field) => field.id === selectedFieldId.value) ?? null);
const canReview = computed(() => Boolean(graph.value && graph.value.status === "saved" && graph.value.id));
const currentStale = computed(() => staleInfo.value.find((item) => item.id === currentId.value && item.stale) ?? null);
const visibleSaved = computed(() => searchHits.value ?? saved.value);
const fallbackEdges = computed(() => edges.value.slice(0, FALLBACK_LIMIT));

const nodeNames = computed(() => {
  const map = new Map<string, string>();
  for (const node of graph.value?.nodes ?? []) map.set(node.id, node.name);
  return map;
});

const fileNameById = computed(() => {
  const map = new Map<string, string>();
  for (const file of graph.value?.files ?? []) map.set(file.file_id, file.name);
  return map;
});

const fieldFlows = computed(() => {
  const node = selectedNode.value;
  const field = selectedField.value;
  if (!node || !field) return { upstream: 0, downstream: 0 };
  let upstream = 0;
  let downstream = 0;
  for (const edge of edges.value) {
    if (edge.target_node_id === node.id && edge.target_field_id === field.id) upstream += 1;
    if (edge.source_node_id === node.id && edge.source_field_id === field.id) downstream += 1;
  }
  return { upstream, downstream };
});

const totalKb = computed(() => {
  const chars = files.value.reduce((sum, file) => sum + file.content.length, 0);
  return (chars / 1024).toFixed(1);
});

const runHint = computed(() => {
  if (!files.value.length) return "";
  return t("lineageRunHint", files.value.length, totalKb.value);
});

const aiNotice = computed(() => {
  if (!graph.value) return "";
  if (aiUsed.value) return "";
  if (aiError.value) return t("lineageAiSkipped", aiError.value);
  return "";
});

const reviewEdgeLabel = computed(() => {
  const edge = selectedEdge.value;
  if (!edge) return "";
  return `${edgeEndLabel(edge, "source")} → ${edgeEndLabel(edge, "target")}`;
});

function keyOrRaw(prefix: string, value: string | null | undefined): string {
  const raw = (value ?? "").trim();
  if (!raw) return "—";
  const key = `${prefix}_${raw.toLowerCase()}`;
  const text = t(key);
  return text === key ? raw : text;
}

function relationLabel(value: string): string {
  return keyOrRaw("lineageRelation", value);
}

function transformLabel(value: string | null): string {
  return keyOrRaw("lineageTransform", value ?? "unknown");
}

function evidenceLabel(value: string): string {
  return keyOrRaw("lineageEvidence", value);
}

function confidenceLabel(value: string): string {
  return keyOrRaw("lineageConfidence", value);
}

function statusLabel(value: LineageVerificationStatus): string {
  return keyOrRaw("lineageStatus", value);
}

function kindLabel(value: string): string {
  return keyOrRaw("lineageKind", value);
}

function originLabel(value: string): string {
  return keyOrRaw("lineageOrigin", value);
}

function severityLabel(value: string): string {
  return keyOrRaw("lineageSeverity", value);
}

function statusIcon(value: LineageVerificationStatus): string {
  return STATUS_ICONS[value] ?? "dot";
}

function nodeName(id: string): string {
  return nodeNames.value.get(id) ?? id;
}

function edgeEndLabel(edge: LineageEdge, side: "source" | "target"): string {
  const nodeId = side === "source" ? edge.source_node_id : edge.target_node_id;
  const fieldId = side === "source" ? edge.source_field_id : edge.target_field_id;
  const base = nodeName(nodeId);
  return fieldId ? `${base}.${fieldId}` : base;
}

function edgeSourceLabel(): string {
  const edge = selectedEdge.value;
  return edge ? edgeEndLabel(edge, "source") : "";
}

function edgeTargetLabel(): string {
  const edge = selectedEdge.value;
  return edge ? edgeEndLabel(edge, "target") : "";
}

function isReviewable(edge: LineageEdge): boolean {
  return REVIEWABLE.includes(edge.verification_status);
}

function staleOf(id: string): LineageStaleInfo | null {
  return staleInfo.value.find((item) => item.id === id && item.stale) ?? null;
}

function fileKb(content: string): string {
  const kb = content.length / 1024;
  return kb >= 1 ? kb.toFixed(1) : (kb).toFixed(2);
}

function evidenceRefLabel(ref: EvidenceRef): string {
  const name = fileNameById.value.get(ref.file_id) ?? ref.file_id;
  if (ref.end_line > ref.start_line) {
    return t("lineageEvidenceRange", name, ref.start_line, ref.end_line);
  }
  return t("lineageEvidenceLine", name, ref.start_line);
}

function issueWhere(fileId: string | null, line: number | null): string {
  if (!fileId) return "";
  const name = fileNameById.value.get(fileId) ?? fileId;
  if (line === null) return name;
  return t("lineageIssueWhere", name, line);
}

function openSettings(): void {
  state.settingsOpen = true;
}

function readFileText(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(typeof reader.result === "string" ? reader.result : "");
    reader.onerror = () => reject(reader.error ?? new Error("read failed"));
    reader.readAsText(file);
  });
}

function skippedItem(name: string, reasonKey: string, ...args: unknown[]): string {
  return t("lineageSkippedItem", name, t(reasonKey, ...args));
}

async function onPick(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement;
  const picked = [...(input.files ?? [])];
  input.value = "";
  error.value = "";
  const skipped: string[] = [];
  for (const [index, file] of picked.entries()) {
    if (files.value.length >= MAX_FILES) {
      for (const rest of picked.slice(index)) {
        skipped.push(skippedItem(rest.name, "lineageSkipReasonTooMany", MAX_FILES));
      }
      break;
    }
    if (file.size > MAX_FILE_BYTES) {
      skipped.push(skippedItem(file.name, "lineageSkipReasonTooLarge"));
      continue;
    }
    let content = "";
    try {
      content = await readFileText(file);
    } catch {
      skipped.push(skippedItem(file.name, "lineageSkipReasonReadFailed"));
      continue;
    }
    if (!content.trim()) {
      skipped.push(skippedItem(file.name, "lineageSkipReasonEmpty"));
      continue;
    }
    files.value.push({ id: nextId++, name: file.name, content });
  }
  if (skipped.length) {
    error.value = t("lineageSkippedSummary", skipped.length, skipped.join(t("lineageSkippedJoin")));
  }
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
  const name = pasteName.value.trim() || t("lineagePasteDefaultName");
  files.value.push({ id: nextId++, name, content });
  pasteName.value = "";
  pasteContent.value = "";
}

function removeFile(id: number): void {
  files.value = files.value.filter((file) => file.id !== id);
}

function requestClearFiles(): void {
  if (!files.value.length) return;
  clearOpen.value = true;
}

function confirmClearFiles(): void {
  clearOpen.value = false;
  files.value = [];
}

function destroyViewer(): void {
  if (viewerHandle) {
    viewerHandle.destroy();
    viewerHandle = null;
  }
  viewerFailed.value = false;
}

async function syncViewer(forceRemount = false): Promise<void> {
  const next = displayGraph.value;
  if (!next || canvasMode.value !== "viewer") {
    if (!next) destroyViewer();
    return;
  }
  if (forceRemount && viewerHandle) {
    destroyViewer();
  }
  if (viewerHandle) {
    viewerHandle.update(next);
    return;
  }
  if (viewerMounting) return;
  viewerMounting = true;
  await nextTick();
  await new Promise<void>((resolve) => window.requestAnimationFrame(() => resolve()));
  const host = viewerHost.value;
  if (!host || viewerClosed || canvasMode.value !== "viewer") {
    viewerMounting = false;
    return;
  }
  try {
    const handle = await mountLineageViewer(host, next, {
      onEdgeClick: (detail) => {
        selectedEdgeId.value = detail.edge.id ?? "";
        selectedNodeId.value = "";
        selectedFieldId.value = "";
      },
      onNodeClick: (detail) => {
        selectedNodeId.value = detail.nodeId;
        selectedFieldId.value = "";
        selectedEdgeId.value = "";
      },
      onFieldClick: (detail) => {
        selectedNodeId.value = detail.nodeId;
        selectedFieldId.value = detail.fieldId;
        selectedEdgeId.value = "";
      },
    });
    viewerMounting = false;
    if (viewerClosed || !displayGraph.value || canvasMode.value !== "viewer") {
      handle.destroy();
      return;
    }
    viewerHandle = handle;
    viewerFailed.value = handle.viewer === null;
    if (displayGraph.value !== next) handle.update(displayGraph.value);
  } catch {
    viewerMounting = false;
    viewerFailed.value = true;
  }
}

function applyGraph(next: LineageGraph): void {
  graph.value = next;
  focusNodeId.value = "";
  focusHistory.value = [];
  selectedBranchKey.value = "all";
  showAllLargeGraph.value = false;
  tablePage.value = 1;
  if (selectedEdgeId.value && !next.edges.some((edge) => edge.id === selectedEdgeId.value)) {
    selectedEdgeId.value = "";
  }
  if (selectedNodeId.value && !next.nodes.some((node) => node.id === selectedNodeId.value)) {
    selectedNodeId.value = "";
    selectedFieldId.value = "";
  }
  if (next.nodes.length > GRAPH_NODE_CAP && !activeEgo.value) {
    canvasMode.value = "table";
  }
  void syncViewer(true);
}


interface CsvMappingConfig {
  mode: "auto" | "sql-batch" | "header-only";
  headers: string[];
  nameCol: number;
  sqlCol: number;
  rowCount: number;
  sqlCount: number;
  expanded: boolean;
}

const csvMappings = ref<Record<number, CsvMappingConfig>>({});

function isCsvLikeFile(name: string): boolean {
  const low = name.toLowerCase();
  return low.endsWith(".csv") || low.endsWith(".tsv");
}

function parseCsvClient(content: string): string[][] {
  const clean = content.startsWith("\uFEFF") ? content.slice(1) : content;
  const firstLine = clean.split(/\r?\n/).find((l) => l.trim().length > 0) ?? "";
  const tabs = (firstLine.match(/\t/g) ?? []).length;
  const commas = (firstLine.match(/,/g) ?? []).length;
  const delim = tabs > commas ? "\t" : ",";
  const rows: string[][] = [];
  let row: string[] = [];
  let field = "";
  let inQuotes = false;
  for (let i = 0; i < clean.length; i += 1) {
    const ch = clean[i];
    if (inQuotes) {
      if (ch === '"') {
        if (clean[i + 1] === '"') {
          field += '"';
          i += 1;
        } else {
          inQuotes = false;
        }
      } else {
        field += ch;
      }
      continue;
    }
    if (ch === '"') {
      inQuotes = true;
    } else if (ch === delim) {
      row.push(field.trim());
      field = "";
    } else if (ch === "\r" || ch === "\n") {
      if (ch === "\r" && clean[i + 1] === "\n") i += 1;
      row.push(field.trim());
      field = "";
      if (row.some((c) => c.length > 0)) rows.push(row);
      row = [];
    } else {
      field += ch;
    }
  }
  if (field.length > 0 || row.length > 0) {
    row.push(field.trim());
    if (row.some((c) => c.length > 0)) rows.push(row);
  }
  return rows;
}

function looksLikeSqlClient(text: string): boolean {
  const up = text.toUpperCase();
  const verb = /\b(SELECT|INSERT|CREATE|MERGE|WITH)\b/.test(up);
  const clause = /\b(FROM|INTO|TABLE|VIEW|JOIN)\b/.test(up);
  return verb && clause;
}

function inspectCsvFile(fileId: number, content: string): void {
  const rows = parseCsvClient(content);
  if (rows.length < 1 || rows[0].length === 0) return;
  const headers = rows[0];
  let bestSqlCol = -1;
  let bestScore = 0;
  for (let c = 0; c < headers.length; c += 1) {
    let hits = 0;
    for (let r = 1; r < Math.min(rows.length, 31); r += 1) {
      if (looksLikeSqlClient(rows[r][c] ?? "")) hits += 1;
    }
    if (hits > 0) {
      const h = headers[c].toLowerCase();
      const bonus = /sql|hql|query|script|code|语句|脚本|内容/.test(h) ? 10 : 0;
      const score = hits * 4 + bonus;
      if (score > bestScore) {
        bestScore = score;
        bestSqlCol = c;
      }
    }
  }
  const sqlCol = bestSqlCol >= 0 ? bestSqlCol : Math.min(1, headers.length - 1);
  let nameCol = 0;
  for (let c = 0; c < headers.length; c += 1) {
    if (c === sqlCol) continue;
    if (/task|job|name|title|table|任务|作业|名称|表名/i.test(headers[c])) {
      nameCol = c;
      break;
    }
  }
  let sqlCount = 0;
  if (bestSqlCol >= 0) {
    for (let r = 1; r < rows.length; r += 1) {
      if (looksLikeSqlClient(rows[r][bestSqlCol] ?? "")) sqlCount += 1;
    }
  }
  csvMappings.value[fileId] = {
    mode: bestSqlCol >= 0 ? "sql-batch" : "auto",
    headers,
    nameCol,
    sqlCol,
    rowCount: Math.max(0, rows.length - 1),
    sqlCount,
    expanded: false,
  };
}

function csvEscapeCell(val: string): string {
  if (val.includes('"') || val.includes(",") || val.includes("\n") || val.includes("\r")) {
    return `"${val.replace(/"/g, '""')}"`;
  }
  return val;
}

function prepareFileForAnalyze(file: { id: number; name: string; content: string }): { name: string; content: string } {
  const cfg = csvMappings.value[file.id];
  if (!cfg || !isCsvLikeFile(file.name) || cfg.mode === "auto") {
    return { name: file.name, content: file.content };
  }
  if (cfg.mode === "header-only") {
    const first = file.content.split(/\r?\n/).find((l) => l.trim().length > 0) ?? "";
    return { name: file.name, content: first };
  }
  const rows = parseCsvClient(file.content);
  if (rows.length < 2) return { name: file.name, content: file.content };
  const out: string[] = ['"task_name","sql_content"'];
  for (let r = 1; r < rows.length; r += 1) {
    const tName = (rows[r][cfg.nameCol] ?? `row_${r}`).trim() || `row_${r}`;
    const tSql = (rows[r][cfg.sqlCol] ?? "").trim();
    out.push(`${csvEscapeCell(tName)},${csvEscapeCell(tSql)}`);
  }
  return { name: file.name, content: out.join("\n") };
}

watch(
  files,
  (list) => {
    for (const f of list) {
      if (isCsvLikeFile(f.name) && !csvMappings.value[f.id]) {
        inspectCsvFile(f.id, f.content);
      }
    }
  },
  { deep: true },
);

async function analyze(reuseId = ""): Promise<void> {
  if (busy.value || !files.value.length) return;
  error.value = "";
  busy.value = true;
  state.busy = "lineage";
  try {
    const view = await lineageAnalyze({
      project_root: root.value,
      files: files.value.map((file) => prepareFileForAnalyze(file)),
      use_ai: useAi.value && providerReady.value,
    });
    aiUsed.value = view.ai_used;
    aiError.value = view.ai_error ?? "";
    const next = reuseId ? { ...view.graph, id: reuseId } : view.graph;
    currentId.value = next.id;
    saveName.value = next.name || files.value[0]?.name || t("lineageDefaultName");
    applyGraph(next);
    showToast(t("lineageDone", next.edges.length), { tone: "success" });
  } catch (reason) {
    error.value = describe(reason);
  } finally {
    busy.value = false;
    if (state.busy === "lineage") state.busy = "";
  }
}

async function refreshSaved(): Promise<void> {
  if (!root.value) {
    saved.value = [];
    return;
  }
  try {
    saved.value = await lineageList({ project_root: root.value });
  } catch {
    saved.value = [];
  }
}

async function refreshStale(): Promise<void> {
  if (!root.value) {
    staleInfo.value = [];
    return;
  }
  try {
    staleInfo.value = await lineageStaleness({ project_root: root.value });
  } catch {
    staleInfo.value = [];
  }
}

async function runSearch(): Promise<void> {
  const query = savedQuery.value.trim();
  if (!query) {
    searchHits.value = null;
    return;
  }
  if (!root.value) return;
  searchToken += 1;
  const token = searchToken;
  try {
    const hits = await lineageSearch({ project_root: root.value, query });
    if (token === searchToken) searchHits.value = hits;
  } catch {
    if (token === searchToken) searchHits.value = [];
  }
}

function requestSave(): void {
  const current = graph.value;
  if (!current) return;
  if (!root.value) {
    error.value = t("lineageNeedProject");
    return;
  }
  saveName.value = saveName.value.trim() || current.name || files.value[0]?.name || t("lineageDefaultName");
  saveOpen.value = true;
}

async function confirmSave(): Promise<void> {
  const current = graph.value;
  if (!current || !root.value) return;
  try {
    const entry = await lineageSave({
      project_root: root.value,
      name: saveName.value.trim(),
      graph: current,
    });
    currentId.value = entry.id;
    graph.value = { ...current, id: entry.id, name: entry.name, status: "saved" };
    saveModal.close();
    showToast(t("lineageSaved", entry.name), { tone: "success" });
    await refreshSaved();
    await refreshStale();
    void refreshCatalogOverview();
  } catch (reason) {
    error.value = describe(reason);
    saveModal.close();
  }
}

async function openSaved(entry: LineageIndexEntry): Promise<void> {
  if (!root.value) return;
  error.value = "";
  try {
    const loaded = await lineageGet({ project_root: root.value, id: entry.id });
    currentId.value = loaded.id;
    saveName.value = loaded.name;
    aiUsed.value = false;
    aiError.value = "";
    selectedEdgeId.value = "";
    selectedNodeId.value = "";
    selectedFieldId.value = "";
    applyGraph(loaded);
    await refreshStale();
    showToast(t("lineageOpened", loaded.name), { tone: "success" });
  } catch (reason) {
    error.value = describe(reason);
  }
}

function requestDelete(entry: LineageIndexEntry): void {
  deleteTarget.value = entry;
  deleteOpen.value = true;
}

async function confirmDelete(): Promise<void> {
  const target = deleteTarget.value;
  if (!target || !root.value) return;
  try {
    await lineageDelete({ project_root: root.value, id: target.id });
    if (currentId.value === target.id) currentId.value = "";
    deleteModal.close();
    deleteTarget.value = null;
    await refreshSaved();
    await refreshStale();
    showToast(t("lineageDeleted", target.name), { tone: "success" });
  } catch (reason) {
    error.value = describe(reason);
    deleteModal.close();
  }
}

function requestReview(edge: LineageEdge, action: LineageReviewAction): void {
  if (!canReview.value) return;
  selectedEdgeId.value = edge.id;
  reviewAction.value = action;
  reviewNote.value = "";
  reviewOpen.value = true;
}

async function confirmReview(): Promise<void> {
  const edge = selectedEdge.value;
  const action = reviewAction.value;
  const current = graph.value;
  if (!edge || !action || !current || !current.id || !root.value) return;
  reviewBusy.value = true;
  const name = actor.value.trim();
  try {
    const next = await lineageReview({
      project_root: root.value,
      id: current.id,
      edge_id: edge.id,
      action,
      actor: name || t("lineageReviewActorDefault"),
      note: reviewNote.value.trim() || null,
    });
    if (name) localStorage.setItem("dbcanon.v3.actor", name);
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

function selectEdge(id: string): void {
  selectedEdgeId.value = id;
  selectedNodeId.value = "";
  selectedFieldId.value = "";
}

function toggleIssues(): void {
  issuesOpen.value = !issuesOpen.value;
}

const filteredHubTables = computed(() => {
  const hubs = catalogOverview.value?.hub_tables ?? [];
  const dom = activeDomainFilter.value;
  const q = egoFocusQuery.value.trim().toLowerCase();
  return hubs.filter((hub) => {
    if (dom && hub.domain !== dom) return false;
    if (q && !hub.table.toLowerCase().includes(q) && !(hub.comment ?? "").toLowerCase().includes(q)) return false;
    return true;
  });
});

async function refreshCatalogOverview(): Promise<void> {
  if (!root.value) {
    catalogOverview.value = null;
    return;
  }
  catalogBusy.value = true;
  try {
    catalogOverview.value = await lineageCatalogOverview(root.value);
  } catch {
    catalogOverview.value = null;
  } finally {
    catalogBusy.value = false;
  }
}

async function openEgoGraph(tableName: string): Promise<void> {
  const target = tableName.trim();
  if (!root.value || !target) return;
  busy.value = true;
  error.value = "";
  try {
    const res = await lineageEgoGraph({
      project_root: root.value,
      focus_table: target,
      direction: egoDirection.value,
      max_depth: egoDepth.value,
      max_nodes: egoMaxNodes.value,
    });
    activeEgo.value = res;
    egoFocusQuery.value = res.focus_table;
    if (res.focus_table) {
      egoHistory.value = [
        res.focus_table,
        ...egoHistory.value.filter((item) => item !== res.focus_table),
      ].slice(0, 6);
    }
    currentId.value = "";
    aiUsed.value = false;
    aiError.value = "";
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

const batchReviewBusy = ref(false);

const batchConfirmableEdges = computed(() => {
  const current = graph.value;
  if (!current) return [] as LineageEdge[];
  const rows = canvasMode.value === "table" ? filteredTableRows.value : null;
  if (rows) {
    return rows
      .filter(
        (row) =>
          row.problems.length === 0 &&
          row.edge.verification_status !== "accepted" &&
          row.edge.verification_status !== "rejected" &&
          row.edge.verification_status !== "superseded",
      )
      .map((row) => row.edge);
  }
  const conflictEdgeIds = new Set<string>();
  for (const issue of current.issues) {
    const code = issue.code.toLowerCase();
    if (
      issue.severity !== "info" &&
      issue.edge_id &&
      (code.includes("conflict") || code.includes("ambig") || code.includes("cycle"))
    ) {
      conflictEdgeIds.add(issue.edge_id);
    }
  }
  return current.edges.filter(
    (edge) =>
      !conflictEdgeIds.has(edge.id) &&
      edge.verification_status !== "accepted" &&
      edge.verification_status !== "rejected" &&
      edge.verification_status !== "superseded",
  );
});

async function batchConfirmCleanEdges(): Promise<void> {
  const current = graph.value;
  if (!current || !root.value) return;
  if (!current.id) {
    showToast(t("lineageBatchConfirmNeedSave"), { tone: "error" });
    return;
  }
  const edgeIds = batchConfirmableEdges.value.map((edge) => edge.id);
  if (!edgeIds.length) {
    showToast(t("lineageBatchConfirmEmpty"), { tone: "error" });
    return;
  }
  batchReviewBusy.value = true;
  error.value = "";
  try {
    const result = await lineageBatchReview({
      project_root: root.value,
      graph_id: current.id,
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

async function consumeFocusRequest(): Promise<void> {
  const target = lineageFocusTable.value.trim();
  if (!target || !root.value) return;
  lineageFocusTable.value = "";
  sideTab.value = "catalog";
  canvasMode.value = "flow";
  await openEgoGraph(target);
}

watch(root, () => {
  void refreshSaved();
  void refreshStale();
  void refreshCatalogOverview();
  void consumeFocusRequest();
});

watch(lineageFocusTable, () => {
  void consumeFocusRequest();
});

onMounted(() => {
  void refreshSaved();
  void refreshStale();
  void refreshCatalogOverview();
  void consumeFocusRequest();
});

onBeforeUnmount(() => {
  viewerClosed = true;
  destroyViewer();
});
</script>

<template>
  <div class="canvas-container fluid-wide lineage-page">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("lineageTitle") }}</h1>
        <p class="page-subtitle">{{ t("lineageDescEvidence") }}</p>
      </div>
      <div v-if="lineageEnabled" class="lineage-head-actions">
        <button
          class="btn btn-sm btn-quiet"
          type="button"
          :aria-pressed="!sideCollapsed"
          @click="sideCollapsed = !sideCollapsed"
        >
          <Icon name="file" :size="12" />
          <span>{{ sideCollapsed ? t("lineageToggleSideShow") : t("lineageToggleSideHide") }}</span>
        </button>
        <button
          class="btn btn-sm btn-quiet"
          type="button"
          :aria-pressed="!detailCollapsed"
          @click="detailCollapsed = !detailCollapsed"
        >
          <Icon name="search" :size="12" />
          <span>{{ detailCollapsed ? t("lineageToggleDetailShow") : t("lineageToggleDetailHide") }}</span>
        </button>
      </div>
    </div>

    <section v-if="!lineageEnabled" class="lineage-notice">
      <div>
        <strong>{{ t("lineageDisabledTitle") }}</strong>
        <p class="section-note">{{ t("lineageDisabledDesc") }}</p>
      </div>
      <button class="btn btn-sm" type="button" @click="openSettings">
        {{ t("lineageOpenSettings") }}
      </button>
    </section>

    <template v-else>
      <section v-if="quality" class="lineage-report">
        <p class="lineage-report-note">{{ quality.coverage_note }}</p>
        <div class="lineage-report-chips">
          <span class="badge lineage-chip">
            <Icon name="file" :size="12" />
            <span>{{ t("lineageQualityFiles", quality.files_parsed, quality.files_total) }}</span>
          </span>
          <span v-if="quality.files_unparsed > 0" class="badge lineage-chip lineage-chip-warn">
            <Icon name="alert" :size="12" />
            <span>{{ t("lineageQualityUnparsed", quality.files_unparsed) }}</span>
          </span>
          <span class="badge lineage-chip lineage-chip-parsed">
            <Icon name="check" :size="12" />
            <span>{{ t("lineageQualityParsed", quality.edges_parsed) }}</span>
          </span>
          <span class="badge lineage-chip lineage-chip-inferred">
            <Icon name="sparkles" :size="12" />
            <span>{{ t("lineageQualityInferred", quality.edges_inferred) }}</span>
          </span>
          <span class="badge lineage-chip lineage-chip-review">
            <Icon name="issue" :size="12" />
            <span>{{ t("lineageQualityReview", quality.edges_review_required) }}</span>
          </span>
          <span v-if="quality.conflicts > 0" class="badge lineage-chip lineage-chip-warn">
            <Icon name="alert" :size="12" />
            <span>{{ t("lineageQualityConflicts", quality.conflicts) }}</span>
          </span>
          <span v-if="quality.ambiguities > 0" class="badge lineage-chip lineage-chip-warn">
            <Icon name="alert" :size="12" />
            <span>{{ t("lineageQualityAmbiguities", quality.ambiguities) }}</span>
          </span>
          <span v-if="quality.issues_count > 0" class="badge lineage-chip lineage-chip-warn">
            <Icon name="issue" :size="12" />
            <span>{{ t("lineageQualityIssues", quality.issues_count) }}</span>
          </span>
        </div>
        <p v-if="aiNotice" class="lineage-ai-notice" role="status">
          <Icon name="alert" :size="12" />
          <span>{{ aiNotice }}</span>
        </p>
      </section>

      <section v-if="currentStale" class="lineage-stale" role="status">
        <div class="lineage-stale-main">
          <strong class="lineage-stale-title">
            <Icon name="alert" :size="13" />
            <span>{{ t("lineageStaleTitle") }}</span>
          </strong>
          <p class="section-note">{{ t("lineageStaleBody", currentStale.changed_files.length) }}</p>
          <ul class="lineage-stale-list">
            <li v-for="change in currentStale.changed_files" :key="change.name" class="lineage-stale-item">
              <span class="mono">{{ change.name }}</span>
              <span class="badge lineage-chip lineage-chip-warn">
                <span>{{ change.change === "missing" ? t("lineageStaleMissing") : t("lineageStaleChanged") }}</span>
              </span>
            </li>
          </ul>
          <p class="section-note">{{ t("lineageStaleHint") }}</p>
        </div>
        <button class="btn btn-sm" type="button" :disabled="busy || !files.length" @click="analyze(currentId)">
          <Icon name="scan" :size="12" />
          <span>{{ t("lineageStaleReanalyze") }}</span>
        </button>
      </section>

      <div
        class="lineage-work"
        :class="{ 'side-collapsed': sideCollapsed, 'detail-collapsed': detailCollapsed }"
      >
        <aside v-show="!sideCollapsed" class="lineage-side">
          <div class="lineage-side-tabs" role="tablist">
            <button
              type="button"
              role="tab"
              class="lineage-side-tab"
              :class="{ active: sideTab === 'sources' }"
              :aria-selected="sideTab === 'sources'"
              @click="sideTab = 'sources'"
            >
              <span>{{ t("lineageTabSources") }}</span>
              <span v-if="files.length" class="lineage-tab-count">{{ files.length }}</span>
            </button>
            <button
              type="button"
              role="tab"
              class="lineage-side-tab"
              :class="{ active: sideTab === 'saved' }"
              :aria-selected="sideTab === 'saved'"
              @click="sideTab = 'saved'"
            >
              <span>{{ t("lineageTabSaved") }}</span>
              <span v-if="saved.length" class="lineage-tab-count">{{ saved.length }}</span>
            </button>
            <button
              type="button"
              role="tab"
              class="lineage-side-tab"
              :class="{ active: sideTab === 'catalog' }"
              :aria-selected="sideTab === 'catalog'"
              @click="sideTab = 'catalog'; if (!catalogOverview) void refreshCatalogOverview()"
            >
              <span>{{ t("lineageTabCatalog") }}</span>
              <span v-if="catalogOverview?.total_tables" class="lineage-tab-count tabular">{{ catalogOverview.total_tables }}</span>
            </button>
          </div>
          <div v-show="sideTab === 'sources'" class="lineage-side-pane">
          <section class="lineage-card">
            <div class="lineage-card-head">
              <div>
                <h2 class="section-title">{{ t("lineageSourceFilesTitle") }}</h2>
                <p class="section-note">{{ t("lineageSourceFilesHint") }}</p>
              </div>
              <div class="lineage-file-actions">
                <input
                  ref="picker"
                  class="lineage-file-input"
                  type="file"
                  multiple
                  accept=".sql,.hql,.ddl,.dml,.csv,.tsv,.json,.jsonl,.yaml,.yml,.markdown,.md,.txt,.xlsx"
                  @change="onPick"
                />
                <button class="btn btn-sm" type="button" :disabled="busy" @click="picker?.click()">
                  <Icon name="file" :size="13" />
                  <span>{{ t("lineagePickFiles") }}</span>
                </button>
                <button
                  v-if="files.length"
                  class="btn btn-sm btn-quiet"
                  type="button"
                  :disabled="busy"
                  @click="requestClearFiles"
                >
                  {{ t("lineageClearFiles") }}
                </button>
              </div>
            </div>
            <div v-if="files.length" class="lineage-file-list">
              <div v-for="file in files" :key="file.id" class="lineage-file-item">
                <div class="lineage-file-chip">
                  <span class="mono lineage-file-name">{{ file.name }}</span>
                  <span class="section-note lineage-file-meta">{{ t("lineageFileSize", fileKb(file.content)) }}</span>
                  <span v-if="csvMappings[file.id]" class="badge lineage-chip lineage-chip-parsed">
                    {{ csvMappings[file.id].sqlCount > 0 ? t("lineageCsvSqlBadge", csvMappings[file.id].sqlCount, csvMappings[file.id].rowCount) : t("lineageCsvHeaderBadge", csvMappings[file.id].headers.length) }}
                  </span>
                  <button
                    v-if="csvMappings[file.id]"
                    type="button"
                    class="btn btn-sm btn-quiet"
                    :disabled="busy"
                    @click="csvMappings[file.id].expanded = !csvMappings[file.id].expanded"
                  >
                    {{ t("lineageCsvMapBtn") }}
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm btn-quiet"
                    :disabled="busy"
                    :aria-label="`${t('lineageRemoveFile')} ${file.name}`"
                    @click="removeFile(file.id)"
                  >
                    <Icon name="close" :size="12" />
                  </button>
                </div>
                <div v-if="csvMappings[file.id]?.expanded" class="lineage-csv-map-panel">
                  <label class="lineage-csv-map-field">
                    <span>{{ t("lineageCsvModeLabel") }}</span>
                    <select v-model="csvMappings[file.id].mode" class="select select-sm">
                      <option value="auto">{{ t("lineageCsvModeAuto") }}</option>
                      <option value="sql-batch">{{ t("lineageCsvModeSqlBatch") }}</option>
                      <option value="header-only">{{ t("lineageCsvModeHeaderOnly") }}</option>
                    </select>
                  </label>
                  <label v-if="csvMappings[file.id].mode === 'sql-batch'" class="lineage-csv-map-field">
                    <span>{{ t("lineageCsvNameCol") }}</span>
                    <select v-model.number="csvMappings[file.id].nameCol" class="select select-sm">
                      <option v-for="(h, idx) in csvMappings[file.id].headers" :key="idx" :value="idx">{{ h || `#${idx + 1}` }}</option>
                    </select>
                  </label>
                  <label v-if="csvMappings[file.id].mode === 'sql-batch'" class="lineage-csv-map-field">
                    <span>{{ t("lineageCsvSqlCol") }}</span>
                    <select v-model.number="csvMappings[file.id].sqlCol" class="select select-sm">
                      <option v-for="(h, idx) in csvMappings[file.id].headers" :key="idx" :value="idx">{{ h || `#${idx + 1}` }}</option>
                    </select>
                  </label>
                </div>
              </div>
            </div>
            <p v-else class="section-note lineage-file-empty">{{ t("lineageNeedFiles") }}</p>
            <div class="lineage-paste">
              <input
                v-model="pasteName"
                class="input"
                type="text"
                :placeholder="t('lineagePasteName')"
                :aria-label="t('lineagePasteName')"
                :disabled="busy"
              />
              <textarea
                v-model="pasteContent"
                class="input lineage-paste-area"
                rows="4"
                :placeholder="t('lineagePastePlaceholder')"
                :aria-label="t('lineagePastePlaceholder')"
                :disabled="busy"
              ></textarea>
              <div class="lineage-paste-foot">
                <button class="btn btn-sm" type="button" :disabled="busy || !pasteContent.trim()" @click="addPasted">
                  {{ t("lineageAddPaste") }}
                </button>
              </div>
            </div>
          </section>

          <section class="lineage-card">
            <GovSwitch
              v-model="useAi"
              :label="t('lineageUseAi')"
              :aria-label="t('lineageUseAi')"
              :disabled="busy || !providerReady"
            />
            <p class="section-note">{{ providerReady ? t("lineageAiOnHint") : t("lineageAiNoProviderHint") }}</p>
            <p v-if="error" class="section-note lineage-error" role="alert">
              <Icon name="alert" :size="13" />
              <span>{{ error }}</span>
            </p>
            <div class="lineage-run-bar">
              <span class="lineage-run-hint">{{ runHint }}</span>
              <button class="btn btn-primary" type="button" :disabled="busy || !files.length" @click="analyze()">
                <Icon :name="busy ? 'scan' : 'play'" :size="13" />
                <span>{{ busy ? t("lineageAnalyzingShort") : t("lineageAnalyze") }}</span>
              </button>
            </div>
          </section>
          </div>

          <div v-show="sideTab === 'saved'" class="lineage-side-pane">
          <section class="lineage-card">
            <div class="lineage-card-head">
              <div>
                <h2 class="section-title">{{ t("lineageSavedTitle") }}</h2>
                <p class="section-note">{{ t("lineageSavedHint") }}</p>
              </div>
            </div>
            <input
              v-model="savedQuery"
              class="input"
              type="search"
              :placeholder="t('lineageSavedSearch')"
              :aria-label="t('lineageSavedSearch')"
              @input="runSearch"
            />
            <p v-if="!visibleSaved.length" class="section-note lineage-file-empty">{{ t("lineageSavedEmpty") }}</p>
            <div v-else class="lineage-saved-list">
              <article
                v-for="entry in visibleSaved"
                :key="entry.id"
                class="lineage-saved-item"
                :class="{ active: entry.id === currentId }"
              >
                <div class="lineage-saved-head">
                  <strong class="mono lineage-saved-name">{{ entry.name }}</strong>
                  <span v-if="staleOf(entry.id)" class="badge lineage-chip lineage-chip-warn">
                    <Icon name="alert" :size="12" />
                    <span>{{ t("lineageStaleBadge") }}</span>
                  </span>
                </div>
                <p class="section-note lineage-saved-meta">
                  {{ formatStamp(entry.updated_at, state.lang) }} ·
                  {{ t("lineageSavedCounts", entry.node_count, entry.edge_count) }}
                </p>
                <div class="lineage-saved-actions">
                  <button class="btn btn-sm" type="button" :disabled="busy" @click="openSaved(entry)">
                    {{ t("lineageSavedOpen") }}
                  </button>
                  <button class="btn btn-sm btn-quiet" type="button" :disabled="busy" @click="requestDelete(entry)">
                    <Icon name="trash" :size="12" />
                    <span>{{ t("lineageSavedDelete") }}</span>
                  </button>
                </div>
              </article>
            </div>
          </section>
          </div>

          <div v-show="sideTab === 'catalog'" class="lineage-side-pane">
            <section class="lineage-card">
              <div class="lineage-card-head">
                <div>
                  <h2 class="section-title">{{ t("lineageCatalogTitle") }}</h2>
                  <p v-if="catalogOverview" class="section-note tabular">
                    {{ t("lineageCatalogMeta", catalogOverview.total_tables, catalogOverview.total_edges, catalogOverview.domains.length) }}
                  </p>
                </div>
                <span v-if="catalogOverview?.is_large_catalog" class="badge lineage-chip lineage-chip-parsed">
                  {{ t("lineageCatalogLargeBadge") }}
                </span>
              </div>

              <div class="lineage-ego-controls">
                <div class="lineage-ego-search-row">
                  <input
                    v-model="egoFocusQuery"
                    class="input"
                    type="search"
                    list="lineage-table-options"
                    :placeholder="t('lineageCatalogSearchPlaceholder')"
                    @keydown.enter="openEgoGraph(egoFocusQuery)"
                  />
                  <datalist id="lineage-table-options">
                    <option v-for="tbl in egoTableOptions" :key="tbl" :value="tbl"></option>
                  </datalist>
                  <button
                    class="btn btn-sm btn-primary"
                    type="button"
                    :disabled="busy || !egoFocusQuery.trim()"
                    @click="openEgoGraph(egoFocusQuery)"
                  >
                    {{ t("lineageCatalogFocusRun") }}
                  </button>
                </div>
                <div class="lineage-ego-pills">
                  <button
                    type="button"
                    class="export-aikb-pill"
                    :class="{ active: egoDirection === 'both' }"
                    @click="egoDirection = 'both'; if (activeEgo) void openEgoGraph(activeEgo.focus_table)"
                  >
                    {{ t("lineageCatalogDirBoth") }}
                  </button>
                  <button
                    type="button"
                    class="export-aikb-pill"
                    :class="{ active: egoDirection === 'upstream' }"
                    @click="egoDirection = 'upstream'; if (activeEgo) void openEgoGraph(activeEgo.focus_table)"
                  >
                    {{ t("lineageCatalogDirUp") }}
                  </button>
                  <button
                    type="button"
                    class="export-aikb-pill"
                    :class="{ active: egoDirection === 'downstream' }"
                    @click="egoDirection = 'downstream'; if (activeEgo) void openEgoGraph(activeEgo.focus_table)"
                  >
                    {{ t("lineageCatalogDirDown") }}
                  </button>
                  <button
                    v-for="d in ([1, 2, 3] as const)"
                    :key="d"
                    type="button"
                    class="export-aikb-pill mono"
                    :class="{ active: egoDepth === d }"
                    @click="egoDepth = d; if (activeEgo) void openEgoGraph(activeEgo.focus_table)"
                  >
                    {{ t("lineageCatalogDepth", d) }}
                  </button>
                </div>
                <div v-if="egoHistory.length" class="lineage-history-row">
                  <span class="section-note">{{ t("lineageHistoryLabel") }}</span>
                  <button
                    v-for="item in egoHistory"
                    :key="item"
                    type="button"
                    class="lineage-history-chip mono"
                    @click="openEgoGraph(item)"
                  >
                    {{ item }}
                  </button>
                </div>
                <div class="lineage-ego-pills">
                  <button
                    v-for="cap in ([40, 60, 100] as const)"
                    :key="cap"
                    type="button"
                    class="export-aikb-pill mono"
                    :class="{ active: egoMaxNodes === cap }"
                    @click="egoMaxNodes = cap; if (activeEgo) void openEgoGraph(activeEgo.focus_table)"
                  >
                    {{ t("lineageCatalogMaxNodes", cap) }}
                  </button>
                </div>
              </div>

              <template v-if="catalogOverview && (catalogOverview.domains.length || catalogOverview.hub_tables.length)">
                <div v-if="catalogOverview.health" class="lineage-scale-section">
                  <div class="section-note">{{ t("lineageHealthTitle") }}</div>
                  <div class="lineage-health-grid tabular">
                    <span class="badge lineage-chip">{{ t("lineageHealthOrphans", catalogOverview.health.orphan_count) }}</span>
                    <span class="badge lineage-chip">{{ t("lineageHealthDeadEnds", catalogOverview.health.dead_end_count) }}</span>
                    <span
                      class="badge lineage-chip"
                      :class="catalogOverview.health.cycle_count > 0 ? 'lineage-chip-warn' : ''"
                    >
                      {{ t("lineageHealthCycles", catalogOverview.health.cycle_count) }}
                    </span>
                    <span
                      class="badge lineage-chip"
                      :class="catalogOverview.health.reverse_layer_count > 0 ? 'lineage-chip-warn' : ''"
                    >
                      {{ t("lineageHealthReverse", catalogOverview.health.reverse_layer_count) }}
                    </span>
                    <span
                      class="badge lineage-chip"
                      :class="catalogOverview.health.pii_unclassified_downstream_count > 0 ? 'lineage-chip-warn' : ''"
                    >
                      {{ t("lineageHealthPiiAlerts", catalogOverview.health.pii_unclassified_downstream_count) }}
                    </span>
                  </div>
                </div>

                <div v-if="catalogOverview.layer_distribution?.length" class="lineage-scale-section">
                  <div class="section-note">{{ t("lineageLayersTitle") }}</div>
                  <div class="lineage-domain-chips">
                    <span
                      v-for="item in catalogOverview.layer_distribution"
                      :key="item.layer"
                      class="semantic-table-chip"
                    >
                      <span class="mono">{{ item.layer }}</span>
                      <span class="section-note tabular">{{ item.table_count }}</span>
                    </span>
                  </div>
                </div>

                <div v-if="catalogOverview.domains.length" class="lineage-scale-section">
                  <div class="section-note">{{ t("lineageCatalogDomainsTitle") }}</div>
                  <div class="lineage-domain-chips">
                    <button
                      v-for="dom in catalogOverview.domains.slice(0, 12)"
                      :key="dom.domain"
                      type="button"
                      class="semantic-table-chip"
                      :class="{ active: activeDomainFilter === dom.domain }"
                      @click="activeDomainFilter = activeDomainFilter === dom.domain ? '' : dom.domain"
                    >
                      <span class="mono">{{ dom.domain }}</span>
                      <span class="section-note tabular">{{ dom.table_count }}</span>
                    </button>
                  </div>
                </div>

                <div v-if="catalogOverview.domain_flows.length" class="lineage-scale-section">
                  <div class="section-note">{{ t("lineageCatalogFlowsTitle") }}</div>
                  <div class="lineage-flow-list">
                    <div
                      v-for="(flow, fi) in catalogOverview.domain_flows.slice(0, 8)"
                      :key="fi"
                      class="lineage-flow-row mono tabular"
                    >
                      <span>{{ flow.from_domain }} → {{ flow.to_domain }}</span>
                      <span class="section-note">{{ flow.edge_count }}</span>
                    </div>
                  </div>
                </div>

                <div class="lineage-scale-section">
                  <div class="section-note">{{ t("lineageCatalogHubsTitle") }}</div>
                  <div class="lineage-hub-list">
                    <button
                      v-for="hub in filteredHubTables"
                      :key="hub.table"
                      type="button"
                      class="lineage-hub-item"
                      :class="{ active: activeEgo?.focus_table === hub.table }"
                      @click="openEgoGraph(hub.table)"
                    >
                      <span class="lineage-hub-head-row">
                        <span class="lineage-hub-name mono">{{ hub.table }}</span>
                        <span class="lineage-hub-badges">
                          <span v-if="hub.risk_tier" class="badge lineage-chip mono">{{ hub.risk_tier }}</span>
                          <span v-if="hub.has_pii_risk" class="badge lineage-chip lineage-chip-warn">{{ t("govPiiConfirmed") }}</span>
                        </span>
                      </span>
                      <span class="section-note tabular">
                        {{ t("lineageCatalogHubMeta", hub.upstream_count, hub.downstream_count, hub.blast_radius) }}
                      </span>
                    </button>
                  </div>
                </div>
              </template>
              <p v-else-if="!catalogBusy" class="section-note lineage-file-empty">{{ t("lineageCatalogEmpty") }}</p>
            </section>
          </div>
        </aside>

        <section class="lineage-main">
          <div class="lineage-main-head">
            <div class="lineage-main-title">
              <h2 class="section-title">{{ graph ? graph.name : t("lineageGraphTitle") }}</h2>
              <p class="section-note">
                {{ graph ? t("lineageGraphMeta", graph.nodes.length, graph.edges.length) : t("lineageGraphIdle") }}
              </p>
            </div>
            <div class="lineage-head-actions">
              <div class="lineage-mode-pills">
                <button
                  type="button"
                  class="export-aikb-pill"
                  :class="{ active: canvasMode === 'table' }"
                  @click="canvasMode = 'table'"
                >
                  {{ t("lineageModeTable") }}
                </button>
                <button
                  type="button"
                  class="export-aikb-pill"
                  :class="{ active: canvasMode === 'flow' }"
                  @click="canvasMode = 'flow'"
                >
                  {{ t("lineageModeFlow") }}
                </button>
                <button
                  type="button"
                  class="export-aikb-pill"
                  :class="{ active: canvasMode === 'swimlane' }"
                  @click="canvasMode = 'swimlane'"
                >
                  {{ t("lineageModeSwimlane") }}
                </button>
                <button
                  type="button"
                  class="export-aikb-pill"
                  :class="{ active: canvasMode === 'viewer' }"
                  @click="canvasMode = 'viewer'"
                >
                  {{ t("lineageModeViewer") }}
                </button>
              </div>
              <button
                class="btn btn-sm"
                type="button"
                :disabled="!graph || !graph.id || !batchConfirmableEdges.length || batchReviewBusy"
                @click="batchConfirmCleanEdges"
              >
                <Icon name="check" :size="12" />
                <span>{{ t("lineageBatchConfirmBtn", batchConfirmableEdges.length) }}</span>
              </button>
              <button class="btn btn-sm" type="button" :disabled="!graph" @click="copyMermaid">
                <span>{{ mermaidCopied ? t("lineageExportCopied") : t("lineageExportMermaid") }}</span>
              </button>
              <button class="btn btn-sm" type="button" :disabled="!graph" @click="downloadSvg">
                <span>{{ t("lineageExportSvg") }}</span>
              </button>
              <button class="btn btn-sm" :class="{ 'btn-primary': aiPanelOpen }" type="button" :disabled="!graph" @click="aiPanelOpen = !aiPanelOpen">
                <span>{{ t("lineageAiOpen") }}</span>
              </button>
              <button class="btn btn-sm" type="button" :disabled="!graph || busy" @click="requestSave">
                <Icon name="download" :size="12" />
                <span>{{ t("lineageSave") }}</span>
              </button>
            </div>
          </div>

          <div v-if="!graph" class="lineage-empty">
            <Icon name="link" :size="22" />
            <strong>{{ t("lineageEmptyTitle") }}</strong>
            <p class="section-note">{{ t("lineageEmptyDescEvidence") }}</p>
          </div>

          <template v-else>
            <div v-if="activeEgo" class="lineage-ego-banner tabular" role="status">
              <div class="lineage-ego-banner-text">
                <Icon :name="activeEgo.truncated_nodes > 0 ? 'alert' : 'link'" :size="13" />
                <span>
                  {{ t("lineageEgoBanner", activeEgo.focus_table, activeEgo.rendered_nodes, activeEgo.matched_nodes, activeEgo.max_depth, activeEgo.truncated_nodes) }}
                </span>
                <span v-if="activeEgo.focus_layer" class="badge lineage-chip mono">{{ activeEgo.focus_layer }}</span>
                <span v-if="activeEgo.risk_tier" class="badge lineage-chip mono">{{ activeEgo.risk_tier }}</span>
                <span v-if="activeEgo.pii_alerts?.length" class="badge lineage-chip lineage-chip-warn">
                  {{ t("lineageHealthPiiAlerts", activeEgo.pii_alerts.length) }}
                </span>
              </div>
              <button
                v-if="activeEgo.impact_brief_markdown"
                type="button"
                class="btn btn-sm"
                @click="copyEgoBrief()"
              >
                <Icon name="copy" :size="12" />
                <span>{{ briefCopied ? t("lineageEgoBriefCopied") : t("lineageEgoCopyBrief") }}</span>
              </button>
            </div>
            <div v-if="activeEgo?.pii_alerts?.length" class="lineage-pii-strip mono">
              <span v-for="(pa, pi) in activeEgo.pii_alerts.slice(0, 4)" :key="pi" class="badge lineage-chip lineage-chip-warn">
                {{ pa.source_tables.join(", ") }} → {{ pa.target_table }} ({{ pa.inherited_level }})
              </span>
            </div>
            <div v-if="aiPanelOpen" class="lineage-ai-panel">
              <div class="lineage-ai-head">
                <strong>{{ t("lineageAiTitle") }}</strong>
                <div class="lineage-head-actions">
                  <button
                    v-if="activeEgo?.focus_table"
                    class="btn btn-sm"
                    type="button"
                    @click="openTable(activeEgo.focus_table)"
                  >
                    {{ t("lineageOpenFocusTable") }}
                  </button>
                  <button class="btn btn-sm btn-primary" type="button" @click="copyAiPrompt">
                    <span>{{ aiPromptCopied ? t("lineageAiCopied") : t("lineageAiCopy") }}</span>
                  </button>
                </div>
              </div>
              <div v-if="activeEgo" class="lineage-ai-scope mono">
                {{
                  t(
                    "lineageAiScopeSummary",
                    activeEgo.focus_table,
                    activeEgo.graph.nodes.length,
                    activeEgo.graph.edges.length,
                    egoDepth,
                    activeEgo.pii_alerts?.length ?? 0,
                  )
                }}
              </div>
              <div class="lineage-ai-chips">
                <button type="button" class="export-aikb-pill" @click="setQuickAiPrompt(t('lineageAiPresetImpact'))">
                  {{ t("lineageAiPresetImpact") }}
                </button>
                <button type="button" class="export-aikb-pill" @click="setQuickAiPrompt(t('lineageAiPresetPii'))">
                  {{ t("lineageAiPresetPii") }}
                </button>
                <button type="button" class="export-aikb-pill" @click="setQuickAiPrompt(t('lineageAiPresetCycle'))">
                  {{ t("lineageAiPresetCycle") }}
                </button>
                <button type="button" class="export-aikb-pill" @click="setQuickAiPrompt(t('lineageAiPresetChecklist'))">
                  {{ t("lineageAiPresetChecklist") }}
                </button>
              </div>
              <input
                v-model="aiQuestion"
                class="input"
                type="text"
                :placeholder="t('lineageAiPlaceholder')"
              />
              <pre class="lineage-ai-preview mono">{{ aiPromptText }}</pre>
            </div>

            <div v-if="graph && focusedStats" class="lineage-focus-bar">
              <div class="lineage-focus-bar-left">
                <button type="button" class="btn btn-sm btn-primary" @click="stepBackFocus">
                  ← {{ focusHistory.length ? t("lineageBackPrev") : t("lineageBackAll") }}
                </button>
                <button
                  v-if="focusHistory.length"
                  type="button"
                  class="btn btn-sm"
                  @click="clearLocalFocus"
                >
                  {{ t("lineageBackAll") }}
                </button>
                <span class="mono lineage-focus-name">{{ focusedStats.name }}</span>
              </div>
              <span class="section-note tabular">
                {{ t("lineageFocusFullMeta", focusedStats.upstreamCount, focusedStats.downstreamCount, focusedStats.graph.edges.length) }}
              </span>
            </div>

            <div v-if="graph" class="lineage-unified-toolbar">
              <div class="lineage-filter-group">
                <button
                  type="button"
                  class="lineage-history-chip"
                  :class="{ active: issueFilter === 'all' }"
                  @click="issueFilter = 'all'"
                >
                  {{ t("lineageIssueFilterAll", filterCounts.all) }}
                </button>
                <button
                  type="button"
                  class="lineage-history-chip"
                  :class="{ active: issueFilter === 'problems', 'is-problem-chip': filterCounts.problems > 0 }"
                  @click="issueFilter = 'problems'"
                >
                  {{ t("lineageIssueFilterProblems", filterCounts.problems) }}
                </button>
                <label
                  class="lineage-history-chip lineage-info-toggle"
                  :class="{ active: includeInfoIssues }"
                >
                  <input
                    v-model="includeInfoIssues"
                    type="checkbox"
                    class="lineage-info-checkbox"
                  />
                  <span>{{ t("lineageFilterIncludeInfo") }}</span>
                </label>
                <button
                  type="button"
                  class="lineage-history-chip"
                  :class="{ active: issueFilter === 'review' }"
                  @click="issueFilter = 'review'"
                >
                  {{ t("lineageIssueFilterReview", filterCounts.review) }}
                </button>
                <button
                  type="button"
                  class="lineage-history-chip"
                  :class="{ active: issueFilter === 'verified' }"
                  @click="issueFilter = 'verified'"
                >
                  {{ t("lineageIssueFilterVerified", filterCounts.verified) }}
                </button>
                <button
                  v-if="hasScriptNodes"
                  type="button"
                  class="lineage-history-chip"
                  :class="{ active: hideScriptNodes }"
                  @click="hideScriptNodes = !hideScriptNodes"
                >
                  {{ t("lineageHideScriptNodes") }}
                </button>
              </div>
              <div class="lineage-search-group">
                <select
                  v-if="branchCatalog.branches.length > 1"
                  v-model="selectedBranchKey"
                  class="select lineage-branch-select"
                  :aria-label="t('lineageBranchSelect')"
                >
                  <option value="all">{{ t("lineageBranchAll", branchCatalog.branches.length) }}</option>
                  <option v-for="b in branchCatalog.branches" :key="b.key" :value="b.key">
                    {{ b.label }} ({{ b.edgeCount }}{{ b.problemCount ? ` · ⚠${b.problemCount}` : "" }})
                  </option>
                </select>
                <input
                  v-model="graphSearch"
                  type="text"
                  class="input lineage-graph-search"
                  :placeholder="t('lineageGraphSearchPlaceholder')"
                />
                <button
                  v-if="focusNodeId"
                  type="button"
                  class="lineage-history-chip active"
                  @click="clearLocalFocus"
                >
                  {{ t("lineageClearFocus", workingNodeMap.get(focusNodeId)?.name ?? focusNodeId) }} ×
                </button>
              </div>
            </div>

            <div
              v-if="graph && issueFilter === 'problems' && visibleIssues.length > 0"
              class="lineage-issues-strip"
            >
              <div class="lineage-issues-strip-head">
                <Icon name="alert" :size="13" />
                <span>{{ t("lineageIssuesStripTitle", visibleIssues.length) }}</span>
              </div>
              <div class="lineage-issues-strip-list">
                <div v-for="iss in visibleIssues.slice(0, 12)" :key="iss.id" class="lineage-issue-pill-row">
                  <span class="badge" :class="iss.severity === 'error' ? 'is-danger' : iss.severity === 'warning' ? 'is-warn' : 'is-muted'">{{ iss.code }}</span>
                  <span class="mono">{{ iss.file_id ? (fileNameById.get(iss.file_id) ?? iss.file_id) : "" }}{{ iss.line ? `:${iss.line}` : "" }}</span>
                  <span>{{ iss.message }}</span>
                </div>
              </div>
            </div>

            <div
              v-if="graph && canvasMode !== 'table' && graphViewportInfo.truncated"
              class="lineage-cap-banner"
            >
              <span>{{ t("lineageCapNotice", graphViewportInfo.totalNodes, GRAPH_NODE_CAP) }}</span>
              <div class="lineage-cap-actions">
                <button type="button" class="btn btn-sm btn-primary" @click="canvasMode = 'table'">
                  {{ t("lineageSwitchToTable") }}
                </button>
                <button type="button" class="btn btn-sm" @click="showAllLargeGraph = true">
                  {{ t("lineageShowAllNodes", graphViewportInfo.totalNodes) }}
                </button>
              </div>
            </div>

            <div v-if="graph && canvasMode === 'table'" class="lineage-table-wrap">
              <div class="lineage-table-head">
                <span class="section-note tabular">
                  {{ t("lineageTableSummary", filteredTableRows.length, branchCatalog.branches.length, filterCounts.problemEdges) }}
                </span>
                <div class="lineage-head-actions">
                  <button
                    type="button"
                    class="btn btn-sm"
                    :disabled="!graph || !graph.id || !batchConfirmableEdges.length || batchReviewBusy"
                    @click="batchConfirmCleanEdges"
                  >
                    <Icon name="check" :size="12" />
                    <span>{{ t("lineageBatchConfirmBtn", batchConfirmableEdges.length) }}</span>
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm"
                    :disabled="!filteredTableRows.length"
                    @click="downloadTableCsv"
                  >
                    <Icon name="download" :size="12" />
                    <span>{{ t("lineageExportCsv") }}</span>
                  </button>
                </div>
              </div>
              <div v-if="!filteredTableRows.length" class="lineage-empty">
                <p class="section-note">{{ t("lineageTableEmpty") }}</p>
              </div>
              <div v-else class="lineage-table-scroll">
                <table class="data-table lineage-branch-table">
                  <thead>
                    <tr>
                      <th>{{ t("lineageColBranch") }}</th>
                      <th>{{ t("lineageColSource") }}</th>
                      <th>{{ t("lineageColScript") }}</th>
                      <th>{{ t("lineageColTarget") }}</th>
                      <th>{{ t("lineageColStatus") }}</th>
                      <th>{{ t("lineageColActions") }}</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr
                      v-for="row in pagedTableRows"
                      :key="row.edge.id"
                      :class="{ active: row.edge.id === selectedEdgeId, 'is-problem-row': row.problems.length > 0 }"
                      @click="selectEdge(row.edge.id)"
                    >
                      <td>
                        <button
                          type="button"
                          class="lineage-branch-tag mono"
                          @click.stop="selectedBranchKey = selectedBranchKey === row.branchKey ? 'all' : row.branchKey"
                        >
                          {{ row.branchLabel }}
                        </button>
                      </td>
                      <td>
                        <button
                          type="button"
                          class="lineage-cell-table lineage-table-link"
                          @click.stop="focusNodeInGraph(row.edge.source_node_id)"
                        >
                          <i class="sl-dot" :class="`sl-layer-${row.sourceLayer.toLowerCase()}`"></i>
                          <span class="mono">{{ row.sourceName }}</span>
                        </button>
                      </td>
                      <td>
                        <div class="lineage-cell-script">
                          <span class="badge">{{ row.edge.relation_type }}</span>
                          <span class="mono section-note">{{ row.scriptLabel }}</span>
                        </div>
                      </td>
                      <td>
                        <button
                          type="button"
                          class="lineage-cell-table lineage-table-link"
                          @click.stop="focusNodeInGraph(row.edge.target_node_id)"
                        >
                          <i class="sl-dot" :class="`sl-layer-${row.targetLayer.toLowerCase()}`"></i>
                          <span class="mono">{{ row.targetName }}</span>
                        </button>
                      </td>
                      <td>
                        <div class="lineage-cell-status">
                          <span class="badge">{{ statusLabel(row.edge.verification_status) }}</span>
                          <span v-for="reason in row.problems" :key="reason" class="lineage-problem-badge">
                            {{ reason }}
                          </span>
                        </div>
                      </td>
                      <td>
                        <div class="lineage-cell-actions">
                          <button
                            type="button"
                            class="btn btn-sm"
                            @click.stop="focusNodeInGraph(row.edge.target_node_id)"
                          >
                            {{ t("lineageFocusAction") }}
                          </button>
                          <button
                            type="button"
                            class="btn btn-sm"
                            @click.stop="selectEdge(row.edge.id)"
                          >
                            {{ t("lineageDetailAction") }}
                          </button>
                        </div>
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>
              <div v-if="totalTablePages > 1" class="lineage-pager">
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="tablePage <= 1"
                  @click="tablePage -= 1"
                >
                  {{ t("lineagePrevPage") }}
                </button>
                <span class="mono section-note">{{ tablePage }} / {{ totalTablePages }}</span>
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="tablePage >= totalTablePages"
                  @click="tablePage += 1"
                >
                  {{ t("lineageNextPage") }}
                </button>
              </div>
            </div>

            <div v-if="(canvasMode === 'flow' || canvasMode === 'swimlane') && swimlane" class="lineage-risk-filter-bar lineage-toolbar-row">
              <div class="lineage-filter-group">
                <button
                  type="button"
                  class="lineage-history-chip"
                  :class="{ active: nodeRiskFilter === 'all' }"
                  @click="nodeRiskFilter = 'all'"
                >
                  {{ t("lineageFilterAll") }}
                </button>
                <button
                  type="button"
                  class="lineage-history-chip"
                  :class="{ active: nodeRiskFilter === 'pii' }"
                  @click="nodeRiskFilter = 'pii'"
                >
                  {{ t("lineageFilterMasking") }}
                </button>
                <button
                  type="button"
                  class="lineage-history-chip"
                  :class="{ active: nodeRiskFilter === 'risk' }"
                  @click="nodeRiskFilter = 'risk'"
                >
                  {{ t("lineageFilterRisk") }}
                </button>
                <span v-if="nodeRiskFilter !== 'all'" class="section-note tabular">
                  {{ t("lineageFilterMatchCount", riskFilterMatchedCount, swimlane.nodes.length) }}
                </span>
              </div>
              <div class="lineage-zoom-group">
                <button type="button" class="lineage-history-chip" :class="{ active: legendOpen }" @click="legendOpen = !legendOpen">
                  {{ t("lineageLegendToggle") }}
                </button>
                <button type="button" class="lineage-history-chip" @click="zoomOut">−</button>
                <button type="button" class="lineage-history-chip lineage-zoom-val tabular" title="Reset 100%" @click="zoomLevel = 1">{{ Math.round(zoomLevel * 100) }}%</button>
                <button type="button" class="lineage-history-chip" @click="zoomIn">+</button>
                <button type="button" class="lineage-history-chip" @click="zoomFit">{{ t("lineageZoomFit") }}</button>
              </div>
            </div>
            <div v-if="legendOpen && (canvasMode === 'flow' || canvasMode === 'swimlane')" class="lineage-legend-bar">
              <span class="lineage-legend-item"><i class="sl-dot sl-layer-ods"></i>ODS</span>
              <span class="lineage-legend-item"><i class="sl-dot sl-layer-dwd"></i>DWD</span>
              <span class="lineage-legend-item"><i class="sl-dot sl-layer-dws"></i>DWS</span>
              <span class="lineage-legend-item"><i class="sl-dot sl-layer-ads"></i>ADS</span>
              <span class="lineage-legend-item"><i class="sl-dot sl-layer-dim"></i>DIM</span>
              <span class="lineage-legend-item"><i class="sl-dot sl-layer-other"></i>OTHER</span>
              <span class="lineage-legend-item"><i class="sl-dot sl-dot-mask"></i>{{ t("lineageLegendMasking") }}</span>
              <span class="lineage-legend-item"><i class="sl-line-sample is-inferred"></i>{{ t("lineageLegendInferred") }}</span>
              <span class="lineage-legend-item"><i class="sl-line-sample is-reverse"></i>{{ t("lineageLegendReverse") }}</span>
            </div>
            <div v-if="(canvasMode === 'flow' || canvasMode === 'swimlane') && swimlane" ref="swimlaneWrap" class="lineage-swimlane-wrap">
              <svg
                class="lineage-swimlane-svg"
                :viewBox="`0 0 ${swimlane.width} ${swimlane.height}`"
                :width="Math.round(swimlane.width * zoomLevel)"
                :height="Math.round(swimlane.height * zoomLevel)"
                @mouseleave="hoveredNodeId = null"
              >
                <defs>
                  <marker id="sl-arrow-default" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto" markerUnits="strokeWidth">
                    <path d="M 0 1 L 7 4 L 0 7 z" class="sl-arrow-fill-default" />
                  </marker>
                  <marker id="sl-arrow-hot" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto" markerUnits="strokeWidth">
                    <path d="M 0 1 L 7 4 L 0 7 z" class="sl-arrow-fill-hot" />
                  </marker>
                  <marker id="sl-arrow-reverse" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto" markerUnits="strokeWidth">
                    <path d="M 0 1 L 7 4 L 0 7 z" class="sl-arrow-fill-reverse" />
                  </marker>
                </defs>
                <g v-for="col in swimlane.columns" :key="col.key">
                  <rect
                    :x="col.x"
                    y="36"
                    :width="col.w"
                    :height="swimlane.height - 56"
                    rx="12"
                    class="sl-col-bg"
                  />
                  <rect
                    :x="col.x"
                    y="36"
                    :width="col.w"
                    height="3"
                    rx="1.5"
                    :class="`sl-col-bar sl-layer-${col.layer.toLowerCase()}`"
                  />
                  <text :x="col.x + 14" y="60" class="sl-col-title mono">
                    {{ col.label }} ({{ col.count }})
                  </text>
                </g>

                <g>
                  <path
                    v-for="edge in swimlane.edges"
                    :key="edge.id"
                    :d="edge.path"
                    class="sl-edge"
                    :marker-end="edge.isReverse ? 'url(#sl-arrow-reverse)' : (hoverChain && hoverChain.edges.has(edge.id) ? 'url(#sl-arrow-hot)' : 'url(#sl-arrow-default)')"
                    :class="{
                      'sl-edge-reverse': edge.isReverse,
                      'sl-edge-inferred': edge.status === 'inferred',
                      'sl-edge-dim': hoverChain && !hoverChain.edges.has(edge.id),
                      'sl-edge-hot': hoverChain && hoverChain.edges.has(edge.id),
                    }"
                  />
                </g>

                <g
                  v-for="node in swimlane.nodes"
                  :key="node.id"
                  class="sl-node"
                  :class="{
                    'sl-node-focus': node.isFocus,
                    'sl-node-pii': node.hasPii,
                    'sl-node-dim': isNodeDimmed(node),
                    'sl-node-hot': hoverChain && hoverChain.nodes.has(node.id),
                  }"
                  @mouseenter="hoveredNodeId = node.id"
                  @click="focusNodeInGraph(node.id, false)"
                >
                  <rect :x="node.x" :y="node.y" :width="node.w" :height="node.h" rx="9" class="sl-node-rect" />
                  <rect :x="node.x" :y="node.y + 8" width="4" :height="node.h - 16" rx="2" :class="`sl-layer-${node.layer.toLowerCase()}`" />
                  <circle v-if="node.hasPii" :cx="node.x + node.w - 13" :cy="node.y + 14" r="4.2" class="sl-pii-dot" />
                  <title>{{ node.name }} ({{ node.layer }} · {{ node.fieldCount }} cols)</title>
                  <text :x="node.x + 14" :y="node.y + 26" class="sl-node-title mono">
                    {{ node.name.length > 23 ? node.name.slice(0, 22) + "…" : node.name }}
                  </text>
                  <text :x="node.x + 14" :y="node.y + 46" class="sl-node-meta tabular">
                    {{ node.layer }} · {{ node.fieldCount }} cols · ↑{{ node.upstreamCount }} ↓{{ node.downstreamCount }}{{ node.hasPii ? " · " + t("lineageLegendMasking") : "" }}
                  </text>
                </g>
              </svg>
            </div>

            <div v-show="canvasMode === 'viewer'" ref="viewerHost" class="lineage-viewer-host"></div>
            <template v-if="viewerFailed">
              <p class="section-note lineage-viewer-fallback" role="status">
                <Icon name="alert" :size="12" />
                <span>{{ t("lineageViewerFallback") }}</span>
              </p>
              <div class="lineage-edge-fallback">
                <button
                  v-for="edge in fallbackEdges"
                  :key="edge.id"
                  type="button"
                  class="lineage-edge-row"
                  :class="{ active: edge.id === selectedEdgeId }"
                  @click="selectEdge(edge.id)"
                >
                  <span class="mono">{{ edgeEndLabel(edge, "source") }}</span>
                  <Icon name="arrowRight" :size="12" />
                  <span class="mono">{{ edgeEndLabel(edge, "target") }}</span>
                  <span class="badge lineage-chip" :class="`lineage-chip-${edge.verification_status}`">
                    <Icon :name="statusIcon(edge.verification_status)" :size="12" />
                    <span>{{ statusLabel(edge.verification_status) }}</span>
                  </span>
                </button>
              </div>
            </template>

            <section v-if="issues.length" class="lineage-issues">
              <button
                class="lineage-issues-toggle"
                :class="{ open: issuesOpen }"
                type="button"
                :aria-expanded="issuesOpen"
                @click="toggleIssues"
              >
                <Icon name="chevron" :size="13" />
                <span>{{ t("lineageIssuesTitle", issues.length) }}</span>
              </button>
              <ul v-if="issuesOpen" class="lineage-issues-list">
                <li v-for="issue in issues" :key="issue.id" class="lineage-issue">
                  <span class="badge lineage-chip" :class="`lineage-severity-${issue.severity}`">
                    <Icon :name="issue.severity === 'error' ? 'alert' : 'issue'" :size="12" />
                    <span>{{ severityLabel(issue.severity) }}</span>
                  </span>
                  <div class="lineage-issue-main">
                    <p class="lineage-issue-message">{{ issue.message }}</p>
                    <p class="section-note lineage-issue-meta">
                      <span class="mono">{{ issue.code }}</span>
                      <span v-if="issueWhere(issue.file_id, issue.line)">
                        · {{ issueWhere(issue.file_id, issue.line) }}
                      </span>
                    </p>
                  </div>
                </li>
              </ul>
            </section>
          </template>
        </section>

        <aside v-show="!detailCollapsed" class="lineage-detail">
          <h2 class="section-title lineage-detail-title">{{ t("lineageDetailTitle") }}</h2>

          <template v-if="selectedEdge">
            <div class="lineage-detail-block">
              <div class="lineage-detail-pair">
                <span class="mono">{{ edgeSourceLabel() }}</span>
                <Icon name="arrowRight" :size="13" />
                <span class="mono">{{ edgeTargetLabel() }}</span>
              </div>
              <span class="badge lineage-chip" :class="`lineage-chip-${selectedEdge.verification_status}`">
                <Icon :name="statusIcon(selectedEdge.verification_status)" :size="12" />
                <span>{{ statusLabel(selectedEdge.verification_status) }}</span>
              </span>
            </div>

            <dl class="lineage-facts">
              <div class="lineage-fact">
                <dt>{{ t("lineageDetailRelation") }}</dt>
                <dd>{{ relationLabel(selectedEdge.relation_type) }}</dd>
              </div>
              <div class="lineage-fact">
                <dt>{{ t("lineageDetailTransform") }}</dt>
                <dd>{{ transformLabel(selectedEdge.transform_type) }}</dd>
              </div>
              <div v-if="selectedEdge.expression" class="lineage-fact">
                <dt>{{ t("lineageDetailExpression") }}</dt>
                <dd class="mono">{{ selectedEdge.expression }}</dd>
              </div>
              <div class="lineage-fact">
                <dt>{{ t("lineageDetailEvidenceType") }}</dt>
                <dd>{{ evidenceLabel(selectedEdge.evidence_type) }}</dd>
              </div>
              <div class="lineage-fact">
                <dt>{{ t("lineageDetailConfidence") }}</dt>
                <dd>{{ confidenceLabel(selectedEdge.confidence_level) }}</dd>
              </div>
              <div v-if="selectedEdge.inference_reason" class="lineage-fact">
                <dt>{{ t("lineageDetailReason") }}</dt>
                <dd>{{ selectedEdge.inference_reason }}</dd>
              </div>
              <div v-if="selectedEdge.ai_model" class="lineage-fact">
                <dt>{{ t("lineageDetailModel") }}</dt>
                <dd class="mono">{{ selectedEdge.ai_model }}</dd>
              </div>
              <div v-if="selectedEdge.parser_name" class="lineage-fact">
                <dt>{{ t("lineageDetailParser") }}</dt>
                <dd class="mono">{{ selectedEdge.parser_name }} {{ selectedEdge.parser_version }}</dd>
              </div>
              <div v-if="selectedEdge.source_expression" class="lineage-fact">
                <dt>{{ t("lineageDetailSourceExpression") }}</dt>
                <dd class="mono">{{ selectedEdge.source_expression }}</dd>
              </div>
              <div v-if="selectedEdge.reviewed_by" class="lineage-fact">
                <dt>{{ t("lineageDetailReview") }}</dt>
                <dd>
                  {{ t("lineageDetailReviewedBy", selectedEdge.reviewed_by, formatStamp(selectedEdge.reviewed_at, state.lang)) }}
                </dd>
              </div>
              <div v-if="selectedEdge.review_note" class="lineage-fact">
                <dt>{{ t("lineageDetailNote") }}</dt>
                <dd>{{ selectedEdge.review_note }}</dd>
              </div>
            </dl>

            <section class="lineage-detail-block">
              <h3 class="lineage-block-title">{{ t("lineageDetailEvidenceRefs") }}</h3>
              <p v-if="!selectedEdge.evidence_refs.length" class="section-note">
                {{ t("lineageDetailNoEvidence") }}
              </p>
              <div v-for="(item, index) in selectedEdge.evidence_refs" :key="index" class="lineage-evidence-item">
                <p class="section-note lineage-evidence-where">{{ evidenceRefLabel(item) }}</p>
                <pre class="lineage-quote">{{ item.quote }}</pre>
              </div>
            </section>

            <section v-if="isReviewable(selectedEdge)" class="lineage-detail-block">
              <label class="section-note lineage-actor-label" for="lineage-actor">{{ t("actorLabel") }}</label>
              <input
                id="lineage-actor"
                v-model="actor"
                class="input"
                type="text"
                :placeholder="t('lineageReviewActorDefault')"
                :disabled="reviewBusy"
              />
              <p v-if="!canReview" class="section-note lineage-hint">{{ t("lineageReviewNeedSave") }}</p>
              <div class="lineage-detail-actions">
                <button
                  v-if="selectedEdge.verification_status !== 'accepted'"
                  class="btn btn-sm"
                  type="button"
                  :disabled="!canReview || reviewBusy"
                  @click="requestReview(selectedEdge, 'accept')"
                >
                  <Icon name="check" :size="12" />
                  <span>{{ t("lineageReviewAccept") }}</span>
                </button>
                <button
                  v-if="selectedEdge.verification_status !== 'rejected'"
                  class="btn btn-sm btn-quiet"
                  type="button"
                  :disabled="!canReview || reviewBusy"
                  @click="requestReview(selectedEdge, 'reject')"
                >
                  <Icon name="close" :size="12" />
                  <span>{{ t("lineageReviewReject") }}</span>
                </button>
                <button
                  v-if="selectedEdge.verification_status === 'accepted'"
                  class="btn btn-sm btn-quiet"
                  type="button"
                  :disabled="!canReview || reviewBusy"
                  @click="requestReview(selectedEdge, 'reopen')"
                >
                  <Icon name="arrowLeft" :size="12" />
                  <span>{{ t("lineageReviewReopen") }}</span>
                </button>
              </div>
            </section>
          </template>

          <template v-else-if="selectedNode">
            <div class="lineage-detail-block">
              <div class="lineage-detail-pair">
                <strong class="mono">{{ selectedNode.name }}</strong>
                <span class="badge lineage-chip">
                  <Icon name="table" :size="12" />
                  <span>{{ kindLabel(selectedNode.kind) }}</span>
                </span>
              </div>
              <p v-if="selectedNode.schema" class="section-note">{{ t("lineageNodeSchema", selectedNode.schema) }}</p>
              <p v-if="selectedNode.description" class="section-note">{{ selectedNode.description }}</p>
              <button
                v-if="root"
                type="button"
                class="btn btn-sm"
                :disabled="busy"
                @click="openEgoGraph(selectedNode.name)"
              >
                <Icon name="search" :size="12" />
                <span>{{ t("lineageEgoRecenter") }}</span>
              </button>
            </div>

            <section v-if="selectedField" class="lineage-detail-block">
              <h3 class="lineage-block-title">{{ t("lineageFieldTitle") }}</h3>
              <div class="lineage-detail-pair">
                <strong class="mono">{{ selectedField.name }}</strong>
                <span v-if="selectedField.data_type" class="mono section-note">{{ selectedField.data_type }}</span>
              </div>
              <p v-if="selectedField.description" class="section-note">{{ selectedField.description }}</p>
              <div class="lineage-field-flows">
                <span class="badge lineage-chip lineage-chip-parsed">
                  <Icon name="arrowLeft" :size="12" />
                  <span>{{ t("lineageFieldUpstream", fieldFlows.upstream) }}</span>
                </span>
                <span class="badge lineage-chip lineage-chip-parsed">
                  <Icon name="arrowRight" :size="12" />
                  <span>{{ t("lineageFieldDownstream", fieldFlows.downstream) }}</span>
                </span>
              </div>
            </section>

            <section class="lineage-detail-block">
              <h3 class="lineage-block-title">{{ t("lineageNodeFields", selectedNode.fields.length) }}</h3>
              <p v-if="!selectedNode.fields.length" class="section-note">{{ t("lineageNodeNoFields") }}</p>
              <div v-else class="lineage-field-table">
                <div class="lineage-field-head">
                  <span>{{ t("lineageFieldColName") }}</span>
                  <span>{{ t("lineageFieldColType") }}</span>
                  <span>{{ t("lineageFieldColOrigin") }}</span>
                </div>
                <button
                  v-for="field in selectedNode.fields"
                  :key="field.id"
                  type="button"
                  class="lineage-field-row"
                  :class="{ active: field.id === selectedFieldId }"
                  @click="selectedFieldId = field.id"
                >
                  <span class="mono">{{ field.name }}</span>
                  <span class="mono section-note">{{ field.data_type ?? "—" }}</span>
                  <span class="section-note">{{ originLabel(field.origin) }}</span>
                </button>
              </div>
            </section>
          </template>

          <p v-else class="section-note lineage-detail-empty">{{ t("lineageDetailEmpty") }}</p>
        </aside>
      </div>
    </template>

    <div v-if="clearOpen" class="backdrop" @click.self="clearModal.closeFromOverlay()">
      <div
        ref="clearEl"
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        aria-describedby="lineage-clear-body"
        :aria-label="t('lineageClearConfirmTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("lineageClearConfirmTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="clearModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p id="lineage-clear-body">{{ t("lineageClearConfirmBody", files.length) }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" @click="clearModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-danger" @click="confirmClearFiles">{{ t("lineageClearConfirm") }}</button>
        </div>
      </div>
    </div>

    <div v-if="saveOpen" class="backdrop" @click.self="saveModal.closeFromOverlay()">
      <div
        ref="saveEl"
        class="modal-sheet setting-confirm-sheet"
        role="dialog"
        aria-modal="true"
        aria-describedby="lineage-save-body"
        :aria-label="t('lineageSaveTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("lineageSaveTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="saveModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body lineage-modal-body">
          <p id="lineage-save-body">
            {{ t("lineageSaveBody", graph?.nodes.length ?? 0, graph?.edges.length ?? 0) }}
          </p>
          <p class="section-note">{{ t("lineageSaveEvidence") }}</p>
          <p class="section-note mono">{{ t("lineageSavePath", root) }}</p>
          <label class="section-note lineage-actor-label" for="lineage-save-name">{{ t("lineageSaveName") }}</label>
          <input id="lineage-save-name" v-model="saveName" class="input" type="text" />
        </div>
        <div class="modal-foot">
          <button class="btn" @click="saveModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-primary" @click="confirmSave()">{{ t("lineageSaveConfirm") }}</button>
        </div>
      </div>
    </div>

    <div v-if="deleteOpen" class="backdrop" @click.self="deleteModal.closeFromOverlay()">
      <div
        ref="deleteEl"
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        aria-describedby="lineage-delete-body"
        :aria-label="t('lineageDeleteTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("lineageDeleteTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="deleteModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p id="lineage-delete-body">{{ t("lineageDeleteBody", deleteTarget?.name ?? "") }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" @click="deleteModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-danger" @click="confirmDelete()">{{ t("lineageDeleteConfirm") }}</button>
        </div>
      </div>
    </div>

    <div v-if="reviewOpen" class="backdrop" @click.self="reviewModal.closeFromOverlay()">
      <div
        ref="reviewEl"
        class="modal-sheet setting-confirm-sheet"
        role="dialog"
        aria-modal="true"
        aria-describedby="lineage-review-body"
        :aria-label="reviewAction ? t(REVIEW_TITLE_KEYS[reviewAction]) : t('lineageDetailReview')"
      >
        <div class="modal-head">
          <div class="modal-title">
            {{ reviewAction ? t(REVIEW_TITLE_KEYS[reviewAction]) : t("lineageDetailReview") }}
          </div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="reviewModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body lineage-modal-body">
          <p id="lineage-review-body">
            {{ reviewAction ? t(REVIEW_BODY_KEYS[reviewAction], reviewEdgeLabel) : "" }}
          </p>
          <label class="section-note lineage-actor-label" for="lineage-review-note">{{ t("lineageReviewNote") }}</label>
          <textarea
            id="lineage-review-note"
            v-model="reviewNote"
            class="input lineage-paste-area"
            rows="3"
            :disabled="reviewBusy"
          ></textarea>
        </div>
        <div class="modal-foot">
          <button class="btn" :disabled="reviewBusy" @click="reviewModal.close()">{{ t("cancel") }}</button>
          <button
            class="btn"
            :class="reviewAction === 'accept' ? 'btn-primary' : 'btn-danger'"
            :disabled="reviewBusy"
            @click="confirmReview()"
          >
            {{ reviewAction ? t(REVIEW_CONFIRM_KEYS[reviewAction]) : t("lineageReviewConfirm") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
