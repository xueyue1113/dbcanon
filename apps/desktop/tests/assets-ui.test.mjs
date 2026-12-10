import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";

const counts = {
  tables: 2,
  views: 1,
  fields: 10,
  commented_fields: 6,
  missing_field_comments: 4,
  commented_tables: 1,
  missing_table_comments: 1,
  distinct_field_names: 8,
  cross_table_field_names: 1,
  concepts: 3,
  metrics: 1,
  issues: 1,
  gaps: 6,
};

const manifestFiles = [
  { path: "registry.yaml", bytes: 1200 },
  { path: "field-inventory.csv", bytes: 800 },
  { path: "gaps.json", bytes: 600 },
  { path: "knowledge/README.md", bytes: 300 },
  { path: "knowledge/NAVIGATION.md", bytes: 200 },
  { path: "knowledge/dictionary.md", bytes: 400 },
  { path: "knowledge/gaps.md", bytes: 500 },
  { path: "knowledge/tables/orders.md", bytes: 220 },
  { path: "knowledge/tables/customers.md", bytes: 180 },
];

const gapReport = {
  schema_version: "v0.01",
  summary: {
    missing_table_comments: 1,
    missing_column_comments: 4,
    duplicate_table_names: 0,
    cross_table_field_names: 1,
    parse_failures: 1,
    source_failures: 0,
    metric_conflicts: 0,
    semantic_issues: 0,
    total: 6,
  },
  actionable: [
    { id: "gap_missing_table_comment_1", kind: "missing_table_comment", severity: "high", actionability: "immediate", subject: "orders", detail: "对象缺少注释", count: 1, related: [] },
    { id: "gap_missing_column_comment_1", kind: "missing_column_comment", severity: "medium", actionability: "batch", subject: "orders.amount", detail: "字段缺少注释（序号 1）", count: 1, related: ["orders"] },
    { id: "gap_sql_parse_failure_1", kind: "sql_parse_failure", severity: "high", actionability: "immediate", subject: "queries/a.sql", detail: "解析失败", count: 1, related: ["issue_a"] },
  ],
  review: [
    { id: "gap_cross_table_field_name_1", kind: "cross_table_field_name", severity: "low", actionability: "review", subject: "amount", detail: "字段名出现在 2 张表中，口径需要确认", count: 2, related: ["orders", "customers"] },
  ],
};

const baseManifest = {
  schema_version: "v0.01",
  tool_version: "0.1.0",
  generated_at: "2026-12-09T03:00:00Z",
  elapsed_ms: 820,
  source: { kind: "connection", label: "demo", dialect: "sqlite" },
  counts,
  files: manifestFiles,
  unrepresentable: [],
  notes: ["manifest.json 自身不在 files 列表内"],
};

const assetsResult = {
  out_dir: "E:/work/gov/assets",
  manifest: baseManifest,
  files: ["E:/work/gov/assets/registry.yaml", "E:/work/gov/assets/knowledge/README.md"],
  gaps: gapReport,
};

function makeInvoke(overrides = {}) {
  const calls = [];
  const invoke = async (command, args) => {
    calls.push({ command, args });
    if (overrides[command]) return overrides[command](args);
    if (command === "assets_generate") return assetsResult;
    if (command === "load_registry") return { schema_version: "1", concepts: [], field_mappings: [], metrics: [], issues: [], sources: [], coverage: { covered_tables: [], uncovered: [], failures: [] } };
    throw new Error(`unexpected command ${command}`);
  };
  return { calls, invoke };
}

async function withApp(overrides, run) {
  for (const key of [
    "dbcanon.desktop.connections",
    "dbcanon.desktop.activeConnection",
    "dbcanon.desktop.connection",
    "dbcanon.desktop.settings",
    "gov.desktop.connections",
    "gov.desktop.activeConnection",
    "gov.desktop.connection",
    "gov.desktop.settings",
  ]) {
    globalThis.localStorage.removeItem(key);
  }
  const harness = makeInvoke(overrides);
  const ui = await mountApp(harness.invoke);
  ui.store.activeTab.value = "overview";
  ui.store.assets.outDir = "";
  ui.store.assets.reset();
  ui.store.assets.section = "generate";
  await new Promise((resolve) => setTimeout(resolve, 15));
  try {
    await run(ui, harness);
  } finally {
    await ui.cleanup();
  }
}

function setInput(ui, selector, value) {
  const input = ui.host.querySelector(selector);
  if (!input) throw new Error(`input not found: ${selector}`);
  input.value = value;
  input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
}

async function setProjectRoot(ui, root) {
  await ui.clickLabel("连接设置");
  setInput(ui, "#project-root", root);
  await ui.clickLabel("保存连接");
}

test("one click generate calls assets_generate and shows the real summary", async () => {
  await withApp({}, async (ui, harness) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("数字资产");
    await ui.clickLabel("一键生成数字资产");
    const call = harness.calls.find((item) => item.command === "assets_generate");
    assert.ok(call);
    assert.deepEqual(Object.keys(call.args), ["input"]);
    assert.equal(call.args.input.out_dir, "E:/work/gov/assets");
    assert.equal(call.args.input.snapshot_path, null);
    const text = ui.text();
    assert.ok(text.includes("E:/work/gov/assets"));
    assert.ok(text.includes("字段注释覆盖率"));
    assert.ok(text.includes("60%"));
    assert.ok(text.includes("knowledge/tables/orders.md"));
  });
});

test("field and gap views read from the returned manifest and gaps", async () => {
  await withApp({}, async (ui) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("数字资产");
    await ui.clickLabel("一键生成数字资产");
    await ui.clickLabel("字段梳理");
    let text = ui.text();
    assert.ok(text.includes("表清单"));
    assert.ok(text.includes("orders"));
    assert.ok(text.includes("customers"));
    setInput(ui, 'input[type="search"]', "ord");
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(ui.text().includes("orders"));
    assert.equal(ui.text().includes("customers"), false);
    await ui.clickLabel("缺口");
    text = ui.text();
    assert.ok(text.includes("可行动缺口"));
    assert.ok(text.includes("3 项"));
    assert.ok(text.includes("orders.amount"));
    assert.equal(text.includes("口径需要确认"), false);
    await ui.clickLabel("待复核候选");
    assert.ok(ui.text().includes("口径需要确认"));
  });
});

test("generation failure surfaces a visible error state", async () => {
  await withApp({ assets_generate: async () => { throw new Error("scan snapshot not found: x.json"); } }, async (ui) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("数字资产");
    await ui.clickLabel("一键生成数字资产");
    await new Promise((resolve) => setTimeout(resolve, 20));
    const text = ui.text();
    assert.ok(text.includes("生成失败"));
    assert.ok(text.includes("scan snapshot not found"));
  });
});

test("missing gap entries fall back to an honest summary pointing at gaps.json", async () => {
  const noGap = { ...assetsResult, gaps: undefined };
  await withApp({ assets_generate: async () => noGap }, async (ui) => {
    await setProjectRoot(ui, "E:/work/gov");
    await ui.clickLabel("数字资产");
    await ui.clickLabel("一键生成数字资产");
    await ui.clickLabel("缺口");
    const text = ui.text();
    assert.ok(text.includes("缺口明细暂未由后端返回"));
    assert.ok(text.includes("gaps.json"));
    assert.ok(text.includes("缺表注释"));
  });
});
