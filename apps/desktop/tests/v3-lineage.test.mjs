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
      comment: "订单",
      prefix: "",
      column_count: 1,
      confirmed_count: 0,
      missing_count: 1,
      issue_count: 0,
    },
  ],
  counts: { tables: 1, views: 0, fields: 1, confirmed_fields: 0, covered_fields: 0, coverage_pct: 0, issues: 0, drafts_pending: 0 },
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
    status: "pending",
    draft_state: "none",
    draft_comment: null,
    confirmed_note: null,
    meaning: "",
    missing: false,
  },
];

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

function lineageEdge(id, extra = {}) {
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
    created_at: "2026-12-20T08:00:00Z",
    reviewed_by: null,
    reviewed_at: null,
    review_note: null,
    ...extra,
  };
}

function lineageGraph(extra = {}) {
  return {
    schema_version: "1.0",
    id: "",
    name: "etl.sql",
    created_at: "2026-12-20T08:00:00Z",
    updated_at: "2026-12-20T08:00:00Z",
    analysis_run_id: "run-1",
    files: [{ file_id: "f1", name: "etl.sql", sha256: "sha-1", chars: 96, kind: "sql", parser: "sqlparser-0.59" }],
    nodes: [
      lineageNode("t:ods_orders", "table", "ods_orders", {
        schema: "ods",
        description: "订单源表",
        fields: [
          lineageField("id", "id", { data_type: "bigint", description: "主键" }),
          lineageField("amount", "amount", { data_type: "decimal" }),
        ],
      }),
      lineageNode("t:dwd_orders", "view", "dwd_orders", {
        fields: [lineageField("amount", "amount", { data_type: "decimal" })],
      }),
    ],
    edges: [
      lineageEdge("e1", {
        source_field_id: "amount",
        target_field_id: "amount",
        relation_type: "aggregate",
        transform_type: "aggregate",
        expression: "SUM(amount)",
        source_expression: "sum(amount)",
        evidence_refs: [
          {
            file_id: "f1",
            file_version: "sha-1",
            start_line: 2,
            end_line: 4,
            quote: "insert into dwd_orders select sum(amount) from ods_orders",
          },
        ],
      }),
      lineageEdge("e2", {
        relation_type: "read",
        evidence_type: "ai_inference",
        ai_model: "gpt-4o-mini",
        verification_status: "inferred",
        inference_reason: "文档提到 dwd_orders 依赖 ods_orders",
        confidence_level: "low",
        evidence_refs: [
          {
            file_id: "f1",
            file_version: "sha-1",
            start_line: 6,
            end_line: 6,
            quote: "dwd_orders 每日从 ods_orders 汇总",
          },
        ],
      }),
    ],
    issues: [
      {
        id: "i1",
        severity: "warning",
        code: "unparsed_statement",
        message: "第 2 条语句无法静态解析",
        file_id: "f1",
        line: 3,
        edge_id: null,
      },
    ],
    quality: {
      files_total: 1,
      files_parsed: 1,
      files_unparsed: 0,
      edges_parsed: 1,
      edges_inferred: 1,
      edges_review_required: 0,
      edges_rejected: 0,
      issues_count: 1,
      conflicts: 0,
      ambiguities: 0,
      coverage_note: "1 个 SQL 文件解析成功；1 条关系来自解析器，1 条来自 AI 推断。",
    },
    status: "draft",
    kb_ref: null,
    ...extra,
  };
}

function indexEntry(graph) {
  return {
    id: graph.id,
    name: graph.name,
    created_at: graph.created_at,
    updated_at: graph.updated_at,
    status: "saved",
    files: graph.files.map((file) => ({ name: file.name, sha256: file.sha256, kind: file.kind })),
    node_count: graph.nodes.length,
    edge_count: graph.edges.length,
    issue_count: graph.issues.length,
    edges_parsed: graph.quality.edges_parsed,
    edges_inferred: graph.quality.edges_inferred,
    edges_review_required: graph.quality.edges_review_required,
    coverage_note: graph.quality.coverage_note,
  };
}

function makeInvoke(options) {
  let config = {
    feature_enabled: true,
    kind: options.kind ?? "disabled",
    base_url: null,
    model: options.model ?? null,
    has_key: options.has_key === true,
    lineage_enabled: options.lineage_enabled === true,
  };
  const calls = [];
  const payloads = [];
  const stored = new Map();
  for (const seeded of options.seeded ?? []) stored.set(seeded.id, seeded);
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
    if (command === "ai_config_get") return { ...config };
    if (command === "ai_models" || command === "ai_models_draft") {
      return { models: options.models ?? [], provider: config.kind };
    }
    if (command === "ai_probe_draft") {
      return {
        ok: true,
        provider: args.input.kind,
        model: args.input.model ?? "gpt-4o-mini",
        latency_ms: 42,
        reply: "可用",
      };
    }
    if (command === "ai_config_save") {
      config = {
        ...config,
        kind: args.input.kind,
        base_url: args.input.base_url,
        model: args.input.model,
        has_key: Boolean(args.input.api_key) || config.has_key,
        lineage_enabled: args.input.lineage_enabled === true,
      };
      return { ...config };
    }
    if (command === "lineage_analyze") {
      return {
        graph: lineageGraph(),
        ai_used: true,
        ai_error: null,
        ai_prompt_version: "lineage-v1",
      };
    }
    if (command === "lineage_save") {
      const graph = { ...args.input.graph };
      if (!graph.id) graph.id = "g1";
      graph.name = args.input.name || graph.name;
      graph.status = "saved";
      stored.set(graph.id, graph);
      return indexEntry(graph);
    }
    if (command === "lineage_list") {
      return [...stored.values()].map(indexEntry);
    }
    if (command === "lineage_search") {
      const query = String(args.input.query ?? "").toLowerCase();
      return [...stored.values()].filter((item) => item.name.toLowerCase().includes(query)).map(indexEntry);
    }
    if (command === "lineage_get") {
      const found = stored.get(args.input.id);
      if (!found) throw new Error("lineage graph not found");
      return found;
    }
    if (command === "lineage_delete") {
      return stored.delete(args.input.id);
    }
    if (command === "lineage_review") {
      const found = stored.get(args.input.id);
      if (!found) throw new Error("lineage graph not found");
      const next = {
        ...found,
        edges: found.edges.map((edge) => {
          if (edge.id !== args.input.edge_id) return edge;
          const status =
            args.input.action === "accept" ? "accepted" : args.input.action === "reject" ? "rejected" : "review_required";
          return {
            ...edge,
            verification_status: status,
            reviewed_by: args.input.action === "reopen" ? null : args.input.actor,
            reviewed_at: args.input.action === "reopen" ? null : "2026-12-20T09:00:00Z",
            review_note: args.input.note ?? null,
          };
        }),
      };
      stored.set(next.id, next);
      return next;
    }
    if (command === "lineage_staleness") {
      return (options.stale ?? []).map((item) => ({
        id: item,
        name: "etl.sql",
        stale: true,
        changed_files: [{ name: "etl.sql", recorded_sha256: "sha-1", current_sha256: "sha-2", change: "changed" }],
        checked_at: "2026-12-20T10:00:00Z",
      }));
    }
    if (command === "catalog_overview") return catalog;
    if (command === "catalog_fields") return { total: 1, matched: 1, offset: 0, limit: 60, rows: columns };
    if (command === "table_detail") {
      return { table: catalog.tables[0], columns, related: [], downstream_views: [], downstream_sql: [], issues: [] };
    }
    if (command === "registry_summary") return summary;
    if (command === "registry_page") return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    if (command === "app_version") return { version: "0.0.4", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "update_check") return { current: "0.0.4", latest: null, notes: null, published: null, available: false };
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

function setSelect(window, element, value) {
  element.value = value;
  element.dispatchEvent(new window.Event("change", { bubbles: true }));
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

async function addPastedSql(ui, name, content) {
  setInput(ui.window, ui.host.querySelector(".lineage-paste input"), name);
  setInput(ui.window, ui.host.querySelector(".lineage-paste textarea"), content);
  await waitFor(() => !buttonByText(ui, "添加为文件").disabled);
  buttonByText(ui, "添加为文件").click();
  await waitFor(() => ui.text().includes(name));
}

function viewerShadow(ui) {
  const viewer = ui.host.querySelector("lineage-viewer");
  return viewer?.shadowRoot?.innerHTML ?? "";
}

function selectEdge(ui, index, id) {
  const rows = [...ui.host.querySelectorAll(".lineage-edge-row")];
  if (rows[index]) {
    rows[index].click();
    return;
  }
  const viewer = ui.host.querySelector("lineage-viewer");
  viewer.dispatchEvent(
    new ui.window.CustomEvent("lineage-edge-click", {
      detail: {
        edgeKey: JSON.stringify([id]),
        edge: { id, source: "t:ods_orders", target: "t:dwd_orders" },
        source: { nodeId: "t:ods_orders", fieldId: null, label: "ods_orders" },
        target: { nodeId: "t:dwd_orders", fieldId: null, label: "dwd_orders" },
        transformType: null,
        expression: null,
      },
    }),
  );
}

async function waitForGraph(ui) {
  await waitFor(() => ui.host.querySelector(".lineage-unified-toolbar") !== null);
  assert.ok(ui.text().includes("ods_orders"));
  assert.ok(ui.text().includes("dwd_orders"));
  if (!ui.host.querySelector("lineage-viewer")) {
    const moreBtn = ui.host.querySelector(".lineage-more-wrap > button");
    if (moreBtn) {
      moreBtn.click();
      await waitFor(() => buttonByText(ui, "画布视图") !== undefined);
      buttonByText(ui, "画布视图").click();
    } else if (buttonByText(ui, "画布视图")) {
      buttonByText(ui, "画布视图").click();
    }
  }
  await waitFor(() => ui.host.querySelector("lineage-viewer") !== null || ui.host.querySelector(".lineage-edge-fallback") !== null);
  await waitFor(
    () =>
      ui.host.querySelectorAll(".lineage-edge-row").length === 2 || viewerShadow(ui).includes("edge-parsed"),
  );
}

test("lineage stays off by default, exposes three AI providers and requires one to enable", { timeout: 30000 }, async () => {
  const invoke = makeInvoke({ kind: "disabled", lineage_enabled: false });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".footer-action") !== null);
    assert.equal(ui.host.querySelectorAll(".rail-nav .nav-item").length, 5);
    assert.ok(!ui.text().includes("数据血缘"));

    ui.host.querySelector(".footer-action").click();
    await waitFor(() => ui.text().includes("AI 协作"));
    await waitFor(() => invoke.count("ai_config_get") >= 2);
    const nav = [...ui.host.querySelectorAll(".settings-nav-btn")].find(
      (item) => item.textContent.trim() === "AI 协作",
    );
    nav.click();
    await waitFor(() => ui.host.querySelector('.settings-pane [role="switch"]') !== null);
    assert.ok(ui.host.querySelector(".settings-pane-head"));
    assert.ok(ui.host.querySelector(".settings-pane-head").textContent.includes("AI 协作"));
    const groupTitles = [...ui.host.querySelectorAll(".settings-group-title")].map((item) =>
      item.textContent.trim(),
    );
    assert.deepEqual(groupTitles, ["AI 接口", "数据血缘分析（默认关闭）"]);

    const providerSelect = ui.host.querySelector(".settings-pane select.select");
    const optionTexts = [...providerSelect.options].map((item) => item.textContent.trim());
    assert.ok(optionTexts.includes("Chat Completions (/chat/completions)"));
    assert.ok(optionTexts.includes("Messages (/v1/messages)"));
    assert.ok(optionTexts.includes("Ollama Chat (/api/chat)"));

    const toggle = ui.host.querySelector('.settings-pane [role="switch"]');
    assert.equal(toggle.getAttribute("aria-checked"), "false");
    toggle.click();
    await waitFor(() => toggle.getAttribute("aria-checked") === "true");

    buttonByText(ui, "保存配置").click();
    await waitFor(() => ui.text().includes("开启数据血缘分析前"));
    assert.equal(invoke.count("ai_config_save"), 0);

    setSelect(ui.window, providerSelect, "openai_compatible");
    await new Promise((resolve) => setTimeout(resolve, 30));
    const inputs = [...ui.host.querySelectorAll(".settings-pane input")];
    setInput(ui.window, inputs[0], "");
    setInput(ui.window, inputs[1], "sk-openai-test");
    setInput(ui.window, inputs[2], "gpt-4o-mini");
    await new Promise((resolve) => setTimeout(resolve, 30));
    buttonByText(ui, "保存配置").click();
    await waitFor(() => invoke.count("ai_config_save") === 1);
    const saved = invoke.last("ai_config_save").input;
    assert.equal(saved.kind, "openai_compatible");
    assert.equal(saved.model, "gpt-4o-mini");
    assert.equal(saved.lineage_enabled, true);
    assert.equal(saved.api_key, "sk-openai-test");

    await waitFor(() => ui.host.querySelectorAll(".rail-nav .nav-item").length === 6);
    assert.ok(ui.text().includes("数据血缘"));
  } finally {
    await ui.cleanup();
  }
});

test("lineage workbench analyzes pasted sql, renders the graph and shows evidence", { timeout: 40000 }, async () => {
  const invoke = makeInvoke({ kind: "openai", model: "gpt-4o-mini", has_key: true, lineage_enabled: true });
  const ui = await mountApp(invoke);
  try {
    await openLineagePage(ui);
    assert.ok(ui.text().includes("拖拽 SQL / CSV / JSON / Markdown 文件到这里，或点击选择"));
    assert.ok(ui.text().includes("还没有保存的血缘记录"));
    assert.equal(buttonByText(ui, "开始分析").disabled, true);
    assert.equal(ui.host.querySelector('[role="switch"]').getAttribute("aria-checked"), "true");

    await addPastedSql(ui, "etl.sql", "insert into dwd_orders select sum(amount) from ods_orders;");
    await waitFor(() => !buttonByText(ui, "开始分析").disabled);
    buttonByText(ui, "开始分析").click();
    await waitFor(() => invoke.count("lineage_analyze") === 1);
    const sent = invoke.last("lineage_analyze").input;
    assert.equal(sent.project_root, "E:/work/demo");
    assert.equal(sent.use_ai, true);
    assert.equal(sent.files.length, 1);
    assert.equal(sent.files[0].name, "etl.sql");

    await waitForGraph(ui);

    const healthPill = ui.host.querySelector(".lineage-health-pill");
    if (healthPill) {
      healthPill.click();
      await waitFor(() => ui.host.querySelector(".lineage-report-compact") !== null);
    }

    assert.ok(ui.text().includes("已解析文件 1/1"));
    assert.ok(ui.text().includes("确定性 1"));
    assert.ok(ui.text().includes("AI 推断 1"));
    assert.ok(ui.text().includes("问题 1"));
    assert.ok(ui.text().includes("2 个节点 · 2 条关系"));

    selectEdge(ui, 1, "e2");
    await waitFor(() => ui.text().includes("文档提到 dwd_orders 依赖 ods_orders"));
    assert.ok(ui.text().includes("gpt-4o-mini"));
    assert.ok(ui.text().includes("dwd_orders 每日从 ods_orders 汇总"));
    assert.ok(ui.text().includes("etl.sql · 第 6 行"));
    assert.ok(ui.text().includes("AI 推断"));
    assert.ok(ui.text().includes("人工复核前需要先保存到知识库。"));
    assert.equal(buttonByText(ui, "确认").disabled, true);

    selectEdge(ui, 0, "e1");
    await waitFor(() => ui.text().includes("SUM(amount)"));
    assert.ok(ui.text().includes("聚合"));
    assert.ok(ui.text().includes("解析器 AST"));
    assert.ok(ui.text().includes("etl.sql · 第 2-4 行"));
    assert.ok(ui.text().includes("insert into dwd_orders select sum(amount) from ods_orders"));
    assert.equal(buttonByText(ui, "确认"), undefined);

    const problemsBtn = [...ui.host.querySelectorAll(".lineage-history-chip")].find((el) =>
      (el.textContent || "").includes("有问题"),
    );
    assert.ok(problemsBtn);
    problemsBtn.click();
    await waitFor(() => ui.text().includes("第 2 条语句无法静态解析"));
    assert.ok(ui.text().includes("unparsed_statement"));
    assert.ok(ui.text().includes("etl.sql · 第 3 行"));
  } finally {
    await ui.cleanup();
  }
});

test("lineage workbench saves, reviews and lists saved lineage", { timeout: 40000 }, async () => {
  const invoke = makeInvoke({ kind: "openai", model: "gpt-4o-mini", has_key: true, lineage_enabled: true });
  const ui = await mountApp(invoke);
  try {
    await openLineagePage(ui);
    await addPastedSql(ui, "etl.sql", "insert into dwd_orders select sum(amount) from ods_orders;");
    await waitFor(() => !buttonByText(ui, "开始分析").disabled);
    buttonByText(ui, "开始分析").click();
    await waitForGraph(ui);

    selectEdge(ui, 1, "e2");
    await waitFor(() => ui.text().includes("文档提到 dwd_orders 依赖 ods_orders"));

    buttonByText(ui, "保存分析结果").click();
    await waitFor(() => ui.text().includes("将保存 2 个节点、2 条关系。"));
    assert.ok(ui.text().includes("每条关系的校验状态、证据引用与复核记录会一并保存。"));
    assert.ok(ui.text().includes("写入 E:/work/demo/lineage/"));
    buttonByText(ui, "确认保存").click();
    await waitFor(() => invoke.count("lineage_save") === 1);
    const savedInput = invoke.last("lineage_save").input;
    assert.equal(savedInput.project_root, "E:/work/demo");
    assert.equal(savedInput.name, "etl.sql");
    assert.equal(savedInput.graph.edges.length, 2);

    await waitFor(() => ui.text().includes("2 节点 · 2 条关系"));
    await waitFor(() => !buttonByText(ui, "确认").disabled);

    buttonByText(ui, "确认").click();
    await waitFor(() => ui.text().includes("确认这条关系？"));
    assert.ok(ui.text().includes("将把 ods_orders → dwd_orders 标记为人工确认"));
    buttonByText(ui, "确认关系").click();
    await waitFor(() => invoke.count("lineage_review") === 1);
    const review = invoke.last("lineage_review").input;
    assert.equal(review.id, "g1");
    assert.equal(review.edge_id, "e2");
    assert.equal(review.action, "accept");
    assert.equal(review.actor, "本机用户");
    await waitFor(() => ui.text().includes("已确认"));
    await waitFor(() => !buttonByText(ui, "重新待人审").disabled);

    buttonByText(ui, "拒绝").click();
    await waitFor(() => ui.text().includes("拒绝这条关系？"));
    buttonByText(ui, "拒绝关系").click();
    await waitFor(() => invoke.count("lineage_review") === 2);
    assert.equal(invoke.last("lineage_review").input.action, "reject");

    setInput(ui.window, ui.host.querySelector('input[type="search"][placeholder="搜索血缘、表或字段…"]'), "etl");
    await waitFor(() => invoke.count("lineage_search") === 1);
    assert.equal(invoke.last("lineage_search").input.query, "etl");
    await waitFor(() => ui.text().includes("etl.sql"));
  } finally {
    await ui.cleanup();
  }
});

test("saved lineage opens with a staleness warning and can be deleted", { timeout: 40000 }, async () => {
  const stored = lineageGraph({ id: "g9", name: "monthly.sql", status: "saved" });
  const invoke = makeInvoke({
    kind: "openai",
    model: "gpt-4o-mini",
    has_key: true,
    lineage_enabled: true,
    seeded: [stored],
    stale: ["g9"],
  });
  const ui = await mountApp(invoke);
  try {
    await openLineagePage(ui);
    await waitFor(() => ui.text().includes("monthly.sql"));
    assert.ok(ui.text().includes("2 节点 · 2 条关系"));
    assert.ok(ui.text().includes("已过期"));
    assert.ok(ui.text().includes("12-20"));

    buttonByText(ui, "打开").click();
    await waitFor(() => invoke.count("lineage_get") >= 1);
    assert.equal(invoke.last("lineage_get").input.id, "g9");
    await waitForGraph(ui);
    await waitFor(() => ui.text().includes("已保存的血缘与当前文件不一致"));
    assert.ok(ui.text().includes("1 个文件的内容与保存时不同"));
    assert.equal(buttonByText(ui, "重新分析").disabled, true);

    buttonByText(ui, "删除").click();
    await waitFor(() => ui.text().includes("删除这条血缘记录？"));
    assert.ok(ui.text().includes("monthly.sql"));
    buttonByText(ui, "确认删除").click();
    await waitFor(() => invoke.count("lineage_delete") === 1);
    assert.equal(invoke.last("lineage_delete").input.id, "g9");
    await waitFor(() => ui.text().includes("还没有保存的血缘记录"));
  } finally {
    await ui.cleanup();
  }
});

test("testing connection fetches models and never saves the draft", { timeout: 30000 }, async () => {
  const invoke = makeInvoke({
    kind: "disabled",
    lineage_enabled: false,
    models: ["gpt-4o-mini", "gpt-4o"],
  });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".footer-action") !== null);
    ui.host.querySelector(".footer-action").click();
    await waitFor(() => invoke.count("ai_config_get") >= 2);
    const nav = [...ui.host.querySelectorAll(".settings-nav-btn")].find(
      (item) => item.textContent.trim() === "AI 协作",
    );
    nav.click();
    await waitFor(() => ui.host.querySelector('.settings-pane [role="switch"]') !== null);
    const select = ui.host.querySelector(".settings-pane select.select");
    setSelect(ui.window, select, "openai_compatible");
    await new Promise((resolve) => setTimeout(resolve, 30));
    const inputs = [...ui.host.querySelectorAll(".settings-pane input")];
    setInput(ui.window, inputs[1], "sk-openai-test");
    await waitFor(() => !buttonByText(ui, "测试连接").disabled);
    buttonByText(ui, "测试连接").click();

    await waitFor(() => invoke.count("ai_models_draft") === 1);
    await waitFor(() => ui.host.querySelector("datalist option") !== null);
    const modelOptions = [...ui.host.querySelectorAll("datalist option")].map((item) =>
      item.getAttribute("value"),
    );
    assert.deepEqual(modelOptions, ["gpt-4o-mini", "gpt-4o"]);
    assert.ok(ui.text().includes("已获取 2 个可用模型"));
    await waitFor(() => inputs[2].value === "gpt-4o-mini");

    await waitFor(() => invoke.count("ai_probe_draft") === 1);
    const draft = invoke.last("ai_probe_draft").input;
    assert.equal(draft.kind, "openai_compatible");
    assert.equal(draft.model, "gpt-4o-mini");
    assert.equal(draft.api_key, "sk-openai-test");
    await waitFor(() => ui.text().includes("连通正常"));
    assert.equal(invoke.count("ai_config_save"), 0);
    assert.equal(invoke.count("ai_probe"), 0);
  } finally {
    await ui.cleanup();
  }
});
