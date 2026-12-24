import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";
import {
  toViewerGraph,
  viewerEdgeType,
  viewerNodeType,
  viewerStyleToken,
  viewerTransformType,
} from "../src/v3/lineageViewer.ts";

function node(id, kind, name, extra = {}) {
  return {
    id,
    kind,
    name,
    display_name: null,
    schema: null,
    description: null,
    fields: [],
    evidence_refs: [],
    ...extra,
  };
}

function field(id, name, extra = {}) {
  return { id, name, data_type: null, description: null, origin: "parsed", ...extra };
}

function edge(id, extra = {}) {
  return {
    id,
    source_node_id: "t:ods_orders",
    target_node_id: "t:dwd_orders",
    source_field_id: null,
    target_field_id: null,
    relation_type: "write",
    transform_type: null,
    expression: null,
    evidence_type: "parser_ast",
    evidence_refs: [],
    source_expression: null,
    parser_name: "sqlparser",
    parser_version: "0.59",
    ai_model: null,
    analysis_run_id: "run-1",
    verification_status: "parsed",
    inference_reason: null,
    confidence_level: "high",
    created_at: "2026-12-20T00:00:00Z",
    reviewed_by: null,
    reviewed_at: null,
    review_note: null,
    ...extra,
  };
}

function graph(edges, nodes) {
  return {
    schema_version: "1.0",
    id: "",
    name: "etl.sql",
    created_at: "2026-12-20T00:00:00Z",
    updated_at: "2026-12-20T00:00:00Z",
    analysis_run_id: "run-1",
    files: [{ file_id: "f1", name: "etl.sql", sha256: "abc", chars: 120, kind: "sql", parser: "sqlparser-0.59" }],
    nodes: nodes ?? defaultNodes(),
    edges,
    issues: [],
    quality: {
      files_total: 1,
      files_parsed: 1,
      files_unparsed: 0,
      edges_parsed: 1,
      edges_inferred: 0,
      edges_review_required: 0,
      edges_rejected: 0,
      issues_count: 0,
      conflicts: 0,
      ambiguities: 0,
      coverage_note: "1 file parsed",
    },
    status: "draft",
    kb_ref: null,
  };
}

function defaultNodes() {
  return [
    node("t:ods_orders", "table", "ods_orders", {
      schema: "ods",
      fields: [
        field("id", "id", { data_type: "bigint", description: "主键" }),
        field("amount", "amount", { data_type: "decimal" }),
      ],
    }),
    node("t:dwd_orders", "view", "dwd_orders", { fields: [field("amount", "amount")] }),
  ];
}

test("node kinds map onto viewer node types and keep the original kind in metadata", () => {
  const nodes = [
    node("a", "table", "a"),
    node("b", "view", "b"),
    node("c", "dataset", "c"),
    node("d", "job", "d"),
    node("e", "custom", "e"),
    node("f", "file", "f"),
    node("g", "report", "g"),
  ];
  const result = toViewerGraph(graph([], nodes));
  assert.deepEqual(
    result.nodes.map((item) => item.type),
    ["table", "view", "dataset", "job", "custom", "custom", "custom"],
  );
  assert.deepEqual(
    result.nodes.map((item) => item.metadata.kind),
    ["table", "view", "dataset", "job", "custom", "file", "report"],
  );
  assert.equal(result.nodes[0].label, "a");
  assert.equal(viewerNodeType("file"), "custom");
  assert.equal(viewerNodeType("report"), "custom");
  assert.equal(viewerNodeType("table"), "table");
  assert.equal(viewerNodeType("unknown_kind"), "custom");
});

test("node fields and subtitles carry over from the internal model", () => {
  const result = toViewerGraph(graph([]));
  const source = result.nodes[0];
  assert.equal(source.id, "t:ods_orders");
  assert.equal(source.label, "ods_orders");
  assert.equal(source.subtitle, "ods");
  assert.deepEqual(source.fields, [
    { id: "id", label: "id", dataType: "bigint", description: "主键" },
    { id: "amount", label: "amount", dataType: "decimal", description: undefined },
  ]);
  assert.equal(result.nodes[1].subtitle, undefined);
  assert.deepEqual(result.nodes[1].fields, [
    { id: "amount", label: "amount", dataType: undefined, description: undefined },
  ]);
  assert.equal(result.schemaVersion, "1.0");
});

test("paired field references are kept when both sides resolve to real fields", () => {
  const result = toViewerGraph(
    graph([
      edge("e1", {
        source_field_id: "amount",
        target_field_id: "amount",
        transform_type: "transform",
        expression: "SUM(amount)",
      }),
    ]),
  );
  assert.equal(result.edges.length, 1);
  const mapped = result.edges[0];
  assert.equal(mapped.id, "e1");
  assert.equal(mapped.source, "t:ods_orders");
  assert.equal(mapped.target, "t:dwd_orders");
  assert.equal(mapped.sourceField, "amount");
  assert.equal(mapped.targetField, "amount");
  assert.equal(mapped.transformType, "transform");
  assert.equal(mapped.expression, "SUM(amount)");
  assert.equal(mapped.label, undefined);
});

test("missing field references degrade the edge to a table level edge", () => {
  const result = toViewerGraph(
    graph([
      edge("e1", { source_field_id: "ghost", target_field_id: "amount" }),
      edge("e2", { source_field_id: "amount", target_field_id: "ghost" }),
      edge("e3", { source_field_id: "amount", target_field_id: null }),
      edge("e4", { source_field_id: null, target_field_id: "amount" }),
      edge("e5", { source_node_id: "t:missing", target_node_id: "t:dwd_orders" }),
    ]),
  );
  assert.equal(result.edges.length, 5);
  for (const mapped of result.edges) {
    assert.equal(mapped.sourceField, undefined);
    assert.equal(mapped.targetField, undefined);
  }
});

test("rejected and superseded edges never reach the viewer", () => {
  const result = toViewerGraph(
    graph([
      edge("keep", { verification_status: "parsed" }),
      edge("drop-rejected", { verification_status: "rejected" }),
      edge("drop-superseded", { verification_status: "superseded" }),
      edge("keep-inferred", { verification_status: "inferred" }),
      edge("keep-review", { verification_status: "review_required" }),
      edge("keep-accepted", { verification_status: "accepted" }),
    ]),
  );
  assert.deepEqual(
    result.edges.map((item) => item.id),
    ["keep", "keep-inferred", "keep-review", "keep-accepted"],
  );
});

test("verification status maps to a lowercase style token and metadata", () => {
  assert.equal(viewerStyleToken("parsed"), "parsed");
  assert.equal(viewerStyleToken("inferred"), "inferred");
  assert.equal(viewerStyleToken("review_required"), "review");
  assert.equal(viewerStyleToken("accepted"), "accepted");
  assert.equal(viewerStyleToken("rejected"), "rejected");
  assert.equal(viewerStyleToken("superseded"), "superseded");
  assert.equal(viewerStyleToken("mystery"), "unknown");
  const result = toViewerGraph(
    graph([
      edge("e1", { verification_status: "parsed", evidence_type: "parser_ast" }),
      edge("e2", { verification_status: "inferred", evidence_type: "ai_inference" }),
      edge("e3", { verification_status: "review_required", evidence_type: "explicit_mapping" }),
      edge("e4", { verification_status: "accepted", evidence_type: "human_verified" }),
    ]),
  );
  assert.deepEqual(
    result.edges.map((item) => item.metadata),
    [
      { status: "parsed", evidenceType: "parser_ast", styleToken: "parsed" },
      { status: "inferred", evidenceType: "ai_inference", styleToken: "inferred" },
      { status: "review_required", evidenceType: "explicit_mapping", styleToken: "review" },
      { status: "accepted", evidenceType: "human_verified", styleToken: "accepted" },
    ],
  );
  for (const item of result.edges) {
    assert.match(item.metadata.styleToken, /^[a-z][a-z0-9-]{0,47}$/);
  }
});

test("relation types and transform types collapse onto viewer vocabulary", () => {
  assert.equal(viewerEdgeType("read"), "dependency");
  assert.equal(viewerEdgeType("write"), "dependency");
  assert.equal(viewerEdgeType("join"), "reference");
  assert.equal(viewerEdgeType("document_reference"), "reference");
  assert.equal(viewerEdgeType("field_mapping"), "lineage");
  assert.equal(viewerEdgeType("aggregate"), "lineage");
  assert.equal(viewerEdgeType("other"), "lineage");
  assert.equal(viewerEdgeType("mystery"), "lineage");
  assert.equal(viewerTransformType(null), "unknown");
  assert.equal(viewerTransformType("unknown"), "unknown");
  assert.equal(viewerTransformType("passthrough"), "passthrough");
  assert.equal(viewerTransformType("rename"), "rename");
  assert.equal(viewerTransformType("transform"), "transform");
  assert.equal(viewerTransformType("aggregate"), "aggregate");
  const result = toViewerGraph(
    graph([
      edge("e1", { relation_type: "read" }),
      edge("e2", { relation_type: "join" }),
      edge("e3", { relation_type: "aggregate", transform_type: "aggregate", expression: "SUM(amount)" }),
    ]),
  );
  assert.deepEqual(
    result.edges.map((item) => item.type),
    ["dependency", "reference", "lineage"],
  );
  assert.deepEqual(
    result.edges.map((item) => item.transformType),
    ["unknown", "unknown", "aggregate"],
  );
  assert.equal(result.edges[2].label, "SUM(amount)");
  assert.equal(result.edges[0].label, undefined);
  assert.equal(result.edges[1].label, undefined);
});

test("aggregate edges without an expression keep an undefined label", () => {
  const result = toViewerGraph(graph([edge("e1", { transform_type: "aggregate", expression: null })]));
  assert.equal(result.edges[0].label, undefined);
  assert.equal(result.edges[0].transformType, "aggregate");
});

const testWindow = globalThis.window;
if (testWindow) {
  globalThis.customElements = testWindow.customElements;
  globalThis.CSS = testWindow.CSS;
  globalThis.ResizeObserver = testWindow.ResizeObserver;
  globalThis.CustomEvent = testWindow.CustomEvent;
}

const catalog = {
  ready: true,
  message: "",
  db_type: "sqlite",
  tables: [
    {
      name: "orders",
      schema: "main",
      kind: "table",
      comment: "订单",
      prefix: "",
      column_count: 1,
      confirmed_count: 0,
      missing_count: 1,
      issue_count: 0,
    },
  ],
  counts: {
    tables: 1,
    views: 0,
    fields: 1,
    confirmed_fields: 0,
    covered_fields: 0,
    coverage_pct: 0,
    issues: 0,
    drafts_pending: 0,
  },
};

const summary = {
  status: "ready",
  message: "",
  project_root: "E:/work/demo",
  db_type: "sqlite",
  has_snapshot: true,
  total_fields: 1,
  confirmed: 0,
  pending: 1,
  batchable: 0,
  must_decide: 0,
  low_count: 0,
  decision_count: 0,
  concepts_total: 0,
  mappings_total: 1,
  metrics_total: 0,
  issues_total: 0,
  actionable_total: 0,
  concept_groups: 0,
  hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
  coverage: { covered_tables: [], uncovered: [], failures: [] },
  sources: [],
  group_facets: {
    all_groups: 0,
    all_fields: 0,
    conflict_groups: 0,
    conflict_fields: 0,
    prefill_groups: 0,
    prefill_fields: 0,
    suggest_groups: 0,
    suggest_fields: 0,
    none_groups: 0,
    none_fields: 0,
    confirmed_groups: 0,
    confirmed_fields: 0,
    ignored_groups: 0,
    ignored_fields: 0,
  },
};

function renderGraph() {
  return graph([
    edge("e1", {
      source_field_id: "amount",
      target_field_id: "amount",
      relation_type: "aggregate",
      transform_type: "aggregate",
      expression: "SUM(amount)",
      evidence_refs: [
        {
          file_id: "f1",
          file_version: "abc",
          start_line: 1,
          end_line: 1,
          quote: "insert into dwd_orders select sum(amount) from ods_orders",
        },
      ],
    }),
    edge("e2", {
      relation_type: "read",
      evidence_type: "ai_inference",
      ai_model: "gpt-4o-mini",
      verification_status: "inferred",
      inference_reason: "文档提到 dwd_orders 依赖 ods_orders",
      confidence_level: "low",
    }),
  ]);
}

function makeInvoke() {
  const calls = [];
  const payloads = [];
  const invoke = async (command, args) => {
    calls.push(command);
    payloads.push(args);
    if (command === "connection_list") {
      return [
        {
          id: "conn-1",
          name: "demo",
          type_key: "sqlite",
          project_root: "E:/work/demo",
          host: null,
          port: null,
          database: null,
          username: null,
          sqlite_path: "demo.db",
          sql_directory: null,
          ssl: false,
          read_only: true,
          save_password: false,
          has_password: false,
          created_at: "",
          updated_at: "2026-12-11T02:00:00Z",
        },
      ];
    }
    if (command === "ai_config_get") {
      return {
        feature_enabled: true,
        kind: "openai",
        base_url: null,
        model: "gpt-4o-mini",
        has_key: true,
        lineage_enabled: true,
      };
    }
    if (command === "lineage_analyze") {
      return { graph: renderGraph(), ai_used: true, ai_error: null, ai_prompt_version: "lineage-v1" };
    }
    if (command === "lineage_list" || command === "lineage_staleness") return [];
    if (command === "lineage_search") return [];
    if (command === "catalog_overview") return catalog;
    if (command === "catalog_fields") return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    if (command === "table_detail") {
      return { table: catalog.tables[0], columns: [], related: [], downstream_views: [], downstream_sql: [], issues: [] };
    }
    if (command === "registry_summary") return summary;
    if (command === "registry_page") return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    if (command === "app_version") return { version: "0.0.4", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "update_check") {
      return { current: "0.0.4", latest: null, notes: null, published: null, available: false };
    }
    return null;
  };
  invoke.calls = calls;
  invoke.payloads = payloads;
  invoke.count = (command) => calls.filter((item) => item === command).length;
  invoke.last = (command) => {
    const index = calls.lastIndexOf(command);
    return index < 0 ? null : payloads[index];
  };
  return invoke;
}

async function waitFor(check, timeoutMs = 5000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  throw new Error("condition not met in time");
}

function buttonByText(ui, text) {
  return [...ui.host.querySelectorAll("button")].find((item) => (item.textContent || "").trim() === text);
}

function setInput(window, element, value) {
  element.value = value;
  element.dispatchEvent(new window.Event("input", { bubbles: true }));
}

test("the workbench mounts a real lineage-viewer element with status part tokens", { timeout: 40000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据血缘"));
    const nav = [...ui.host.querySelectorAll(".rail-nav .nav-item")].find((item) =>
      (item.textContent || "").includes("数据血缘"),
    );
    nav.click();
    await waitFor(() => ui.host.querySelector(".lineage-page") !== null);

    setInput(ui.window, ui.host.querySelector(".lineage-paste input"), "etl.sql");
    setInput(ui.window, ui.host.querySelector(".lineage-paste textarea"), "select 1;");
    await waitFor(() => !buttonByText(ui, "添加为文件").disabled);
    buttonByText(ui, "添加为文件").click();
    await waitFor(() => ui.text().includes("etl.sql"));
    await waitFor(() => !buttonByText(ui, "开始分析").disabled);
    buttonByText(ui, "开始分析").click();
    await waitFor(() => invoke.count("lineage_analyze") === 1);
    await waitFor(() => ui.host.querySelector(".lineage-unified-toolbar") !== null);
    ui.host.querySelector(".lineage-more-wrap > button").click();
    await waitFor(() => buttonByText(ui, "画布视图") !== undefined);
    buttonByText(ui, "画布视图").click();

    await waitFor(() => ui.host.querySelector("lineage-viewer") !== null);
    const viewer = ui.host.querySelector("lineage-viewer");
    await waitFor(() => (viewer.shadowRoot?.innerHTML ?? "").includes("edge-parsed"));
    const shadow = viewer.shadowRoot.innerHTML;
    assert.ok(shadow.includes('part="edge edge-parsed"'));
    assert.ok(shadow.includes('part="edge edge-inferred"'));
    assert.ok(shadow.includes("data-edge-key"));
    assert.equal(ui.host.querySelector(".lineage-edge-fallback"), null);
    assert.equal(viewer.getAttribute("class"), "lineage-canvas");
    assert.ok(ui.host.querySelector(".lineage-health-pill"));
    assert.ok(ui.text().includes("已解析 1"));

    viewer.dispatchEvent(
      new ui.window.CustomEvent("lineage-edge-click", {
        detail: {
          edgeKey: JSON.stringify(["e2"]),
          edge: { id: "e2", source: "t:ods_orders", target: "t:dwd_orders" },
          source: { nodeId: "t:ods_orders", fieldId: null, label: "ods_orders" },
          target: { nodeId: "t:dwd_orders", fieldId: null, label: "dwd_orders" },
          transformType: null,
          expression: null,
        },
      }),
    );
    await waitFor(() => ui.text().includes("文档提到 dwd_orders 依赖 ods_orders"));
    assert.ok(ui.text().includes("AI 推断"));
    assert.ok(ui.text().includes("人工复核前需要先保存到知识库。"));

    viewer.dispatchEvent(
      new ui.window.CustomEvent("lineage-node-click", {
        detail: { nodeId: "t:ods_orders", node: { id: "t:ods_orders", label: "ods_orders" } },
      }),
    );
    await waitFor(() => ui.text().includes("字段（2）"));
    assert.ok(ui.text().includes("数据表"));
    assert.ok(ui.text().includes("解析得出"));
  } finally {
    await ui.cleanup();
  }
});
