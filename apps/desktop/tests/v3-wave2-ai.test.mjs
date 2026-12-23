import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";

const summary = {
  status: "ready",
  message: "",
  project_root: "E:/work/demo",
  db_type: "sqlite",
  has_snapshot: true,
  total_fields: 2,
  confirmed: 0,
  pending: 2,
  batchable: 0,
  must_decide: 0,
  low_count: 0,
  decision_count: 0,
  concepts_total: 0,
  mappings_total: 2,
  metrics_total: 0,
  issues_total: 1,
  actionable_total: 1,
  concept_groups: 0,
  hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
  coverage: { covered_tables: [], uncovered: [], failures: [] },
  sources: [],
  group_facets: {
    all_groups: 1,
    all_fields: 2,
    conflict_groups: 1,
    conflict_fields: 2,
    prefill_groups: 0,
    prefill_fields: 0,
    suggest_groups: 0,
    suggest_fields: 0,
    none_groups: 0,
    none_fields: 0,
    confirmed_groups: 0,
    confirmed_fields: 0,
  },
};

const catalog = {
  ready: true,
  message: "",
  db_type: "sqlite",
  tables: [
    { name: "orders", schema: "main", kind: "table", comment: "订单", prefix: "", column_count: 2, confirmed_count: 0, missing_count: 2, issue_count: 1 },
  ],
  counts: { tables: 1, views: 0, fields: 2, confirmed_fields: 0, covered_fields: 0, coverage_pct: 0, issues: 1, drafts_pending: 0 },
};

function columns(drafted) {
  return [
    {
      table: "orders",
      schema: "main",
      table_kind: "table",
      name: "id",
      data_type: "bigint",
      nullable: false,
      primary_key: true,
      unique: true,
      source_comment: null,
      comment_source: null,
      concept_id: null,
      concept_name: null,
      status: "pending",
      draft_state: drafted ? "suggestion" : "none",
      draft_comment: drafted ? "订单主键标识" : null,
      confirmed_note: null,
      meaning: drafted ? "订单主键标识" : "",
      missing: !drafted,
    },
  ];
}

const groupRow = {
  key: "g1",
  name: "member_code",
  status: "conflict",
  table_count: 2,
  field_count: 3,
  meanings: 2,
  comment_forms: 2,
  kind: "same_comment_different_data",
  severity: "high",
};

function makeInvoke(options = {}) {
  let hasKey = options.hasKey === true;
  const calls = [];
  const payloads = [];
  let drafted = false;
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
    if (command === "catalog_overview") return catalog;
    if (command === "catalog_fields") return { total: 1, matched: 1, offset: 0, limit: 60, rows: columns(drafted) };
    if (command === "table_detail") {
      return {
        table: catalog.tables[0],
        columns: columns(drafted),
        related: [],
        downstream_views: [],
        downstream_sql: [],
        issues: [],
      };
    }
    if (command === "registry_summary") return summary;
    if (command === "registry_page") {
      return { total: 1, matched: 1, offset: 0, limit: 60, rows: [groupRow] };
    }
    if (command === "app_version") return { version: "0.0.4", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "update_check") return { current: "0.0.4", latest: null, notes: null, published: null, available: false };
    if (command === "ai_config_get") {
      return {
        feature_enabled: false,
        kind: "ollama",
        base_url: "http://127.0.0.1:11434",
        model: "qwen2.5",
        has_key: hasKey,
        key_hint: hasKey ? "••••abcd" : "",
        lineage_enabled: false,
      };
    }
    if (command === "ai_config_save") {
      if (args.input.api_key === "") hasKey = false;
      else if (args.input.api_key) hasKey = true;
      return {
        feature_enabled: false,
        kind: args.input.kind,
        base_url: args.input.base_url,
        model: args.input.model,
        has_key: hasKey,
        key_hint: hasKey ? "••••abcd" : "",
        lineage_enabled: args.input.lineage_enabled === true,
      };
    }
    if (command === "ai_models" || command === "ai_models_draft") return { models: ["qwen2.5", "qwen2.5-coder"], provider: "ollama" };
    if (command === "ai_probe_draft") return { ok: true, provider: "ollama", model: "qwen2.5-coder", latency_ms: 42, reply: "可用" };
    if (command === "ai_draft_comments") {
      drafted = true;
      return {
        drafts: [
          { table: "orders", column: "id", comment: "订单主键标识", basis: "字段名", confidence: 0.6, status: "pending" },
        ],
        skipped: 0,
        provider: "ollama",
        model: "qwen2.5",
        requested: 1,
      };
    }
    if (command === "ai_draft_accept") return { note: "订单主键标识", table: "orders", column: "id" };
    if (command === "ai_draft_accept_batch") {
      return { accepted: 1, skipped: 0, tables: ["orders"] };
    }
    if (command === "ai_draft_reject") return 1;
    if (command === "ai_explain_issue") {
      return {
        explanation: "同名字段在不同表承担了不同含义。",
        suggested_action: "按业务域拆分口径后再统一命名。",
        confidence: 0.7,
        provider: "ollama",
        model: "qwen2.5",
      };
    }
    if (command === "export_status") return { directory: "E:/work/demo/report", files: [] };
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

async function waitFor(check, timeoutMs = 4000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  throw new Error("condition not met in time");
}

async function openTree(ui, name) {
  for (let attempt = 0; attempt < 40; attempt += 1) {
    const target = [...ui.host.querySelectorAll(".tree-item")].find((item) =>
      item.textContent.includes(name),
    );
    if (target) {
      target.click();
      return;
    }
    for (const group of ui.host.querySelectorAll(".domain-group-btn")) group.click();
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  throw new Error(`tree item not found: ${name}`);
}

function buttonByText(ui, text) {
  return [...ui.host.querySelectorAll("button")].find((item) => item.textContent.trim() === text);
}

function setInput(window, element, value) {
  element.value = value;
  element.dispatchEvent(new window.Event("input", { bubbles: true }));
}

test("settings ai pane loads config, saves without leaking the key, and probes", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".footer-action") !== null);
    ui.host.querySelector(".footer-action").click();
    await waitFor(() => ui.text().includes("AI 协作"));
    await waitFor(() => invoke.count("ai_config_get") >= 2);
    const nav = [...ui.host.querySelectorAll(".settings-nav-btn")].find((item) => item.textContent.trim() === "AI 协作");
    nav.click();
    await waitFor(() => ui.text().includes("仅发送表结构元数据"));
    assert.ok(ui.text().includes("当前版本未包含 AI 协作"));

    const inputs = [...ui.host.querySelectorAll(".settings-pane input")];
    setInput(ui.window, inputs[1], "sk-should-not-persist");
    setInput(ui.window, inputs[2], "qwen2.5-coder");
    await new Promise((resolve) => setTimeout(resolve, 40));
    buttonByText(ui, "保存配置").click();
    await waitFor(() => invoke.count("ai_config_save") === 1);
    const saved = invoke.last("ai_config_save");
    assert.equal(saved.input.kind, "ollama");
    assert.equal(saved.input.model, "qwen2.5-coder");
    assert.equal(saved.input.api_key, "sk-should-not-persist");
    assert.equal(saved.input.lineage_enabled, false);

    await waitFor(() => {
      const probe = buttonByText(ui, "测试连接");
      return probe !== undefined && !probe.disabled;
    });
    const savesBeforeProbe = invoke.count("ai_config_save");
    buttonByText(ui, "测试连接").click();
    await waitFor(() => invoke.count("ai_probe_draft") === 1);
    await waitFor(() => ui.text().includes("连通正常"));
    assert.ok(ui.text().includes("42 ms"));
    const draft = invoke.last("ai_probe_draft").input;
    assert.equal(draft.kind, "ollama");
    assert.equal(draft.model, "qwen2.5-coder");
    assert.equal(invoke.count("ai_config_save"), savesBeforeProbe);
    assert.equal(invoke.count("ai_probe"), 0);
  } finally {
    await ui.cleanup();
  }
});

function focusSpy(ui) {
  const proto = ui.window.HTMLElement.prototype;
  const original = proto.focus;
  const calls = [];
  proto.focus = function patchedFocus() {
    calls.push(this);
    return original.call(this);
  };
  return {
    wasFocused: (element) =>
      element !== undefined &&
      calls.some((item) => item === element || item.isSameNode?.(element) === true),
    restore: () => {
      proto.focus = original;
    },
  };
}


test("clearing a saved api key needs a red confirmation and sends an empty key", { timeout: 20000 }, async () => {
  const invoke = makeInvoke({ hasKey: true });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".footer-action") !== null);
    ui.host.querySelector(".footer-action").click();
    await waitFor(() => invoke.count("ai_config_get") >= 2);
    const nav = [...ui.host.querySelectorAll(".settings-nav-btn")].find(
      (item) => item.textContent.trim() === "AI 协作",
    );
    nav.click();
    await waitFor(() => ui.text().includes("当前已保存密钥"));

    const spy = focusSpy(ui);
    try {
      const clear = buttonByText(ui, "清除密钥");
      assert.ok(clear, "a saved key should expose a clear-key button");
      assert.ok(clear.classList.contains("btn-danger"));
      clear.click();

      await waitFor(() => ui.host.querySelector(".setting-confirm-sheet") !== null);
      const cancel = buttonByText(ui, "取消");
      await waitFor(() => spy.wasFocused(cancel));
      assert.equal(invoke.count("ai_config_save"), 0);

      buttonByText(ui, "确认清除").click();
      await waitFor(() => invoke.count("ai_config_save") === 1);
      const cleared = invoke.last("ai_config_save").input;
      assert.equal(cleared.api_key, "");
      assert.equal(cleared.kind, "ollama");
      await waitFor(() => ui.text().includes("API 密钥已清除"));
      assert.ok(!buttonByText(ui, "清除密钥"));
    } finally {
      spy.restore();
    }
  } finally {
    await ui.cleanup();
  }
});

test("table page shows comment and business note columns read-only", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".domain-group-btn").length > 0);
    await openTree(ui, "orders");
    await waitFor(() => ui.text().includes("id"));

    const headers = [...ui.host.querySelectorAll(".precision-table thead th")].map((node) =>
      (node.textContent ?? "").trim(),
    );
    assert.ok(headers.includes("注释"));
    assert.ok(headers.includes("业务说明"));
    assert.equal(ui.host.querySelector(".gov-switch"), null);
    assert.ok(!ui.text().includes("AI 起草缺失注释"));
    assert.ok(!ui.text().includes("编辑字典"));
    assert.ok(!ui.text().includes("AI 草稿"));
    assert.ok(!ui.text().includes("AI 草稿·待确认"));
  } finally {
    await ui.cleanup();
  }
});

test("issues page explains a selected problem through ai", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".rail-nav .nav-item").length >= 4);
    buttonByText(ui, "问题清单").click();
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length > 0);
    ui.host.querySelector(".triage-item").click();
    await waitFor(() => buttonByText(ui, "AI 解释") !== undefined);
    buttonByText(ui, "AI 解释").click();
    await waitFor(() => invoke.count("ai_explain_issue") === 1);
    const payload = invoke.last("ai_explain_issue");
    assert.equal(payload.input.field_name, "member_code");
    assert.equal(payload.input.kind, "same_comment_different_data");
    assert.equal(payload.input.severity, "high");
    await waitFor(() => ui.text().includes("同名字段在不同表承担了不同含义"));
    assert.ok(ui.text().includes("建议动作"));
  } finally {
    await ui.cleanup();
  }
});

test("overview accepts every pending draft across the project", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  catalog.counts.drafts_pending = 2;
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => buttonByText(ui, "全部采纳（2）") !== undefined);
    buttonByText(ui, "全部采纳（2）").click();
    await waitFor(() => ui.host.querySelector(".modal-sheet") !== null);
    assert.ok(ui.text().includes("将把 2 条 AI 草稿写成已确认的业务说明"));
    assert.ok(ui.text().includes("不会修改源库"));
    buttonByText(ui, "确认采纳").click();
    await waitFor(() => invoke.count("ai_draft_accept_batch") === 1);
    assert.equal(invoke.last("ai_draft_accept_batch").input.table, undefined);
    await waitFor(() => ui.text().includes("已采纳 1 条 AI 草稿"));
  } finally {
    catalog.counts.drafts_pending = 0;
    await ui.cleanup();
  }
});

test("overview drafts missing comments for the whole project", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => buttonByText(ui, "为整个项目起草缺失注释") !== undefined);
    buttonByText(ui, "为整个项目起草缺失注释").click();
    await waitFor(() => invoke.count("ai_draft_comments") === 1);
    assert.equal(invoke.last("ai_draft_comments").input.table, null);
    await waitFor(() => ui.text().includes("本轮新增 1 条草稿"));
  } finally {
    await ui.cleanup();
  }
});
