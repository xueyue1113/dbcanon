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
  key: string;
  label: string;
  layer: WarehouseLayerName;
  x: number;
  w: number;
  count: number;
}

export type LineageLayoutMode = "flow" | "swimlane";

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

function sortColumnsByBarycenter(
  cols: Array<LineageGraph["nodes"]>,
  visibleEdges: LineageGraph["edges"],
): void {
  if (cols.length < 2) return;
  const inNeighbors = new Map<string, string[]>();
  const outNeighbors = new Map<string, string[]>();
  for (const edge of visibleEdges) {
    let outL = outNeighbors.get(edge.source_node_id);
    if (!outL) {
      outL = [];
      outNeighbors.set(edge.source_node_id, outL);
    }
    outL.push(edge.target_node_id);
    let inL = inNeighbors.get(edge.target_node_id);
    if (!inL) {
      inL = [];
      inNeighbors.set(edge.target_node_id, inL);
    }
    inL.push(edge.source_node_id);
  }
  const rebuildIndex = (): Map<string, number> => {
    const idx = new Map<string, number>();
    for (const col of cols) {
      col.forEach((n, i) => idx.set(n.id, i));
    }
    return idx;
  };
  const avg = (ids: string[] | undefined, idx: Map<string, number>, fallback: number): number => {
    if (!ids || ids.length === 0) return fallback;
    let sum = 0;
    let count = 0;
    for (const id of ids) {
      const v = idx.get(id);
      if (v !== undefined) {
        sum += v;
        count += 1;
      }
    }
    return count > 0 ? sum / count : fallback;
  };
  for (let pass = 0; pass < 4; pass += 1) {
    let idx = rebuildIndex();
    for (let ci = 1; ci < cols.length; ci += 1) {
      const col = cols[ci];
      col.sort((a, b) => {
        const da = avg(inNeighbors.get(a.id), idx, idx.get(a.id) ?? 0);
        const db = avg(inNeighbors.get(b.id), idx, idx.get(b.id) ?? 0);
        return da !== db ? da - db : a.name.localeCompare(b.name);
      });
    }
    idx = rebuildIndex();
    for (let ci = cols.length - 2; ci >= 0; ci -= 1) {
      const col = cols[ci];
      col.sort((a, b) => {
        const da = avg(outNeighbors.get(a.id), idx, idx.get(a.id) ?? 0);
        const db = avg(outNeighbors.get(b.id), idx, idx.get(b.id) ?? 0);
        return da !== db ? da - db : a.name.localeCompare(b.name);
      });
    }
  }
}

function buildRoutedEdges(
  visibleEdges: LineageGraph["edges"],
  nodePos: Map<string, SwimlaneNode>,
  colIndexMap: Map<string, number>,
  colTopY: number,
  colBottomY: number,
  useLayerReverse: boolean,
): SwimlaneEdge[] {
  const outByNode = new Map<string, LineageGraph["edges"]>();
  const inByNode = new Map<string, LineageGraph["edges"]>();
  for (const edge of visibleEdges) {
    if (!nodePos.has(edge.source_node_id) || !nodePos.has(edge.target_node_id)) continue;
    let outL = outByNode.get(edge.source_node_id);
    if (!outL) {
      outL = [];
      outByNode.set(edge.source_node_id, outL);
    }
    outL.push(edge);
    let inL = inByNode.get(edge.target_node_id);
    if (!inL) {
      inL = [];
      inByNode.set(edge.target_node_id, inL);
    }
    inL.push(edge);
  }
  const outPortY = new Map<string, number>();
  const inPortY = new Map<string, number>();
  for (const [id, list] of outByNode.entries()) {
    const node = nodePos.get(id);
    if (!node) continue;
    list.sort((a, b) => (nodePos.get(a.target_node_id)?.y ?? 0) - (nodePos.get(b.target_node_id)?.y ?? 0));
    const n = list.length;
    list.forEach((edge, i) => {
      const ratio = n === 1 ? 0.5 : 0.24 + (0.52 * i) / (n - 1);
      outPortY.set(edge.id, node.y + node.h * ratio);
    });
  }
  for (const [id, list] of inByNode.entries()) {
    const node = nodePos.get(id);
    if (!node) continue;
    list.sort((a, b) => (nodePos.get(a.source_node_id)?.y ?? 0) - (nodePos.get(b.source_node_id)?.y ?? 0));
    const n = list.length;
    list.forEach((edge, i) => {
      const ratio = n === 1 ? 0.5 : 0.24 + (0.52 * i) / (n - 1);
      inPortY.set(edge.id, node.y + node.h * ratio);
    });
  }
  const edges: SwimlaneEdge[] = [];
  let sameColTrack = 0;
  let skipTrack = 0;
  for (const edge of visibleEdges) {
    const s = nodePos.get(edge.source_node_id);
    const t = nodePos.get(edge.target_node_id);
    if (!s || !t) continue;
    const sci = colIndexMap.get(s.id) ?? 0;
    const tci = colIndexMap.get(t.id) ?? 0;
    const y1 = outPortY.get(edge.id) ?? s.y + s.h / 2;
    const y2 = inPortY.get(edge.id) ?? t.y + t.h / 2;
    let path = "";
    if (sci === tci) {
      const laneOffset = 18 + (sameColTrack % 5) * 9;
      sameColTrack += 1;
      const x1 = s.x + s.w;
      const x2 = t.x + t.w;
      const gx = x1 + laneOffset;
      const r = 8;
      const dir = y2 >= y1 ? 1 : -1;
      path = `M ${x1} ${y1} L ${gx - r} ${y1} Q ${gx} ${y1} ${gx} ${y1 + dir * r} L ${gx} ${y2 - dir * r} Q ${gx} ${y2} ${gx - r} ${y2} L ${x2} ${y2}`;
    } else if (sci < tci && tci - sci === 1) {
      const x1 = s.x + s.w;
      const x2 = t.x;
      const dx = Math.max(32, (x2 - x1) * 0.48);
      path = `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
    } else if (sci < tci) {
      const x1 = s.x + s.w;
      const x2 = t.x;
      const goTop = skipTrack % 2 === 0;
      const railOffset = 14 + Math.floor(skipTrack / 2) * 8;
      skipTrack += 1;
      const railY = goTop ? colTopY - railOffset : colBottomY + railOffset;
      const midX1 = x1 + 20;
      const midX2 = x2 - 20;
      path = `M ${x1} ${y1} L ${midX1} ${y1} Q ${midX1 + 8} ${y1} ${midX1 + 8} ${goTop ? y1 - 8 : y1 + 8} L ${midX1 + 8} ${railY} L ${midX2 - 8} ${railY} L ${midX2 - 8} ${goTop ? y2 - 8 : y2 + 8} Q ${midX2 - 8} ${y2} ${midX2} ${y2} L ${x2} ${y2}`;
    } else {
      const x1 = s.x;
      const x2 = t.x + t.w;
      const dx = Math.max(36, (x1 - x2) * 0.42);
      path = `M ${x1} ${y1} C ${x1 - dx} ${y1}, ${x2 + dx} ${y2}, ${x2} ${y2}`;
    }
    const isReverse = useLayerReverse
      ? layerRank(s.layer) > layerRank(t.layer) && t.layer !== "OTHER" && s.layer !== "OTHER"
      : sci > tci;
    edges.push({
      id: edge.id,
      sourceId: s.id,
      targetId: t.id,
      path,
      status: edge.verification_status,
      relation: edge.relation_type,
      isReverse,
    });
  }
  return edges;
}

function finalizeLayout(
  graph: LineageGraph,
  colSpecs: Array<{ key: string; label: string; layer: WarehouseLayerName; items: LineageGraph["nodes"] }>,
  visibleEdges: LineageGraph["edges"],
  metaMap: Map<string, LineageNodeMeta>,
  focusTable: string,
  useLayerReverse: boolean,
): SwimlaneLayout {
  const upCount = new Map<string, number>();
  const downCount = new Map<string, number>();
  for (const edge of visibleEdges) {
    downCount.set(edge.source_node_id, (downCount.get(edge.source_node_id) ?? 0) + 1);
    upCount.set(edge.target_node_id, (upCount.get(edge.target_node_id) ?? 0) + 1);
  }
  sortColumnsByBarycenter(
    colSpecs.map((c) => c.items),
    visibleEdges,
  );
  const colW = 240;
  const colGap = 76;
  const cardW = 216;
  const cardH = 66;
  const rowGap = 16;
  const headerH = 44;
  const padX = 28;
  const padY = 44;
  let maxRows = 1;
  for (const spec of colSpecs) {
    if (spec.items.length > maxRows) maxRows = spec.items.length;
  }
  const contentH = maxRows * cardH + Math.max(0, maxRows - 1) * rowGap;
  const columns: SwimlaneColumn[] = [];
  const nodes: SwimlaneNode[] = [];
  const nodePos = new Map<string, SwimlaneNode>();
  const colIndexMap = new Map<string, number>();
  colSpecs.forEach((spec, ci) => {
    const cx = padX + ci * (colW + colGap);
    columns.push({ key: spec.key, label: spec.label, layer: spec.layer, x: cx, w: colW, count: spec.items.length });
    const listH = spec.items.length * cardH + Math.max(0, spec.items.length - 1) * rowGap;
    const startY = padY + headerH + Math.max(0, (contentH - listH) / 2);
    spec.items.forEach((node, ri) => {
      const m = metaMap.get(node.name.toLowerCase()) ?? metaMap.get(node.name);
      const layer = inferWarehouseLayer(node.name);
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
        y: startY + ri * (cardH + rowGap),
        w: cardW,
        h: cardH,
      };
      nodes.push(sn);
      nodePos.set(sn.id, sn);
      colIndexMap.set(sn.id, ci);
    });
  });
  const colTopY = padY + headerH;
  const colBottomY = padY + headerH + contentH;
  const edges = buildRoutedEdges(visibleEdges, nodePos, colIndexMap, colTopY, colBottomY, useLayerReverse);
  const width = Math.max(560, padX * 2 + colSpecs.length * colW + Math.max(0, colSpecs.length - 1) * colGap);
  const height = Math.max(300, padY * 2 + headerH + contentH);
  return { width, height, columns, nodes, edges };
}

export function computeLayeredSwimlanes(
  graph: LineageGraph,
  metaMap: Map<string, LineageNodeMeta> = new Map(),
  focusTable = "",
): SwimlaneLayout {
  if (!graph.nodes.length) {
    return { width: 560, height: 300, columns: [], nodes: [], edges: [] };
  }
  const visibleEdges = graph.edges.filter((edge) => !HIDDEN_STATUS.includes(edge.verification_status));
  const buckets = new Map<WarehouseLayerName, LineageGraph["nodes"]>();
  for (const layer of LAYER_ORDER) buckets.set(layer, []);
  for (const node of graph.nodes) {
    buckets.get(inferWarehouseLayer(node.name))?.push(node);
  }
  const colSpecs = LAYER_ORDER
    .map((layer) => ({
      key: layer,
      label: layer,
      layer,
      items: (buckets.get(layer) ?? []).slice().sort((a, b) => a.name.localeCompare(b.name)),
    }))
    .filter((c) => c.items.length > 0);
  return finalizeLayout(graph, colSpecs, visibleEdges, metaMap, focusTable, true);
}

export function computeFlowLayout(
  graph: LineageGraph,
  metaMap: Map<string, LineageNodeMeta> = new Map(),
  focusTable = "",
): SwimlaneLayout {
  if (!graph.nodes.length) {
    return { width: 560, height: 300, columns: [], nodes: [], edges: [] };
  }
  const visibleEdges = graph.edges.filter((edge) => !HIDDEN_STATUS.includes(edge.verification_status));
  const outMap = new Map<string, string[]>();
  const inMap = new Map<string, string[]>();
  const inDegree = new Map<string, number>();
  for (const node of graph.nodes) {
    outMap.set(node.id, []);
    inMap.set(node.id, []);
    inDegree.set(node.id, 0);
  }
  for (const edge of visibleEdges) {
    if (!outMap.has(edge.source_node_id) || !inMap.has(edge.target_node_id)) continue;
    outMap.get(edge.source_node_id)?.push(edge.target_node_id);
    inMap.get(edge.target_node_id)?.push(edge.source_node_id);
    inDegree.set(edge.target_node_id, (inDegree.get(edge.target_node_id) ?? 0) + 1);
  }
  const rank = new Map<string, number>();
  const focusNode = focusTable
    ? graph.nodes.find((n) => n.name.toLowerCase() === focusTable.toLowerCase())
    : undefined;
  if (focusNode) {
    rank.set(focusNode.id, 0);
    const upQueue: Array<{ id: string; d: number }> = [{ id: focusNode.id, d: 0 }];
    while (upQueue.length > 0) {
      const cur = upQueue.shift();
      if (!cur) continue;
      for (const prev of inMap.get(cur.id) ?? []) {
        const nextD = cur.d - 1;
        if (!rank.has(prev) || (rank.get(prev) ?? 0) > nextD) {
          if (Math.abs(nextD) <= 6) {
            rank.set(prev, nextD);
            upQueue.push({ id: prev, d: nextD });
          }
        }
      }
    }
    const downQueue: Array<{ id: string; d: number }> = [{ id: focusNode.id, d: 0 }];
    while (downQueue.length > 0) {
      const cur = downQueue.shift();
      if (!cur) continue;
      for (const nxt of outMap.get(cur.id) ?? []) {
        const nextD = cur.d + 1;
        if (!rank.has(nxt) || (rank.get(nxt) ?? 0) < nextD) {
          if (Math.abs(nextD) <= 6) {
            rank.set(nxt, nextD);
            downQueue.push({ id: nxt, d: nextD });
          }
        }
      }
    }
    for (const node of graph.nodes) {
      if (!rank.has(node.id)) rank.set(node.id, 0);
    }
  } else {
    const queue: string[] = [];
    for (const [id, deg] of inDegree.entries()) {
      if (deg === 0) {
        rank.set(id, 0);
        queue.push(id);
      }
    }
    const seen = new Set<string>(queue);
    while (queue.length > 0) {
      const cur = queue.shift();
      if (!cur) continue;
      const curR = rank.get(cur) ?? 0;
      for (const nxt of outMap.get(cur) ?? []) {
        const nextR = curR + 1;
        if (nextR > (rank.get(nxt) ?? 0) && nextR <= 10) {
          rank.set(nxt, nextR);
        }
        const rem = (inDegree.get(nxt) ?? 1) - 1;
        inDegree.set(nxt, rem);
        if (rem <= 0 && !seen.has(nxt)) {
          seen.add(nxt);
          queue.push(nxt);
        }
      }
    }
    for (const node of graph.nodes) {
      if (!rank.has(node.id)) rank.set(node.id, 0);
    }
  }
  const vals = Array.from(new Set(rank.values())).sort((a, b) => a - b);
  const colSpecs = vals.map((val, idx) => {
    const items = graph.nodes
      .filter((n) => rank.get(n.id) === val)
      .sort((a, b) => a.name.localeCompare(b.name));
    let label = `L${idx + 1}`;
    if (focusNode) {
      if (val === 0) label = "FOCUS";
      else if (val < 0) label = `UP ${Math.abs(val)}`;
      else label = `DOWN ${val}`;
    } else if (idx === 0) {
      label = "SOURCE";
    } else if (idx === vals.length - 1) {
      label = "TARGET";
    } else {
      label = `STAGE ${idx}`;
    }
    return {
      key: `rank_${val}`,
      label,
      layer: "OTHER" as WarehouseLayerName,
      items,
    };
  });
  return finalizeLayout(graph, colSpecs, visibleEdges, metaMap, focusTable, false);
}

export function computeLineageLayout(
  graph: LineageGraph,
  mode: LineageLayoutMode,
  metaMap: Map<string, LineageNodeMeta> = new Map(),
  focusTable = "",
): SwimlaneLayout {
  if (mode === "flow") {
    return computeFlowLayout(graph, metaMap, focusTable);
  }
  return computeLayeredSwimlanes(graph, metaMap, focusTable);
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
  mode: LineageLayoutMode = "flow",
): string {
  const layout = computeLineageLayout(graph, mode, metaMap, focusTable);
  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${layout.width} ${layout.height}" width="${layout.width}" height="${layout.height}" font-family="Segoe UI, system-ui, sans-serif">`,
    `<rect width="${layout.width}" height="${layout.height}" fill="#f8fafc"/>`,
  ];
  for (const col of layout.columns) {
    parts.push(`<rect x="${col.x}" y="36" width="${col.w}" height="${layout.height - 56}" rx="10" fill="#ffffff" stroke="#e2e8f0"/>`);
    parts.push(`<text x="${col.x + 12}" y="58" font-size="12" font-weight="700" fill="#0f172a">${escapeXml(col.label)} (${col.count})</text>`);
  }
  for (const edge of layout.edges) {
    const stroke = edge.isReverse ? "#dc2626" : edge.status === "inferred" ? "#94a3b8" : "#64748b";
    const dash = edge.status === "inferred" ? ' stroke-dasharray="5 4"' : "";
    parts.push(`<path d="${edge.path}" fill="none" stroke="${stroke}" stroke-width="1.6"${dash} opacity="0.8"/>`);
  }
  for (const node of layout.nodes) {
    const stroke = node.isFocus ? "#2563eb" : node.hasPii ? "#dc2626" : "#cbd5e1";
    const fill = node.isFocus ? "#eff6ff" : "#ffffff";
    const clipW = (s: string, max: number) => { let w = 0; let o = ""; for (const ch of s) { const cw = (ch.codePointAt(0) ?? 0) > 0x2e7f ? 2 : 1; if (w + cw > max) return o + "…"; o += ch; w += cw; } return s; };
    const shortName = clipW(node.name, 24);
    const sub = `${node.fieldCount} cols · ↑${node.upstreamCount} ↓${node.downstreamCount}${node.riskTier ? " · " + node.riskTier : ""}${node.hasPii ? " · PII" : ""}`;
    parts.push(`<rect x="${node.x}" y="${node.y}" width="${node.w}" height="${node.h}" rx="8" fill="${fill}" stroke="${stroke}" stroke-width="${node.isFocus ? 2 : 1.2}"/>`);
    parts.push(`<text x="${node.x + 10}" y="${node.y + 26}" font-size="12" font-weight="600" fill="#0f172a">${escapeXml(shortName)}</text>`);
    parts.push(`<text x="${node.x + 10}" y="${node.y + 46}" font-size="10.5" fill="#64748b">${escapeXml(clipW(sub, 30))}</text>`);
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
