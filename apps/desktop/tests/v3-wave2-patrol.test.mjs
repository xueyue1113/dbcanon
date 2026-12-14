import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";
import { hasKey } from "../src/v3/i18n.ts";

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
  tables: [
    { name: "orders", schema: "main", kind: "table", comment: "订单", prefix: "", column_count: 1, confirmed_count: 0, missing_count: 1, issue_count: 0 },
  ],
  counts: { tables: 1, views: 0, fields: 1, confirmed_fields: 0, covered_fields: 0, coverage_pct: 0, issues: 0, drafts_pending: 0 },
};

const entries = [
  {
    id: "20261212T080000Z",
    created_at: "2026-12-12T08:00:00Z",
    starred: true,
    table_count: 1,
    column_count: 4,
    issue_count: 2,
    issue_ids: ["i1", "i2"],
    change_total: 3,
  },
  {
    id: "20261211T080000Z",
    created_at: "2026-12-11T08:00:00Z",
    starred: false,
    table_count: 1,
    column_count: 3,
    issue_count: 1,
    issue_ids: ["i1"],
    change_total: 0,
  },
];

const patrolView = {
  enabled: true,
  interval_hours: 24,
  retain: 30,
  archive_dir: "E:/work/demo/archives",
  git_commit: false,
  git_template: "patrol: {entry}",
  policy: { send_on_new_issues: true, send_on_structural_changes: true, send_on_first_run: false },
  entries: 2,
  latest_at: "2026-12-12T08:00:00Z",
  next_run_at: "2026-12-13T08:00:00Z",
};

const notifyView = {
  smtp: {
    host: "smtp.example.com",
    port: 587,
    security: "starttls",
    username: "bot",
    from: "dbcanon@example.com",
    to: ["dba@example.com"],
    has_password: true,
  },
  webhooks: [{ kind: "feishu", name: "值班群", url_masked: "https://open.feishu.cn/…" }],
  policy: { send_on_new_issues: true, send_on_structural_changes: true, send_on_first_run: false },
  retry: { attempts: 3, base_delay_ms: 300 },
  configured: true,
};

function makeInvoke() {
  const calls = [];
  let cli = "C:/tools/dbcanon.exe";
  const payloads = [];
  const invoke = async (command, args) => {
    calls.push(command);
    payloads.push(args);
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
          updated_at: "2026-12-11T02:00:00Z",
        },
      ];
    }
    if (command === "catalog_overview") return catalog;
    if (command === "registry_summary") return summary;
    if (command === "registry_page") return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    if (command === "app_version") return { version: "0.0.4", identifier: "app.desktop", target: "windows" };
    if (command === "export_status") return { directory: "E:/work/demo/report", files: [] };
    if (command === "patrol_config_get") return patrolView;
    if (command === "patrol_config_save") return { ...patrolView, enabled: args.input.enabled, retain: args.input.retain };
    if (command === "patrol_history_list") {
      return {
        archive_dir: "E:/work/demo/archives",
        entries,
        latest_at: "2026-12-12T08:00:00Z",
        next_run_at: "2026-12-13T08:00:00Z",
      };
    }
    if (command === "patrol_run_now") {
      return {
        entry: entries[0],
        new_issues: 2,
        structural_changes: 3,
        change_total: 3,
        pruned: [],
        git: "git commit: abc1234",
        git_committed: true,
        notify_decision: "发现 2 个新问题",
        notify_channels: ["smtp smtp.example.com:587: sent"],
        first_run: false,
      };
    }
    if (command === "patrol_diff_entries") {
      return { from: args.input.from, to: args.input.to, markdown: "# 留档对比\n\n+ 新增字段 orders.member_code" };
    }
    if (command === "patrol_pin_entry") return patrolView;
    if (command === "patrol_entry_detail") {
      return { entry: entries[0], issues_markdown: "# 问题清单\n\n- i1 同名字段冲突" };
    }
    if (command === "agent_env") {
      return {
        cli_path: cli,
        cli_version: cli ? "dbcanon 0.0.4" : null,
        project_root: "E:/work/demo",
        hint: cli ? "" : "install the CLI",
      };
    }
    if (command === "patrol_schedule_script") {
      return {
        file_name: "dbcanon-patrol.ps1",
        content: "& $exe patrol run --project-dir 'E:/work/demo'",
        written_path: "E:/work/demo/.dbcanon/schedule/dbcanon-patrol.ps1",
      };
    }
    if (command === "notify_config_get") return notifyView;
    if (command === "notify_config_save") return notifyView;
    if (command === "notify_send_test") {
      return {
        results: [{ channel: "smtp smtp.example.com:587", ok: true, message: "smtp smtp.example.com:587: sent" }],
        all_ok: true,
      };
    }
    if (command === "notify_preview_digest") {
      return {
        title: "dbcanon 巡查 · demo：2 个新问题 / 3 处结构变更",
        text: "项目：demo\n问题：新增 2，当前共 2\n结构变更：3 处\n留档：20261212T080000Z\n",
        html: "<html></html>",
        send_decision: "发现 2 个新问题",
        new_issues: 2,
        total_issues: 2,
        structural_changes: 3,
      };
    }
    return null;
  };
  invoke.setCli = (value) => {
    cli = value;
  };
  invoke.calls = calls;
  invoke.payloads = payloads;
  invoke.count = (command) => calls.filter((item) => item === command).length;
  invoke.last = (command) => {
    const index = calls.lastIndexOf(command);
    return index < 0 ? null : payloads[index];
  };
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

test("patrol page shows the archive timeline and runs a real patrol", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".rail-nav .nav-item").length >= 4);
    buttonByText(ui, "巡查与留档").click();
    await waitFor(() => invoke.count("patrol_history_list") === 1);
    await waitFor(() => ui.text().includes("20261212T080000Z") || ui.text().includes("2026-12-12T08:00:00Z"));
    assert.ok(ui.text().includes("应用开启时按此计划自动执行巡查"));
    assert.ok(ui.text().includes("2 份留档"));
    assert.ok(ui.text().includes("下次计划"));
    assert.ok(ui.text().includes("置顶保护"));

    buttonByText(ui, "立即巡查").click();
    await waitFor(() => invoke.count("patrol_run_now") === 1);
    await waitFor(() => ui.text().includes("巡查完成：新增问题 2 个，结构变更 3 处"));
    assert.ok(ui.text().includes("git commit: abc1234"));
    assert.ok(invoke.count("patrol_config_get") >= 1);
  } finally {
    await ui.cleanup();
  }
});

test("patrol page compares archives, opens detail and exports the schedule", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".rail-nav .nav-item").length >= 4);
    buttonByText(ui, "巡查与留档").click();
    await waitFor(() => buttonByText(ui, "对比") !== undefined);

    buttonByText(ui, "对比").click();
    await waitFor(() => invoke.count("patrol_diff_entries") === 1);
    await waitFor(() => ui.text().includes("新增字段 orders.member_code"));

    buttonByText(ui, "查看问题清单").click();
    await waitFor(() => invoke.count("patrol_entry_detail") === 1);
    await waitFor(() => ui.text().includes("同名字段冲突"));

    buttonByText(ui, "配置计划").click();
    await waitFor(() => buttonByText(ui, "Windows") !== undefined);
    buttonByText(ui, "Windows").click();
    await waitFor(() => invoke.count("patrol_schedule_script") === 1);
    await waitFor(() => ui.text().includes("dbcanon-patrol.ps1"));
    assert.equal(invoke.last("patrol_schedule_script").input.os, "windows");
    assert.equal(invoke.last("patrol_schedule_script").input.cli_path, "C:/tools/dbcanon.exe");

    buttonByText(ui, "保存计划").click();
    await waitFor(() => invoke.count("patrol_config_save") === 1);
    assert.equal(invoke.last("patrol_config_save").input.retain, 30);
    assert.equal(invoke.last("patrol_config_save").input.policy.send_on_new_issues, true);
  } finally {
    await ui.cleanup();
  }
});

test("notifications settings save smtp and send a real test", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".footer-action") !== null);
    ui.host.querySelector(".footer-action").click();
    await waitFor(() => ui.text().includes("通知与邮件"));
    const nav = [...ui.host.querySelectorAll(".settings-nav-btn")].find((item) => item.textContent.trim() === "通知与邮件");
    nav.click();
    await waitFor(() => invoke.count("notify_config_get") === 1);
    await waitFor(() => {
      const host = [...ui.host.querySelectorAll(".settings-pane input")][0];
      return host !== undefined && host.value === "smtp.example.com";
    });

    const inputs = [...ui.host.querySelectorAll(".settings-pane input")];
    const password = inputs.find((item) => item.type === "password");
    assert.ok(password !== undefined);
    password.value = "smtp-secret";
    password.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 40));

    await waitFor(() => {
      const save = buttonByText(ui, "保存通知配置");
      return save !== undefined && !save.disabled;
    });
    buttonByText(ui, "保存通知配置").click();
    await waitFor(() => invoke.count("notify_config_save") === 1);
    const saved = invoke.last("notify_config_save");
    assert.equal(saved.input.smtp.host, "smtp.example.com");
    assert.equal(saved.input.smtp.password, "smtp-secret");
    assert.equal(saved.input.smtp.clear, false);
    assert.deepEqual(saved.input.smtp.to, ["dba@example.com"]);
    assert.equal(saved.input.webhooks[0].kind, "feishu");

    await waitFor(() => {
      const probe = buttonByText(ui, "发送测试邮件");
      return probe !== undefined && !probe.disabled;
    });
    buttonByText(ui, "发送测试邮件").click();
    await waitFor(() => invoke.count("notify_send_test") === 1);
    await waitFor(() => ui.text().includes("smtp smtp.example.com:587: sent"));
  } finally {
    await ui.cleanup();
  }
});

test("patrol and notification copy keys exist in both dictionaries", () => {
  const keys = [
    "patrolEnabled",
    "patrolDisabled",
    "patrolNextRun",
    "patrolRunDone",
    "patrolEntryCount",
    "patrolPin",
    "patrolUnpin",
    "patrolCompare",
    "patrolDiffTitle",
    "patrolPlanInterval",
    "patrolPlanRetain",
    "patrolPlanGit",
    "patrolPlanPolicy",
    "patrolPolicyNew",
    "patrolPolicyStructural",
    "patrolPolicyFirst",
    "patrolPlanSave",
    "patrolScriptExport",
    "patrolScriptSaved",
    "settingSmtpSecurity",
    "settingSmtpPassword",
    "settingMailTo",
    "settingWebhookKind",
    "settingWebhookUrl",
    "settingWebhookAdd",
    "settingWebhookRemove",
    "settingNotifySave",
    "settingNotifySaved",
    "settingNotifyTestDone",
    "settingNotifyPreview",
    "settingNotifyPolicy",
    "settingNotifySecretHint",
  ];
  for (const key of keys) assert.ok(hasKey(key), `missing i18n key: ${key}`);
});

test("schedule export refuses to write a script without the CLI", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  invoke.setCli(null);
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".rail-nav .nav-item").length >= 4);
    buttonByText(ui, "巡查与留档").click();
    await waitFor(() => invoke.count("patrol_history_list") === 1);
    buttonByText(ui, "配置计划").click();
    await waitFor(() => buttonByText(ui, "Windows") !== undefined);
    buttonByText(ui, "Windows").click();
    await waitFor(() => invoke.count("agent_env") === 1);
    await waitFor(() => ui.text().includes("未检测到 dbcanon 命令行"));
    assert.equal(invoke.count("patrol_schedule_script"), 0);
  } finally {
    await ui.cleanup();
  }
});
