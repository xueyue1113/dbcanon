import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";
import { hasKey } from "../src/v3/i18n.ts";

const GROUPS = [
  { prefix: "dwd_", tables: 1, fields: 4 },
  { prefix: "ods_", tables: 2, fields: 6 },
  { prefix: "", tables: 1, fields: 2 },
];

const ARTIFACTS = [
  { key: "dictionary", group: "human", path: "E:/work/demo/report/dictionary.html", relative: "dictionary.html", bytes: 18432, exists: true, preview: "dictionary preview" },
  { key: "inventory", group: "human", path: "E:/work/demo/report/field-inventory.csv", relative: "field-inventory.csv", bytes: 4096, exists: true, preview: "inventory preview" },
  { key: "llms", group: "ai", path: "E:/work/demo/knowledge/llms.txt", relative: "llms.txt", bytes: 1024, exists: true, preview: "llms preview" },
];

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
    { name: "ods_order", schema: "main", kind: "table", comment: "订单", prefix: "ods_", column_count: 3, confirmed_count: 0, missing_count: 3, issue_count: 0 },
    { name: "dwd_customer", schema: "main", kind: "table", comment: "客户", prefix: "dwd_", column_count: 4, confirmed_count: 0, missing_count: 4, issue_count: 0 },
  ],
  counts: { tables: 2, views: 0, fields: 7, confirmed_fields: 0, covered_fields: 0, coverage_pct: 0, issues: 0, drafts_pending: 0 },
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
    if (command === "registry_page") return { total: 1, matched: 1, offset: 0, limit: 60, rows: [] };
    if (command === "app_version") return { version: "0.0.20", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "export_status") return { directory: "E:/work/demo/report", files: ARTIFACTS };
    if (command === "export_prefix_groups") return GROUPS;
    if (command === "export_bundle") return { directory: "E:/work/demo/report", files: ARTIFACTS };
    if (command === "export_artifact") {
      const key = args.input.key;
      const item = ARTIFACTS.find((file) => file.key === key) ?? ARTIFACTS[0];
      return { ...item, path: `E:/work/demo/${item.group === "human" ? "report" : "knowledge"}/${item.relative}` };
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

function groupChip(ui, label) {
  return [...ui.host.querySelectorAll(".export-prefix-list button")].find((item) => item.textContent.includes(label));
}

async function openExport(ui, invoke) {
  await waitFor(() => ui.host.querySelectorAll(".header-actions button").length > 0);
  buttonByText(ui, "导出").click();
  await waitFor(() => invoke.count("export_status") === 1);
  await waitFor(() => invoke.count("export_prefix_groups") === 1);
}

async function openPrefix(ui) {
  buttonByText(ui, "按表前缀").click();
  await waitFor(() => ui.host.querySelectorAll(".export-prefix-list button").length === 3);
}

test("export sheet defaults to whole database and exports without a prefix filter", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await openExport(ui, invoke);
    assert.ok(ui.text().includes("① 选择表范围"));
    assert.ok(ui.text().includes("全库 4 个对象 · 12 个字段"));
    assert.ok(ui.text().includes("② 选择要导出的文件"));
    buttonByText(ui, "导出全部文件").click();
    await waitFor(() => invoke.count("export_bundle") === 1);
    assert.equal(invoke.last("export_bundle").input.prefixes, null);
    await waitFor(() => ui.text().includes("已导出 3 个文件"));
  } finally {
    await ui.cleanup();
  }
});

test("choosing one prefix sends only that prefix for bundle and single-file export", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await openExport(ui, invoke);
    await openPrefix(ui);
    assert.ok(ui.text().includes("0 / 3 个前缀"));
    groupChip(ui, "ods_").click();
    await waitFor(() => ui.text().includes("已选 1 / 3 个前缀"));
    assert.ok(ui.text().includes("已选 1 个前缀 · 2 张表 · 6 个字段"));
    buttonByText(ui, "导出全部文件").click();
    await waitFor(() => invoke.count("export_bundle") === 1);
    assert.deepEqual(invoke.last("export_bundle").input.prefixes, ["ods_"]);
    await waitFor(() => {
      const btn = ui.host.querySelector(".export-file-row .export-row-btn");
      return Boolean(btn) && !btn.disabled;
    });
    const rowButton = ui.host.querySelector(".export-file-row .export-row-btn");
    rowButton.click();
    await waitFor(() => invoke.count("export_artifact") === 1);
    assert.deepEqual(invoke.last("export_artifact").input.prefixes, ["ods_"]);
  } finally {
    await ui.cleanup();
  }
});

test("empty prefix selection blocks export and select all restores the whole database", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await openExport(ui, invoke);
    await openPrefix(ui);
    await waitFor(() => ui.text().includes("至少选择一个前缀才能导出"));
    const exportAll = buttonByText(ui, "导出全部文件");
    assert.equal(exportAll.disabled, true);
    exportAll.click();
    await new Promise((resolve) => setTimeout(resolve, 60));
    assert.equal(invoke.count("export_bundle"), 0);
    buttonByText(ui, "全选").click();
    await waitFor(() => ui.text().includes("已选 3 / 3 个前缀"));
    assert.ok(!ui.text().includes("至少选择一个前缀才能导出"));
    buttonByText(ui, "导出全部文件").click();
    await waitFor(() => invoke.count("export_bundle") === 1);
    assert.deepEqual([...invoke.last("export_bundle").input.prefixes].sort(), ["", "dwd_", "ods_"]);
  } finally {
    await ui.cleanup();
  }
});

test("search narrows the visible prefix groups without changing the selection", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await openExport(ui, invoke);
    await openPrefix(ui);
    const search = ui.host.querySelector(".export-prefix-search");
    assert.ok(search);
    search.value = "ods";
    search.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await waitFor(() => ui.host.querySelectorAll(".export-prefix-list button").length === 1);
    assert.ok(ui.host.querySelector(".export-prefix-list button").textContent.includes("ods_"));
    assert.ok(ui.text().includes("0 / 3 个前缀"));
    search.value = "zzz";
    search.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await waitFor(() => ui.text().includes("没有匹配的前缀"));
    search.value = "";
    search.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await waitFor(() => ui.host.querySelectorAll(".export-prefix-list button").length === 3);
  } finally {
    await ui.cleanup();
  }
});

test("export prefix i18n keys exist in both dictionaries", () => {
  const keys = [
    "exportPrefixTitle",
    "exportPrefixSelected",
    "exportPrefixSearch",
    "exportPrefixAll",
    "exportPrefixClear",
    "exportPrefixGroupCount",
    "exportPrefixEmpty",
    "exportPrefixNoMatch",
    "exportScopeTitle",
    "exportScopeAll",
    "exportScopePrefix",
    "exportScopeAllSummary",
    "exportScopePickedSummary",
    "exportFilesTitle",
    "exportDestTitle",
    "exportDestReport",
    "exportDestKnowledge",
    "exportDestPending",
    "exportOpenFolder",
  ];
  for (const key of keys) assert.ok(hasKey(key), `missing i18n key: ${key}`);
});
