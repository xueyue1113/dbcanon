import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";

const catalog = {
  ready: true,
  message: "",
  db_type: "sqlite",
  tables: [],
  counts: {
    tables: 0,
    views: 0,
    fields: 0,
    confirmed_fields: 0,
    covered_fields: 0,
    coverage_pct: 0,
    issues: 0,
    drafts_pending: 0,
  },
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
    confirmed_groups: 0,
    confirmed_fields: 0,
  },
};

async function waitFor(check, timeoutMs = 5000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 30));
  }
  throw new Error("condition not met in time");
}

test("scan shows a live progress bar, disables duplicate scans and clears afterwards", { timeout: 20000 }, async () => {
  const calls = [];
  let progress = { phase: "connect", current: 0, total: 1, percent: 3, detail: null };
  let releaseScan = null;
  let scanCalls = 0;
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
          updated_at: "2026-12-14T00:00:00Z",
        },
      ];
    }
    if (command === "catalog_overview") return catalog;
    if (command === "registry_summary") return summary;
    if (command === "registry_page") return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    if (command === "project_status") {
      return {
        project_root: "E:/work/demo",
        has_snapshot: true,
        scanned_at: "2026-12-14T02:00:00Z",
        snapshot_bytes: 0,
        registry_bytes: 0,
        annotations_bytes: 0,
      };
    }
    if (command === "update_check") {
      return { current: "0.0.10", latest: null, notes: null, published: null, available: false };
    }
    if (command === "export_inventory") return { ready: false, message: "none", files: [] };
    if (command === "scan_progress") return progress;
    if (command === "scan") {
      scanCalls += 1;
      return await new Promise((resolve) => {
        releaseScan = () =>
          resolve({
            project_root: "E:/work/demo",
            registry: {},
            available_drivers: ["sqlite"],
            notes: [],
            snapshot: { tables: 0, views: 0, routines: 0, profiles: 0, sql_files: 0, failed_sql_files: 0 },
          });
      });
    }
    if (command === "load_registry") return {};
    return null;
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    const scanButton = [...ui.host.querySelectorAll("button")].find(
      (node) => node.textContent.trim() === "扫描",
    );
    assert.ok(scanButton);
    scanButton.click();
    await waitFor(() => ui.host.querySelector(".scan-progress") !== null);
    assert.equal(scanCalls, 1);
    assert.equal(scanButton.disabled, true);

    progress = { phase: "catalog", current: 0, total: 1, percent: 12, detail: null };
    await waitFor(() => ui.text().includes("读取表结构"));
    assert.ok(ui.text().includes("12%"));
    const bar = ui.host.querySelector(".scan-progress");
    assert.equal(bar.getAttribute("role"), "progressbar");
    assert.equal(bar.getAttribute("aria-valuenow"), "12");
    assert.equal(bar.querySelector(".scan-progress-fill").style.width, "12%");

    scanButton.click();
    await new Promise((resolve) => setTimeout(resolve, 160));
    assert.equal(scanCalls, 1);

    progress = { phase: "routines", current: 0, total: 1, percent: 22, detail: null };
    await waitFor(() => ui.text().includes("读取视图与例程"));
    assert.ok(ui.text().includes("22%"));

    releaseScan();
    await waitFor(() => ui.host.querySelector(".scan-progress") === null);
    assert.equal(scanButton.disabled, false);
    assert.ok(ui.text().includes("扫描"));
  } finally {
    await ui.cleanup();
  }
});
