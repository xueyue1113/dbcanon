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


const registry = {
  schema_version: "1",
  concepts: [
    { id: "concept_amount", name: "Order Amount", kind: "measure", entity: "orders", definition: "Gross amount", aliases: [], status: "suggested", confidence: 0.8 },
    { id: "concept_name", name: "Customer Name", kind: "dimension", entity: "customers", definition: null, aliases: [], status: "suggested", confidence: 0.6 },
  ],
  field_mappings: [
    {
      field: { table: "orders", column: "amount" },
      concept_id: "concept_amount",
      status: "suggested",
      confidence: 0.7,
      evidence: [
        { kind: "sql", summary: "From orders query", source: "queries/orders.sql", score: 0.7, data_verified: true },
      ],
    },
  ],
  metrics: [],
  issues: [
    {
      id: "issue_conflict",
      kind: "metric_conflict",
      severity: "high",
      evidence: [{ kind: "sql", summary: "Two conflicting definitions", source: null, score: null, data_verified: false }],
      status: "Conflict",
      source: "core",
    },
  ],
  sources: [],
  coverage: { covered_tables: [], uncovered: [], failures: [] },
};

const publishResult = {
  directory: "E:/work/dbcanon/knowledge",
  files: ["E:/work/dbcanon/knowledge/README.md"],
  confirmed_fields: 1,
  resolved_issues: 1,
  open_issues: 0,
  notes: [],
};

function makeInvoke(overrides = {}) {
  const calls = [];
  let current = structuredClone(registry);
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
    if (command === "load_registry") return registryOutcome(current);
    if (command === "confirm_mappings_batch") {
      current = {
        ...current,
        field_mappings: current.field_mappings.map((item) => ({
          ...item,
          status: "Confirmed",
        })),
      };
      return current;
    }
    if (command === "resolve_issue") {
      current = {
        ...current,
        issues: current.issues.map((item) =>
          item.id === args.input.issue_id ? { ...item, status: "Confirmed" } : item,
        ),
      };
      return current;
    }
    if (command === "publish_dictionary") return publishResult;
    if (command === "context_preview") return { out_dir: "E:/work/dbcanon/assets", files: [] };
    if (command === "assets_load") throw new Error("not generated yet");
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
  await ui.clickLabel("Connections");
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

test("triage inbox resolves conflicts, batch-confirms concepts, and publishes context", async () => {
  await withApp({}, async (ui, harness) => {
    await setProjectRoot(ui, "E:/work/dbcanon");
    await ui.clickLabel("Open Registry");
    await new Promise((resolve) => setTimeout(resolve, 40));
    await ui.clickLabel("Triage");
    await ui.clickLabel("Inbox");
    await new Promise((resolve) => setTimeout(resolve, 40));
    const text = ui.text();
    assert.ok(text.includes("Confirmed canon"));
    assert.ok(text.includes("Metric definition conflict"));
    await ui.clickLabel("Resolve");
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(harness.calls.some((call) => call.command === "resolve_issue"));
    await ui.clickLabel("Concepts (1)");
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(ui.text().includes("Order Amount"));
    await ui.clickLabel("Confirm all fields in concept");
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(harness.calls.some((call) => call.command === "confirm_mappings_batch"));
    assert.ok(ui.text().includes("1 / 1"));
    await ui.clickLabel("Publish Context");
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(harness.calls.some((call) => call.command === "publish_dictionary"));
    assert.ok(ui.text().includes("E:/work/dbcanon/knowledge"));
  });
});
