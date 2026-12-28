import { computed, ref, watch, type ComputedRef, type Ref } from "vue";
import type { LineageEdge, LineageGraph, LineageIssue, LineageNode } from "../api";

export interface CatalogMatchStatus {
  matched: boolean;
  canonicalTable?: string;
  schema?: string;
}

export interface ColumnFormulaStep {
  depth: number;
  sourceTable: string;
  sourceColumn: string;
  targetTable: string;
  targetColumn: string;
  transform: string;
  fileName: string;
  line?: number;
}

export interface LineageTableRow {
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

export interface LineageBranchItem {
  key: string;
  label: string;
  edgeCount: number;
  nodeCount: number;
  problemCount: number;
}

export interface CsvMappingConfig {
  mode: "auto" | "sql-batch" | "header-only";
  headers: string[];
  nameCol: number;
  sqlCol: number;
  rowCount: number;
  sqlCount: number;
  expanded: boolean;
}

export type LineageIssueFilter = "all" | "problems" | "review" | "verified" | "unmatched";

export interface CatalogTableLike {
  name: string;
  schema?: string | null;
}

export const TABLE_PAGE_SIZE = 50;
export const GRAPH_NODE_CAP = 48;

export const LAYER_ORDER: Record<string, number> = {
  ODS: 0,
  DWD: 1,
  DIM: 2,
  DWS: 3,
  ADS: 4,
  OTHER: 5,
};

export function inferTableLayer(name: string): string {
  const low = name.toLowerCase();
  if (low.startsWith("ods_") || low.includes(".ods_")) return "ODS";
  if (low.startsWith("dwd_") || low.includes(".dwd_")) return "DWD";
  if (low.startsWith("dim_") || low.includes(".dim_")) return "DIM";
  if (low.startsWith("dws_") || low.includes(".dws_")) return "DWS";
  if (low.startsWith("ads_") || low.includes(".ads_") || low.startsWith("dm_") || low.startsWith("rpt_")) return "ADS";
  return "OTHER";
}

export function isReverseFlow(srcLayer: string, dstLayer: string): boolean {
  const a = LAYER_ORDER[srcLayer] ?? 5;
  const b = LAYER_ORDER[dstLayer] ?? 5;
  return a < 5 && b < 5 && a > b;
}

export function collapseScriptNodes(
  raw: LineageGraph | null,
  hideScriptNodes: boolean,
): { graph: LineageGraph | null; scriptByEdge: Map<string, string> } {
  const scriptByEdge = new Map<string, string>();
  if (!raw) return { graph: null, scriptByEdge };
  const hasScripts = raw.nodes.some((node) => node.kind === "file" || node.kind === "job");
  if (!hideScriptNodes || !hasScripts) {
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
}

export function buildCatalogMatchIndex(tables: CatalogTableLike[]): Map<string, CatalogMatchStatus> {
  const index = new Map<string, CatalogMatchStatus>();
  for (const table of tables) {
    const cleanName = table.name.trim();
    if (!cleanName) continue;
    const cleanSchema = (table.schema ?? "").trim();
    const status: CatalogMatchStatus = {
      matched: true,
      canonicalTable: cleanName,
      schema: cleanSchema || undefined,
    };
    const lowName = cleanName.toLowerCase();
    if (cleanSchema) {
      index.set(`${cleanSchema.toLowerCase()}.${lowName}`, status);
    }
    if (!index.has(lowName)) {
      index.set(lowName, status);
    }
    if (cleanName.includes(".")) {
      const tail = cleanName.split(".").pop()?.trim().toLowerCase() ?? "";
      if (tail && !index.has(tail)) {
        index.set(tail, status);
      }
    }
  }
  return index;
}

export function resolveCatalogMatch(
  index: Map<string, CatalogMatchStatus>,
  nodeName: string,
  nodeSchema?: string | null,
): CatalogMatchStatus {
  const cleanName = nodeName.trim();
  if (!cleanName || index.size === 0) return { matched: false };
  const cleanSchema = (nodeSchema ?? "").trim().toLowerCase();
  const lowName = cleanName.toLowerCase();
  if (cleanSchema) {
    const qualified = index.get(`${cleanSchema}.${lowName}`);
    if (qualified) return qualified;
  }
  const direct = index.get(lowName);
  if (direct) return direct;
  if (lowName.includes(".")) {
    const tail = lowName.split(".").pop()?.trim() ?? "";
    if (tail) {
      const byTail = index.get(tail);
      if (byTail) return byTail;
    }
  }
  return { matched: false };
}

export function buildNodeCatalogMatchMap(
  nodes: LineageNode[],
  tables: CatalogTableLike[],
): Map<string, CatalogMatchStatus> {
  const result = new Map<string, CatalogMatchStatus>();
  if (!tables.length) return result;
  const index = buildCatalogMatchIndex(tables);
  for (const node of nodes) {
    if (node.kind === "file" || node.kind === "job") continue;
    result.set(node.id, resolveCatalogMatch(index, node.name, node.schema));
  }
  return result;
}

export function extractFullTableLineage(
  g: LineageGraph,
  centerId: string,
  maxHops: number | null = null,
): { graph: LineageGraph; upstreamCount: number; downstreamCount: number; hopLimit: number | null } {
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
    const queue: Array<{ id: string; depth: number }> = [{ id: centerId, depth: 0 }];
    while (queue.length) {
      const { id: cur, depth } = queue.shift()!;
      if (maxHops !== null && depth >= maxHops) continue;
      for (const e of adj.get(cur) ?? []) {
        keepEdges.add(e.id);
        const nxt = pickNext(e);
        if (!seen.has(nxt)) {
          seen.add(nxt);
          bucket.add(nxt);
          queue.push({ id: nxt, depth: depth + 1 });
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
    hopLimit: maxHops,
  };
}

export function traceColumnFormulaChain(
  graph: LineageGraph | null,
  nodeId: string,
  fieldId: string,
  direction: "upstream" | "downstream",
  maxDepth = 10,
): ColumnFormulaStep[] {
  if (!graph || !nodeId || !fieldId || maxDepth <= 0) return [];
  const nodeById = new Map(graph.nodes.map((node) => [node.id, node]));
  const fileById = new Map(graph.files.map((file) => [file.file_id, file.name]));
  const adj = new Map<string, LineageEdge[]>();
  for (const edge of graph.edges) {
    if (!edge.source_field_id || !edge.target_field_id) continue;
    const key =
      direction === "upstream"
        ? `${edge.target_node_id}::${edge.target_field_id}`
        : `${edge.source_node_id}::${edge.source_field_id}`;
    const list = adj.get(key) ?? [];
    list.push(edge);
    adj.set(key, list);
  }
  const fieldNameOf = (id: string, colId: string): string => {
    const node = nodeById.get(id);
    return node?.fields.find((field) => field.id === colId)?.name ?? colId;
  };
  const steps: ColumnFormulaStep[] = [];
  const startKey = `${nodeId}::${fieldId}`;
  const visitedNodes = new Set<string>([startKey]);
  const visitedEdges = new Set<string>();
  const queue: { key: string; depth: number }[] = [{ key: startKey, depth: 0 }];
  while (queue.length > 0) {
    const current = queue.shift()!;
    if (current.depth >= maxDepth) continue;
    const candidates = adj.get(current.key) ?? [];
    for (const edge of candidates) {
      if (visitedEdges.has(edge.id)) continue;
      visitedEdges.add(edge.id);
      const srcColId = edge.source_field_id!;
      const dstColId = edge.target_field_id!;
      const nextKey =
        direction === "upstream"
          ? `${edge.source_node_id}::${srcColId}`
          : `${edge.target_node_id}::${dstColId}`;
      if (visitedNodes.has(nextKey)) continue;
      visitedNodes.add(nextKey);
      const ref = edge.evidence_refs[0];
      const fileName = ref?.file_id ? (fileById.get(ref.file_id) ?? ref.file_id) : (edge.parser_name ?? "");
      const transform = (edge.expression || edge.source_expression || edge.transform_type || edge.relation_type || "").trim();
      steps.push({
        depth: current.depth + 1,
        sourceTable: nodeById.get(edge.source_node_id)?.name ?? edge.source_node_id,
        sourceColumn: fieldNameOf(edge.source_node_id, srcColId),
        targetTable: nodeById.get(edge.target_node_id)?.name ?? edge.target_node_id,
        targetColumn: fieldNameOf(edge.target_node_id, dstColId),
        transform,
        fileName,
        line: ref?.start_line,
      });
      queue.push({ key: nextKey, depth: current.depth + 1 });
    }
  }
  return steps;
}

export function buildBranchCatalog(
  g: LineageGraph | null,
  nodeMap: Map<string, LineageNode>,
  edgeProblems: Map<string, string[]>,
): { edgeToBranch: Map<string, string>; branches: LineageBranchItem[] } {
  const edgeToBranch = new Map<string, string>();
  const branches: LineageBranchItem[] = [];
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
    const compNodes = [...comp].map((id) => nodeMap.get(id)).filter(Boolean);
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
    if (edgeProblems.has(edge.id)) {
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
}

export function isCsvLikeFile(name: string): boolean {
  const low = name.toLowerCase();
  return low.endsWith(".csv") || low.endsWith(".tsv");
}

export function parseCsvClient(content: string): string[][] {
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

export function looksLikeSqlClient(text: string): boolean {
  const up = text.toUpperCase();
  const verb = /\b(SELECT|INSERT|CREATE|MERGE|WITH)\b/.test(up);
  const clause = /\b(FROM|INTO|TABLE|VIEW|JOIN)\b/.test(up);
  return verb && clause;
}

export function inspectCsvFileData(content: string): CsvMappingConfig | null {
  const rows = parseCsvClient(content);
  if (rows.length < 1 || rows[0].length === 0) return null;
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
  return {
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

export function prepareFilePayload(
  file: { id: number; name: string; content: string },
  cfg: CsvMappingConfig | undefined,
): { name: string; content: string } {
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

export interface UseLineageGraphOptions {
  graph: Ref<LineageGraph | null>;
  catalogTables: ComputedRef<CatalogTableLike[]>;
  fileNameById: ComputedRef<Map<string, string>>;
  t: (key: string, ...args: unknown[]) => string;
  onFocusNodeSelected?: (nodeId: string, switchToFlow: boolean) => void;
  onFocusStepBack?: (nodeId: string) => void;
}

export function useLineageGraph(options: UseLineageGraphOptions) {
  const { graph, catalogTables, fileNameById, t } = options;

  const hideScriptNodes = ref(true);
  const issueFilter = ref<LineageIssueFilter>("all");
  const includeInfoIssues = ref(false);
  const graphSearch = ref("");
  const selectedBranchKey = ref("all");
  const focusNodeId = ref("");
  const focusHistory = ref<string[]>([]);
  const hopLimit = ref<number | null>(null);
  const showAllLargeGraph = ref(false);
  const tablePage = ref(1);

  const hasScriptNodes = computed(() =>
    (graph.value?.nodes ?? []).some((node) => node.kind === "file" || node.kind === "job"),
  );

  const collapsedModel = computed(() => collapseScriptNodes(graph.value, hideScriptNodes.value));
  const workingGraph = computed(() => collapsedModel.value.graph);

  const workingNodeMap = computed(() => {
    const map = new Map<string, LineageNode>();
    for (const node of workingGraph.value?.nodes ?? []) {
      map.set(node.id, node);
    }
    return map;
  });

  const hasCatalog = computed(() => catalogTables.value.length > 0);

  const catalogMatchMap = computed(() => {
    const nodes = graph.value?.nodes ?? [];
    return buildNodeCatalogMatchMap(nodes, catalogTables.value);
  });

  const isEdgeUnmatched = (edge: LineageEdge): boolean => {
    if (!hasCatalog.value) return false;
    const src = catalogMatchMap.value.get(edge.source_node_id);
    const dst = catalogMatchMap.value.get(edge.target_node_id);
    return (src !== undefined && !src.matched) || (dst !== undefined && !dst.matched);
  };

  const visibleIssues = computed<LineageIssue[]>(() => {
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
      for (const msg of issueByEdge.get(edge.id) ?? []) reasons.push(msg);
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

  const branchCatalog = computed(() =>
    buildBranchCatalog(workingGraph.value, workingNodeMap.value, edgeProblemMap.value),
  );

  const filterCounts = computed(() => {
    const edgesList = workingGraph.value?.edges ?? [];
    let problems = 0;
    let review = 0;
    let verified = 0;
    let unmatched = 0;
    for (const edge of edgesList) {
      if (edgeProblemMap.value.has(edge.id)) problems += 1;
      if (edge.verification_status === "review_required" || edge.verification_status === "inferred") review += 1;
      if (edge.verification_status === "parsed" || edge.verification_status === "accepted") verified += 1;
      if (isEdgeUnmatched(edge)) unmatched += 1;
    }
    return {
      all: edgesList.length,
      problems: problems + visibleIssues.value.filter((i) => !i.edge_id).length,
      problemEdges: problems,
      review,
      verified,
      unmatched,
    };
  });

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
      if (issueFilter.value === "unmatched" && !isEdgeUnmatched(edge)) continue;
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
      const refFile = edge.evidence_refs[0]?.file_id ? (fileNameById.value.get(edge.evidence_refs[0].file_id) ?? "") : "";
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

  const focusedStats = computed(() => {
    const g = workingGraph.value;
    if (!g || !focusNodeId.value || !g.nodes.some((n) => n.id === focusNodeId.value)) return null;
    const res = extractFullTableLineage(g, focusNodeId.value, hopLimit.value);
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
      if (issueFilter.value === "unmatched") {
        const st = catalogMatchMap.value.get(n.id);
        return hasCatalog.value && st !== undefined && !st.matched;
      }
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
    options.onFocusNodeSelected?.(nodeId, switchToFlow);
  }

  function stepBackFocus(): void {
    if (focusHistory.value.length > 0) {
      const prev = focusHistory.value[focusHistory.value.length - 1];
      focusHistory.value = focusHistory.value.slice(0, -1);
      focusNodeId.value = prev;
      options.onFocusStepBack?.(prev);
    } else {
      focusNodeId.value = "";
      options.onFocusStepBack?.("");
    }
  }

  function clearLocalFocus(): void {
    focusHistory.value = [];
    focusNodeId.value = "";
  }

  function resetForGraph(): void {
    focusNodeId.value = "";
    focusHistory.value = [];
    hopLimit.value = null;
    selectedBranchKey.value = "all";
    showAllLargeGraph.value = false;
    tablePage.value = 1;
  }

  return {
    hideScriptNodes,
    issueFilter,
    includeInfoIssues,
    graphSearch,
    selectedBranchKey,
    focusNodeId,
    focusHistory,
    hopLimit,
    showAllLargeGraph,
    tablePage,
    hasScriptNodes,
    hasCatalog,
    collapsedModel,
    workingGraph,
    workingNodeMap,
    catalogMatchMap,
    visibleIssues,
    edgeProblemMap,
    branchCatalog,
    filterCounts,
    filteredTableRows,
    totalTablePages,
    pagedTableRows,
    focusedStats,
    graphViewportInfo,
    displayGraph,
    focusNodeInGraph,
    stepBackFocus,
    clearLocalFocus,
    resetForGraph,
  };
}
