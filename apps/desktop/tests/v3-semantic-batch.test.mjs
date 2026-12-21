import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";

const connection = {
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
};

function makeRow(table, column, status = "mismatch", resolved = null) {
  return {
    table,
    column,
    data_type: "varchar",
    comment: "状态",
    source: "source_comment",
    declared: [{ value: "1", label: "已支付" }],
    observed: [{ value: "0", count: 10 }, { value: "1", count: 2 }],
    null_samples: 0,
    unexpected: ["0"],
    missing: [],
    rule_issues: [],
    note: null,
    stats: { sampled: 12, non_null: 12, nulls: 0, empty: 0, distinct: 2, duplicates: 1, min_value: null, max_value: null, min_length: 1, max_length: 1 },
    rules: ["enum"],
    issue_key: `${table}.${column}`,
    signature: `sig-${table}-${column}`,
    status,
    resolved,
  };
}

function delay(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function waitFor(check, timeoutMs = 5000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (check()) return;
    await delay(40);
  }
  throw new Error("condition not met in time");
}

test("semantic result rows can be batch marked and reopened from the selection bar", { timeout: 30000 }, async () => {
  const rows = [makeRow("orders", "status"), makeRow("orders", "channel"), makeRow("orders", "name", "ok")];
  const calls = [];
  const view = () => ({
    report: {
      project_root: "E:/work/demo",
      generated_at: "2026-12-17T10:00:00Z",
      sample_rows: 200,
      full_table: false,
      max_tables: 30,
      queries: 1,
      sampled_tables: 1,
      checked_fields: rows.length,
      mismatch_fields: rows.filter((row) => row.status === "mismatch").length,
      resolved_fields: rows.filter((row) => row.status === "mismatch" && row.resolved).length,
      ok_fields: rows.filter((row) => row.status === "ok").length,
      info_fields: 0,
      unknown_fields: 0,
      rows,
    },
    changes: { new_keys: [], gone_keys: [] },
  });
  const invoke = async (command, args) => {
    calls.push({ command, args });
    const input = args?.input ?? {};
    if (command === "connection_list") return [connection];
    if (command === "catalog_overview") {
      return {
        ready: true,
        message: "",
        db_type: "sqlite",
        tables: [],
        counts: { tables: 0, views: 0, fields: 0, confirmed_fields: 0, covered_fields: 0, coverage_pct: 0, issues: 0, drafts_pending: 0 },
      };
    }
    if (command === "registry_summary") {
      return {
        status: "ready",
        message: "",
        project_root: "E:/work/demo",
        db_type: "sqlite",
        has_snapshot: true,
        total_fields: 0,
        confirmed: 0,
        pending: 0,
        batchable: 0,
        must_decide: 0,
        low_count: 0,
        decision_count: 0,
        concepts_total: 0,
        mappings_total: 0,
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
          ignored_groups: 0,
          ignored_fields: 0,
          confirmed_groups: 0,
          confirmed_fields: 0,
        },
      };
    }
    if (command === "semantic_report") return view();
    if (command === "semantic_checklist_text") {
      return {
        markdown: "# checklist",
        csv: "field\norders.status",
        ai_prompt: "prompt",
        directory: "E:/work/demo/semantic-check",
        markdown_path: "E:/work/demo/semantic-check/semantic-checklist.md",
        csv_path: "E:/work/demo/semantic-check/semantic-checklist.csv",
      };
    }
    if (command === "semantic_fields") return [];
    if (command === "semantic_resolve_batch") {
      const keys = new Set(input.items.map((item) => `${item.table}.${item.column}`));
      for (const row of rows) {
        if (keys.has(`${row.table}.${row.column}`)) row.resolved = input.action;
      }
      return view();
    }
    if (command === "semantic_reopen_batch") {
      const keys = new Set(input.items.map((item) => `${item.table}.${item.column}`));
      for (const row of rows) {
        if (keys.has(`${row.table}.${row.column}`)) row.resolved = null;
      }
      return view();
    }
    if (command === "project_status") {
      return { project_root: "E:/work/demo", has_snapshot: true, scanned_at: "2026-12-17T09:00:00Z", snapshot_bytes: 0, registry_bytes: 0, annotations_bytes: 0 };
    }
    if (command === "app_version") return { version: "0.0.32", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "export_inventory") return { ready: false, message: "none", files: [] };
    if (command === "connection_catalog") return [];
    if (command === "gate_status") return null;
    if (command === "patrol_ledger") return [];
    return null;
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.host.querySelectorAll(".semantic-row").length === 3);
    await waitFor(() => ui.host.querySelector(".semantic-batch-bar") !== null);
    const bar = () => ui.host.querySelector(".semantic-batch-bar");
    assert.ok(bar().textContent.includes("全选当前筛选的 2 条取值超出注释字段"));
    assert.ok(bar().textContent.includes("已选 0 条"));
    const batchButtons = () => [...bar().querySelectorAll("button")];
    const findBatch = (label) => batchButtons().find((node) => node.textContent.includes(label));
    assert.equal(findBatch("标记已复核").disabled, true);
    assert.equal(findBatch("恢复为待复核").disabled, true);

    bar().querySelector(".semantic-batch-check input").click();
    await waitFor(() => bar().textContent.includes("已选 2 条"));
    assert.equal(findBatch("标记已复核").disabled, false);
    assert.ok(findBatch("标记已复核").textContent.includes("(2)"));
    findBatch("标记已复核").click();
    await waitFor(() => calls.some((item) => item.command === "semantic_resolve_batch"));
    const resolveCall = calls.find((item) => item.command === "semantic_resolve_batch");
    assert.equal(resolveCall.args.input.action, "confirmed");
    assert.deepEqual(
      resolveCall.args.input.items.map((item) => `${item.table}.${item.column}`).sort(),
      ["orders.channel", "orders.status"],
    );
    await waitFor(() => ui.host.querySelectorAll(".semantic-row.is-resolved").length === 2);
    await waitFor(() => bar().textContent.includes("已选 0 条"));
    assert.equal(findBatch("标记已复核").disabled, true);

    const resolvedRow = [...ui.host.querySelectorAll(".semantic-row")].find((node) =>
      node.textContent.includes("orders.status"),
    );
    resolvedRow.querySelector(".semantic-row-check input").click();
    await waitFor(() => bar().textContent.includes("已选 1 条"));
    const reopen = findBatch("恢复为待复核");
    assert.ok(reopen);
    assert.equal(reopen.disabled, false);
    assert.ok(reopen.textContent.includes("(1)"));
    reopen.click();
    await waitFor(() => calls.some((item) => item.command === "semantic_reopen_batch"));
    const reopenCall = calls.find((item) => item.command === "semantic_reopen_batch");
    assert.deepEqual(reopenCall.args.input.items, [{ table: "orders", column: "status" }]);
    await waitFor(() => ui.host.querySelectorAll(".semantic-row.is-resolved").length === 1);
  } finally {
    await ui.cleanup();
  }
});
