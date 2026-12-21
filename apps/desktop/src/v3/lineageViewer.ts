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
