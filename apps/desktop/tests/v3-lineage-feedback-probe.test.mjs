import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";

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
      comment: "订单主表",
      prefix: "",
      column_count: 3,
      confirmed_count: 1,
      missing_count: 1,
      issue_count: 0,
    },
  ],
  counts: { tables: 1, views: 0, fields: 3, confirmed_fields: 1, covered_fields: 2, coverage_pct: 67, issues: 0, drafts_pending: 0 },
};

const summary = {
  status: "ready",
  message: "",
  project_root: "E:/work/demo",
  db_type: "sqlite",
  has_snapshot: true,
  total_fields: 3,
  confirmed: 1,
  pending: 2,
  batchable: 0,
  must_decide: 0,
  low_count: 0,
  decision_count: 0,
  concepts_total: 0,
  mappings_total: 3,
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

const columns = [
  {
    table: "orders",
    schema: "main",
    table_kind: "table",
    name: "id",
    data_type: "bigint",
    nullable: false,
    primary_key: true,
    unique: true,
    source_comment: "订单主键",
    comment_source: "database",
    concept_id: null,
    concept_name: null,
    status: "confirmed",
    draft_state: "none",
    draft_comment: null,
    confirmed_note: "订单主键",
    meaning: "订单主键",
    missing: false,
  },
  {
    table: "orders",
    schema: "main",
    table_kind: "table",
    name: "user_phone",
    data_type: "varchar",
    nullable: true,
    primary_key: false,
    unique: false,
    source_comment: "手机号",
    comment_source: "database",
    concept_id: null,
    concept_name: null,
    status: "pending",
    draft_state: "none",
    draft_comment: null,
    confirmed_note: null,
    meaning: "",
    missing: false,
  },
  {
    table: "orders",
    schema: "main",
    table_kind: "table",
    name: "updated_at",
    data_type: "datetime",
    nullable: false,
    primary_key: false,
    unique: false,
    source_comment: "更新时间",
    comment_source: "database",
    concept_id: null,
    concept_name: null,
    status: "pending",
    draft_state: "none",
    draft_comment: null,
    confirmed_note: null,
    meaning: "",
    missing: true,
  },
];

const tableDetail = {
  table: catalog.tables[0],
  columns,
  related: [],
  downstream_views: [],
  downstream_sql: [],
  issues: [],
};

function lineageNode(id, kind, name, extra = {}) {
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

function lineageField(id, name, extra = {}) {
  return { id, name, data_type: null, description: null, origin: "parsed", ...extra };
}

function lineageEdge(id, source, target, extra = {}) {
  return {
    id,
    source_node_id: source,
    target_node_id: target,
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
    created_at: "2026-12-23T08:00:00Z",
    reviewed_by: null,
    reviewed_at: null,
    review_note: null,
    ...extra,
  };
}

function buildHubSinkGraph() {
  return {
    schema_version: "1.0",
    id: "g-hub",
    name: "hub_sink.sql",
    created_at: "2026-12-23T08:00:00Z",
    updated_at: "2026-12-23T08:00:00Z",
    analysis_run_id: "run-1",
    files: [{ file_id: "f1", name: "hub_sink.sql", sha256: "sha-hub", chars: 120, kind: "sql", parser: "sqlparser-0.59" }],
    nodes: [
      lineageNode("t:ods_core", "table", "ods_core", {
        schema: "ods",
        fields: [lineageField("id", "id", { data_type: "bigint" })],
      }),
      lineageNode("t:dwd_a", "table", "dwd_a", {
        schema: "dwd",
        fields: [lineageField("id", "id", { data_type: "bigint" })],
      }),
      lineageNode("t:dwd_b", "table", "dwd_b", {
        schema: "dwd",
        fields: [lineageField("id", "id", { data_type: "bigint" })],
      }),
      lineageNode("t:dws_c", "table", "dws_c", {
        schema: "dws",
        fields: [lineageField("id", "id", { data_type: "bigint" })],
      }),
    ],
    edges: [
      lineageEdge("e1", "t:ods_core", "t:dwd_a", {
        expression: "ods_core.id -> dwd_a.id",
        inference_reason: "CORE_TO_A",
      }),
      lineageEdge("e2", "t:ods_core", "t:dwd_b", {
        expression: "ods_core.id -> dwd_b.id",
        inference_reason: "CORE_TO_B",
      }),
      lineageEdge("e3", "t:ods_core", "t:dws_c", {
        expression: "ods_core.id -> dws_c.id",
        inference_reason: "CORE_TO_C",
      }),
    ],
    issues: [],
    quality: {
      files_total: 1,
      files_parsed: 1,
      files_unparsed: 0,
      edges_parsed: 3,
      edges_inferred: 0,
      edges_review_required: 0,
      edges_rejected: 0,
      issues_count: 0,
      conflicts: 0,
      ambiguities: 0,
      coverage_note: "ok",
    },
    status: "saved",
    kb_ref: null,
  };
}

function makeFeedbackPlan() {
  return {
    comment_suggestions: [
      {
        target_table: "dwd_orders",
        target_column: "order_amt",
        suggested_meaning: "订单实付金额（分）",
        source_table: "ods_orders",
        source_column: "pay_amt",
        confidence: "high",
        path: ["ods_orders.pay_amt", "dwd_orders.order_amt"],
      },
    ],
    sensitivity_suggestions: [
      {
        target_table: "dwd_orders",
        target_column: "buyer_phone",
        current_level: "L2",
        suggested_level: "L3",
        propagate_pii: true,
        source_table: "ods_orders",
        source_column: "phone",
        path: ["ods_orders.phone", "dwd_orders.buyer_phone"],
      },
    ],
    table_profiles: [
      {
        table: "ods_core",
        layer: "ODS",
        upstream_count: 0,
        downstream_count: 3,
        dws_ads_downstream_count: 1,
        role: "HUB",
      },
    ],
    summary: "发现 1 条可继承字段语义与 1 条敏感等级升级建议。",
  };
}

function makeProbePlan() {
  return {
    dialect: "sqlite",
    table: "main.orders",
    sample_limit: 200,
    freshness_column: "updated_at",
    pk_columns: ["id"],
    sql: "SELECT COUNT(*) AS sampled_rows, MAX(updated_at) AS latest_freshness FROM main.orders LIMIT 200;",
  };
}

function makeProbeReport() {
  return {
    table: "main.orders",
    sampled_rows: 200,
    freshness_column: "updated_at",
    latest_freshness: "2026-12-23T09:15:00Z",
    pk_duplicate_count: 3,
    columns: [
      {
        column: "id",
        null_count: 0,
        null_rate: 0,
        distinct_count: 197,
        distinct_ratio: 0.985,
        health: "healthy",
      },
      {
        column: "user_phone",
        null_count: 25,
        null_rate: 0.125,
        distinct_count: 170,
        distinct_ratio: 0.85,
        health: "warning",
      },
    ],
    health: "critical",
    warnings: ["检测到主键存在重复记录，请核对上游写入幂等性。"],
  };
}

function makeInvoke(options = {}) {
  const calls = [];
  const payloads = [];
  const graph = options.graph ?? buildHubSinkGraph();
  const feedbackPlan = options.feedbackPlan ?? makeFeedbackPlan();
  const probePlan = options.probePlan ?? makeProbePlan();
  const probeReport = options.probeReport ?? makeProbeReport();
  const invoke = async (command, payload) => {
    calls.push(command);
    payloads.push(payload);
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
          updated_at: "2026-12-23T08:00:00Z",
        },
      ];
    }
    if (command === "connection_catalog") return [];
    if (command === "catalog_overview") return catalog;
    if (command === "catalog_fields") return { total: columns.length, matched: columns.length, offset: 0, limit: 60, rows: columns };
    if (command === "table_detail") return tableDetail;
    if (command === "registry_summary") return summary;
    if (command === "export_inventory") return { ready: false, message: "none", files: [] };
    if (command === "ai_config_get") {
      return {
        feature_enabled: true,
        kind: "openai_compatible",
        base_url: null,
        model: "gpt-4o-mini",
        has_key: true,
        lineage_enabled: true,
      };
    }
    if (command === "lineage_list") {
      return [
        {
          id: graph.id,
          name: graph.name,
          created_at: graph.created_at,
          updated_at: graph.updated_at,
          status: "saved",
          files: graph.files.map((f) => ({ name: f.name, sha256: f.sha256, kind: f.kind })),
          node_count: graph.nodes.length,
          edge_count: graph.edges.length,
          issue_count: graph.issues.length,
          edges_parsed: graph.quality.edges_parsed,
          edges_inferred: graph.quality.edges_inferred,
          edges_review_required: graph.quality.edges_review_required,
          coverage_note: graph.quality.coverage_note,
        },
      ];
    }
    if (command === "lineage_get") return graph;
    if (command === "lineage_staleness") return [];
    if (command === "lineage_ego_graph") return { graph: { ...graph, nodes: [], edges: [] }, focus_table: "", truncated: false };
    if (command === "lineage_feedback_preview") return feedbackPlan;
    if (command === "lineage_feedback_apply") {
      return {
        applied_comments: payload.input.apply_comments ? 1 : 0,
        skipped_comments: 0,
        applied_sensitivity: payload.input.apply_sensitivity ? 1 : 0,
        skipped_sensitivity: 0,
      };
    }
    if (command === "table_quality_probe_plan") return probePlan;
    if (command === "table_quality_probe_run") return probeReport;
    return null;
  };
  invoke.count = (command) => calls.filter((item) => item === command).length;
  invoke.last = (command) => {
    for (let i = calls.length - 1; i >= 0; i -= 1) {
      if (calls[i] === command) return payloads[i];
    }
    return undefined;
  };
  return invoke;
}

async function waitFor(check, timeoutMs = 4000) {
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

async function openLineagePage(ui) {
  await waitFor(() => ui.text().includes("数据血缘"));
  const nav = [...ui.host.querySelectorAll(".rail-nav .nav-item")].find((item) =>
    (item.textContent || "").includes("数据血缘"),
  );
  assert.ok(nav);
  nav.click();
  await waitFor(() => ui.host.querySelector(".lineage-page") !== null);
}

test("lineage feedback modal previews suggestions and applies feedback", { timeout: 30000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await openLineagePage(ui);
    await waitFor(() => ui.host.querySelector(".lineage-more-wrap > button") !== null);
    ui.host.querySelector(".lineage-more-wrap > button").click();
    await waitFor(() => buttonByText(ui, "血缘反哺") !== undefined);
    buttonByText(ui, "血缘反哺").click();
    await waitFor(() => invoke.count("lineage_feedback_preview") === 1);
    await waitFor(() => ui.host.querySelector(".feedback-sheet") !== null);
    const modalText = ui.host.querySelector(".feedback-sheet").textContent.replace(/\s+/g, " ");
    assert.ok(modalText.includes("订单实付金额（分）"));
    assert.ok(modalText.includes("dwd_orders.buyer_phone"));
    assert.ok(modalText.includes("L2 → L3"));
    assert.ok(modalText.includes("个人敏感信息传播"));
    assert.ok(modalText.includes("HUB"));

    await waitFor(() => buttonByText(ui, "确认反哺") !== undefined && !buttonByText(ui, "确认反哺").disabled);
    buttonByText(ui, "确认反哺").click();
    await waitFor(() => invoke.count("lineage_feedback_apply") === 1);
    const applyInput = invoke.last("lineage_feedback_apply").input;
    assert.equal(applyInput.project_root, "E:/work/demo");
    assert.equal(applyInput.apply_comments, true);
    assert.equal(applyInput.apply_sensitivity, true);
    await waitFor(() => ui.host.querySelector(".feedback-sheet") === null);
    await waitFor(() => ui.text().includes("反哺完成"));
  } finally {
    await ui.cleanup();
  }
});

test("lineage graph canvas renders swimlane edge hit targets and hub/sink roles and selects edge on click", { timeout: 30000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await openLineagePage(ui);
    await waitFor(() => invoke.count("lineage_list") >= 1);
    const tabs = [...ui.host.querySelectorAll(".lineage-side-tab")];
    assert.ok(tabs[1]);
    tabs[1].click();
    await waitFor(() => ui.text().includes("hub_sink.sql"));
    buttonByText(ui, "打开").click();
    await waitFor(() => invoke.count("lineage_get") >= 1);
    await waitFor(() => buttonByText(ui, "分层泳道") !== undefined);
    buttonByText(ui, "分层泳道").click();
    await waitFor(() => ui.host.querySelectorAll(".sl-edge-hit").length === 3);
    const metaTexts = [...ui.host.querySelectorAll(".sl-node-meta")].map((el) => el.textContent.replace(/\s+/g, " "));
    assert.ok(metaTexts.some((txt) => txt.includes("枢纽") || txt.includes("HUB")));
    assert.ok(metaTexts.some((txt) => txt.includes("终端") || txt.includes("SINK")));

    const hitPaths = ui.host.querySelectorAll(".sl-edge-hit");
    hitPaths[0].dispatchEvent(new ui.window.MouseEvent("click", { bubbles: true }));
    await waitFor(() => ui.host.querySelector(".sl-edge-selected") !== null);
  } finally {
    await ui.cleanup();
  }
});

test("table page runs read-only quality probe and renders structured report", { timeout: 30000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".clickable-row").length > 0);
    const row = [...ui.host.querySelectorAll(".clickable-row")].find((node) =>
      (node.textContent || "").includes("orders"),
    );
    assert.ok(row);
    row.click();
    await waitFor(() => buttonByText(ui, "结构工具") !== undefined);
    buttonByText(ui, "结构工具").click();
    await waitFor(() => buttonByText(ui, "质量探查") !== undefined);
    buttonByText(ui, "质量探查").click();
    await waitFor(() => invoke.count("table_quality_probe_plan") === 1);
    await waitFor(() => ui.host.querySelector(".probe-sql") !== null);
    assert.ok(ui.host.querySelector(".probe-sql").textContent.includes("SELECT COUNT(*)"));

    const runBtn = buttonByText(ui, "执行只读探查");
    assert.ok(runBtn);
    assert.equal(runBtn.disabled, false);
    runBtn.click();
    await waitFor(() => invoke.count("table_quality_probe_run") === 1);
    const runInput = invoke.last("table_quality_probe_run").input;
    assert.equal(runInput.project_root, "E:/work/demo");
    assert.equal(runInput.connection_id, "conn-1");
    assert.equal(runInput.table, "main.orders");

    await waitFor(() => ui.host.querySelector(".probe-report") !== null);
    const reportEl = ui.host.querySelector(".probe-report");
    const reportText = reportEl.textContent.replace(/\s+/g, " ");
    assert.ok(reportText.includes("高危"));
    assert.ok(reportText.includes("200"));
    assert.ok(reportText.includes("2026-12-23T09:15:00Z"));
    assert.ok(reportText.includes("12.5%"));
    assert.ok(reportText.includes("85.0%"));
    assert.ok(reportText.includes("检测到主键存在重复记录"));
    const dangerItem = reportEl.querySelector(".probe-summary-item.is-danger");
    assert.ok(dangerItem);
    assert.ok(dangerItem.textContent.includes("3"));
  } finally {
    await ui.cleanup();
  }
});
