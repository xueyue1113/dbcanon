import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import { makeRegistryPageMock } from "./support/registry-mock.mjs";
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

const tables = [
  { name: "ods_member", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
  { name: "ads_a", schema: "main", kind: "table", comment: null, prefix: "ads_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
  { name: "ads_b", schema: "main", kind: "table", comment: null, prefix: "ads_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
  { name: "dwd_z", schema: "main", kind: "table", comment: null, prefix: "dwd_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
];

function mapping(table, column, comment) {
  return {
    field: { table, column },
    concept_id: null,
    status: "Inferred",
    confidence: null,
    evidence: [],
    draft: comment
      ? { state: "prefill", rule: "source_comment", comment, prefill: true, needs_translation: false }
      : null,
  };
}

function makeRegistry() {
  return {
    schema_version: "1",
    concepts: [],
    metrics: [],
    issues: [],
    field_mappings: [
      mapping("ods_member", "member_code", "会员编号"),
      mapping("ads_a", "pay_amount_30d", null),
      mapping("ads_b", "pay_amount_60d", null),
      mapping("dwd_z", "note", null),
    ],
    sources: [],
    coverage: { covered_tables: [], uncovered: [], failures: [] },
  };
}

const semanticRow = {
  table: "orders",
  column: "status",
  data_type: "varchar",
  comment: "状态",
  rules: ["enum"],
  declared: [{ value: "1", label: "已支付" }],
  observed: [{ value: "0", count: 10 }, { value: "1", count: 2 }],
  unexpected: ["0"],
  missing: [],
  rule_issues: [],
  note: null,
  stats: { sampled: 12, nulls: 0, distinct: 2, min_length: 1, max_length: 1, min_value: null, max_value: null },
  status: "mismatch",
  resolved: null,
};

const tableDetail = {
  table: tables[0],
  columns: [
    {
      name: "member_code",
      table: "ods_member",
      data_type: "varchar",
      nullable: true,
      primary_key: false,
      unique: false,
      source_comment: "会员编号",
      draft_comment: null,
      confirmed_note: "会员编号",
      status: "confirmed",
      concept_name: null,
    },
  ],
  related: [],
  downstream_views: [],
  downstream_sql: [],
  issues: [],
};

function delay(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function waitFor(check, timeoutMs = 5000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (check()) return;
    await delay(40);
  }
  throw new Error("condition not met in time");
}

function clearStorage() {
  for (let index = window.localStorage.length - 1; index >= 0; index -= 1) {
    const key = window.localStorage.key(index);
    if (key && key.startsWith("dbcanon.v3.")) window.localStorage.removeItem(key);
  }
}

function makeInvoke() {
  const registry = makeRegistry();
  const ignored = new Set();
  const calls = [];
  const groups = () => {
    const known = new Map();
    for (const item of registry.field_mappings) {
      const name = item.field.column;
      if (!known.has(name)) known.set(name, []);
      known.get(name).push(item);
    }
    return [...known.keys()];
  };
  const statusOf = (name) => {
    if (ignored.has(name)) return "ignored";
    return name === "member_code" ? "prefill" : "none";
  };
  const summary = () => {
    const facets = {
      all_groups: groups().length,
      all_fields: registry.field_mappings.length,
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
    };
    let ignoredFields = 0;
    for (const name of groups()) {
      const status = statusOf(name);
      const count = registry.field_mappings.filter((item) => item.field.column === name).length;
      if (status === "prefill") {
        facets.prefill_groups += 1;
        facets.prefill_fields += count;
      } else if (status === "ignored") {
        facets.ignored_groups += 1;
        facets.ignored_fields += count;
        ignoredFields += count;
      } else {
        facets.none_groups += 1;
        facets.none_fields += count;
      }
    }
    return {
      status: "ready",
      message: "",
      project_root: "E:/work/demo",
      db_type: "sqlite",
      has_snapshot: true,
      total_fields: registry.field_mappings.length,
      confirmed: 0,
      pending: registry.field_mappings.length - ignoredFields,
      batchable: 0,
      must_decide: 0,
      low_count: 0,
      decision_count: 0,
      concepts_total: 0,
      mappings_total: registry.field_mappings.length,
      metrics_total: 0,
      issues_total: 0,
      actionable_total: 0,
      concept_groups: 0,
      hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
      coverage: { covered_tables: [], uncovered: [], failures: [] },
      sources: [],
      ignored_groups: facets.ignored_groups,
      ignored_fields: facets.ignored_fields,
      group_facets: facets,
    };
  };
  const pageMock = makeRegistryPageMock(registry, "zh", { ignored });
  const invoke = async (command, args) => {
    calls.push({ command, args });
    const input = args?.input ?? {};
    if (command === "connection_list") return [connection];
    if (command === "catalog_overview") {
      return {
        ready: true,
        message: "",
        db_type: "sqlite",
        tables,
        counts: { tables: 4, views: 0, fields: 4, confirmed_fields: 0, covered_fields: 4, coverage_pct: 100, issues: 0, drafts_pending: 1 },
      };
    }
    if (command === "catalog_fields") return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    if (command === "table_detail") return tableDetail;
    if (command === "registry_summary") return summary();
    if (command === "registry_page") return pageMock(command, args);
    if (command === "registry_ignore") {
      const columns = [...(input.columns ?? [])];
      if (input.facet === "none") {
        for (const name of groups()) {
          if (statusOf(name) === "none") columns.push(name);
        }
      }
      if (input.facet === "ignored") {
        for (const name of [...ignored]) columns.push(name);
      }
      for (const name of columns) {
        if (input.ignored) ignored.add(name);
        else ignored.delete(name);
      }
      return summary();
    }
    if (command === "registry_similar_clusters") {
      const missing = groups().filter((name) => statusOf(name) === "none");
      const pay = missing.filter((name) => name.startsWith("pay_amount_"));
      if (pay.length > 1) {
        return [
          {
            key: "payamountd",
            fields: pay.length,
            groups: pay.map((name) => ({ name, field_count: 1, table_count: 1, status: "none" })),
          },
        ];
      }
      return [];
    }
    if (command === "registry_similar_refs") return [];
    if (command === "registry_group_members" || command === "registry_group_member") return { rows: [] };
    if (command === "semantic_report") {
      return {
        report: {
          project_root: "E:/work/demo",
          generated_at: "2026-12-17T10:00:00Z",
          sample_rows: 200,
          full_table: false,
          max_tables: 30,
          queries: 1,
          sampled_tables: 1,
          checked_fields: 1,
          mismatch_fields: 1,
          ok_fields: 0,
          unknown_fields: 0,
          rows: [semanticRow],
        },
        changes: { new_keys: [], gone_keys: [] },
      };
    }
    if (command === "semantic_sample_fields") return [];
    if (command === "app_version") return { version: "0.0.4", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "update_check") return { current: "0.0.4", latest: null, notes: null, published: null, available: false };
    if (command === "export_inventory") return { ready: false, message: "none", files: [] };
    if (command === "connection_catalog") return [];
    if (command === "project_status") {
      return { project_root: "E:/work/demo", has_snapshot: true, scanned_at: "2026-12-17T09:00:00Z", snapshot_bytes: 0, registry_bytes: 0, annotations_bytes: 0 };
    }
    if (command === "gate_status") return null;
    if (command === "patrol_ledger") return [];
    if (command === "semantic_fields") return [];
    return null;
  };
  invoke.calls = calls;
  invoke.ignored = ignored;
  invoke.callsOf = (command) => calls.filter((item) => item.command === command);
  return invoke;
}

async function openIssues(ui, facetLabel) {
  await waitFor(() => ui.text().includes("数据资产总览"));
  await ui.clickLabel("问题清单");
  await waitFor(() => ui.host.querySelector(".triage-split") !== null);
  if (facetLabel) {
    const tab = [...ui.host.querySelectorAll(".query-toolbar .seg-tab")].find((node) =>
      node.textContent.includes(facetLabel),
    );
    assert.ok(tab, `facet tab ${facetLabel}`);
    tab.click();
    await delay(60);
  }
}

test("missing-comment groups can be ignored one by one or in batch and restored from the ignored facet", { timeout: 30000 }, async () => {
  clearStorage();
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await openIssues(ui, "无依据");
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 3);
    await waitFor(() => ui.host.querySelector(".group-detail-actions button") !== null);
    const ignoreButton = [...ui.host.querySelectorAll(".group-detail-actions button")].find((node) =>
      node.textContent.includes("忽略此组"),
    );
    ignoreButton.click();
    await waitFor(() => invoke.ignored.has("note"));
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 2);

    const moreBtn = [...ui.host.querySelectorAll(".triage-more-wrap button")].find((node) =>
      node.getAttribute("aria-expanded") !== null,
    );
    assert.ok(moreBtn);
    moreBtn.click();
    await waitFor(() => ui.host.querySelector(".triage-more-pop") !== null);
    const batchButton = [...ui.host.querySelectorAll(".triage-more-pop button")].find((node) =>
      node.textContent.includes("批量忽略缺注释"),
    );
    assert.ok(batchButton);
    batchButton.click();
    await waitFor(() => ui.host.querySelector(".ignore-sheet") !== null);
    const modal = ui.host.querySelector(".ignore-sheet");
    assert.ok(modal.textContent.includes("2 组、2 个字段"));
    modal.querySelector(".modal-foot .btn-danger").click();
    await waitFor(() => invoke.ignored.size === 3);
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 0);
    assert.equal(ui.host.querySelector(".ignore-sheet"), null);
    const batchCall = invoke.callsOf("registry_ignore").at(-1);
    assert.equal(batchCall.args.input.facet, "none");
    assert.equal(batchCall.args.input.ignored, true);

    const ignoredTab = [...ui.host.querySelectorAll(".query-toolbar .seg-tab")].find((node) =>
      node.textContent.includes("已忽略"),
    );
    assert.ok(ignoredTab.textContent.includes("3"));
    ignoredTab.click();
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 3);
    await waitFor(() => ui.host.querySelector(".group-ignored-note") !== null);
    assert.equal(ui.host.querySelectorAll(".meaning-option").length, 0);
    const restore = [...ui.host.querySelectorAll(".group-detail-actions button")].find((node) =>
      node.textContent.includes("恢复待确认"),
    );
    assert.ok(restore);
    restore.click();
    await waitFor(() => invoke.ignored.size === 2);
    const restoreMoreBtn = [...ui.host.querySelectorAll(".triage-more-wrap button")].find((node) =>
      node.getAttribute("aria-expanded") !== null,
    );
    assert.ok(restoreMoreBtn);
    restoreMoreBtn.click();
    await waitFor(() => ui.host.querySelector(".triage-more-pop") !== null);
    await waitFor(() => {
      const node = [...ui.host.querySelectorAll(".triage-more-pop button")].find((item) =>
        item.textContent.includes("全部恢复"),
      );
      return Boolean(node) && !node.disabled;
    });
    const restoreAll = [...ui.host.querySelectorAll(".triage-more-pop button")].find((node) =>
      node.textContent.includes("全部恢复"),
    );
    restoreAll.click();
    await waitFor(() => invoke.ignored.size === 0);
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 0);
    const restoreAllCall = invoke.callsOf("registry_ignore").at(-1);
    assert.equal(restoreAllCall.args.input.facet, "ignored");
    assert.equal(restoreAllCall.args.input.ignored, false);
  } finally {
    await ui.cleanup();
  }
});

test("similar missing-comment fields are clustered and a cluster can be ignored at once", { timeout: 30000 }, async () => {
  clearStorage();
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await openIssues(ui, "无依据");
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 3);
    const moreBtn = [...ui.host.querySelectorAll(".triage-more-wrap button")].find((node) =>
      node.getAttribute("aria-expanded") !== null,
    );
    assert.ok(moreBtn);
    moreBtn.click();
    await waitFor(() => ui.host.querySelector(".triage-more-pop") !== null);
    const toggle = [...ui.host.querySelectorAll(".triage-more-pop button")].find((node) =>
      node.textContent.includes("相似字段归堆"),
    );
    assert.ok(toggle);
    toggle.click();
    await waitFor(() => ui.host.querySelectorAll(".cluster-card").length === 1);
    const card = ui.host.querySelector(".cluster-card");
    assert.ok(card.textContent.includes("payamountd"));
    assert.ok(card.textContent.includes("2 组 · 2 个字段"));
    const names = [...card.querySelectorAll(".cluster-member")].map((node) =>
      node.textContent.replace(/\s+/g, " ").trim(),
    );
    assert.ok(names.some((text) => text.includes("pay_amount_30d")));
    assert.ok(names.some((text) => text.includes("pay_amount_60d")));
    const ignoreButton = [...card.querySelectorAll("button")].find((node) =>
      node.textContent.includes("忽略整堆"),
    );
    ignoreButton.click();
    await waitFor(() => invoke.ignored.has("pay_amount_30d") && invoke.ignored.has("pay_amount_60d"));
    await waitFor(() => ui.host.querySelectorAll(".cluster-card").length === 0);
    assert.ok(ui.text().includes("当前缺注释分组里没有相似字段"));
    const call = invoke.callsOf("registry_ignore").at(-1);
    assert.deepEqual([...call.args.input.columns].sort(), ["pay_amount_30d", "pay_amount_60d"]);
    assert.equal(call.args.input.ignored, true);
  } finally {
    await ui.cleanup();
  }
});

test("issue checklist tab renders the semantic checklist as a table", { timeout: 30000 }, async () => {
  clearStorage();
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await openIssues(ui);
    const tab = [...ui.host.querySelectorAll(".tabs-line .tab-line")].find((node) =>
      node.textContent.includes("语义检查"),
    );
    assert.ok(tab);
    tab.click();
    await waitFor(() => ui.host.querySelector(".semantic-issue-panel table.semantic-table") !== null);
    const table = ui.host.querySelector(".semantic-issue-panel table.semantic-table");
    const headers = [...table.querySelectorAll("thead th")].map((node) => node.textContent.trim());
    assert.deepEqual(headers.slice(0, 4), ["表 / 字段", "类型", "字段注释", "提示规则"]);
    const row = table.querySelector("tbody tr");
    assert.ok(row);
    assert.ok(row.textContent.includes("orders.status"));
    assert.ok(row.textContent.includes("样本出现注释未列出的值"));
    assert.equal(row.querySelectorAll(".semantic-row-resolve button").length, 2);
  } finally {
    await ui.cleanup();
  }
});

test("layout splitters support keyboard resize and double-click reset on issues, semantic and table drawer", { timeout: 30000 }, async () => {
  clearStorage();
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await openIssues(ui);
    const split = ui.host.querySelector(".triage-split");
    assert.equal(split.style.getPropertyValue("--triage-left-w"), "520px");
    const resizer = ui.host.querySelector(".split-resizer");
    assert.equal(resizer.getAttribute("role"), "separator");
    resizer.dispatchEvent(new ui.window.KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    await delay(40);
    assert.equal(split.style.getPropertyValue("--triage-left-w"), "536px");
    resizer.dispatchEvent(new ui.window.MouseEvent("dblclick", { bubbles: true }));
    await delay(40);
    assert.equal(split.style.getPropertyValue("--triage-left-w"), "520px");

    await ui.clickLabel("语义检查");
    await waitFor(() => ui.host.querySelector(".semantic-split-resizer") !== null);
    const semanticSplit = ui.host.querySelector(".semantic-split");
    const semanticResizer = ui.host.querySelector(".semantic-split-resizer");
    assert.equal(semanticSplit.style.getPropertyValue("--semantic-left-w"), "440px");
    semanticResizer.dispatchEvent(new ui.window.KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    await delay(40);
    assert.equal(semanticSplit.style.getPropertyValue("--semantic-left-w"), "456px");
    semanticResizer.dispatchEvent(new ui.window.MouseEvent("dblclick", { bubbles: true }));
    await delay(40);
    assert.equal(semanticSplit.style.getPropertyValue("--semantic-left-w"), "440px");

    await ui.clickLabel("数据资产总览");
    await waitFor(() => ui.host.querySelector("tr.clickable-row") !== null);
    ui.host.querySelector("tr.clickable-row").click();
    await waitFor(() => ui.host.querySelector(".precision-table") !== null);
    await delay(60);
    const fieldRow = [...ui.host.querySelectorAll(".precision-table tbody tr")].find((node) =>
      node.textContent.includes("member_code"),
    );
    assert.ok(fieldRow);
    fieldRow.click();
    await waitFor(() => ui.host.querySelector(".drawer-sheet.table-drawer") !== null);
    const drawer = ui.host.querySelector(".drawer-sheet.table-drawer");
    assert.ok(drawer.style.width.includes("540px"));
    const drawerResizer = drawer.querySelector(".drawer-resizer");
    drawerResizer.dispatchEvent(new ui.window.KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    await delay(40);
    assert.ok(drawer.style.width.includes("556px"));
    drawerResizer.dispatchEvent(new ui.window.MouseEvent("dblclick", { bubbles: true }));
    await delay(40);
    assert.ok(drawer.style.width.includes("540px"));
  } finally {
    await ui.cleanup();
  }
});

test("similar field references fill the custom meaning input before confirmation", { timeout: 30000 }, async () => {
  clearStorage();
  const base = makeInvoke();
  const refs = [
    {
      name: "pay_amount_30d",
      status: "prefill",
      meaning: "近30天支付金额",
      field_count: 1,
      table_count: 1,
    },
  ];
  const confirmCalls = [];
  const invoke = async (command, args) => {
    if (command === "registry_similar_refs") return refs;
    if (command === "confirm_group") {
      confirmCalls.push(args.input);
      return null;
    }
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await openIssues(ui, "无依据");
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 3);
    const targetRow = [...ui.host.querySelectorAll(".triage-item")].find((node) =>
      node.textContent.includes("pay_amount_60d"),
    );
    assert.ok(targetRow);
    targetRow.click();
    await waitFor(() => {
      const detail = ui.host.querySelector(".triage-detail");
      return Boolean(
        detail &&
          detail.textContent.includes("pay_amount_60d") &&
          ui.host.querySelector(".similar-refs .similar-ref"),
      );
    }, 2000);
    const chip = ui.host.querySelector(".similar-ref-meaning");
    assert.ok(chip);
    assert.equal(chip.textContent.trim(), "近30天支付金额");
    const refButton = ui.host.querySelector(".similar-refs .similar-ref");
    assert.ok(refButton.textContent.includes("pay_amount_30d"));
    refButton.click();
    await waitFor(() => {
      const input = ui.host.querySelector(".meaning-custom input.input");
      return input && input.value === "近30天支付金额";
    });
    const radio = ui.host.querySelector(".meaning-custom .meaning-radio");
    assert.equal(radio.checked, true);
    const confirm = ui.host.querySelector(".meaning-confirm-bar .btn");
    assert.equal(confirm.disabled, false);
    confirm.click();
    await waitFor(() => confirmCalls.length === 1);
    assert.equal(confirmCalls[0].column, "pay_amount_60d");
    assert.equal(confirmCalls[0].meaning, "近30天支付金额");
  } finally {
    await ui.cleanup();
  }
});
