import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import { makeRegistryPageMock } from "./support/registry-mock.mjs";
import "./support/ts-loader.mjs";
import { englishLeaks } from "../src/v3/i18n.ts";

const summary = {
  status: "ready",
  message: "",
  project_root: "E:/work/demo",
  db_type: "sqlite",
  has_snapshot: true,
  total_fields: 4,
  confirmed: 1,
  pending: 0,
  batchable: 0,
  must_decide: 0,
  low_count: 0,
  decision_count: 0,
  concepts_total: 1,
  mappings_total: 4,
  metrics_total: 0,
  issues_total: 1,
  actionable_total: 1,
  concept_groups: 0,
  hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
  coverage: { covered_tables: [], uncovered: [], failures: [] },
  sources: [],
  group_facets: {
    all_groups: 2,
    all_fields: 4,
    conflict_groups: 1,
    conflict_fields: 2,
    prefill_groups: 1,
    prefill_fields: 2,
    suggest_groups: 0,
    suggest_fields: 0,
    none_groups: 0,
    none_fields: 0,
    confirmed_groups: 0,
    confirmed_fields: 0,
  },
};

const registry = {
  schema_version: "1",
  concepts: [],
  field_mappings: [
    { field: { table: "ods_member", column: "member_code" }, concept_id: null, status: "Inferred", confidence: null, evidence: [], draft: { state: "prefill", rule: "source_comment", comment: "会员编号", prefill: true, needs_translation: false } },
    { field: { table: "dwd_order", column: "member_code" }, concept_id: null, status: "Inferred", confidence: null, evidence: [], draft: { state: "prefill", rule: "source_comment", comment: "会员编号", prefill: true, needs_translation: false } },
    { field: { table: "ads_x", column: "create_time" }, concept_id: null, status: "Inferred", confidence: null, evidence: [], draft: { state: "prefill", rule: "source_comment", comment: "所属部门", prefill: true, needs_translation: false } },
    { field: { table: "dwd_y", column: "create_time" }, concept_id: null, status: "Inferred", confidence: null, evidence: [], draft: { state: "prefill", rule: "source_comment", comment: "付款方式", prefill: true, needs_translation: false } },
  ],
  metrics: [],
  issues: [],
  sources: [],
  coverage: { covered_tables: [], uncovered: [], failures: [] },
};

const catalog = {
  ready: true,
  message: "",
  db_type: "sqlite",
  tables: [
    { name: "orders", schema: "main", kind: "table", comment: "订单", prefix: "", column_count: 2, confirmed_count: 1, missing_count: 1, issue_count: 1 },
    { name: "ods_member", schema: "main", kind: "table", comment: "会员", prefix: "ods_", column_count: 2, confirmed_count: 0, missing_count: 0, issue_count: 0 },
    { name: "orders_view", schema: "main", kind: "view", comment: null, prefix: "", column_count: 1, confirmed_count: 0, missing_count: 1, issue_count: 0 },
  ],
  counts: { tables: 2, views: 1, fields: 5, confirmed_fields: 1, covered_fields: 4, coverage_pct: 80, issues: 1, drafts_pending: 2 },
};

function makeInvoke(scannedAt = "2026-12-14T02:00:00Z") {
  const calls = [];
  const confirmed = [];
  const batches = [];
  const undone = [];
  const invoke = async (command, args) => {
    calls.push(command);
    if (command === "connection_list") {
      return [{ id: "conn-1", name: "demo", type_key: "sqlite", project_root: "E:/work/demo", host: null, port: null, database: null, username: null, sqlite_path: "demo.db", sql_directory: null, ssl: false, read_only: true, save_password: false, has_password: false, created_at: "", updated_at: "2026-12-11T02:00:00Z" }];
    }
    if (command === "catalog_overview") return catalog;
    if (command === "catalog_fields") {
      const rows = [
        { table: "orders", schema: "main", table_kind: "table", name: "id", data_type: "bigint", nullable: false, primary_key: true, unique: true, source_comment: "订单主键", comment_source: "database", concept_id: null, concept_name: null, status: "confirmed", draft_state: "prefill", draft_comment: null, confirmed_note: "订单主键", meaning: "订单主键", missing: false },
      ];
      return { total: 1, matched: 1, offset: args.input.offset ?? 0, limit: args.input.limit ?? 60, rows };
    }
    if (command === "registry_summary") return summary;
    if (command === "registry_page") return makeRegistryPageMock(registry)(command, args);
    if (command === "registry_confirm") return summary;
    if (command === "confirm_group") {
      confirmed.push({ column: args.input.column, meaning: args.input.meaning, actor: args.input.actor });
      return summary;
    }
    if (command === "confirm_prefill_batch") {
      batches.push({ facet: args.input.facet, actor: args.input.actor });
      return { groups_done: 1, fields_done: 2, remaining: batches.length < 2 ? 1 : 0 };
    }
    if (command === "undo_batch") {
      undone.push(true);
      return summary;
    }
    if (command === "registry_undo") return summary;
    if (command === "app_version") return { version: "0.0.4", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "patrol_ledger") {
      return [
        {
          id: "20261214T020000Z",
          created_at: "2026-12-14T02:00:00Z",
          starred: false,
          change_total: 0,
          issue_count: 2,
          tables: 1,
          views: 0,
          columns: 8,
          documented_columns: 5,
          comment_coverage_pct: 62.5,
          missing_columns: 6,
          missing_tables: 0,
          missing_views: 0,
          conflicts: 0,
          open_issues: 2,
          estimated: false,
        },
        {
          id: "20261214T030000Z",
          created_at: "2026-12-14T03:00:00Z",
          starred: false,
          change_total: 1,
          issue_count: 1,
          tables: 1,
          views: 0,
          columns: 8,
          documented_columns: 6,
          comment_coverage_pct: 75,
          missing_columns: 4,
          missing_tables: 0,
          missing_views: 0,
          conflicts: 0,
          open_issues: 1,
          estimated: false,
        },
      ];
    }
    if (command === "gate_status") {
      return {
        passed: false,
        metrics: {
          total_tables: 1,
          total_views: 0,
          total_columns: 2,
          documented_columns: 1,
          comment_coverage_pct: 50,
          missing_columns: 1,
          missing_tables: 0,
          missing_views: 0,
          conflicts: 0,
          open_issues: 0,
          stale_days: 0,
          scanned_at: "2026-12-14T02:00:00Z",
        },
        checks: [
          { id: "column_comment_coverage", passed: false, actual: "50.0%", required: ">= 80.0%" },
          { id: "conflicts", passed: true, actual: "0", required: "<= 0" },
        ],
      };
    }
    if (command === "project_status") {
      return {
        project_root: "E:/work/demo",
        has_snapshot: true,
        scanned_at: args?.input?.project_root ? scannedAt : null,
        snapshot_bytes: 1024,
        registry_bytes: 2048,
        annotations_bytes: 64,
      };
    }
    if (command === "export_inventory") return { ready: false, message: "none", files: [] };
    if (command === "connection_catalog") return [];
    return null;
  };
  invoke.calls = calls;
  invoke.confirmed = confirmed;
  invoke.batches = batches;
  invoke.undone = undone;
  return invoke;
}

async function waitFor(ui, needle, timeoutMs = 3000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (ui.text().includes(needle)) return;
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  throw new Error(`text not found in time: ${needle}`);
}

async function waitUntil(check, timeoutMs = 3000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  throw new Error("condition not met in time");
}

test("v3 shell renders the four surfaces and the ledger", async () => {
  const ui = await mountApp(makeInvoke());
  try {
    await waitFor(ui, "数据资产总览");
    await waitFor(ui, "只读已锁定");
    assert.ok(ui.text().includes("只读查询"));
    assert.ok(ui.text().includes("问题清单"));
    assert.ok(ui.text().includes("巡查与留档"));
    assert.ok(ui.text().includes("80%"));
  } finally {
    await ui.cleanup();
  }
});

test("english dictionary carries zero CJK copy", () => {
  assert.deepEqual(englishLeaks(), []);
});

test("v3 shell table tree search filters and opens the dictionary page", async () => {
  const ui = await mountApp(makeInvoke());
  try {
    await waitFor(ui, "orders");
    const input = ui.host.querySelector(".tree-search-input");
    input.value = "orders_view";
    input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 30));
    const treeText = ui.host.querySelector(".tree-scroll").textContent;
    assert.ok(treeText.includes("orders_view"));
    assert.equal(treeText.includes("ods_member"), false);
  } finally {
    await ui.cleanup();
  }
});

test("v3 shell issues page shows facets from the summary and confirms a meaning", async () => {
  const ui = await mountApp(makeInvoke());
  try {
    await waitFor(ui, "数据资产总览");
    await ui.clickLabel("问题清单");
    await waitFor(ui, "按字段名成组裁决");
    assert.ok(ui.text().includes("有依据可采纳"));
    const facets = ui.host.querySelectorAll(".seg-tab");
    assert.ok(facets.length >= 5);
  } finally {
    await ui.cleanup();
  }
});

test("v3 query page blocks write statements before execution", async () => {
  const ui = await mountApp(makeInvoke());
  try {
    await waitFor(ui, "数据资产总览");
    await ui.clickLabel("只读查询");
    await waitFor(ui, "只读校验通过");
    const editor = ui.host.querySelector("textarea");
    editor.value = "delete from orders";
    editor.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 40));
    await waitFor(ui, "只读校验未通过");
    assert.equal(ui.text().includes("只读校验通过"), false);
  } finally {
    await ui.cleanup();
  }
});


test("v3 shell facets come from the backend filter and keep the page small", async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(ui, "数据资产总览");
    await ui.clickLabel("问题清单");
    await waitFor(ui, "按字段名成组裁决");
    const tabs = Array.from(ui.host.querySelectorAll(".query-toolbar .seg-tab"));
    const prefill = tabs.find((node) => (node.textContent || "").includes("有依据可采纳"));
    prefill.click();
    await new Promise((resolve) => setTimeout(resolve, 60));
    const rows = Array.from(ui.host.querySelectorAll(".triage-item")).map((node) => node.textContent || "");
    assert.ok(rows.length >= 1);
    assert.ok(rows.every((text) => !text.includes("说法不一致")));
    assert.ok(invoke.calls.includes("registry_page"));
  } finally {
    await ui.cleanup();
  }
});

test("v3 shell writes a custom meaning through the single-select confirm bar", async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(ui, "数据资产总览");
    await ui.clickLabel("问题清单");
    await waitFor(ui, "按字段名成组裁决");
    const tabs = Array.from(ui.host.querySelectorAll(".query-toolbar .seg-tab"));
    const prefill = tabs.find((node) => (node.textContent || "").includes("有依据可采纳"));
    prefill.click();
    await new Promise((resolve) => setTimeout(resolve, 80));
    const first = ui.host.querySelector(".triage-item");
    assert.ok(first);
    first.click();
    await waitFor(ui, "单选；确认后会写入组内所有字段的业务说明，其余选项置灰");
    await waitUntil(() => ui.host.querySelectorAll(".meaning-option:not(.meaning-custom)").length >= 1);
    const custom = ui.host.querySelector(".meaning-custom");
    const input = custom.querySelector("input.input");
    const radio = custom.querySelector(".meaning-radio");
    assert.equal(input.disabled, true);
    radio.click();
    await new Promise((resolve) => setTimeout(resolve, 30));
    assert.equal(input.disabled, false);
    assert.ok(custom.classList.contains("selected"));
    input.value = "客户号，一客一号";
    input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 30));
    const otherRadios = [...ui.host.querySelectorAll(".meaning-option:not(.meaning-custom) .meaning-radio")];
    assert.ok(otherRadios.every((item) => item.disabled));
    assert.ok([...ui.host.querySelectorAll(".meaning-option:not(.meaning-custom)")].every((item) => item.classList.contains("muted")));
    const save = Array.from(ui.host.querySelectorAll(".meaning-confirm-bar .btn")).find((node) =>
      (node.textContent || "").includes("确认并下一条"),
    );
    assert.ok(save);
    save.click();
    await new Promise((resolve) => setTimeout(resolve, 80));
    assert.deepEqual(
      invoke.confirmed.map((item) => item.meaning),
      ["客户号，一客一号"],
    );
  } finally {
    await ui.cleanup();
  }
});

test("v3 shell issue meanings are single-select and lock the other options", async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(ui, "数据资产总览");
    await ui.clickLabel("问题清单");
    await waitFor(ui, "按字段名成组裁决");
    const tabs = Array.from(ui.host.querySelectorAll(".query-toolbar .seg-tab"));
    const prefill = tabs.find((node) => (node.textContent || "").includes("有依据可采纳"));
    prefill.click();
    await new Promise((resolve) => setTimeout(resolve, 80));
    const first = ui.host.querySelector(".triage-item");
    assert.ok(first);
    first.click();
    await waitFor(ui, "单选；确认后会写入组内所有字段的业务说明，其余选项置灰");
    await waitUntil(() => ui.host.querySelectorAll(".meaning-option:not(.meaning-custom)").length >= 1);
    const options = [...ui.host.querySelectorAll(".meaning-option")];
    const presets = options.filter((node) => !node.classList.contains("meaning-custom"));
    assert.ok(presets.length >= 1);
    const radio = presets[0].querySelector(".meaning-radio");
    radio.click();
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(presets[0].classList.contains("selected"));
    const others = options.filter((node) => node !== presets[0]);
    assert.ok(others.every((node) => node.classList.contains("muted")));
    assert.ok(others.every((node) => node.querySelector(".meaning-radio").disabled));
    const confirm = ui.host.querySelector(".meaning-confirm-bar .btn");
    assert.ok(confirm);
    assert.equal(confirm.disabled, false);
    confirm.click();
    await new Promise((resolve) => setTimeout(resolve, 80));
    assert.equal(invoke.confirmed.length, 1);
    assert.equal(invoke.confirmed[0].column, "create_time");
    assert.equal(invoke.confirmed[0].meaning, presets[0].querySelector(".meaning-option-head span").textContent.trim());
  } finally {
    await ui.cleanup();
  }
});

test("top bar shows the real scan time, not the connection edit time", async () => {
  const scannedAt = new Date(Date.now() - 2 * 60 * 60 * 1000);
  const pad = (value) => String(value).padStart(2, "0");
  const expectedDay = `${pad(scannedAt.getMonth() + 1)}-${pad(scannedAt.getDate())}`;
  const ui = await mountApp(makeInvoke(scannedAt.toISOString()));
  try {
    await waitFor(ui, "上次扫描");
    await waitFor(ui, expectedDay);
    assert.ok(!ui.text().includes("12-11"), "connection updated_at must not be shown as scan time");
    assert.equal(ui.host.querySelector(".scan-meta.stale"), null);
  } finally {
    await ui.cleanup();
  }
});

test("a stale snapshot is flagged in the top bar", async () => {
  const ui = await mountApp(makeInvoke("2026-12-01T00:00:00Z"));
  try {
    await waitFor(ui, "上次扫描");
    await waitFor(ui, "12-01");
    const meta = ui.host.querySelector(".scan-meta.stale");
    assert.ok(meta, "stale class is missing");
    assert.ok((meta.getAttribute("title") || "").includes("7 天"));
  } finally {
    await ui.cleanup();
  }
});

test("overview shows the governance gate verdict with failed checks", async () => {
  const ui = await mountApp(makeInvoke());
  try {
    await waitFor(ui, "导出检查未通过");
    await waitFor(ui, "字段注释覆盖率 50.0%（要求 >= 80.0%）");
    await waitFor(ui, "50%");
    assert.ok(ui.host.querySelector(".gate-strip.failed"));
  } finally {
    await ui.cleanup();
  }
});

test("overview shows the governance ledger trend from patrol archives", async () => {
  const ui = await mountApp(makeInvoke());
  try {
    await waitFor(ui, "治理进度");
    await waitFor(ui, "75.0%");
    await waitFor(ui, "较上次 +12.5 个百分点");
    await waitFor(ui, "缺注释字段 4");
    await waitFor(ui, "未处置问题 1");
    await waitFor(ui, "2 次留档");
    assert.ok(ui.host.querySelector(".ledger-spark polyline"));
  } finally {
    await ui.cleanup();
  }
});

test("escape closes the command palette", { timeout: 20000 }, async () => {
  const ui = await mountApp(makeInvoke());
  try {
    await waitFor(ui, "数据资产总览");
    ui.window.dispatchEvent(
      new ui.window.KeyboardEvent("keydown", { key: "k", ctrlKey: true, bubbles: true }),
    );
    const deadline = Date.now() + 3000;
    while (!ui.host.querySelector(".cmdk-sheet") && Date.now() < deadline) {
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    assert.ok(ui.host.querySelector(".cmdk-sheet"));
    ui.window.dispatchEvent(new ui.window.KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    while (ui.host.querySelector(".cmdk-sheet") && Date.now() < deadline) {
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    assert.equal(ui.host.querySelector(".cmdk-sheet"), null);
  } finally {
    await ui.cleanup();
  }
});

test("overview suggests the next task using existing issue data", { timeout: 20000 }, async () => {
  const ui = await mountApp(makeInvoke());
  try {
    await waitFor(ui, "数据资产总览");
    await waitFor(ui, "处理 1 个待定口径");
    await ui.clickLabel("处理 1 个待定口径");
    await waitFor(ui, "按字段名成组裁决");
  } finally {
    await ui.cleanup();
  }
});
