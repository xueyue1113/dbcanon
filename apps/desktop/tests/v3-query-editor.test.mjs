import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";
import { tokenizeSql } from "../src/v3/sqlHighlight.ts";
import { applyCompletion, buildSqlCatalog, completionCandidates, extractAliases, getWordContext } from "../src/v3/sqlCompletion.ts";
import { hasKey, translate } from "../src/v3/i18n.ts";

const tables = [
  { name: "orders", schema: "main", kind: "table", comment: "订单", prefix: "", column_count: 2, confirmed_count: 0, missing_count: 0, issue_count: 0 },
  { name: "customers", schema: "main", kind: "table", comment: "客户", prefix: "", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
];

const fields = [
  { table: "orders", schema: "main", table_kind: "table", name: "id", data_type: "bigint", nullable: false, primary_key: true, unique: true, source_comment: "订单主键", comment_source: "database", concept_id: null, concept_name: null, status: "pending", draft_state: "none", draft_comment: null, confirmed_note: null, meaning: "", missing: false },
  { table: "orders", schema: "main", table_kind: "table", name: "customer_id", data_type: "bigint", nullable: false, primary_key: false, unique: false, source_comment: null, comment_source: null, concept_id: null, concept_name: null, status: "pending", draft_state: "none", draft_comment: null, confirmed_note: null, meaning: "", missing: true },
  { table: "customers", schema: "main", table_kind: "table", name: "cust_id", data_type: "bigint", nullable: false, primary_key: true, unique: true, source_comment: null, comment_source: null, concept_id: null, concept_name: null, status: "pending", draft_state: "none", draft_comment: null, confirmed_note: null, meaning: "", missing: true },
];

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
  must_decide: 0,
  low_count: 0,
  decision_count: 0,
  concepts_total: 0,
  mappings_total: 3,
  metrics_total: 0,
  issues_total: 0,
  actionable_total: 0,
  concept_groups: 0,
  hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
  coverage: { covered_tables: [], uncovered: [], failures: [] },
  sources: [],
  group_facets: {
    all_groups: 2,
    all_fields: 3,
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
  },
};

function makeInvoke() {
  const calls = [];
  const payloads = [];
  const invoke = async (command, args) => {
    calls.push(command);
    payloads.push(args);
    if (command === "connection_list") {
      return [{ id: "conn-1", name: "demo", type_key: "sqlite", project_root: "E:/work/demo", host: null, port: null, database: null, username: null, sqlite_path: "demo.db", sql_directory: null, ssl: false, read_only: true, save_password: false, has_password: false, created_at: "", updated_at: "2026-12-15T02:00:00Z" }];
    }
    if (command === "catalog_overview") {
      return {
        ready: true,
        message: "",
        db_type: "sqlite",
        tables,
        counts: { tables: 2, views: 0, fields: 3, confirmed_fields: 0, covered_fields: 0, coverage_pct: 0, issues: 0, drafts_pending: 0 },
      };
    }
    if (command === "catalog_fields") {
      const offset = args?.input?.offset ?? 0;
      const limit = args?.input?.limit ?? 60;
      return { total: fields.length, matched: fields.length, offset, limit, rows: fields.slice(offset, offset + limit) };
    }
    if (command === "registry_summary") return summary;
    if (command === "patrol_ledger") return [];
    if (command === "gate_status") {
      return { passed: true, metrics: { total_tables: 2, total_views: 0, total_columns: 3, documented_columns: 1, comment_coverage_pct: 33.3, missing_columns: 2, missing_tables: 0, missing_views: 0, conflicts: 0, open_issues: 0, stale_days: 0, scanned_at: "2026-12-15T02:00:00Z" }, checks: [] };
    }
    if (command === "project_status") {
      return { project_root: "E:/work/demo", has_snapshot: true, scanned_at: "2026-12-15T02:00:00Z", snapshot_bytes: 1024, registry_bytes: 2048, annotations_bytes: 64 };
    }
    if (command === "export_inventory") return { ready: false, message: "", files: [] };
    if (command === "query_history_list") return { entries: [] };
    if (command === "saved_sql_list") return [];
    if (command === "app_version") return { version: "0.0.19", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "query_execute") {
      const input = args?.input ?? {};
      const sql = input.sql ?? "";
      if (sql.toLowerCase().includes("boom")) {
        return {
          execution_id: input.execution_id,
          status: "failed",
          result: null,
          error: { kind: "database", message: "database is locked" },
          audit: { id: "h2", executed_at: "2026-12-15T02:00:00Z", execution_id: input.execution_id, db_type: "sqlite", connection_name: "demo", database: null, sql, sql_digest: "sha256:x", source: "adhoc", success: false, error_kind: "database", rows_returned: 0, truncation: null, elapsed_ms: 4 },
        };
      }
      if (sql.toLowerCase().includes("limit")) {
        return {
          execution_id: input.execution_id,
          status: "failed",
          result: null,
          error: {
            kind: "validation",
            message: "read-only SQL validation failed: LIMIT/FETCH inside a subquery is not allowed",
            code: "limit_in_subquery",
            suggestion: "Move LIMIT/FETCH to the outermost query, or rank inside the subquery with ROW_NUMBER() OVER (...) and filter outside it",
          },
          audit: { id: "h1", executed_at: "2026-12-15T02:00:00Z", execution_id: input.execution_id, db_type: "sqlite", connection_name: "demo", database: null, sql, sql_digest: "sha256:x", source: "adhoc", success: false, error_kind: "validation", rows_returned: 0, truncation: null, elapsed_ms: 2 },
        };
      }
      return {
        execution_id: input.execution_id,
        status: "succeeded",
        result: { columns: [{ name: "id", data_type: "bigint" }], rows: [[1]], truncation: "none", elapsed_ms: 1, has_more: false },
        error: null,
        audit: { id: "h0", executed_at: "2026-12-15T02:00:00Z", execution_id: input.execution_id, db_type: "sqlite", connection_name: "demo", database: null, sql, sql_digest: "sha256:x", source: "adhoc", success: true, error_kind: null, rows_returned: 1, truncation: null, elapsed_ms: 1 },
      };
    }
    if (command === "connection_catalog") return [];
    return null;
  };
  invoke.calls = calls;
  invoke.payloads = payloads;
  return invoke;
}

async function waitFor(ui, needle, timeoutMs = 3000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (ui.text().includes(needle)) return;
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  throw new Error(`text not found in time: ${needle}`);
}

async function waitUntil(check, timeoutMs = 3000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  throw new Error("condition not met in time");
}

function setEditor(ui, value, caret = value.length) {
  const editor = ui.host.querySelector("textarea");
  editor.value = value;
  editor.setSelectionRange(caret, caret);
  editor.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
  return editor;
}

function keydown(ui, editor, init) {
  const event = new ui.window.KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  editor.dispatchEvent(event);
  return event;
}

test("sql tokenizer highlights clauses literals and comments without changing text", () => {
  const sql = "select id, 'abc' as label, 42 from orders -- note\nwhere id >= 1 limit 5";
  const tokens = tokenizeSql(sql);
  assert.equal(tokens.map((token) => token.text).join(""), sql);
  assert.ok(tokens.some((token) => token.kind === "keyword" && token.text === "select"));
  assert.ok(tokens.some((token) => token.kind === "keyword" && token.text === "limit"));
  assert.ok(tokens.some((token) => token.kind === "string" && token.text === "'abc'"));
  assert.ok(tokens.some((token) => token.kind === "number" && token.text === "42"));
  assert.ok(tokens.some((token) => token.kind === "comment" && token.text === "-- note"));
  const fn = tokenizeSql("select row_number() over (partition by k order by ts) from orders");
  assert.ok(fn.some((token) => token.kind === "function" && token.text === "row_number"));
});

test("sql completion builds table column and alias candidates", () => {
  const catalog = buildSqlCatalog(tables, [
    { table: "orders", name: "id", data_type: "bigint" },
    { table: "orders", name: "customer_id", data_type: "bigint" },
    { table: "customers", name: "cust_id", data_type: "bigint" },
  ]);
  const tableResult = completionCandidates({ sql: "select * from ord", caret: 17, catalog });
  assert.ok(tableResult);
  assert.equal(tableResult.items[0].kind, "table");
  assert.equal(tableResult.items[0].label, "orders");
  assert.equal(tableResult.start, 14);
  assert.equal(tableResult.end, 17);
  const keywordResult = completionCandidates({ sql: "sel", caret: 3, catalog });
  assert.ok(keywordResult);
  assert.ok(keywordResult.items.some((item) => item.kind === "keyword" && item.label === "SELECT"));
  const qualified = completionCandidates({ sql: "select o. from orders o", caret: 9, catalog });
  assert.ok(qualified);
  assert.deepEqual(qualified.items.map((item) => item.label), ["id", "customer_id"]);
  const customerQualified = completionCandidates({ sql: "select customers. from customers", caret: 17, catalog });
  assert.ok(customerQualified);
  assert.deepEqual(customerQualified.items.map((item) => item.label), ["cust_id"]);
  const aliases = extractAliases("SELECT * FROM orders AS o JOIN customers c ON o.customer_id = c.cust_id");
  assert.equal(aliases.get("o"), "orders");
  assert.equal(aliases.get("c"), "customers");
  const context = getWordContext("select ord.id from orders", 11);
  assert.equal(context.qualifier, "ord");
  assert.equal(context.word, "");
  assert.equal(context.start, 11);
  const applied = applyCompletion("select * from ord", 14, 17, "orders");
  assert.equal(applied.sql, "select * from orders");
  assert.equal(applied.caret, 20);
  const manual = completionCandidates({ sql: "select ", caret: 7, catalog, manual: true });
  assert.ok(manual);
  assert.ok(manual.items.some((item) => item.kind === "table" && item.label === "orders"));
});

test("query editor copy exists in both languages", () => {
  for (const key of [
    "completionTable",
    "completionColumn",
    "completionKeyword",
    "queryErrorTitle",
    "queryErrorLimitInSubqueryTitle",
    "queryErrorLimitInSubqueryHint",
    "queryErrorLimitInSubquerySuggestion",
  ]) {
    assert.ok(hasKey(key), key);
  }
  assert.ok(translate("zh", "queryErrorLimitInSubqueryHint").includes("只读安全"));
  assert.ok(translate("en", "queryErrorLimitInSubqueryHint").includes("read-only"));
  assert.ok(translate("zh", "queryErrorLimitInSubquerySuggestion").includes("ROW_NUMBER() OVER"));
  assert.ok(translate("en", "queryErrorLimitInSubquerySuggestion").includes("ROW_NUMBER() OVER"));
});

test("query editor highlights sql and completes tables columns and keywords", async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(ui, "数据资产总览");
    await ui.clickLabel("只读查询");
    await waitFor(ui, "只读校验通过");
    const editor = setEditor(ui, "select * from ord");
    await waitUntil(() => ui.host.querySelector(".sql-highlight .sql-tok-keyword") !== null);
    assert.equal(ui.host.querySelector(".sql-highlight").textContent, "select * from ord");
    await waitUntil(() => ui.host.querySelector(".sql-completion-menu") !== null);
    const menu = ui.host.querySelector(".sql-completion-menu");
    assert.ok(menu.textContent.includes("orders"));
    const before = invoke.calls.filter((command) => command === "query_execute").length;
    keydown(ui, editor, { key: "Enter" });
    await waitUntil(() => editor.value === "select * from orders");
    await waitUntil(() => ui.host.querySelector(".sql-completion-menu") === null);
    assert.equal(invoke.calls.filter((command) => command === "query_execute").length, before);
    setEditor(ui, "select * from orders where orders.");
    await waitUntil(() => ui.host.querySelector(".sql-completion-menu") !== null);
    const qualifiedMenu = ui.host.querySelector(".sql-completion-menu");
    assert.ok(qualifiedMenu.textContent.includes("id"));
    assert.ok(qualifiedMenu.textContent.includes("customer_id"));
    assert.equal(qualifiedMenu.textContent.includes("cust_id"), false);
    keydown(ui, editor, { key: "Tab" });
    await waitUntil(() => editor.value === "select * from orders where orders.id");
    keydown(ui, editor, { key: "Enter", ctrlKey: true });
    await waitUntil(() => invoke.calls.filter((command) => command === "query_execute").length === before + 1);
    const last = invoke.payloads[invoke.payloads.length - 1];
    assert.equal(last.input.sql, "select * from orders where orders.id");
  } finally {
    await ui.cleanup();
  }
});

test("query page shows localized limit-in-subquery explanation and code suggestion", async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(ui, "数据资产总览");
    await ui.clickLabel("只读查询");
    await waitFor(ui, "只读校验通过");
    setEditor(ui, "select * from (select id from orders limit 5) x");
    await new Promise((resolve) => setTimeout(resolve, 40));
    await ui.clickLabel("执行");
    await waitFor(ui, "子查询里不能写 LIMIT / FETCH");
    assert.ok(ui.host.querySelector(".query-error-box"));
    assert.ok(ui.text().includes("为保证只读安全"));
    const suggestion = ui.host.querySelector(".query-error-suggestion");
    assert.ok(suggestion);
    assert.ok(suggestion.textContent.includes("ROW_NUMBER() OVER"));
    assert.ok(suggestion.querySelector("code"));
    assert.equal(ui.text().includes("LIMIT/FETCH inside a subquery is not allowed"), false);
    await new Promise((resolve) => setTimeout(resolve, 40));
    setEditor(ui, "select boom");
    await new Promise((resolve) => setTimeout(resolve, 40));
    await ui.clickLabel("执行");
    await waitFor(ui, "database is locked");
    assert.ok(ui.host.querySelector(".query-error-message"));
    assert.equal(ui.host.querySelector(".query-error-suggestion"), null);
  } finally {
    await ui.cleanup();
  }
});
