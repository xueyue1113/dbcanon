import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
function registryOutcome(value) {
  return {
    project_root: "E:/work/gov",
    status: "ready",
    message: "",
    registry: value,
    db_type: "sqlite",
    has_snapshot: true,
  };
}


const emptyRegistry = {
  schema_version: "1",
  concepts: [],
  field_mappings: [],
  metrics: [],
  issues: [],
  sources: [],
  coverage: { covered_tables: [], uncovered: [], failures: [] },
};

const registry = {
  ...emptyRegistry,
  concepts: [
    {
      id: "concept_amount",
      name: "订单金额",
      kind: "measure",
      entity: "orders",
      definition: "含税金额",
      aliases: ["金额"],
      status: "suggested",
      confidence: 0.8,
    },
    {
      id: "concept_name",
      name: "客户名称",
      kind: "dimension",
      entity: "customers",
      definition: null,
      aliases: [],
      status: "confirmed",
      confidence: null,
    },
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
  metrics: [
    {
      id: "metric_gmv",
      name: "成交总额",
      definition: null,
      expression: "SUM(orders.amount)",
      sources: ["orders"],
      status: "active",
      confidence: null,
    },
  ],
  issues: [
    {
      id: "issue_missing",
      kind: "missing_mapping",
      severity: "high",
      evidence: [],
      status: "open",
      source: "core",
    },
  ],
};

const scanResult = {
  project_root: "E:/work/gov",
  registry,
  snapshot: { tables: 3, views: 1, routines: 0, profiles: 2, sql_files: 4, failed_sql_files: 0 },
  available_drivers: ["sqlite", "doris"],
  notes: ["扫描完成"],
};

const exportResult = {
  project_root: "E:/work/gov",
  directory: "E:/work/gov/output/report",
  files: ["E:/work/gov/output/report/registry.json", "E:/work/gov/output/report/report.html"],
};

function makeInvoke(overrides = {}) {
  const calls = [];
  const invoke = async (command, args) => {
    calls.push({ command, args });
    if (overrides[command]) return overrides[command](args);
    if (command === "scan") return scanResult;
    if (command === "load_registry") return registryOutcome(registry);
    if (command === "confirm_concept") {
      return {
        ...registry,
        field_mappings: registry.field_mappings.map((item) => (
          item.field.table === args.input.table && item.field.column === args.input.column
            ? { ...item, concept_id: args.input.concept_id, status: "confirmed" }
            : item
        )),
      };
    }
    if (command === "export_report") return exportResult;
    throw new Error(`unexpected command ${command}`);
  };
  return { calls, invoke };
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

function setInput(ui, selector, value) {
  const input = typeof selector === "string" ? ui.host.querySelector(selector) : selector;
  if (!input) throw new Error(`input not found: ${selector}`);
  input.value = value;
  input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
}

async function setProjectRoot(ui, root) {
  await ui.clickLabel("Connections");
  setInput(ui, "#project-root", root);
  await ui.clickLabel("保存连接");
}

test("scan calls the existing IPC with the input envelope and fills the workbench", async () => {
  await withApp({}, async (ui, harness) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("Scan Database");
    assert.ok(harness.calls.some((call) => call.command === "scan"));
    const scan = harness.calls.find((call) => call.command === "scan");
    assert.deepEqual(Object.keys(scan.args), ["input"]);
    assert.equal(scan.args.input.project_root, "E:/work/gov");
    assert.equal(scan.args.input.driver, "sqlite");
    await ui.clickLabel("Triage");
    await ui.clickLabel("Concepts");
    assert.ok(ui.text().includes("订单金额"));
    assert.ok(ui.text().includes("dbcanon"));
    assert.ok(ui.text().includes("已连接"));
  });
});

test("load registry, filters, and table selection drive the inspector", async () => {
  await withApp({}, async (ui, harness) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("Open Registry");
    assert.ok(harness.calls.some((call) => call.command === "load_registry"));
    await ui.clickLabel("Triage");
    await ui.clickLabel("Concepts");
    assert.ok(ui.text().includes("订单金额"));
    setInput(ui, 'input[type="search"]', "客户");
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(!ui.text().includes("订单金额"));
    const row = [...ui.host.querySelectorAll("tbody tr")].find((item) => item.textContent.includes("客户名称"));
    assert.ok(row);
    row.click();
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(ui.host.querySelector(".inspector-pane").textContent.includes("客户名称"));
  });
});

test("manual confirmation happens in the inspector without window.prompt", async () => {
  let prompted = false;
  const originalPrompt = globalThis.window.prompt;
  globalThis.window.prompt = () => {
    prompted = true;
    return "concept_amount";
  };
  await withApp({}, async (ui, harness) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("Open Registry");
    await ui.clickLabel("Triage");
    await ui.clickLabel("Mappings");
    const row = [...ui.host.querySelectorAll("tbody tr")].find((item) => item.textContent.includes("orders"));
    assert.ok(row);
    row.click();
    await new Promise((resolve) => setTimeout(resolve, 20));
    await ui.clickLabel("选择概念并确认");
    const select = ui.host.querySelector("#confirm-concept");
    assert.ok(select);
    assert.ok(ui.text().includes("人工确认"));
    await ui.clickLabel("写入确认");
    const confirm = harness.calls.find((call) => call.command === "confirm_concept");
    assert.ok(confirm);
    assert.deepEqual(Object.keys(confirm.args), ["input"]);
    assert.equal(confirm.args.input.table, "orders");
    assert.equal(confirm.args.input.column, "amount");
    assert.equal(confirm.args.input.concept_id, "concept_amount");
  });
  globalThis.window.prompt = originalPrompt;
  assert.equal(prompted, false);
});

test("metrics without evidence arrays show expression and sources", async () => {
  await withApp({}, async (ui) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("Open Registry");
    await ui.clickLabel("Triage");
    await ui.clickLabel("Metrics");
    const row = [...ui.host.querySelectorAll("tbody tr")].find((item) => item.textContent.includes("成交总额"));
    assert.ok(row);
    row.click();
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(ui.text().includes("SUM(orders.amount)"));
    assert.ok(ui.text().includes("orders"));
  });
});

test("settings and export use the configured project root and show file paths", async () => {
  await withApp({}, async (ui, harness) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("Open Registry");
    await ui.clickLabel("Settings");
    assert.ok(ui.text().includes("主题模式"));
    assert.ok(ui.text().includes("表格密度"));
    const theme = ui.host.querySelector("#theme-mode");
    theme.value = "dark";
    theme.dispatchEvent(new ui.window.Event("change", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    const density = ui.host.querySelector("#table-density");
    density.value = "compact";
    density.dispatchEvent(new ui.window.Event("change", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.equal(ui.window.document.documentElement.dataset.theme, "dark");
    assert.equal(ui.window.document.documentElement.dataset.density, "compact");
    await ui.clickLabel("Triage");
    await ui.clickLabel("Overview");
    await ui.clickLabel("Export");
    await ui.clickLabel("导出报告");
    const exportCall = harness.calls.find((call) => call.command === "export_report");
    assert.ok(exportCall);
    assert.deepEqual(exportCall.args, { input: { project_root: "E:/work/gov" } });
    assert.ok(ui.text().includes("E:/work/gov/output/report"));
    assert.ok(ui.text().includes("registry.json"));
  });
});

test("IPC errors surface as a visible banner instead of a crash", async () => {
  await withApp({ load_registry: async () => { throw new Error("registry read failed"); } }, async (ui) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("Open Registry");
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(ui.text().includes("registry read failed"));
    assert.ok(ui.host.querySelector('[role="alert"]'));
  });
});
