import assert from "node:assert/strict";
import test from "node:test";
import "./support/ts-loader.mjs";
import {
  buildCatalogMatchIndex,
  buildNodeCatalogMatchMap,
  collapseScriptNodes,
  resolveCatalogMatch,
  traceColumnFormulaChain,
} from "../src/v3/lineage/useLineageGraph.ts";

function makeNode(id, name, fields = [], kind = "table", schema = null) {
  return {
    id,
    kind,
    name,
    display_name: null,
    schema,
    description: null,
    fields: fields.map((f) => ({ id: f, name: f, data_type: "string", description: null, origin: "parsed" })),
    evidence_refs: [],
  };
}

function makeEdge(id, src, dst, extra = {}) {
  return {
    id,
    source_node_id: src,
    target_node_id: dst,
    source_field_id: null,
    target_field_id: null,
    relation_type: "field_mapping",
    transform_type: "transform",
    expression: null,
    evidence_type: "parser_ast",
    evidence_refs: [],
    source_expression: null,
    parser_name: "sqlparser",
    parser_version: "0.59",
    ai_model: null,
    analysis_run_id: "r1",
    verification_status: "parsed",
    inference_reason: null,
    confidence_level: "high",
    created_at: "2026-12-23T00:00:00Z",
    reviewed_by: null,
    reviewed_at: null,
    review_note: null,
    ...extra,
  };
}

function makeGraph(nodes, edges, files = [{ file_id: "f1", name: "etl.sql", sha256: "a", chars: 10, kind: "sql", parser: "sqlparser" }]) {
  return {
    schema_version: "1.0",
    id: "g1",
    name: "test",
    created_at: "2026-12-23T00:00:00Z",
    updated_at: "2026-12-23T00:00:00Z",
    analysis_run_id: "r1",
    files,
    nodes,
    edges,
    issues: [],
    quality: {
      files_total: files.length,
      files_parsed: files.length,
      files_unparsed: 0,
      edges_parsed: edges.length,
      edges_inferred: 0,
      edges_review_required: 0,
      edges_rejected: 0,
      issues_count: 0,
      conflicts: 0,
      ambiguities: 0,
      coverage_note: "",
    },
    status: "saved",
    kb_ref: null,
  };
}

test("catalog match index resolves case-insensitively and handles db.table prefixes", () => {
  const index = buildCatalogMatchIndex([
    { name: "Orders", schema: "Main" },
    { name: "users", schema: "public" },
  ]);
  assert.deepEqual(resolveCatalogMatch(index, "orders"), {
    matched: true,
    canonicalTable: "Orders",
    schema: "Main",
  });
  assert.deepEqual(resolveCatalogMatch(index, "analytics.ORDERS"), {
    matched: true,
    canonicalTable: "Orders",
    schema: "Main",
  });
  assert.deepEqual(resolveCatalogMatch(index, "public.users"), {
    matched: true,
    canonicalTable: "users",
    schema: "public",
  });
  assert.deepEqual(resolveCatalogMatch(index, "ghost_table"), { matched: false });

  const map = buildNodeCatalogMatchMap(
    [
      makeNode("n1", "ods.orders"),
      makeNode("n2", "ghost_temp"),
      makeNode("f1", "job.sql", [], "file"),
    ],
    [{ name: "Orders", schema: "Main" }],
  );
  assert.equal(map.get("n1")?.matched, true);
  assert.equal(map.get("n1")?.canonicalTable, "Orders");
  assert.equal(map.get("n2")?.matched, false);
  assert.equal(map.has("f1"), false);
});

test("traceColumnFormulaChain performs bounded cycle-safe BFS upstream and downstream", () => {
  const nodes = [];
  const edges = [];
  for (let i = 0; i <= 12; i += 1) {
    nodes.push(makeNode(`t${i}`, `tbl_${i}`, ["col"]));
  }
  for (let i = 0; i < 12; i += 1) {
    edges.push(
      makeEdge(`e${i}`, `t${i}`, `t${i + 1}`, {
        source_field_id: "col",
        target_field_id: "col",
        expression: `fn_${i}(col)`,
        evidence_refs: [{ file_id: "f1", file_version: "a", start_line: i + 10, end_line: i + 10, quote: "q" }],
      }),
    );
  }
  edges.push(
    makeEdge("e_cycle", "t2", "t0", {
      source_field_id: "col",
      target_field_id: "col",
      expression: "cycle_fn(col)",
    }),
  );
  const g = makeGraph(nodes, edges);

  const down = traceColumnFormulaChain(g, "t0", "col", "downstream", 10);
  assert.equal(down.length, 10);
  assert.equal(down[0].depth, 1);
  assert.equal(down[0].sourceTable, "tbl_0");
  assert.equal(down[0].targetTable, "tbl_1");
  assert.equal(down[0].transform, "fn_0(col)");
  assert.equal(down[0].fileName, "etl.sql");
  assert.equal(down[0].line, 10);
  assert.equal(down[9].depth, 10);

  const up = traceColumnFormulaChain(g, "t2", "col", "upstream", 10);
  assert.ok(up.length >= 2);
  assert.equal(up[0].sourceTable, "tbl_1");
  assert.equal(up[0].targetTable, "tbl_2");
  assert.ok(up.every((step) => step.depth <= 10));
});

test("collapseScriptNodes merges table -> file -> table chains", () => {
  const g = makeGraph(
    [
      makeNode("a", "ods_orders"),
      makeNode("j", "load.sql", [], "file"),
      makeNode("b", "dwd_orders"),
    ],
    [makeEdge("e1", "a", "j"), makeEdge("e2", "j", "b")],
  );
  const res = collapseScriptNodes(g, true);
  assert.equal(res.graph?.nodes.length, 2);
  assert.equal(res.graph?.edges.length, 1);
  assert.equal(res.graph?.edges[0].source_node_id, "a");
  assert.equal(res.graph?.edges[0].target_node_id, "b");
  assert.equal(res.scriptByEdge.get("e1__e2"), "load.sql");
});
