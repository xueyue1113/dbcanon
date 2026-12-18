import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";
import { maskedConnectionUrl, parseConnectionUrl, parseSmartQueryJson } from "../src/v3/connUrl.ts";

const summary = {
  status: "ready",
  message: "",
  project_root: "E:/work/demo",
  db_type: "sqlite",
  has_snapshot: true,
  total_fields: 1,
  confirmed: 0,
  pending: 1,
  batchable: 0,
  must_decide: 0,
  low_count: 0,
  decision_count: 0,
  concepts_total: 0,
  mappings_total: 1,
  metrics_total: 0,
  issues_total: 0,
  actionable_total: 0,
  concept_groups: 0,
  hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
  coverage: { covered_tables: [], uncovered: [], failures: [] },
  sources: [],
  group_facets: {
    all_groups: 0,
    all_fields: 1,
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

const catalog = {
  ready: true,
  message: "",
  db_type: "sqlite",
  tables: [],
  counts: { tables: 0, views: 0, fields: 0, confirmed_fields: 0, covered_fields: 0, coverage_pct: 0, issues: 0, drafts_pending: 0 },
};

const driverCatalog = [
  {
    key: "mysql",
    label: "MySQL",
    default_port: 3306,
    form_kind: "standard",
    runtime_mode: "native",
    support_level: "understand",
    local_file: false,
    required_fields: [],
    fields: [],
    capabilities: [],
    enabled: true,
    note: null,
  },
  {
    key: "sqlite",
    label: "SQLite",
    default_port: null,
    form_kind: "file",
    runtime_mode: "file",
    support_level: "understand",
    local_file: true,
    required_fields: [],
    fields: [],
    capabilities: [],
    enabled: true,
    note: null,
  },
];

const connection = {
  id: "conn-1",
  name: "老连接",
  type_key: "mysql",
  project_root: "E:/work/demo",
  host: "db.internal",
  port: 3306,
  database: "sales",
  username: "reader",
  sqlite_path: null,
  sql_directory: null,
  ssl: false,
  read_only: true,
  save_password: true,
  has_password: true,
  created_at: "",
  updated_at: "2026-12-11T02:00:00Z",
};

function makeInvoke() {
  const calls = [];
  const payloads = [];
  const state = { connections: [connection] };
  const invoke = async (command, args) => {
    calls.push(command);
    payloads.push(args);
    if (command === "connection_list") return state.connections.slice();
    if (command === "connection_catalog") return driverCatalog;
    if (command === "connection_meta_list") {
      return [{ connection_id: "conn-1", color: "blue", group: "生产", schemas: ["sales"], excluded_tables: ["tmp_*"] }];
    }
    if (command === "connection_meta_save") return { ...args.input };
    if (command === "connection_save") return { connection: { ...connection, id: "conn-2", name: args.input.name } };
    if (command === "connection_delete") {
      state.connections = state.connections.filter((item) => item.id !== args.input.connection_id);
      return null;
    }
    if (command === "connection_test_draft") {
      return { ok: true, status: "ok", message: "mysql ok", info: { product: "MySQL", version: "8.0.36", database: "sales" } };
    }
    if (command === "catalog_overview") return catalog;
    if (command === "registry_summary") return summary;
    if (command === "registry_page") return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    if (command === "app_version") return { version: "0.0.4", identifier: "app.desktop", target: "windows" };
    if (command === "export_status") return { directory: "E:/work/demo/report", files: [] };
    if (command === "ai_config_get") return { feature_enabled: false, kind: "disabled", base_url: null, model: null, has_key: false, lineage_enabled: false };
    if (command === "notify_config_get") {
      return {
        smtp: null,
        webhooks: [],
        policy: { send_on_new_issues: true, send_on_structural_changes: true, send_on_first_run: false },
        retry: { attempts: 3, base_delay_ms: 300 },
        configured: false,
      };
    }
    if (command === "agent_env") {
      return {
        cli_path: "C:/bin/dbcanon.exe",
        cli_version: "dbcanon 0.0.4",
        project_root: "E:/work/demo",
        hint: args.input.allow_readonly_query ? "已允许只读查询" : "默认仅暴露元数据",
      };
    }
    if (command === "agent_config") {
      return {
        target: args.input.target,
        format: args.input.target === "codex" ? "toml" : "json",
        suggested_path: args.input.target === "codex" ? "config.toml" : ".mcp.json",
        content: args.input.target === "codex"
          ? "[mcp_servers.dbcanon]\ncommand = \"dbcanon\"\nargs = [\"mcp\", \"E:/work/demo\"]\n"
          : "{\n  \"mcpServers\": {\n    \"dbcanon\": {\n      \"command\": \"dbcanon\",\n      \"args\": [\"mcp\", \"E:/work/demo\"]\n    }\n  }\n}\n",
        command: "dbcanon mcp E:/work/demo",
        note: "写入后重启会话",
        writable: args.input.target !== "codex",
        written_path: args.input.target === "codex" ? null : "E:/work/demo/.mcp.json",
      };
    }
    if (command === "patrol_config_get") {
      return {
        enabled: false,
        interval_hours: 24,
        retain: 30,
        archive_dir: "E:/work/demo/archives",
        git_commit: false,
        git_template: "patrol: {entry}",
        policy: { send_on_new_issues: true, send_on_structural_changes: true, send_on_first_run: false },
        entries: 0,
        latest_at: null,
        next_run_at: null,
      };
    }
    if (command === "patrol_history_list") {
      return { archive_dir: "E:/work/demo/archives", entries: [], latest_at: null, next_run_at: null };
    }
    return null;
  };
  invoke.calls = calls;
  invoke.payloads = payloads;
  invoke.count = (command) => calls.filter((item) => item === command).length;
  invoke.last = (command) => {
    const index = calls.lastIndexOf(command);
    return index < 0 ? null : payloads[index];
  };
  invoke.state = state;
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

test("connection url parsing covers the supported schemes", () => {
  const mysql = parseConnectionUrl("mysql://root:p%40ss@db.internal:3306/sales");
  assert.ok(mysql);
  assert.equal(mysql.driver, "mysql");
  assert.equal(mysql.host, "db.internal");
  assert.equal(mysql.port, 3306);
  assert.equal(mysql.database, "sales");
  assert.equal(mysql.username, "root");
  assert.equal(mysql.password, "p@ss");

  const pg = parseConnectionUrl("postgresql://report@10.0.0.8/warehouse");
  assert.equal(pg.driver, "postgres");
  assert.equal(pg.port, null);
  assert.equal(pg.username, "report");

  const file = parseConnectionUrl("sqlite:///E:/work/demo.db");
  assert.equal(file.driver, "sqlite");
  assert.equal(file.sqlitePath, "/E:/work/demo.db");

  assert.equal(parseConnectionUrl("redis://localhost"), null);
  assert.equal(parseConnectionUrl("not a url"), null);
});

test("masked url never exposes the password", () => {
  const masked = maskedConnectionUrl({
    driver: "mysql",
    sqlitePath: "",
    host: "db.internal",
    port: 3306,
    database: "sales",
    username: "reader",
    hasPassword: true,
  });
  assert.equal(masked, "mysql://reader:••••@db.internal:3306/sales");
  assert.equal(masked.includes("root"), false);
});

test("smart query json fills a connection form", () => {
  const fromUrl = parseSmartQueryJson(JSON.stringify({ url: "mysql://reader@db:3307/ops" }));
  assert.equal(fromUrl.driver, "mysql");
  assert.equal(fromUrl.port, 3307);
  assert.equal(fromUrl.database, "ops");

  const plain = parseSmartQueryJson(
    JSON.stringify({ connection: { type: "postgres", host: "pg.internal", port: "5433", db: "crm", user: "etl", password: "pw" } }),
  );
  assert.equal(plain.driver, "postgres");
  assert.equal(plain.port, 5433);
  assert.equal(plain.database, "crm");
  assert.equal(plain.username, "etl");

  assert.equal(parseSmartQueryJson("{broken"), null);
  assert.equal(parseSmartQueryJson(JSON.stringify({ nothing: true })), null);
});

test("connection wizard parses a pasted url and saves color, group and scope", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".conn-btn") !== null);
    ui.host.querySelector(".conn-btn").click();
    await waitFor(() => ui.host.querySelector(".conn-menu") !== null);
    [...ui.host.querySelectorAll(".conn-menu-item")].find((item) => item.textContent.includes("新建连接")).click();
    await waitFor(() => ui.host.querySelector(".conn-wizard-sheet") !== null);
    await waitFor(() => ui.host.querySelectorAll(".cw-driver-card").length > 0);

    const paste = ui.host.querySelector(".cw-row input.input.mono");
    assert.ok(paste !== null);
    paste.value = "mysql://root:pw@db.internal:3306/sales";
    paste.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 40));
    buttonByText(ui, "解析").click();
    await waitFor(() => ui.text().includes("脱敏连接串"));
    assert.ok(ui.text().includes("mysql://root:••••@db.internal:3306/sales"));

    const nameInput = [...ui.host.querySelectorAll(".cw-row input")][0];
    nameInput.value = "生产只读库";
    nameInput.dispatchEvent(new ui.window.Event("input", { bubbles: true }));

    const projectRoot = [...ui.host.querySelectorAll("input")].find((item) => item.placeholder === "E:/work/project");
    assert.ok(projectRoot !== undefined);
    projectRoot.value = "E:/work/demo";
    projectRoot.dispatchEvent(new ui.window.Event("input", { bubbles: true }));

    const groupInput = [...ui.host.querySelectorAll("input")].find((item) => item.placeholder === "例如：生产 / 测试 / 本地");
    groupInput.value = "测试";
    groupInput.dispatchEvent(new ui.window.Event("input", { bubbles: true }));

    const swatches = [...ui.host.querySelectorAll(".cw-color-row .color-dot-btn")];
    assert.equal(swatches.length, 7);
    swatches[1].click();
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(swatches[1].classList.contains("active"));
    assert.ok(!swatches[0].classList.contains("active"));

    const schemaInput = [...ui.host.querySelectorAll("input")].find((item) =>
      item.placeholder.includes("Schema 白名单"),
    );
    schemaInput.value = "sales, ops";
    schemaInput.dispatchEvent(new ui.window.Event("input", { bubbles: true }));

    await new Promise((resolve) => setTimeout(resolve, 60));
    buttonByText(ui, "保存并连接").click();
    await waitFor(() => invoke.count("connection_save") === 1);
    const saved = invoke.last("connection_save");
    assert.equal(saved.input.driver, "mysql");
    assert.equal(saved.input.host, "db.internal");
    assert.equal(saved.input.username, "root");
    assert.equal(saved.input.password, "pw");

    await waitFor(() => invoke.count("connection_meta_save") === 1);
    const meta = invoke.last("connection_meta_save");
    assert.deepEqual(meta.input.schemas, ["sales", "ops"]);
    assert.equal(meta.input.group, "测试");
    assert.ok(meta.input.color.length > 0);
    assert.equal(meta.input.color, "blue");
  } finally {
    await ui.cleanup();
  }
});

test("editing an existing connection prefills it from saved state", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".conn-btn") !== null);
    ui.host.querySelector(".conn-btn").click();
    await waitFor(() => ui.host.querySelector('button[aria-label="编辑"]') !== null);
    ui.host.querySelector('button[aria-label="编辑"]').click();
    await waitFor(() => ui.text().includes("编辑连接"));
    await waitFor(() => {
      const nameInput = [...ui.host.querySelectorAll(".cw-row input")][0];
      return nameInput !== undefined && nameInput.value === "老连接";
    });
    const groupInput = [...ui.host.querySelectorAll("input")].find(
      (item) => item.placeholder === "例如：生产 / 测试 / 本地",
    );
    assert.equal(groupInput.value, "生产");
    const schemaInput = [...ui.host.querySelectorAll("input")].find((item) =>
      item.placeholder.includes("Schema 白名单"),
    );
    assert.equal(schemaInput.value, "sales");
    const excludeInput = [...ui.host.querySelectorAll("input")].find((item) =>
      item.placeholder.includes("排除表名"),
    );
    assert.equal(excludeInput.value, "tmp_*");
    assert.ok(ui.text().includes("db.internal"));
  } finally {
    await ui.cleanup();
  }
});

test("connection menu deletes a connection only after confirmation", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".conn-btn") !== null);
    ui.host.querySelector(".conn-btn").click();
    await waitFor(() => ui.host.querySelector('button[aria-label="删除"]') !== null);
    ui.host.querySelector('button[aria-label="删除"]').click();
    await waitFor(() => ui.host.querySelector(".conn-delete-sheet") !== null);
    assert.equal(invoke.count("connection_delete"), 0);
    assert.ok(ui.text().includes("确定删除连接「老连接」吗？"));
    buttonByText(ui, "取消").click();
    await waitFor(() => ui.host.querySelector(".conn-delete-sheet") === null);
    assert.equal(invoke.count("connection_delete"), 0);
    ui.host.querySelector('.conn-menu button[aria-label="删除"]').click();
    await waitFor(() => ui.host.querySelector(".conn-delete-sheet") !== null);
    buttonByText(ui, "删除连接").click();
    await waitFor(() => invoke.count("connection_delete") === 1);
    assert.equal(invoke.last("connection_delete").input.connection_id, "conn-1");
    await waitFor(() => ui.host.querySelector(".conn-delete-sheet") === null);
    assert.ok(ui.text().includes("已删除连接"));
    assert.equal(invoke.state.connections.length, 0);
  } finally {
    await ui.cleanup();
  }
});

test("agents pane detects the cli and generates per-client config", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".footer-action") !== null);
    ui.host.querySelector(".footer-action").click();
    await waitFor(() => ui.text().includes("外部 Agent 与 MCP"));
    const nav = [...ui.host.querySelectorAll(".settings-nav-btn")].find(
      (item) => item.textContent.trim() === "外部 Agent 与 MCP",
    );
    nav.click();
    await waitFor(() => invoke.count("agent_config") === 1);
    await waitFor(() => ui.text().includes("mcpServers"));
    assert.ok(ui.text().includes("C:/bin/dbcanon.exe"));
    assert.ok(ui.text().includes("dbcanon mcp E:/work/demo"));
    assert.equal(invoke.last("agent_config").input.target, "claude");
    assert.equal(invoke.last("agent_config").input.allow_readonly_query, false);

    const toggle = [...ui.host.querySelectorAll(".settings-pane .gov-switch")].at(-1);
    toggle.click();
    await waitFor(() => invoke.count("agent_config") >= 2);
    assert.equal(invoke.last("agent_config").input.allow_readonly_query, true);
    assert.ok(ui.text().includes("已允许只读查询"));

    buttonByText(ui, "写入配置并复制").click();
    await waitFor(() => ui.text().includes("已写入 E:/work/demo/.mcp.json"));
  } finally {
    await ui.cleanup();
  }
});
