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

function makeInvoke(options = {}) {
  const config = typeof options === "boolean" ? { autoPending: options, manualPending: options } : options;
  const rawPrefs = window.localStorage.getItem("dbcanon.v3.preferences");
  if (rawPrefs) {
    try {
      const parsed = JSON.parse(rawPrefs);
      if (parsed.prefs) {
        delete parsed.prefs.dismissedUpdate;
        window.localStorage.setItem("dbcanon.v3.preferences", JSON.stringify(parsed));
      }
    } catch {
      undefined;
    }
  }
  const calls = [];
  let checks = 0;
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
      return { feature_enabled: true, kind: "disabled", base_url: null, model: null, has_key: false, lineage_enabled: false };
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
      checks += 1;
      const pending = checks === 1 ? Boolean(config.autoPending) : Boolean(config.manualPending);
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
    (item) => item.textContent.trim() === "更新与关于",
  );
  assert.ok(nav, "update section is missing");
  nav.click();
  await waitFor(() => buttonByText(ui, "检查更新") !== undefined);
}

test("startup shows an in-app update prompt and can be postponed", { timeout: 20000 }, async () => {
  const invoke = makeInvoke({ autoPending: true, manualPending: true });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".update-notice") !== null);
    await waitFor(() => ui.text().includes("发现新版本 v0.0.5"));
    assert.ok(ui.text().includes("当前版本 v0.0.4 → 新版本 v0.0.5"));
    assert.ok(ui.text().includes("离线字典缺注释计数与筛选"));
    assert.ok(ui.text().includes("2026-12-14"));
    assert.equal(invoke.count("update_check"), 1);

    buttonByText(ui, "忽略此版本").click();
    await waitFor(() => ui.host.querySelector(".update-notice") === null);
    assert.equal(invoke.count("update_install"), 0);
    const saved = JSON.parse(ui.window.localStorage.getItem("dbcanon.v3.preferences"));
    assert.equal(saved.prefs.dismissedUpdate, "0.0.5");
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(ui.host.querySelector(".update-notice"), null);
  } finally {
    await ui.cleanup();
  }
});

test("startup update prompt can be postponed for this session only", { timeout: 20000 }, async () => {
  const invoke = makeInvoke({ autoPending: true, manualPending: true });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".update-notice") !== null);
    buttonByText(ui, "稍后提醒（本次会话）").click();
    await waitFor(() => ui.host.querySelector(".update-notice") === null);
    assert.equal(invoke.count("update_install"), 0);
    const raw = ui.window.localStorage.getItem("dbcanon.v3.preferences");
    const saved = raw ? JSON.parse(raw) : { prefs: {} };
    assert.notEqual(saved.prefs?.dismissedUpdate, "0.0.5");
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(ui.host.querySelector(".update-notice"), null);
  } finally {
    localStorage.removeItem("dbcanon.v3.preferences");
    await ui.cleanup();
  }
});

test("startup update prompt installs the update from the dialog", { timeout: 20000 }, async () => {
  const invoke = makeInvoke({ autoPending: true, manualPending: true });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".update-notice") !== null);
    const install = buttonByText(ui, "下载并安装");
    assert.ok(install);
    install.click();
    await waitFor(() => invoke.count("update_install") === 1);
    await waitFor(() => ui.text().includes("新版本已安装"));
    assert.ok(buttonByText(ui, "立即重启"));
    assert.equal(buttonByText(ui, "下载并安装"), undefined);
  } finally {
    await ui.cleanup();
  }
});

test("startup stays quiet when the app is already up to date", { timeout: 20000 }, async () => {
  const invoke = makeInvoke({ autoPending: false, manualPending: false });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => invoke.count("update_check") === 1);
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(ui.host.querySelector(".update-notice"), null);
    assert.equal(invoke.count("update_install"), 0);
  } finally {
    await ui.cleanup();
  }
});

test("settings manual check still installs the new version", { timeout: 20000 }, async () => {
  const invoke = makeInvoke({ autoPending: false, manualPending: true });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => invoke.count("update_check") === 1);
    await openUpdates(ui);
    buttonByText(ui, "检查更新").click();
    await waitFor(() => invoke.count("update_check") === 2);
    assert.equal(ui.host.querySelector(".update-notice"), null);
    await waitFor(() => buttonByText(ui, "下载并安装") !== undefined);
    assert.ok(ui.text().includes("发现新版本 0.0.5"));
    buttonByText(ui, "下载并安装").click();
    await waitFor(() => invoke.count("update_install") === 1);
    await waitFor(() => ui.text().includes("安装完成后请点击「立即重启」使新版本生效"));
  } finally {
    await ui.cleanup();
  }
});

test("update section reports the latest version without an install button", { timeout: 20000 }, async () => {
  const invoke = makeInvoke({ autoPending: false, manualPending: false });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => invoke.count("update_check") === 1);
    await openUpdates(ui);
    buttonByText(ui, "检查更新").click();
    await waitFor(() => invoke.count("update_check") === 2);
    await waitFor(() => ui.text().includes("已是最新"));
    assert.equal(buttonByText(ui, "下载并安装"), undefined);
    assert.equal(invoke.count("update_install"), 0);
  } finally {
    await ui.cleanup();
  }
});

function readSavedPrefs() {
  const raw = localStorage.getItem("dbcanon.v3.preferences");
  return raw ? JSON.parse(raw).prefs : null;
}

function segmentByText(ui, text) {
  return [...ui.host.querySelectorAll(".setting-row .seg-tab")].find(
    (item) => item.textContent.trim() === text,
  );
}

test("update settings persist auto-check toggle and interval choices", { timeout: 20000 }, async () => {
  const invoke = makeInvoke({ autoPending: false, manualPending: false });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => invoke.count("update_check") === 1);
    await openUpdates(ui);
    await waitFor(() => ui.text().includes("自动检查更新"));
    const switchButton = ui.host.querySelector('.setting-row .gov-switch[aria-label="自动检查更新"]');
    assert.ok(switchButton);
    assert.equal(switchButton.getAttribute("aria-checked"), "true");
    assert.ok(ui.text().includes("启动时检查一次"));

    const day = segmentByText(ui, "每 1 天");
    const half = segmentByText(ui, "每 30 分钟");
    const hour = segmentByText(ui, "每 1 小时");
    assert.ok(day && half && hour);
    assert.ok(day.classList.contains("active"));
    assert.equal(half.disabled, false);

    half.click();
    await waitFor(() => half.classList.contains("active"));
    assert.equal(day.classList.contains("active"), false);
    assert.equal(readSavedPrefs().autoUpdateInterval, "30m");

    switchButton.click();
    await waitFor(() => switchButton.getAttribute("aria-checked") === "false");
    assert.equal(readSavedPrefs().autoUpdateCheck, false);
    assert.ok(ui.text().includes("已关闭自动检查"));
    assert.equal(half.disabled, true);
    assert.equal(hour.disabled, true);
    assert.equal(day.disabled, true);
    assert.equal(invoke.count("update_check"), 1);

    switchButton.click();
    await waitFor(() => invoke.count("update_check") === 2);
    assert.equal(readSavedPrefs().autoUpdateCheck, true);
    assert.equal(half.disabled, false);
  } finally {
    localStorage.removeItem("dbcanon.v3.preferences");
    await ui.cleanup();
  }
});

test("disabled auto-check stays quiet on startup and periodic scheduling follows the selected interval", { timeout: 20000 }, async () => {
  const win = globalThis.window;
  const originalSetTimeout = win.setTimeout;
  const scheduled = [];
  let nextId = 900000;
  win.setTimeout = (fn, delay, ...args) => {
    if (typeof delay === "number" && delay >= 60_000) {
      nextId += 1;
      scheduled.push({ delay, id: nextId });
      return nextId;
    }
    return originalSetTimeout.call(win, fn, delay, ...args);
  };
  localStorage.setItem(
    "dbcanon.v3.preferences",
    JSON.stringify({ prefs: { autoUpdateCheck: false, autoUpdateInterval: "1h" } }),
  );
  const invoke = makeInvoke({ autoPending: true, manualPending: true });
  const ui = await mountApp(invoke);
  try {
    await new Promise((resolve) => setTimeout(resolve, 160));
    assert.equal(invoke.count("update_check"), 0);
    assert.equal(ui.host.querySelector(".update-notice"), null);
    assert.equal(scheduled.length, 0);

    await openUpdates(ui);
    const switchButton = ui.host.querySelector('.setting-row .gov-switch[aria-label="自动检查更新"]');
    assert.equal(switchButton.getAttribute("aria-checked"), "false");
    assert.ok(segmentByText(ui, "每 1 小时").classList.contains("active"));
    const half = segmentByText(ui, "每 30 分钟");
    assert.equal(half.disabled, true);

    switchButton.click();
    await waitFor(() => invoke.count("update_check") === 1);
    await waitFor(() => ui.host.querySelector(".update-notice") !== null);
    await waitFor(() => scheduled.some((item) => item.delay === 3_600_000));

    half.click();
    await waitFor(() => scheduled.some((item) => item.delay === 1_800_000));
    segmentByText(ui, "每 1 天").click();
    await waitFor(() => scheduled.some((item) => item.delay === 86_400_000));

    const beforeDisable = scheduled.length;
    switchButton.click();
    await waitFor(() => switchButton.getAttribute("aria-checked") === "false");
    await new Promise((resolve) => setTimeout(resolve, 80));
    assert.equal(scheduled.length, beforeDisable);
  } finally {
    win.setTimeout = originalSetTimeout;
    localStorage.removeItem("dbcanon.v3.preferences");
    await ui.cleanup();
  }
});

test("startup skips a version already postponed in a previous session", { timeout: 20000 }, async () => {
  const invoke = makeInvoke({ autoPending: true, manualPending: true });
  const saved = JSON.parse(window.localStorage.getItem("dbcanon.v3.preferences") || "{}");
  saved.prefs = { ...(saved.prefs || {}), dismissedUpdate: "0.0.5" };
  window.localStorage.setItem("dbcanon.v3.preferences", JSON.stringify(saved));
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => invoke.count("update_check") === 1);
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(ui.host.querySelector(".update-notice"), null);
  } finally {
    await ui.cleanup();
  }
});

test("about page shows author, github and site links and opens them", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const opened = [];
  const invoke = async (command, args) => {
    if (command === "open_url") {
      opened.push(args.input.url);
      return null;
    }
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".footer-action") !== null);
    ui.host.querySelector(".footer-action").click();
    await waitFor(() => ui.host.querySelectorAll(".settings-nav-btn").length > 0);
    const nav = [...ui.host.querySelectorAll(".settings-nav-btn")].find(
      (item) => item.textContent.trim() === "更新与关于",
    );
    assert.ok(nav);
    nav.click();
    await waitFor(() => ui.host.querySelector(".setting-sub-tabs") !== null);
    const aboutTab = [...ui.host.querySelectorAll(".setting-sub-tabs .seg-tab")].find(
      (item) => item.textContent.trim() === "关于",
    );
    assert.ok(aboutTab, "about tab is missing");
    aboutTab.click();
    await waitFor(() => ui.text().includes("github.com/xueyue1113/dbcanon"));
    assert.ok(ui.text().includes("薛岳"));
    assert.ok(ui.text().includes("https://xueyue.zckj.store"));
    assert.ok(ui.text().includes("v0.0.4"));
    const rows = [...ui.host.querySelectorAll(".about-row")];
    const rowOf = (url) =>
      rows.find((row) => row.querySelector(".about-value")?.textContent.trim() === url);
    const githubRow = rowOf("https://github.com/xueyue1113/dbcanon");
    assert.ok(githubRow);
    assert.ok(rowOf("https://xueyue.zckj.store"));
    assert.ok(rowOf("https://github.com/xueyue1113/dbcanon/releases"));
    const openButton = [...githubRow.querySelectorAll("button")].find(
      (node) => node.textContent.trim() === "打开",
    );
    assert.ok(openButton);
    openButton.click();
    await waitFor(() => opened.length === 1);
    assert.equal(opened[0], "https://github.com/xueyue1113/dbcanon");
  } finally {
    await ui.cleanup();
  }
});
