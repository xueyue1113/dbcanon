import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";

const sampleResult = {
  out_dir: "E:/work/dbcanon/assets",
  files: [
    "E:/work/dbcanon/assets/manifest.json",
    "E:/work/dbcanon/assets/llms.txt",
    "E:/work/dbcanon/assets/traps.md",
    "E:/work/dbcanon/assets/knowledge/tables/orders.md",
    "E:/work/dbcanon/assets/knowledge/tables/customers.md",
  ],
  manifest: {
    schema_version: "1",
    tool_version: "0.0.1",
    generated_at: "2026-12-10T00:00:00Z",
    elapsed_ms: 42,
    source: { kind: "connection", label: "demo", dialect: "sqlite" },
    counts: {
      tables: 2,
      views: 0,
      fields: 5,
      commented_fields: 3,
      missing_field_comments: 2,
      commented_tables: 1,
      missing_table_comments: 1,
      distinct_field_names: 4,
      cross_table_field_names: 1,
      concepts: 2,
      metrics: 1,
      issues: 1,
      gaps: 3,
    },
    files: [
      { path: "llms.txt", bytes: 420 },
      { path: "traps.md", bytes: 310 },
      { path: "knowledge/README.md", bytes: 200 },
      { path: "knowledge/tables/orders.md", bytes: 180 },
      { path: "knowledge/tables/customers.md", bytes: 150 },
    ],
    unrepresentable: [],
    notes: [],
  },
  gaps: {
    schema_version: "1",
    headline: 3,
    summary: {
      missing_table_comments: 1,
      missing_column_comments: 2,
      duplicate_table_names: 0,
      cross_table_field_names: 1,
      parse_failures: 0,
      source_failures: 0,
      metric_conflicts: 0,
      semantic_issues: 1,
      total: 4,
    },
    actionable: [
      {
        id: "gap-1",
        kind: "missing_column_comment",
        severity: "high",
        actionability: "actionable",
        subject: "orders.amount",
        detail: "Missing comment on orders.amount",
        count: 1,
        related: [],
      },
    ],
    review: [
      {
        id: "gap-2",
        kind: "cross_table_field_name",
        severity: "low",
        actionability: "review",
        subject: "amount",
        detail: "Verify canonical meaning across tables",
        count: 2,
        related: [],
      },
    ],
  },
};

const samplePreview = {
  out_dir: "E:/work/dbcanon/assets",
  files: [
    {
      key: "llms",
      path: "llms.txt",
      label: "llms.txt",
      content: "# dbcanon Context\nTables: orders, customers",
      bytes: 42,
      estimated_tokens: 11,
    },
    {
      key: "traps",
      path: "traps.md",
      label: "traps.md",
      content: "# Known Traps\n- orders.amount vs refunds.amount",
      bytes: 48,
      estimated_tokens: 12,
    },
  ],
};

function makeInvoke(overrides = {}) {
  const calls = [];
  const invoke = async (command, args) => {
    calls.push({ command, args });
    if (overrides[command]) return overrides[command](args);
    if (command === "connection_catalog") return [];
    if (command === "connection_list") return [];
    if (command === "connection_save") {
      return {
        connection: {
          id: "conn-1",
          name: args.input.name || "demo",
          type_key: args.input.driver,
          project_root: args.input.project_root,
          sqlite_path: args.input.sqlite_path,
          host: args.input.host,
          port: args.input.port,
          database: args.input.database,
          username: args.input.username,
          sql_directory: args.input.sql_directory,
          has_password: false,
          updated_at: "2026-12-10T00:00:00Z",
        },
      };
    }
    if (command === "assets_load") throw new Error("not generated yet");
    if (command === "assets_generate") return sampleResult;
    if (command === "context_preview") return samplePreview;
    if (command === "bootstrap_demo") {
      return {
        project_root: "E:/work/dbcanon/demo",
        sqlite_path: "E:/work/dbcanon/demo/demo.db",
        sql_directory: "E:/work/dbcanon/demo/queries",
        scan: {
          project_root: "E:/work/dbcanon/demo",
          registry: {
            schema_version: "1",
            concepts: [],
            field_mappings: [],
            metrics: [],
            issues: [],
            sources: [],
            coverage: { covered_tables: [], uncovered: [], failures: [] },
          },
          available_drivers: ["sqlite"],
          notes: [],
          snapshot: { tables: 2, views: 0, routines: 0, profiles: 2, sql_files: 2, failed_sql_files: 0 },
        },
        assets: sampleResult,
        preview: samplePreview,
      };
    }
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
  await ui.clickLabel("连接");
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

test("empty state launches built-in messy-demo in one click and previews llms.txt and traps.md", async () => {
  await withApp({}, async (ui, harness) => {
    ui.store.updateSettings({ lang: "en" });
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(ui.text().includes("Generate your digital assets"));
    await ui.clickLabel("Try messy-demo (30s)");
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(harness.calls.some((call) => call.command === "bootstrap_demo"));
    assert.ok(ui.text().includes("# dbcanon Context"));
    await ui.clickLabel("traps.md");
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(ui.text().includes("orders.amount vs refunds.amount"));
  });
});

test("generate context calls assets_generate, shows metrics, and filters fields and gaps", async () => {
  await withApp({}, async (ui, harness) => {
    ui.store.updateSettings({ lang: "en" });
    await setProjectRoot(ui, "E:/work/dbcanon");
    ui.store.setTab("publish");
    await new Promise((resolve) => setTimeout(resolve, 100));
    await ui.clickLabel("Generate Assets");
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(harness.calls.some((call) => call.command === "assets_generate"));
    assert.ok(ui.text().includes("60%"));
    assert.ok(ui.text().includes("dbcanon mcp"));
    await ui.clickLabel("Fields");
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(ui.text().includes("orders"));
    assert.ok(ui.text().includes("customers"));
    await ui.clickLabel("Gaps");
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(ui.text().includes("orders.amount"));
  });
});

test("assets generation errors display a visible alert", async () => {
  await withApp(
    {
      assets_generate: async () => {
        throw new Error("scan snapshot not found");
      },
    },
    async (ui) => {
      ui.store.updateSettings({ lang: "zh" });
      ui.store.assets.result = null;
      ui.store.assets.status = "idle";
      ui.store.assets.error = "";
      ui.store.assets.section = "generate";
      await new Promise((resolve) => setTimeout(resolve, 40));
      await setProjectRoot(ui, "E:/work/dbcanon");
      ui.store.setTab("publish");
      await ui.clickLabel("一键生成数字资产");
      await new Promise((resolve) => setTimeout(resolve, 40));
      assert.ok(ui.text().includes("生成失败"));
      assert.ok(ui.text().includes("scan snapshot not found"));
    },
  );
});
