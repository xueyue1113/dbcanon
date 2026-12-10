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


const baseRegistry = {
  schema_version: "1",
  concepts: [],
  field_mappings: [],
  metrics: [],
  issues: [],
  sources: [],
  coverage: { covered_tables: [], uncovered: [], failures: [] },
};

const issue = (id, kind, severity, evidence = [], status = "open") => ({
  id,
  kind,
  severity,
  evidence,
  status,
  source: "core",
});

function makeInvoke(registry) {
  const calls = [];
  const invoke = async (command, args) => {
    calls.push({ command, args });
    if (command === "load_registry") return registryOutcome(registry);
    if (command === "scan") {
      return {
        project_root: "E:/work/gov",
        registry,
        snapshot: { tables: 1, views: 0, routines: 0, profiles: 0, sql_files: 2, failed_sql_files: 0 },
        available_drivers: ["sqlite"],
        notes: [],
      };
    }
    if (command === "query_execute" || command === "saved_sql_list" || command === "query_history_list") {
      throw new Error("not needed");
    }
    throw new Error(`unexpected command ${command}`);
  };
  return { calls, invoke };
}

async function withApp(registry, run) {
  for (const key of [
    "dbcanon.desktop.connections",
    "dbcanon.desktop.activeConnection",
    "dbcanon.desktop.connection",
    "dbcanon.desktop.query.drafts",
    "dbcanon.desktop.settings",
    "dbcanon.desktop.query.limits",
    "dbcanon.desktop.query.context",
    "gov.desktop.connections",
    "gov.desktop.activeConnection",
    "gov.desktop.connection",
    "gov.desktop.query.drafts",
    "gov.desktop.settings",
    "gov.desktop.query.limits",
    "gov.desktop.query.context",
  ]) {
    globalThis.localStorage.removeItem(key);
  }
  const harness = makeInvoke(registry);
  const ui = await mountApp(harness.invoke);
  try {
    await run(ui, harness);
  } finally {
    await ui.cleanup();
  }
}

async function setProjectRoot(ui, root) {
  await ui.clickLabel("连接");
  const input = ui.host.querySelector("#project-root");
  input.value = root;
  input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
  await ui.clickLabel("保存连接");
}

test("overview shows only actionable issues and folds other information", async () => {
  const registry = {
    ...baseRegistry,
    metrics: [{
      id: "metric_amount",
      name: "成交总额",
      definition: null,
      expression: "SELECT SUM(amount) FROM orders",
      sources: ["orders"],
      status: "active",
      confidence: null,
    }],
    issues: [
      issue("issue_same", "same_name_different_meaning", "high"),
      issue("issue_parse", "sql_parse_failure", "high"),
      issue("issue_conflict", "metric_conflict", "critical", [
        { kind: "sql", summary: "成交总额在两个来源中定义不同", source: "queries/a.sql", score: 0.8, data_verified: true },
      ]),
      issue("issue_comment", "same_comment_different_data", "medium", [
        { kind: "sql", summary: "同注释下数值不一致", source: "queries/b.sql", score: 0.7, data_verified: true },
      ]),
      issue("issue_done", "metric_conflict", "low", [], "resolved"),
    ],
  };
  await withApp(registry, async (ui) => {
    ui.store.updateSettings({ lang: "en" });
    await new Promise((resolve) => setTimeout(resolve, 40));
    await setProjectRoot(ui, "E:/work/gov");
    ui.store.runLoad();
    await new Promise((resolve) => setTimeout(resolve, 100));
    ui.store.setTab("triage");
    await new Promise((resolve) => setTimeout(resolve, 100));
    ui.store.setTab("overview");
    await new Promise((resolve) => setTimeout(resolve, 100));
    const text = ui.text();
    assert.ok(text.includes("待处理问题"));
    assert.ok(text.includes("成交总额"));
    assert.ok(text.includes("同注释下数值不一致"));
    assert.equal(text.includes("same_name_different_meaning"), false);
    assert.ok(text.includes("疑似同名字段 1"));
    assert.ok(text.includes("解析未覆盖 1"));
    assert.ok(text.includes("已处理 1"));
    assert.equal(ui.host.querySelectorAll(".issue-card").length, 2);
  });
});

test("overview caps the main list at ten issues until more is requested", async () => {
  const registry = {
    ...baseRegistry,
    issues: Array.from({ length: 12 }, (_, index) => issue(
      `issue_${index}`,
      "metric_conflict",
      "high",
      [{ kind: "sql", summary: `冲突 ${index}`, source: "core", score: 0.5, data_verified: false }],
    )),
  };
  await withApp(registry, async (ui) => {
    ui.store.updateSettings({ lang: "en" });
    await setProjectRoot(ui, "E:/work/gov");
    ui.store.runLoad();
    await new Promise((resolve) => setTimeout(resolve, 100));
    ui.store.setTab("triage");
    await new Promise((resolve) => setTimeout(resolve, 100));
    ui.store.setTab("overview");
    await new Promise((resolve) => setTimeout(resolve, 100));
    assert.equal(ui.host.querySelectorAll(".issue-card").length, 10);
    assert.ok(ui.text().includes("共 12 项"));
    await ui.clickLabel("查看更多");
    assert.equal(ui.host.querySelectorAll(".issue-card").length, 12);
  });
});

test("verify action opens the query tab with available expression and honest fallback", async () => {
  const registry = {
    ...baseRegistry,
    metrics: [{
      id: "metric_amount",
      name: "成交总额",
      definition: null,
      expression: "SELECT SUM(amount) FROM orders",
      sources: ["orders"],
      status: "active",
      confidence: null,
    }],
    issues: [
      { ...issue("issue_conflict", "metric_conflict", "high"), source: "成交总额" },
      { ...issue("issue_comment", "same_comment_different_data", "low"), source: "其他指标" },
    ],
  };
  await withApp(registry, async (ui) => {
    ui.store.updateSettings({ lang: "en" });
    await setProjectRoot(ui, "E:/work/gov");
    ui.store.runLoad();
    await new Promise((resolve) => setTimeout(resolve, 100));
    ui.store.setTab("triage");
    await new Promise((resolve) => setTimeout(resolve, 100));
    ui.store.setTab("overview");
    await new Promise((resolve) => setTimeout(resolve, 100));
    await new Promise((resolve) => setTimeout(resolve, 20));
    const verifyButtons = [...ui.host.querySelectorAll("button")].filter((button) => button.textContent.trim() === "去查询验证");
    assert.ok(verifyButtons.length > 0);
    verifyButtons[0].click();
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(ui.host.querySelector(".editor-input").value.includes("SUM(amount)"));
    assert.ok(ui.text().includes("已预填可验证 SQL"));
    ui.store.setTab("triage");
    await new Promise((resolve) => setTimeout(resolve, 100));
    ui.store.setTab("overview");
    await new Promise((resolve) => setTimeout(resolve, 100));
    const buttons = [...ui.host.querySelectorAll("button")].filter((button) => button.textContent.trim() === "查看生成限制");
    assert.ok(buttons.length > 0);
    await buttons[0].click();
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(ui.text().includes("没有可生成的只读 SQL"));
  });
});

test("connection profiles persist non-sensitive fields and never store passwords", async () => {
  await withApp(baseRegistry, async (ui) => {
    ui.store.updateSettings({ lang: "en" });
    await ui.clickLabel("连接");
    const name = ui.host.querySelector("#profile-name");
    name.value = "本地数据库";
    name.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    setInput(ui, "#project-root", "E:/work/gov");
    const select = ui.host.querySelector("#driver");
    select.value = "doris";
    select.dispatchEvent(new ui.window.Event("change", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    setInput(ui, "#host", "db.internal");
    setInput(ui, "#port", "9030");
    setInput(ui, "#database", "sales");
    setInput(ui, "#username", "reader");
    await ui.clickLabel("保存连接");
    await new Promise((resolve) => setTimeout(resolve, 20));
    ui.store.setTab("settings");
    await new Promise((resolve) => setTimeout(resolve, 100));
    assert.ok(ui.text().includes("本地数据库"));
    assert.ok(ui.text().includes("db.internal:9030 / sales"));
    const saved = ui.store.connectionProfiles.value.find((item) => item.name === "本地数据库");
    assert.ok(saved);
    assert.equal(saved.form.database, "sales");
    assert.equal(saved.form.driver, "doris");
    assert.equal(saved.form.username, "reader");
    assert.equal(saved.hasPassword, false);
    for (let index = 0; index < globalThis.localStorage.length; index += 1) {
      const key = globalThis.localStorage.key(index);
      const value = globalThis.localStorage.getItem(key) || "";
      assert.equal(value.includes("password"), false);
      assert.equal(value.includes("secret"), false);
    }
  });
});

test("empty state tells the engineer to select or create a connection first", async () => {
  await withApp(baseRegistry, async (ui) => {
    ui.store.updateSettings({ lang: "en" });
    ui.store.activeTab.value = "overview";
    ui.store.form.project_root = "";
    await new Promise((resolve) => setTimeout(resolve, 20));
    const text = ui.text();
    assert.ok(text.includes("选择或新建连接"));
    assert.ok(text.includes("读取数据库结构后再看这里"));
    assert.equal(ui.host.querySelector(".issue-card"), null);
  });
});

function setInput(ui, selector, value) {
  const input = ui.host.querySelector(selector);
  if (!input) throw new Error(`input not found: ${selector}`);
  input.value = value;
  input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
}
