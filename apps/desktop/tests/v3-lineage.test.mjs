import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";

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
    if (command === "ai_models") {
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
    if (command === "ai_lineage_analyze") {
      return {
        summary: "dwd_orders 由 ods_orders 通过 INSERT…SELECT 生成。",
        edges: [
          {
            source: "ods_orders",
            target: "dwd_orders",
            relation: "insert_select",
            evidence: "insert into dwd_orders select * from ods_orders",
            confidence: 0.86,
            note: "表级血缘",
          },
        ],
        nodes: [{ name: "ods_orders", role: "source", note: "源表" }],
        warnings: ["缺少字段级映射说明"],
        files: [{ name: "etl.sql", chars: 52, truncated: false }],
        truncated: false,
        provider: "openai",
        model: "gpt-4o-mini",
      };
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

test("lineage page analyzes pasted sql through the configured AI API", { timeout: 30000 }, async () => {
  const invoke = makeInvoke({ kind: "openai", model: "gpt-4o-mini", has_key: true, lineage_enabled: true });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据血缘"));
    const nav = [...ui.host.querySelectorAll(".rail-nav .nav-item")].find((item) =>
      (item.textContent || "").includes("数据血缘"),
    );
    assert.ok(nav);
    nav.click();
    await waitFor(() => ui.host.querySelector(".lineage-page") !== null);
    assert.ok(ui.text().includes("数据血缘分析"));
    assert.ok(ui.text().includes("当前接口：ChatGPT（OpenAI 接口） · gpt-4o-mini"));
    assert.equal(buttonByText(ui, "开始分析").disabled, true);

    const nameInput = ui.host.querySelector(".lineage-paste input");
    const area = ui.host.querySelector(".lineage-paste textarea");
    setInput(ui.window, nameInput, "etl.sql");
    setInput(ui.window, area, "insert into dwd_orders select * from ods_orders;");
    await waitFor(() => !buttonByText(ui, "添加为文件").disabled);
    buttonByText(ui, "添加为文件").click();
    await waitFor(() => ui.text().includes("etl.sql"));
    assert.ok(ui.text().includes("48 字"));
    await waitFor(() => !buttonByText(ui, "开始分析").disabled);
    buttonByText(ui, "开始分析").click();
    await waitFor(() => invoke.count("ai_lineage_analyze") === 1);
    const sent = invoke.last("ai_lineage_analyze").input.files;
    assert.equal(sent.length, 1);
    assert.equal(sent[0].name, "etl.sql");
    assert.equal(sent[0].content, "insert into dwd_orders select * from ods_orders;");
    await waitFor(() => ui.text().includes("dwd_orders 由 ods_orders 通过 INSERT…SELECT 生成。"));
    const row = ui.host.querySelector(".lineage-edge-row");
    assert.ok(row);
    assert.ok(row.textContent.includes("ods_orders"));
    assert.ok(row.textContent.includes("dwd_orders"));
    assert.ok(row.textContent.includes("INSERT…SELECT"));
    assert.ok(row.textContent.includes("86%"));
    assert.ok(ui.text().includes("缺少字段级映射说明"));
    assert.ok(ui.text().includes("上游来源"));
    assert.ok(ui.text().includes("AI：ChatGPT（OpenAI 接口） · gpt-4o-mini"));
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

    await waitFor(() => invoke.count("ai_models") === 1);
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
