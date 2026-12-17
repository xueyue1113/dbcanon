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

const summary = {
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
  ignored_groups: 0,
  ignored_fields: 0,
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

function delay(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function waitFor(check, timeoutMs = 6000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (check()) return;
    await delay(40);
  }
  throw new Error("condition not met in time");
}

test("auto scan catches up on startup when the last scan is older than the interval", { timeout: 30000 }, async () => {
  const lastScan = new Date(Date.now() - 12 * 60 * 1000).toISOString();
  window.localStorage.setItem(
    "dbcanon.v3.preferences",
    JSON.stringify({ prefs: { autoScan: true, autoScanInterval: "5m" } }),
  );
  window.localStorage.setItem(
    "dbcanon.v3.scanStatus",
    JSON.stringify({
      lastScanAt: lastScan,
      lastScanOk: true,
      lastScanError: "",
      lastScanTrigger: "manual",
      nextAutoScanAt: "",
    }),
  );
  const calls = [];
  const invoke = async (command, args) => {
    calls.push({ command, args });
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
    if (command === "catalog_fields") return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    if (command === "registry_summary") return summary;
    if (command === "scan") return { project_root: "E:/work/demo" };
    if (command === "load_registry") return { project_root: "E:/work/demo", status: "ready", registry: null, db_type: "sqlite", has_snapshot: true };
    if (command === "project_status") {
      return { project_root: "E:/work/demo", has_snapshot: true, scanned_at: "2026-12-17T09:00:00Z", snapshot_bytes: 0, registry_bytes: 0, annotations_bytes: 0 };
    }
    if (command === "app_version") return { version: "0.0.31", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "export_inventory") return { ready: false, message: "none", files: [] };
    if (command === "connection_catalog") return [];
    if (command === "gate_status") return null;
    if (command === "patrol_ledger") return [];
    return null;
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => calls.filter((item) => item.command === "scan").length === 1);
    const scanCall = calls.find((item) => item.command === "scan");
    assert.equal(scanCall.args.input.project_root, "E:/work/demo");
    assert.equal(scanCall.args.input.driver, "sqlite");
    await waitFor(() => {
      const raw = window.localStorage.getItem("dbcanon.v3.scanStatus");
      if (!raw) return false;
      const status = JSON.parse(raw);
      return status.lastScanTrigger === "auto" && status.lastScanOk === true;
    });
    const status = JSON.parse(window.localStorage.getItem("dbcanon.v3.scanStatus"));
    assert.ok(status.lastScanAt && status.lastScanAt !== lastScan);
    assert.ok(status.nextAutoScanAt);
    assert.ok(Date.parse(status.nextAutoScanAt) > Date.now() + 4 * 60 * 1000);
    assert.ok(ui.text().includes("数据资产总览"));
  } finally {
    await ui.cleanup();
  }
});
