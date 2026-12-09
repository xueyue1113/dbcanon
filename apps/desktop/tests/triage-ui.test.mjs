import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";

const registry = {
  schema_version: "1",
  concepts: [
    { id: "concept_amount", name: "订单金额", kind: "measure", entity: "orders", definition: "含税金额", aliases: [], status: "suggested", confidence: 0.8 },
    { id: "concept_name", name: "客户名称", kind: "dimension", entity: "customers", definition: null, aliases: [], status: "suggested", confidence: 0.6 },
  ],
  field_mappings: [
    {
      field: { table: "orders", column: "amount" },
      concept_id: null,
      status: "suggested",
      confidence: 0.7,
      evidence: [
        { kind: "sql", summary: "来自订单查询", source: "queries/orders.sql", score: 0.7, data_verified: true },
      ],
    },
  ],
  metrics: [],
  issues: [
    {
      id: "issue_conflict",
      kind: "metric_conflict",
      severity: "high",
      evidence: [{ kind: "sql", summary: "两种算法不一致", source: null, score: null, data_verified: false }],
      status: "open",
      source: "core",
    },
  ],
  sources: [],
  coverage: { covered_tables: [], uncovered: [], failures: [] },
};

const exportResult = {
  project_root: "E:/work/gov",
  directory: "E:/work/gov/output/report",
  files: ["E:/work/gov/output/report/registry.json"],
};

function makeInvoke(overrides = {}) {
  const calls = [];
  const invoke = async (command, args) => {
    calls.push({ command, args });
    if (overrides[command]) return overrides[command](args);
    if (command === "scan") {
      return {
        project_root: "E:/work/gov",
        registry,
        snapshot: { tables: 1, views: 0, routines: 0, profiles: 0, sql_files: 0, failed_sql_files: 0 },
        available_drivers: ["sqlite"],
        notes: [],
      };
    }
    if (command === "load_registry") return registry;
    if (command === "confirm_concept") {
      return {
        ...registry,
        field_mappings: registry.field_mappings.map((item) =>
          item.field.table === args.input.table && item.field.column === args.input.column
            ? { ...item, concept_id: args.input.concept_id, status: "confirmed" }
            : item,
        ),
      };
    }
    if (command === "export_report") return exportResult;
    throw new Error(`unexpected command ${command}`);
  };
  return { calls, invoke };
}

function setInput(ui, selector, value) {
  const input = typeof selector === "string" ? ui.host.querySelector(selector) : selector;
  if (!input) throw new Error(`input not found: ${selector}`);
  input.value = value;
  input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
}

async function setProjectRoot(ui, root) {
  await ui.clickLabel("连接设置");
  setInput(ui, "#project-root", root);
  await ui.clickLabel("保存连接");
}

async function withApp(overrides, run) {
  const harness = makeInvoke(overrides);
  const ui = await mountApp(harness.invoke);
  try {
    await run(ui, harness);
  } finally {
    await ui.cleanup();
  }
}

test("triage workbench confirms a field, defers a conflict and publishes", async () => {
  await withApp({}, async (ui, harness) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("打开语义资产");
    await new Promise((resolve) => setTimeout(resolve, 40));
    await ui.clickLabel("治理");
    await new Promise((resolve) => setTimeout(resolve, 40));
    const text = ui.text();
    assert.ok(text.includes("字段口径"));
    assert.ok(text.includes("认字段"));
    assert.ok(text.includes("orders.amount"));
    assert.ok(text.includes("定冲突"));
    await ui.clickLabel("确认");
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(harness.calls.some((call) => call.command === "confirm_concept"));
    assert.ok(ui.text().includes("1 / 1"));
    await ui.clickLabel("先不管");
    await new Promise((resolve) => setTimeout(resolve, 20));
    await ui.clickLabel("发布数据字典");
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(harness.calls.some((call) => call.command === "export_report"));
    assert.ok(ui.text().includes("E:/work/gov/output/report"));
  });
});
