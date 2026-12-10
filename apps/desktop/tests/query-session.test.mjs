import assert from "node:assert/strict";
import test from "node:test";
import { Window } from "happy-dom";
import "./support/ts-loader.mjs";
import { createQuerySession } from "../src/stores/query-session.ts";
import {
  createMockQueryBackend,
  defaultMockResult,
  outcomeCancelled,
  outcomeFailed,
  outcomeSucceeded,
  targetFromForm,
} from "../src/api/query-mock.ts";

const testWindow = new Window({ url: "http://localhost/" });
globalThis.window = testWindow;
globalThis.localStorage = testWindow.localStorage;

const form = {
  driver: "sqlite",
  sqlite_path: "fixtures/demo.db",
  database: "",
  host: "",
  port: 9030,
  username: "",
  project_root: "E:/work/gov",
  sql_directory: "",
  with_profile: false,
};

function setup() {
  localStorage.clear();
  const backend = createMockQueryBackend();
  const session = createQuerySession(backend);
  return { session, backend, target: targetFromForm(form) };
}

function requestFor(tab, session, sql = tab.sql) {
  return {
    execution_id: tab.execution_id,
    target: tab.target,
    sql,
    limits: session.limits,
    source: "adhoc",
  };
}

function succeeded(request, patch = {}) {
  return outcomeSucceeded(request, { ...defaultMockResult(request), ...patch });
}

test("new tabs are independent and switching does not share result or sql", async () => {
  const { session, backend } = setup();
  const first = session.activeTab();
  session.setSql(first.id, "SELECT 1");
  session.setTarget(first.id, form);
  const second = session.newTab({ sql: "SELECT 2" });
  session.setTarget(second.id, { ...form, sqlite_path: "fixtures/other.db" });
  assert.equal(session.tabs.length, 2);
  assert.notEqual(first.id, second.id);
  assert.equal(session.findTab(first.id).sql, "SELECT 1");
  assert.equal(session.findTab(second.id).sql, "SELECT 2");
  assert.notDeepEqual(session.findTab(first.id).target, session.findTab(second.id).target);
  session.selectTab(first.id);
  assert.equal(session.activeTab().id, first.id);
  const pending = session.execute({ projectRoot: "E:/work/gov" });
  backend.setOutcome(first.execution_id, succeeded(requestFor(first, session)));
  await pending;
  assert.ok(session.findTab(first.id).result);
  assert.equal(session.findTab(second.id).result, null);
  session.selectTab(second.id);
  assert.equal(session.activeTab().sql, "SELECT 2");
  assert.equal(session.activeTab().result, null);
});

test("dirty tabs require confirmation before close and drafts restore without result rows", () => {
  const { session, backend } = setup();
  const tab = session.activeTab();
  session.setSql(tab.id, "SELECT 1");
  assert.equal(tab.dirty, true);
  assert.equal(tab.original_sql, "");
  session.requestCloseTab(tab.id);
  assert.deepEqual(session.pendingClose.value, { tabId: tab.id, title: tab.title });
  assert.equal(session.tabs.length, 1);
  session.cancelClose();
  assert.equal(session.pendingClose.value, null);
  const draft = JSON.parse(localStorage.getItem("dbcanon.desktop.query.drafts"));
  assert.equal(draft.length, 1);
  assert.equal(draft[0].sql, "SELECT 1");
  assert.equal("result" in draft[0], false);
  assert.equal("rows" in draft[0], false);
  session.newTab({ sql: "SELECT 2" });
  session.requestCloseTab(tab.id);
  session.confirmClose();
  assert.equal(session.tabs.length, 1);
  const restored = createQuerySession(backend);
  assert.equal(restored.tabs.length, 1);
  assert.equal(restored.activeTab().sql, "SELECT 2");
  assert.equal(restored.activeTab().result, null);
  assert.equal(restored.activeTab().status, "editing");
});

test("selected statement execution sends only the selected SQL", async () => {
  const { session, backend } = setup();
  const tab = session.activeTab();
  session.setTarget(tab.id, form);
  session.setSql(tab.id, "SELECT 1;\nSELECT 42;");
  const pending = session.executeSelection({ start: 10, end: 19 }, "E:/work/gov");
  const call = backend.calls.find((item) => item.command === "query_execute");
  assert.ok(call);
  assert.equal(call.args.input.sql, "SELECT 42");
  assert.equal(call.args.input.source, "adhoc");
  assert.equal(call.args.input.project_root, "E:/work/gov");
  backend.setOutcome(call.args.input.execution_id, succeeded(call.args.input));
  await pending;
  assert.equal(session.activeTab().status, "succeeded");
});

test("execution and cancel states track the matching execution id", async () => {
  const { session, backend } = setup();
  const tab = session.activeTab();
  session.setTarget(tab.id, form);
  session.setSql(tab.id, "SELECT 1");
  const pending = session.execute({ projectRoot: "E:/work/gov" });
  assert.equal(tab.status, "running");
  assert.ok(tab.execution_id);
  assert.equal(session.canCancel.value, true);
  await session.cancel();
  assert.equal(tab.status, "cancelling");
  assert.equal(tab.cancellation.database_terminal, null);
  const cancelCall = backend.calls.find((item) => item.command === "query_cancel");
  assert.deepEqual(cancelCall.args, { input: { execution_id: tab.execution_id } });
  backend.setOutcome(tab.execution_id, outcomeCancelled(requestFor(tab, session)));
  await pending;
  assert.equal(tab.status, "cancelled");
});

test("structured errors keep the failed tab editable and recoverable", async () => {
  const { session, backend } = setup();
  const tab = session.activeTab();
  session.setTarget(tab.id, form);
  session.setSql(tab.id, "SELECT missing_column FROM t");
  const pending = session.execute({ projectRoot: "E:/work/gov" });
  backend.setOutcome(tab.execution_id, outcomeFailed(requestFor(tab, session), "sql", "no such column"));
  await pending;
  assert.equal(tab.status, "failed");
  assert.deepEqual(tab.error, { kind: "sql", message: "no such column" });
  assert.equal(tab.result, null);
  session.setSql(tab.id, "SELECT 1");
  assert.equal(tab.status, "editing");
  assert.equal(tab.error.kind, "sql");
  const retry = session.execute({ projectRoot: "E:/work/gov" });
  backend.setOutcome(tab.execution_id, succeeded(requestFor(tab, session, "SELECT 1")));
  await retry;
  assert.equal(tab.status, "succeeded");
});

test("validation failure is reported before any IPC call", async () => {
  const { session, backend } = setup();
  session.setSql(session.activeTab().id, "DELETE FROM orders");
  await session.execute({ projectRoot: "E:/work/gov" });
  assert.equal(backend.calls.length, 0);
  assert.equal(session.activeTab().error.kind, "validation");
  assert.equal(session.activeTab().status, "failed");
});

test("truncation reason and NULL versus empty string survive in the result view", async () => {
  const { session, backend } = setup();
  const tab = session.activeTab();
  session.setTarget(tab.id, form);
  session.setSql(tab.id, "SELECT id, label, note FROM t");
  const pending = session.execute({ projectRoot: "E:/work/gov" });
  backend.setOutcome(tab.execution_id, succeeded(requestFor(tab, session), {
    truncation: "max_rows",
    has_more: true,
    elapsed_ms: 77,
  }));
  await pending;
  const result = tab.result;
  assert.equal(result.truncation, "max_rows");
  assert.equal(result.has_more, true);
  assert.equal(result.elapsed_ms, 77);
  assert.deepEqual(result.rows[0][1], { kind: "text", value: "row-1" });
  assert.deepEqual(result.rows[1][1], { kind: "text", value: "" });
  assert.deepEqual(result.rows[0][2], { kind: "null" });
  assert.notDeepEqual(result.rows[1][1], result.rows[0][2]);
  assert.equal(session.cellText(result.rows[1][1]), "");
  assert.equal(session.cellText(result.rows[0][2]), "NULL");
});

test("history restores sql only, never result rows", async () => {
  const { session, backend } = setup();
  const tab = session.activeTab();
  session.setTarget(tab.id, form);
  session.setSql(tab.id, "SELECT 7");
  const pending = session.execute({ projectRoot: "E:/work/gov" });
  backend.setOutcome(tab.execution_id, succeeded(requestFor(tab, session, "SELECT 7")));
  await pending;
  assert.ok(tab.result);
  await session.loadHistory(50);
  assert.equal(session.history.value.length, 1);
  const historyCall = backend.calls.find((item) => item.command === "query_history_list");
  assert.deepEqual(historyCall.args, { input: { limit: 50, cursor: null } });
  const entry = session.history.value[0];
  assert.equal(entry.sql, "SELECT 7");
  assert.equal("rows" in entry, false);
  session.restoreHistory(entry);
  const restored = session.activeTab();
  assert.equal(restored.sql, "SELECT 7");
  assert.equal(restored.result, null);
  assert.equal(restored.execution_id, null);
  assert.notEqual(restored.id, tab.id);
});

test("saved sql passes include_in_governance and reopening restores sql without rows", async () => {
  const { session, backend } = setup();
  const tab = session.activeTab();
  session.setTarget(tab.id, form);
  session.setSql(tab.id, "SELECT 9");
  session.includeInGovernance.value = true;
  await session.saveSql("E:/work/gov");
  const saveCall = backend.calls.find((item) => item.command === "saved_sql_save");
  assert.equal(saveCall.args.input.include_in_governance, true);
  assert.equal(saveCall.args.input.sql, "SELECT 9");
  assert.equal(saveCall.args.input.target.db_type, "sqlite");
  assert.equal(tab.dirty, false);
  assert.equal(tab.saved_path, "queries/query-1.sql");
  session.includeInGovernance.value = false;
  await session.saveSql("E:/work/gov", "queries/private.sql");
  const second = backend.calls.filter((item) => item.command === "saved_sql_save")[1];
  assert.equal(second.args.input.include_in_governance, false);
  assert.equal(second.args.input.path, "queries/private.sql");
  await session.openSaved("E:/work/gov", "queries/query-1.sql");
  const opened = session.activeTab();
  assert.equal(opened.sql, "SELECT 9");
  assert.equal(opened.result, null);
  assert.equal(opened.saved_path, "queries/query-1.sql");
});

test("context mode switches explicitly without touching governance selection", () => {
  const { session } = setup();
  session.setContextMode("evidence");
  assert.equal(session.contextMode.value, "evidence");
  session.setContextMode("execution");
  assert.equal(session.contextMode.value, "execution");
});

test.after(() => {
  testWindow.happyDOM.close();
});
