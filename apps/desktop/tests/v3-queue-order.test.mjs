import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";

const summary = {
  status: "ready",
  message: "",
  project_root: "E:/work/demo",
  db_type: "sqlite",
  has_snapshot: true,
  total_fields: 6,
  confirmed: 0,
  pending: 0,
  batchable: 0,
  must_decide: 0,
  low_count: 0,
  decision_count: 0,
  concepts_total: 0,
  mappings_total: 6,
  metrics_total: 0,
  issues_total: 0,
  actionable_total: 0,
  concept_groups: 0,
  hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
  coverage: { covered_tables: [], uncovered: [], failures: [] },
  sources: [],
  group_facets: {
    all_groups: 3,
    all_fields: 6,
    conflict_groups: 3,
    conflict_fields: 6,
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

const columns = [
  { table: "ods_member", column: "member_code" },
  { table: "dwd_member", column: "member_code" },
  { table: "dwd_order", column: "order_no" },
  { table: "dws_order", column: "order_no" },
  { table: "ads_time", column: "create_time" },
  { table: "dwd_time", column: "create_time" },
];

const groups = ["member_code", "order_no", "create_time"].map((name) => ({
  key: name,
  kind: "group",
  name,
  status: "conflict",
  table_count: 2,
  field_count: 2,
  caliber: name === "member_code" ? "会员编号" : name,
  translation_pending: false,
  suggestion: "",
  meanings: 1,
  meaning_forms: [{ forms: [name === "member_code" ? "会员编号" : name], fields: 2 }],
  comment_forms: 1,
}));

function delay(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function makeInvoke() {
  return async (command, args) => {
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
    if (command === "catalog_overview") {
      return {
        ready: true,
        message: "",
        db_type: "sqlite",
        tables: columns.map((item, index) => ({
          name: item.table,
          schema: "main",
          kind: "table",
          comment: null,
          prefix: "",
          column_count: 1,
          confirmed_count: 0,
          missing_count: 0,
          issue_count: 0,
          index,
        })),
        counts: { tables: 6, views: 0, fields: 6, confirmed_fields: 0, covered_fields: 6, coverage_pct: 100, issues: 0, drafts_pending: 6 },
      };
    }
    if (command === "catalog_fields") {
      return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    }
    if (command === "registry_summary") return summary;
    if (command === "registry_page") {
      const input = args?.input ?? {};
      if (input.view === "groups") {
        const q = String(input.q ?? "").trim().toLowerCase();
        const facet = String(input.facet ?? "").trim();
        await delay(q ? 15 : 700);
        const byFacet =
          facet && facet !== "all"
            ? groups.filter((item) => item.status === facet || (facet === "prefill" && item.status === "conflict"))
            : groups;
        const filtered = q ? byFacet.filter((item) => item.name.toLowerCase().includes(q)) : byFacet;
        return { view: "groups", offset: 0, limit: input.limit ?? 60, matched: filtered.length, total: groups.length, rows: filtered };
      }
      if (input.view === "group_members") {
        const name = String(input.q ?? "").trim();
        const rows = columns
          .filter((item) => item.column === name)
          .map((item) => ({ key: `${item.table}.${item.column}`, kind: "member", table: item.table, column: item.column, concept_id: null, status: "Inferred", confidence: null, evidence: [], draft: { state: "prefill", rule: "source_comment", comment: name, prefill: true, needs_translation: false } }));
        return { view: "group_members", offset: 0, limit: 200, matched: rows.length, total: rows.length, rows };
      }
      return { view: input.view, offset: 0, limit: 60, matched: 0, total: 0, rows: [] };
    }
    if (command === "app_version") return { version: "0.0.4", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "export_inventory") return { ready: false, message: "none", files: [] };
    if (command === "connection_catalog") return [];
    return null;
  };
}

function queueNumber(ui) {
  const spans = [...ui.host.querySelectorAll(".query-toolbar span.mono.tabular")];
  const hit = spans.find((item) => item.textContent.includes("当前队列"));
  if (!hit) return null;
  const match = hit.textContent.match(/(\d+)/);
  return match ? Number(match[1]) : null;
}

function rowNames(ui) {
  return [...ui.host.querySelectorAll(".triage-item")].map((item) => item.querySelector(".mono")?.textContent.trim() ?? "");
}

test("issue queue number and rows follow the latest search even when an older response lands later", async () => {
  const ui = await mountApp(makeInvoke());
  try {
    const deadline = Date.now() + 3000;
    while (Date.now() < deadline && !ui.text().includes("数据资产总览")) {
      await delay(40);
    }
    await ui.clickLabel("问题清单");
    await delay(40);
    const input = ui.host.querySelector(".query-toolbar input.input");
    assert.ok(input, "issues search input must exist");
    input.value = "member";
    input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));

    await delay(1000);

    assert.equal(queueNumber(ui), 1, "queue number must describe the filtered queue");
    assert.deepEqual(rowNames(ui), ["member_code"], "rows must not be replaced by the slower unfiltered response");
    assert.equal(input.value, "member");
  } finally {
    await ui.cleanup();
  }
});

test("issue queue number stays equal to the rendered rows after switching facets", async () => {
  const ui = await mountApp(makeInvoke());
  try {
    const deadline = Date.now() + 3000;
    while (Date.now() < deadline && !ui.text().includes("数据资产总览")) {
      await delay(40);
    }
    await ui.clickLabel("问题清单");
    await delay(1000);
    assert.equal(queueNumber(ui), 3, "the default commented facet holds every group in this fixture");

    const chips = [...ui.host.querySelectorAll(".query-toolbar .seg-tab")];
    const prefill = chips.find((item) => item.textContent.includes("冲突"));
    assert.ok(prefill, "the commented facet chip must exist");
    prefill.click();
    await delay(1000);

    assert.equal(queueNumber(ui), 3);
    assert.equal(rowNames(ui).length, 3);

    const suggest = chips.find((item) => item.textContent.includes("建议"));
    assert.ok(suggest, "suggestion facet chip must exist");
    suggest.click();
    await delay(1000);

    assert.equal(queueNumber(ui), 0);
    assert.deepEqual(rowNames(ui), []);
  } finally {
    await ui.cleanup();
  }
});

test("the status guide explains the facet order without counting patch copy", async () => {
  const ui = await mountApp(makeInvoke());
  try {
    const deadline = Date.now() + 3000;
    while (Date.now() < deadline && !ui.text().includes("数据资产总览")) {
      await delay(40);
    }
    await ui.clickLabel("问题清单");
    await delay(300);
    await delay(60);
    assert.equal(ui.text().includes("优先级：已确认"), false, "the guide starts collapsed");
    await ui.clickLabel("状态说明");
    await delay(60);
    const text = ui.text();
    assert.ok(text.includes("优先级：已确认"), "the guide must spell out the facet order on first visit");
    assert.equal(text.includes("两者数字不必相等"), false, "the counting patch copy is gone");
    await ui.clickLabel("收起说明");
    await delay(60);
    assert.equal(ui.text().includes("优先级：已确认"), false, "the guide collapses again");
  } finally {
    await ui.cleanup();
  }
});
