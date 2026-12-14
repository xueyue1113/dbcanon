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

function makeInvoke(pending) {
  const calls = [];
  const invoke = async (command) => {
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
    if (command === "app_version") {
      return { version: "0.0.4", identifier: "dev.dbcanon.desktop", target: "windows-x86_64" };
    }
    if (command === "ai_config_get") {
      return { feature_enabled: true, kind: "disabled", base_url: null, model: null, has_key: false };
    }
    if (command === "notify_config_get") {
      return {
        smtp: null,
        webhooks: [],
        policy: {
          send_on_new_issues: true,
          send_on_structural_changes: true,
          send_on_first_run: false,
        },
        retry: { attempts: 3, base_delay_ms: 300 },
        configured: false,
      };
    }
    if (command === "agent_env") {
      return { cli_path: null, cli_version: null, project_root: "E:/work/demo", hint: "" };
    }
    if (command === "agent_config") {
      return {
        target: "claude",
        format: "json",
        suggested_path: "E:/work/demo/.mcp.json",
        content: "{}",
        command: "dbcanon mcp",
        note: "",
        writable: true,
        written_path: null,
      };
    }
    if (command === "update_check") {
      return pending
        ? {
            current: "0.0.4",
            latest: "0.0.5",
            notes: "离线字典缺注释计数与筛选",
            published: "2026-12-14T09:00:00Z",
            available: true,
          }
        : { current: "0.0.4", latest: null, notes: null, published: null, available: false };
    }
    if (command === "update_install") return null;
    if (command === "export_status") return { directory: "", files: [] };
    return null;
  };
  invoke.calls = calls;
  invoke.count = (command) => calls.filter((item) => item === command).length;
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

function buttonByText(ui, text) {
  return [...ui.host.querySelectorAll("button")].find((item) => item.textContent.trim() === text);
}

async function openUpdates(ui) {
  await waitFor(() => ui.host.querySelector(".footer-action") !== null);
  ui.host.querySelector(".footer-action").click();
  await waitFor(() => ui.host.querySelectorAll(".settings-nav-btn").length > 0);
  const nav = [...ui.host.querySelectorAll(".settings-nav-btn")].find(
    (item) => item.textContent.trim() === "更新管理",
  );
  assert.ok(nav, "update section is missing");
  nav.click();
  await waitFor(() => buttonByText(ui, "检查更新") !== undefined);
}

test("update section installs the new version from inside the app", { timeout: 20000 }, async () => {
  const invoke = makeInvoke(true);
  const ui = await mountApp(invoke);
  try {
    await openUpdates(ui);
    buttonByText(ui, "检查更新").click();
    await waitFor(() => invoke.count("update_check") === 1);
    await waitFor(() => buttonByText(ui, "下载并安装") !== undefined);
    await waitFor(() => ui.text().includes("发现新版本 0.0.5"));
    assert.ok(ui.text().includes("离线字典缺注释计数与筛选"));

    buttonByText(ui, "下载并安装").click();
    await waitFor(() => invoke.count("update_install") === 1);
    await waitFor(() => ui.text().includes("安装完成后应用会自动重启"));
  } finally {
    await ui.cleanup();
  }
});

test("update section reports the latest version without an install button", { timeout: 20000 }, async () => {
  const invoke = makeInvoke(false);
  const ui = await mountApp(invoke);
  try {
    await openUpdates(ui);
    buttonByText(ui, "检查更新").click();
    await waitFor(() => invoke.count("update_check") === 1);
    await waitFor(() => ui.text().includes("已是最新"));
    assert.equal(buttonByText(ui, "下载并安装"), undefined);
    assert.equal(invoke.count("update_install"), 0);
  } finally {
    await ui.cleanup();
  }
});
