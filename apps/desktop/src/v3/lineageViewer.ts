import type {
  LineageEdgeClickEventDetail,
  LineageEdgeType,
  LineageFieldClickEventDetail,
  LineageGraphData,
  LineageNodeClickEventDetail,
  LineageNodeType,
  LineageSelectionChangeEventDetail,
  LineageTransformType as ViewerTransformType,
  LineageViewerElement,
  LineageViewerOptions,
} from "lineage-viewer";
import type {
  LineageGraph,
  LineageNodeKind,
  LineageRelationType,
  LineageTransformType,
  LineageVerificationStatus,
} from "./api";

const NODE_TYPES: Record<LineageNodeKind, LineageNodeType> = {
  table: "table",
  view: "view",
  dataset: "dataset",
  job: "job",
  custom: "custom",
  file: "custom",
  report: "custom",
};

const EDGE_TYPES: Record<LineageRelationType, LineageEdgeType> = {
  read: "dependency",
  write: "dependency",
  join: "reference",
  document_reference: "reference",
  field_mapping: "lineage",
  rename: "lineage",
  transform: "lineage",
  aggregate: "lineage",
  other: "lineage",
};

const STYLE_TOKENS: Record<LineageVerificationStatus, string> = {
  parsed: "parsed",
  inferred: "inferred",
  review_required: "review",
  accepted: "accepted",
  rejected: "rejected",
  superseded: "superseded",
};

const HIDDEN_STATUS: LineageVerificationStatus[] = ["rejected", "superseded"];

const NAMED_TRANSFORMS: LineageTransformType[] = ["passthrough", "rename", "transform", "aggregate"];

export const VIEWER_OPTIONS: Partial<LineageViewerOptions> = {
  direction: "LR",
  fitOnLoad: true,
  viewMode: "mixed",
  fieldDensity: "related",
};

export function viewerNodeType(kind: LineageNodeKind): LineageNodeType {
  return NODE_TYPES[kind] ?? "custom";
}

export function viewerEdgeType(relation: LineageRelationType): LineageEdgeType {
  return EDGE_TYPES[relation] ?? "lineage";
}

export function viewerStyleToken(status: LineageVerificationStatus): string {
  return STYLE_TOKENS[status] ?? "unknown";
}

export function viewerTransformType(transform: LineageTransformType | null): ViewerTransformType {
  if (transform && NAMED_TRANSFORMS.includes(transform)) return transform;
  return "unknown";
}

export function toViewerGraph(graph: LineageGraph): LineageGraphData {
  const fieldIds = new Map<string, Set<string>>();
  for (const node of graph.nodes) {
    fieldIds.set(node.id, new Set(node.fields.map((field) => field.id)));
  }
  const nodes = graph.nodes.map((node) => ({
    id: node.id,
    label: node.name,
    type: viewerNodeType(node.kind),
    subtitle: node.schema ?? undefined,
    fields: node.fields.map((field) => ({
      id: field.id,
      label: field.name,
      dataType: field.data_type ?? undefined,
      description: field.description ?? undefined,
    })),
    metadata: { kind: node.kind },
  }));
  const edges = graph.edges
    .filter((edge) => !HIDDEN_STATUS.includes(edge.verification_status))
    .map((edge) => {
      const sourceFields = fieldIds.get(edge.source_node_id);
      const targetFields = fieldIds.get(edge.target_node_id);
      const paired =
        edge.source_field_id !== null &&
        edge.target_field_id !== null &&
        sourceFields !== undefined &&
        targetFields !== undefined &&
        sourceFields.has(edge.source_field_id) &&
        targetFields.has(edge.target_field_id);
      const sourceField = paired && edge.source_field_id !== null ? edge.source_field_id : undefined;
      const targetField = paired && edge.target_field_id !== null ? edge.target_field_id : undefined;
      const label = edge.transform_type === "aggregate" ? (edge.expression ?? undefined) : undefined;
      return {
        id: edge.id,
        source: edge.source_node_id,
        target: edge.target_node_id,
        sourceField,
        targetField,
        label,
        type: viewerEdgeType(edge.relation_type),
        transformType: viewerTransformType(edge.transform_type),
        expression: edge.expression ?? undefined,
        metadata: {
          status: edge.verification_status,
          evidenceType: edge.evidence_type,
          styleToken: viewerStyleToken(edge.verification_status),
        },
      };
    });
  return { schemaVersion: "1.0", nodes, edges };
}

export interface LineageViewerHandlers {
  onEdgeClick?: (detail: LineageEdgeClickEventDetail) => void;
  onNodeClick?: (detail: LineageNodeClickEventDetail) => void;
  onFieldClick?: (detail: LineageFieldClickEventDetail) => void;
  onSelectionChange?: (detail: LineageSelectionChangeEventDetail) => void;
}

export interface LineageViewerHandle {
  viewer: LineageViewerElement | null;
  update: (graph: LineageGraph) => void;
  destroy: () => void;
}

type ViewerModule = typeof import("lineage-viewer");

let viewerModule: Promise<ViewerModule> | null = null;

function loadViewerModule(): Promise<ViewerModule> {
  if (!viewerModule) viewerModule = import("lineage-viewer");
  return viewerModule;
}

export async function mountLineageViewer(
  host: HTMLElement,
  graph: LineageGraph,
  handlers: LineageViewerHandlers = {},
): Promise<LineageViewerHandle> {
  let viewer: LineageViewerElement | null = null;
  const disposers: (() => void)[] = [];
  try {
    const module = await loadViewerModule();
    module.defineLineageViewer();
    const element = document.createElement("lineage-viewer") as LineageViewerElement;
    if (typeof element.setData !== "function") {
      throw new Error("lineage-viewer element is not upgraded");
    }
    element.setAttribute("class", "lineage-canvas");
    element.options = { ...VIEWER_OPTIONS };
    element.data = toViewerGraph(graph);
    const bind = <T>(name: string, callback?: (detail: T) => void): void => {
      if (!callback) return;
      const listener = (event: Event): void => {
        callback((event as CustomEvent<T>).detail);
      };
      element.addEventListener(name, listener);
      disposers.push(() => element.removeEventListener(name, listener));
    };
    bind("lineage-edge-click", handlers.onEdgeClick);
    bind("lineage-node-click", handlers.onNodeClick);
    bind("lineage-field-click", handlers.onFieldClick);
    bind("lineage-selection-change", handlers.onSelectionChange);
    host.appendChild(element);
    viewer = element;
  } catch {
    viewer = null;
    while (disposers.length) {
      const dispose = disposers.pop();
      if (dispose) dispose();
    }
  }
  const update = (next: LineageGraph): void => {
    if (!viewer) return;
    try {
      viewer.setData(toViewerGraph(next));
    } catch {
      viewer = null;
    }
  };
  const destroy = (): void => {
    while (disposers.length) {
      const dispose = disposers.pop();
      if (dispose) dispose();
    }
    const element = viewer;
    viewer = null;
    if (!element) return;
    try {
      element.destroy();
      element.remove();
    } catch {
      void 0;
    }
  };
  return { viewer, update, destroy };
}


export type WarehouseLayerName = "ODS" | "DWD" | "DWS" | "ADS" | "DIM" | "OTHER";

export const LAYER_ORDER: WarehouseLayerName[] = ["ODS", "DWD", "DWS", "ADS", "DIM", "OTHER"];

export interface LineageNodeMeta {
  riskTier?: string;
  hasPii?: boolean;
}

export interface SwimlaneNode {
  id: string;
  name: string;
  schema: string | null;
  kind: LineageNodeKind;
  layer: WarehouseLayerName;
  fieldCount: number;
  upstreamCount: number;
  downstreamCount: number;
  riskTier?: string;
  hasPii: boolean;
  isFocus: boolean;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface SwimlaneEdge {
  id: string;
  sourceId: string;
  targetId: string;
  path: string;
  status: LineageVerificationStatus;
  relation: LineageRelationType;
  isReverse: boolean;
}

export interface SwimlaneColumn {
  layer: WarehouseLayerName;
  x: number;
  w: number;
  count: number;
}

export interface SwimlaneLayout {
  width: number;
  height: number;
  columns: SwimlaneColumn[];
  nodes: SwimlaneNode[];
  edges: SwimlaneEdge[];
}

export function inferWarehouseLayer(name: string): WarehouseLayerName {
  const bare = (name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : name).toLowerCase();
  if (bare.startsWith("ods_") || bare.startsWith("raw_") || bare.startsWith("stg_")) return "ODS";
  if (bare.startsWith("dwd_") || bare.startsWith("fact_") || bare.startsWith("detail_")) return "DWD";
  if (bare.startsWith("dws_") || bare.startsWith("dm_") || bare.startsWith("agg_")) return "DWS";
  if (bare.startsWith("ads_") || bare.startsWith("rpt_") || bare.startsWith("mart_")) return "ADS";
  if (bare.startsWith("dim_") || bare.startsWith("dict_") || bare.startsWith("ref_")) return "DIM";
  return "OTHER";
}

const LAYER_RANK: Record<WarehouseLayerName, number> = {
  ODS: 0,
  DWD: 1,
  DWS: 2,
  ADS: 3,
  DIM: 4,
  OTHER: 5,
};

function layerRank(layer: WarehouseLayerName): number {
  return LAYER_RANK[layer];
}

export function computeLayeredSwimlanes(
  graph: LineageGraph,
  metaMap: Map<string, LineageNodeMeta> = new Map(),
  focusTable = "",
): SwimlaneLayout {
  const visibleEdges = graph.edges.filter((edge) => !HIDDEN_STATUS.includes(edge.verification_status));
  const upCount = new Map<string, number>();
  const downCount = new Map<string, number>();
  for (const edge of visibleEdges) {
    downCount.set(edge.source_node_id, (downCount.get(edge.source_node_id) ?? 0) + 1);
    upCount.set(edge.target_node_id, (upCount.get(edge.target_node_id) ?? 0) + 1);
  }
  const buckets = new Map<WarehouseLayerName, typeof graph.nodes>();
  for (const layer of LAYER_ORDER) buckets.set(layer, []);
  for (const node of graph.nodes) {
    const layer = inferWarehouseLayer(node.name);
    buckets.get(layer)?.push(node);
  }
  const activeLayers = LAYER_ORDER.filter((layer) => (buckets.get(layer)?.length ?? 0) > 0);
  const colW = 228;
  const colGap = 56;
  const cardW = 204;
  const cardH = 66;
  const rowGap = 16;
  const headerH = 44;
  const padX = 24;
  const padY = 20;
  const columns: SwimlaneColumn[] = [];
  const nodes: SwimlaneNode[] = [];
  const nodePos = new Map<string, SwimlaneNode>();
  let maxRows = 1;
  activeLayers.forEach((layer, ci) => {
    const list = (buckets.get(layer) ?? []).slice().sort((a, b) => a.name.localeCompare(b.name));
    if (list.length > maxRows) maxRows = list.length;
    const cx = padX + ci * (colW + colGap);
    columns.push({ layer, x: cx, w: colW, count: list.length });
    list.forEach((node, ri) => {
      const m = metaMap.get(node.name.toLowerCase()) ?? metaMap.get(node.name);
      const sn: SwimlaneNode = {
        id: node.id,
        name: node.name,
        schema: node.schema,
        kind: node.kind,
        layer,
        fieldCount: node.fields.length,
        upstreamCount: upCount.get(node.id) ?? 0,
        downstreamCount: downCount.get(node.id) ?? 0,
        riskTier: m?.riskTier,
        hasPii: Boolean(m?.hasPii),
        isFocus: Boolean(focusTable) && node.name.toLowerCase() === focusTable.toLowerCase(),
        x: cx + (colW - cardW) / 2,
        y: padY + headerH + ri * (cardH + rowGap),
        w: cardW,
        h: cardH,
      };
      nodes.push(sn);
      nodePos.set(sn.id, sn);
    });
  });
  const edges: SwimlaneEdge[] = [];
  for (const edge of visibleEdges) {
    const s = nodePos.get(edge.source_node_id);
    const t = nodePos.get(edge.target_node_id);
    if (!s || !t) continue;
    const sameCol = s.x === t.x;
    let x1 = s.x + s.w;
    let y1 = s.y + s.h / 2;
    let x2 = t.x;
    let y2 = t.y + t.h / 2;
    let path = "";
    if (sameCol) {
      x1 = s.x + s.w;
      x2 = t.x + t.w;
      const curve = 34;
      path = `M ${x1} ${y1} C ${x1 + curve} ${y1}, ${x2 + curve} ${y2}, ${x2} ${y2}`;
    } else if (s.x < t.x) {
      const dx = Math.max(36, (x2 - x1) * 0.45);
      path = `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
    } else {
      x1 = s.x;
      x2 = t.x + t.w;
      const dx = Math.max(36, (x1 - x2) * 0.45);
      path = `M ${x1} ${y1} C ${x1 - dx} ${y1}, ${x2 + dx} ${y2}, ${x2} ${y2}`;
    }
    edges.push({
      id: edge.id,
      sourceId: s.id,
      targetId: t.id,
      path,
      status: edge.verification_status,
      relation: edge.relation_type,
      isReverse: layerRank(s.layer) > layerRank(t.layer) && t.layer !== "OTHER" && s.layer !== "OTHER",
    });
  }
  const width = Math.max(480, padX * 2 + activeLayers.length * colW + Math.max(0, activeLayers.length - 1) * colGap);
  const height = Math.max(260, padY * 2 + headerH + maxRows * cardH + Math.max(0, maxRows - 1) * rowGap);
  return { width, height, columns, nodes, edges };
}

export interface LineageAdjacency {
  outMap: Map<string, LineageGraph["edges"]>;
  inMap: Map<string, LineageGraph["edges"]>;
}

export function buildLineageAdjacency(graph: LineageGraph): LineageAdjacency {
  const outMap = new Map<string, LineageGraph["edges"]>();
  const inMap = new Map<string, LineageGraph["edges"]>();
  for (const edge of graph.edges) {
    if (HIDDEN_STATUS.includes(edge.verification_status)) continue;
    let outList = outMap.get(edge.source_node_id);
    if (!outList) {
      outList = [];
      outMap.set(edge.source_node_id, outList);
    }
    outList.push(edge);
    let inList = inMap.get(edge.target_node_id);
    if (!inList) {
      inList = [];
      inMap.set(edge.target_node_id, inList);
    }
    inList.push(edge);
  }
  return { outMap, inMap };
}

export function traceConnectedChainFromAdj(
  adjData: LineageAdjacency,
  nodeId: string,
): { nodes: Set<string>; edges: Set<string> } {
  const { outMap, inMap } = adjData;
  const nodes = new Set<string>([nodeId]);
  const edges = new Set<string>();
  const walk = (start: string, adj: Map<string, LineageGraph["edges"]>, isForward: boolean): void => {
    const queue: string[] = [start];
    const seen = new Set<string>([start]);
    while (queue.length > 0) {
      const cur = queue.shift();
      if (!cur) continue;
      for (const edge of adj.get(cur) ?? []) {
        edges.add(edge.id);
        const next = isForward ? edge.target_node_id : edge.source_node_id;
        nodes.add(next);
        if (!seen.has(next)) {
          seen.add(next);
          queue.push(next);
        }
      }
    }
  };
  walk(nodeId, outMap, true);
  walk(nodeId, inMap, false);
  return { nodes, edges };
}

export function traceConnectedChain(
  graph: LineageGraph,
  nodeId: string,
): { nodes: Set<string>; edges: Set<string> } {
  return traceConnectedChainFromAdj(buildLineageAdjacency(graph), nodeId);
}

function safeMermaidId(raw: string): string {
  return "n_" + raw.replace(/[^a-zA-Z0-9_]/g, "_");
}

function escapeXml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export function exportLineageMermaid(graph: LineageGraph): string {
  const lines: string[] = ["flowchart LR"];
  const groups = new Map<WarehouseLayerName, typeof graph.nodes>();
  for (const layer of LAYER_ORDER) groups.set(layer, []);
  for (const node of graph.nodes) {
    groups.get(inferWarehouseLayer(node.name))?.push(node);
  }
  for (const layer of LAYER_ORDER) {
    const list = groups.get(layer) ?? [];
    if (list.length === 0) continue;
    lines.push(`  subgraph ${layer}["${layer} (${list.length})"]`);
    for (const node of list) {
      const label = node.name.replace(/"/g, "'");
      lines.push(`    ${safeMermaidId(node.id)}["${label}"]`);
    }
    lines.push("  end");
  }
  const visibleEdges = graph.edges.filter((edge) => !HIDDEN_STATUS.includes(edge.verification_status));
  for (const edge of visibleEdges) {
    const src = safeMermaidId(edge.source_node_id);
    const dst = safeMermaidId(edge.target_node_id);
    const arrow = edge.verification_status === "inferred" ? "-.->" : "-->";
    lines.push(`  ${src} ${arrow} ${dst}`);
  }
  return lines.join("\n");
}

export function exportLineageSvgString(
  graph: LineageGraph,
  metaMap: Map<string, LineageNodeMeta> = new Map(),
  focusTable = "",
): string {
  const layout = computeLayeredSwimlanes(graph, metaMap, focusTable);
  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${layout.width} ${layout.height}" width="${layout.width}" height="${layout.height}" font-family="Segoe UI, system-ui, sans-serif">`,
    `<rect width="${layout.width}" height="${layout.height}" fill="#f8fafc"/>`,
  ];
  for (const col of layout.columns) {
    parts.push(`<rect x="${col.x}" y="12" width="${col.w}" height="${layout.height - 24}" rx="10" fill="#ffffff" stroke="#e2e8f0"/>`);
    parts.push(`<text x="${col.x + 12}" y="34" font-size="12" font-weight="700" fill="#0f172a">${escapeXml(col.layer)} (${col.count})</text>`);
  }
  for (const edge of layout.edges) {
    const stroke = edge.isReverse ? "#ef4444" : edge.status === "inferred" ? "#94a3b8" : "#2563eb";
    const dash = edge.status === "inferred" ? ' stroke-dasharray="5 4"' : "";
    parts.push(`<path d="${edge.path}" fill="none" stroke="${stroke}" stroke-width="1.6"${dash} opacity="0.8"/>`);
  }
  for (const node of layout.nodes) {
    const stroke = node.isFocus ? "#2563eb" : node.hasPii ? "#dc2626" : "#cbd5e1";
    const fill = node.isFocus ? "#eff6ff" : "#ffffff";
    const shortName = node.name.length > 26 ? node.name.slice(0, 25) + "…" : node.name;
    const sub = `${node.fieldCount} cols · ↑${node.upstreamCount} ↓${node.downstreamCount}${node.riskTier ? " · " + node.riskTier : ""}${node.hasPii ? " · PII" : ""}`;
    parts.push(`<rect x="${node.x}" y="${node.y}" width="${node.w}" height="${node.h}" rx="8" fill="${fill}" stroke="${stroke}" stroke-width="${node.isFocus ? 2 : 1.2}"/>`);
    parts.push(`<text x="${node.x + 10}" y="${node.y + 26}" font-size="12" font-weight="600" fill="#0f172a">${escapeXml(shortName)}</text>`);
    parts.push(`<text x="${node.x + 10}" y="${node.y + 46}" font-size="10.5" fill="#64748b">${escapeXml(sub)}</text>`);
  }
  parts.push("</svg>");
  return parts.join("\n");
}

export function buildAiLineagePrompt(
  graph: LineageGraph,
  focusTable: string,
  question: string,
  piiAlerts: { source_tables: string[]; target_table: string; inherited_level: string }[] = [],
  impactBriefMarkdown = "",
): string {
  const lines: string[] = [
    "You are a senior data engineer and analyst. Answer strictly using the verified lineage facts below (do not invent unverified tables or columns).",
    "",
    `Graph: ${graph.name} (${graph.nodes.length} nodes, ${graph.edges.length} edges)`,
  ];
  if (focusTable) lines.push(`Focus table: ${focusTable}`);
  lines.push(`Question: ${question.trim() || "Analyze change impact, upstream dependencies, downstream blast radius, and PII risks."}`);
  if (piiAlerts.length > 0) {
    lines.push("", "PII Propagation Alerts:");
    for (const pa of piiAlerts.slice(0, 8)) {
      lines.push(`- ${pa.source_tables.join(", ")} -> ${pa.target_table} (${pa.inherited_level})`);
    }
  }
  if (impactBriefMarkdown.trim()) {
    lines.push("", "Impact Brief:", impactBriefMarkdown.trim());
  } else {
    lines.push("", "Mermaid Topology:", "```mermaid", exportLineageMermaid(graph), "```");
  }
  return lines.join("\n");
}
