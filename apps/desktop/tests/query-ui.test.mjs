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


function digest(sql) {
  return `sha256:${sql.replace(/\s+/g, " ").trim()}`;
}

function makeInvoke(state) {
  const calls = [];
  const invoke = async (command, args) => {
    calls.push({ command, args });
    if (command === "scan") return state.scan;
    if (command === "load_registry") return registryOutcome(state.registry);
    if (command === "confirm_concept") return state.registry;
    if (command === "export_report") return state.export;
    if (command === "query_execute") return state.execute(args.input);
    if (command === "query_cancel") return state.cancel(args.input);
    if (command === "query_history_list") return { entries: state.history, next_cursor: null };
    if (command === "saved_sql_list") return state.savedList;
    if (command === "saved_sql_save") {
      state.savedList.push({ path: args.input.path ?? "queries/new.sql", title: "new.sql", updated_at: "2026-01-01", target: args.input.target });
      return { path: args.input.path ?? "queries/new.sql" };
    }
    if (command === "saved_sql_open") return state.savedOpen;
    throw new Error(`unexpected command ${command}`);
  };
  return { calls, invoke };
}

const registry = {
  schema_version: "1",
  concepts: [],
  field_mappings: [],
  metrics: [],
  issues: [],
  sources: [],
  coverage: { covered_tables: ["orders"], uncovered: [], failures: [] },
};

const baseState = () => ({
  scan: { project_root: "E:/work/gov", registry, snapshot: { tables: 1, views: 0, routines: 0, profiles: 0, sql_files: 1, failed_sql_files: 0 }, available_drivers: ["sqlite"], notes: [] },
  registry,
  export: { project_root: "E:/work/gov", directory: "out", files: [] },
  execute: (input) => ({
    execution_id: input.execution_id,
    status: "succeeded",
    result: {
      columns: [{ name: "id", data_type: "INTEGER" }, { name: "note", data_type: "TEXT" }],
      rows: [
        [{ kind: "number", value: 1 }, { kind: "null" }],
        [{ kind: "number", value: 2 }, { kind: "text", value: "" }],
      ],
      truncation: "max_rows",
      elapsed_ms: 21,
      has_more: true,
    },
    error: null,
    audit: {
      id: input.execution_id,
      executed_at: "2026-01-01",
      execution_id: input.execution_id,
      db_type: input.target.db_type,
      connection_name: input.target.connection_name,
      database: input.target.database,
      sql: input.sql,
      sql_digest: digest(input.sql),
      source: input.source,
      success: true,
      error_kind: null,
      rows_returned: 2,
      truncation: "max_rows",
      elapsed_ms: 21,
    },
  }),
  cancel: () => ({ requested: true, terminal: false, database_terminal: null }),
  history: [{
    id: "h1",
    executed_at: "2026-01-01",
    execution_id: "old-1",
    db_type: "sqlite",
    connection_name: "demo.db",
    database: null,
    sql: "SELECT 77",
    sql_digest: digest("SELECT 77"),
    source: "adhoc",
    success: true,
    error_kind: null,
    rows_returned: 1,
    truncation: "none",
    elapsed_ms: 3,
  }],
  savedList: [],
  savedOpen: { path: "queries/a.sql", title: "a.sql", sql: "SELECT 9", target: { db_type: "sqlite", connection_name: "demo.db", database: null, sqlite_path: "demo.db", host: null, port: null, username: null } },
});

async function withApp(run, overrides = {}) {
  const state = { ...baseState(), ...overrides };
  const harness = makeInvoke(state);
  for (const key of [
    "dbcanon.desktop.query.drafts",
    "dbcanon.desktop.query.limits",
    "dbcanon.desktop.connection",
    "dbcanon.desktop.settings",
    "gov.desktop.query.drafts",
    "gov.desktop.query.limits",
    "gov.desktop.connection",
    "gov.desktop.settings",
  ]) {
    globalThis.localStorage.removeItem(key);
  }
  const ui = await mountApp(harness.invoke);
  try {
    ui.store.updateSettings({ lang: "en" });
    await new Promise((resolve) => setTimeout(resolve, 40));
    await run(ui, harness, state);
  } finally {
    await ui.cleanup();
  }
}

const tick = () => new Promise((resolve) => setTimeout(resolve, 30));

async function enterQuery(ui) {
  ui.store.setTab("query");
    await new Promise((resolve) => setTimeout(resolve, 100));
  await tick();
}

function setSql(ui, sql) {
  const area = ui.host.querySelector(".editor-input");
  if (!area) throw new Error("editor not found");
  area.value = sql;
  area.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
}

function activeTabTitle(ui) {
  const tab = ui.host.querySelector(".query-tab.active .query-tab-name");
  return tab?.textContent.trim() ?? null;
}

test("query workbench renders editor, result table and separates query selection from governance selection", async () => {
  await withApp(async (ui, harness) => {
    await enterQuery(ui);
    assert.ok(ui.host.querySelector(".sql-editor"));
    assert.ok(ui.host.querySelector(".editor-input"));
    assert.ok(ui.host.querySelector(".query-tabs"));
    assert.ok(ui.text().includes("执行详情"));
    assert.ok(ui.text().includes("语义证据"));
    setSql(ui, "SELECT 1");
    await tick();
    await ui.clickLabel("执行");
    const execute = harness.calls.find((call) => call.command === "query_execute");
    assert.ok(execute);
    assert.deepEqual(Object.keys(execute.args), ["input"]);
    assert.equal(execute.args.input.sql, "SELECT 1");
    assert.equal(execute.args.input.target.db_type, "sqlite");
    await tick();
    assert.ok(ui.host.querySelector(".result-table"));
    assert.ok(ui.text().includes("截断：达到行数上限"));
    const cells = [...ui.host.querySelectorAll(".result-table td")].map((cell) => cell.textContent.trim());
    assert.ok(cells.includes("NULL"));
    assert.ok(cells.includes(""));
    await ui.clickLabel("语义证据");
    assert.ok(ui.host.querySelector(".inspector-pane"));
    assert.ok(!ui.host.querySelector(".inspector-pane").textContent.includes("订单金额"));
  });
});

test("multiple query tabs keep independent results in the UI", async () => {
  await withApp(async (ui, harness) => {
    await enterQuery(ui);
    setSql(ui, "SELECT 1");
    await tick();
    await ui.clickLabel("执行");
    await tick();
    assert.ok(ui.host.querySelector(".result-table"));
    const firstTitle = activeTabTitle(ui);
    await ui.clickLabel("＋");
    await tick();
    const secondTitle = activeTabTitle(ui);
    assert.notEqual(secondTitle, firstTitle);
    assert.equal(ui.host.querySelector(".editor-input").value, "");
    assert.ok(!ui.host.querySelector(".result-table"));
    setSql(ui, "SELECT 2");
    await tick();
    await ui.clickLabel("执行");
    await tick();
    assert.ok(ui.host.querySelector(".result-table"));
    const calls = harness.calls.filter((call) => call.command === "query_execute");
    assert.equal(calls.length, 2);
    assert.notEqual(calls[0].args.input.execution_id, calls[1].args.input.execution_id);
    assert.equal(ui.host.querySelectorAll(".query-tab").length, 2);
    await ui.clickLabel(firstTitle);
    assert.ok(ui.host.querySelector(".result-table"));
    assert.equal(ui.host.querySelector(".editor-input").value, "SELECT 1");
  });
});

test("saved SQL, governance flag and history restoration work in the UI", async () => {
  await withApp(async (ui, harness) => {
    await ui.clickLabel("连接");
    const root = ui.host.querySelector("#project-root");
    root.value = "E:/work/gov";
    root.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await ui.clickLabel("保存连接");
    await enterQuery(ui);
    setSql(ui, "SELECT 5");
    await tick();
    await ui.clickLabel("保存 SQL");
    await tick();
    const save = harness.calls.find((call) => call.command === "saved_sql_save");
    assert.ok(save);
    assert.equal(save.args.input.include_in_governance, true);
    assert.equal(save.args.input.sql, "SELECT 5");
    const executionTab = [...ui.host.querySelectorAll(".context-switch button")].find((button) => button.textContent.trim() === "执行详情");
    assert.ok(executionTab);
    executionTab.click();
    await tick();
    await ui.clickLabel("刷新历史");
    await tick();
    const historyButton = [...ui.host.querySelectorAll(".side-list button")].find((button) => button.textContent.includes(digest("SELECT 77").slice(-8)));
    assert.ok(historyButton);
    historyButton.click();
    await tick();
    assert.equal(ui.host.querySelector(".editor-input").value, "SELECT 77");
    assert.ok(!ui.host.querySelector(".result-table"));
    await ui.clickLabel("刷新列表");
    await tick();
    assert.ok(ui.text().includes("new.sql"));
  });
});
