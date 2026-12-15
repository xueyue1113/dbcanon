import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import { makeRegistryPageMock } from "./support/registry-mock.mjs";
import "./support/ts-loader.mjs";

const catalog = {
  ready: true,
  message: "",
  db_type: "sqlite",
  tables: [],
  counts: { tables: 0, views: 0, fields: 0, confirmed_fields: 0, covered_fields: 0, coverage_pct: 0, issues: 0, drafts_pending: 0 },
};

const summary = {
  status: "ready",
  message: "",
  project_root: "E:/work/demo",
  db_type: "sqlite",
  has_snapshot: true,
  total_fields: 3,
  confirmed: 0,
  pending: 3,
  batchable: 0,
  must_decide: 2,
  low_count: 0,
  decision_count: 0,
  concepts_total: 0,
  mappings_total: 3,
  metrics_total: 0,
  issues_total: 1,
  actionable_total: 1,
  concept_groups: 0,
  hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
  coverage: { covered_tables: [], uncovered: [], failures: [] },
  sources: [],
  group_facets: {
    all_groups: 1,
    all_fields: 3,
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

function makeRegistry() {
  const mapping = (table, comment, status = "Inferred", evidence = []) => ({
    field: { table, column: "id" },
    concept_id: null,
    status,
    confidence: null,
    evidence,
    draft: { state: "prefill", rule: "source_comment", comment, prefill: true, needs_translation: false },
  });
  return {
    schema_version: "1",
    concepts: [],
    field_mappings: [mapping("orders", "自增长主键"), mapping("order_items", "行号")],
    metrics: [],
    issues: [
      {
        id: "issue_conflict_id",
        kind: "naming_conflict",
        severity: "medium",
        status: "Conflict",
        source: null,
        evidence: [{ kind: "naming_conflict", summary: "字段名 id 在多张表中含义不一致", source: null, score: null, data_verified: false }],
      },
    ],
    sources: [],
    coverage: { covered_tables: [], uncovered: [], failures: [] },
  };
}

function makeInvoke() {
  const calls = [];
  const confirmed = [];
  const registry = makeRegistry();
  const invoke = async (command, args) => {
    calls.push(command);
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
          updated_at: "",
        },
      ];
    }
    if (command === "catalog_overview") return catalog;
    if (command === "catalog_fields") return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    if (command === "registry_summary") return summary;
    if (command === "registry_page") return makeRegistryPageMock(registry)(command, args);
    if (command === "confirm_group") {
      confirmed.push({ column: args.input.column, meaning: args.input.meaning, actor: args.input.actor });
      for (const mapping of registry.field_mappings) {
        if (mapping.field.column !== args.input.column) continue;
        mapping.status = "Confirmed";
        mapping.evidence = [
          { kind: "manual_confirmation", summary: args.input.meaning, source: "manual", score: null, data_verified: false },
          { kind: "manual_confirmation_actor", summary: "测试员 · 2026-12-15T08:00:00Z", source: "manual", score: null, data_verified: false },
        ];
      }
      return summary;
    }
    if (command === "app_version") return { version: "0.0.8", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "project_status") {
      return { project_root: "E:/work/demo", has_snapshot: true, scanned_at: "2026-12-14T02:00:00Z", snapshot_bytes: 0, registry_bytes: 0, annotations_bytes: 0 };
    }
    if (command === "gate_status") return null;
    if (command === "patrol_ledger") return [];
    if (command === "update_check") return { current: "0.0.8", latest: null, notes: null, published: null, available: false };
    if (command === "export_inventory") return { ready: false, message: "none", files: [] };
    if (command === "connection_catalog") return [];
    return null;
  };
  invoke.calls = calls;
  invoke.confirmed = confirmed;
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

test("issue meaning selection locks other options and keeps the confirmed choice highlighted", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("问题清单");
    await waitFor(() => ui.text().includes("按字段名成组裁决"));
    await waitFor(() => ui.host.querySelectorAll(".meaning-option").length >= 3);

    const options = () => [...ui.host.querySelectorAll(".meaning-option")];
    const presets = () => options().filter((node) => !node.classList.contains("meaning-custom"));
    const custom = () => ui.host.querySelector(".meaning-custom");
    const confirm = () => ui.host.querySelector(".meaning-confirm-bar .btn");

    assert.equal(presets().length, 2);
    assert.deepEqual(
      [...presets()[0].querySelectorAll(".table-chip")].map((node) => node.textContent.trim()),
      ["orders"],
    );
    assert.deepEqual(
      [...presets()[1].querySelectorAll(".table-chip")].map((node) => node.textContent.trim()),
      ["order_items"],
    );
    assert.deepEqual(
      [...custom().querySelectorAll(".table-chip")].map((node) => node.textContent.trim()),
      ["order_items", "orders"],
    );
    assert.ok(options().every((node) => !node.classList.contains("selected")));
    assert.ok(options().every((node) => !node.querySelector(".meaning-radio").disabled));
    assert.equal(confirm().disabled, true);

    presets()[1].querySelector(".meaning-radio").click();
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(presets()[1].classList.contains("selected"));
    assert.ok(presets()[0].classList.contains("muted"));
    assert.equal(presets()[0].querySelector(".meaning-radio").disabled, true);
    assert.ok(custom().classList.contains("muted"));
    assert.equal(custom().querySelector(".meaning-radio").disabled, true);
    assert.equal(confirm().disabled, false);

    confirm().click();
    await waitFor(() => invoke.confirmed.length === 1);
    assert.deepEqual(invoke.confirmed[0], { column: "id", meaning: "行号", actor: "" });
    await waitFor(() => ui.host.querySelector(".meaning-confirm-bar") === null);
    await waitFor(() => ui.host.querySelectorAll("[data-noop]").length === 0);
    await new Promise((resolve) => setTimeout(resolve, 80));

    assert.ok(presets()[1].classList.contains("selected"));
    assert.ok(presets()[1].textContent.includes("人工已确认"));
    assert.ok(presets()[0].classList.contains("muted"));
    assert.equal(presets()[0].querySelector(".meaning-radio").disabled, true);
    assert.ok(custom().classList.contains("muted"));
    assert.equal(custom().querySelector(".meaning-radio").disabled, true);
    assert.equal(ui.host.querySelector(".meaning-confirm-bar"), null);
  } finally {
    await ui.cleanup();
  }
});
