import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";
import { hasKey } from "../src/v3/i18n.ts";

const HUMAN_KEYS = [
  ["dictionary", "dictionary.html", 18432],
  ["remediation", "remediation.md", 2048],
  ["inventory", "field-inventory.csv", 4096],
  ["downstream", "downstream.md", 512],
];

const AI_KEYS = [
  ["manifest", "manifest.json", 1536],
  ["ddl", "schema.ddl.sql", 3072],
  ["joins", "joins.json", 2048],
  ["recipes", "recipes.md", 1792],
  ["llms", "llms.txt", 1024],
  ["traps", "traps.md", 768],
  ["schema", "schema.json", 8192],
  ["concepts", "concepts.inferred.json", 128],
  ["agents", "AGENTS.md", 640],
  ["claude", "CLAUDE.md", 640],
  ["cursor", ".cursor/rules/db-context.mdc", 320],
  ["mcp", "mcp.example.json", 256],
];

function artifacts(exists) {
  return [
    ...HUMAN_KEYS.map(([key, relative, bytes]) => ({
      key,
      group: "report",
      path: `E:/work/demo/report/${relative}`,
      relative,
      bytes: exists ? bytes : 0,
      exists,
      preview: exists ? `${relative} preview` : "",
    })),
    ...AI_KEYS.map(([key, relative, bytes]) => ({
      key,
      group: "knowledge",
      path: `E:/work/demo/knowledge/${relative}`,
      relative,
      bytes: exists ? bytes : 0,
      exists,
      preview: exists ? `${relative} preview` : "",
    })),
  ];
}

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
  issues_total: 1,
  actionable_total: 1,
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
    none_fields: 1,
    confirmed_groups: 0,
    confirmed_fields: 0,
  },
};

const catalog = {
  ready: true,
  message: "",
  db_type: "sqlite",
  tables: [
    { name: "orders", schema: "main", kind: "table", comment: "订单", prefix: "", column_count: 1, confirmed_count: 0, missing_count: 1, issue_count: 1 },
  ],
  counts: { tables: 1, views: 0, fields: 1, confirmed_fields: 0, covered_fields: 0, coverage_pct: 0, issues: 1, drafts_pending: 0 },
};

const entry = {
  id: "comment:orders.member_code",
  table: "orders",
  column: "member_code",
  kind: "supplement_comment",
  local_text: "下单会员编号",
  suggestion: "add_source_comment",
  issue_kind: null,
  fields: ["orders.member_code"],
  reason: "still_missing",
  verified: false,
  verified_at: null,
};

function makeInvoke() {
  const calls = [];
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
    if (command === "registry_page") {
      return { total: 1, matched: 1, offset: 0, limit: 60, rows: [] };
    }
    if (command === "app_version") return { version: "0.0.4", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "export_status") return { directory: "E:/work/demo/report", files: artifacts(false) };
    if (command === "export_bundle") return { directory: "E:/work/demo/report", files: artifacts(true) };
    if (command === "export_artifact") {
      return {
        key: args.input.key,
        group: "report",
        path: `E:/work/demo/report/remediation.md`,
        relative: "remediation.md",
        bytes: 2048,
        exists: true,
        preview: "remediation.md preview",
      };
    }
    if (command === "remediation_preview") {
      return {
        items: [entry],
        markdown: "# 整改建议\n\n| 表 | 字段 |\n| --- | --- |\n| orders | member_code |\n",
        sql_draft: "-- 未执行 · 需人工审核\n-- [手工处理] orders.member_code = 下单会员编号\n",
        generated_at: "2026-12-12T00:00:00Z",
        total: 1,
        supplement: 1,
        resolutions: 0,
        cleanup: 0,
      };
    }
    if (command === "remediation_resolved_list") {
      return { items: [], markdown: "", has_previous: false, note: "还没有上一次扫描留档，先执行一次复扫再对账" };
    }
    if (command === "open_path") return null;
    return null;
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

test("export sheet lists real artifacts and exports the whole matrix", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".header-actions button").length > 0);
    buttonByText(ui, "导出").click();
    await waitFor(() => invoke.count("export_status") === 1);
    await waitFor(() => ui.text().includes("数据字典（离线 HTML）"));
    assert.ok(ui.text().includes("整改建议文档"));
    assert.ok(ui.text().includes("字段清单（CSV）"));
    assert.equal(buttonByText(ui, "给「AI」看"), undefined);
    assert.equal(buttonByText(ui, "给「人」看"), undefined);
    assert.ok(ui.text().includes("全部导出物（16）"));
    assert.ok(ui.text().includes("llms.txt"));
    assert.ok(ui.text().includes("MCP 示例配置"));
    assert.ok(ui.host.querySelectorAll(".export-folder-tag").length === 16);
    buttonByText(ui, "导出全部").click();
    await waitFor(() => invoke.count("export_bundle") === 1);
    await waitFor(() => ui.text().includes("已导出 16 个文件"));
    assert.ok(ui.text().includes("KB"));
    assert.equal(invoke.count("export_artifact"), 0);
    await waitFor(() => ui.host.querySelector(".vim-mode") !== null);
    const vimViewer = ui.host.querySelector(".vim-viewer");
    assert.ok(vimViewer.querySelector(".vim-mode").textContent.includes("普通模式"));
    assert.ok(vimViewer.querySelector(".vim-status").textContent.includes("dictionary.html"));
    assert.ok(vimViewer.querySelectorAll(".vim-line").length >= 1);
  } finally {
    await ui.cleanup();
  }
});

test("issues remediation tab renders items and draft sql", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".rail-nav .nav-item").length >= 4);
    buttonByText(ui, "问题清单").click();
    await waitFor(() => ui.host.querySelectorAll(".query-toolbar .seg-tab").length > 0);
    const confirmedTab = [...ui.host.querySelectorAll(".query-toolbar .seg-tab")].find((node) =>
      (node.textContent || "").includes("已确认"),
    );
    assert.ok(confirmedTab, "the confirmed queue tab must exist");
    confirmedTab.click();
    await waitFor(() => [...ui.host.querySelectorAll("button")].find((item) => (item.textContent || "").includes("整改建议文档")) !== undefined);
    [...ui.host.querySelectorAll("button")].find((item) => (item.textContent || "").includes("整改建议文档")).click();
    await waitFor(() => invoke.count("remediation_preview") === 1);
    await waitFor(() => ui.text().includes("共 1 项"));
    assert.ok(ui.text().includes("补源库注释"));
    assert.ok(ui.text().includes("在源库补注释，与本地说明一致"));
    assert.ok(ui.text().includes("orders.member_code"));
    assert.ok(ui.text().includes("草稿 SQL（不会执行）"));
  } finally {
    await ui.cleanup();
  }
});

test("issues resolved tab reports the rescan ledger honestly", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".rail-nav .nav-item").length >= 4);
    buttonByText(ui, "问题清单").click();
    await waitFor(() => ui.host.querySelectorAll(".query-toolbar .seg-tab").length > 0);
    const confirmedTab = [...ui.host.querySelectorAll(".query-toolbar .seg-tab")].find((node) =>
      (node.textContent || "").includes("已确认"),
    );
    assert.ok(confirmedTab, "the confirmed queue tab must exist");
    confirmedTab.click();
    await waitFor(() => [...ui.host.querySelectorAll("button")].find((item) => (item.textContent || "").includes("源库已解决")) !== undefined);
    [...ui.host.querySelectorAll("button")].find((item) => (item.textContent || "").includes("源库已解决")).click();
    await waitFor(() => invoke.count("remediation_resolved_list") === 1);
    await waitFor(() => ui.text().includes("还没有上一次扫描留档"));
    assert.ok(ui.text().includes("还没有复扫解决记录"));
  } finally {
    await ui.cleanup();
  }
});

test("dynamic artifact and remediation keys exist in both dictionaries", () => {
  const keys = [
    ...HUMAN_KEYS.map(([key]) => `artifact_${key}`),
    ...AI_KEYS.map(([key]) => `artifact_${key}`),
    "remed_kind_supplement_comment",
    "remed_kind_issue_resolution",
    "remed_kind_cleanup_temporary",
    "remed_action_add_source_comment",
    "remed_action_unify_in_source",
    "remed_action_drop_when_unreferenced",
    "remed_action_move_consumers_first",
    "remed_reason_source_comment_added",
    "remed_reason_object_removed",
    "remed_reason_source_table_removed",
    "remed_reason_source_issue_gone",
    "remed_reason_still_missing",
    "remed_reason_table_still_present",
    "remed_reason_issue_still_open",
    "remed_reason_not_rescanned",
  ];
  for (const key of keys) assert.ok(hasKey(key), `missing i18n key: ${key}`);
});
