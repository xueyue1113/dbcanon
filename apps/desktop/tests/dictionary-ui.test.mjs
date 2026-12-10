import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";

const registry = {
  schema_version: "1",
  concepts: [
    { id: "c1", name: "会员编码", kind: "dimension", entity: "member", definition: "唯一会员编号", aliases: [], status: "confirmed", confidence: null },
  ],
  field_mappings: [
    { field: { table: "ods_member", column: "member_code" }, concept_id: "c1", status: "Confirmed", confidence: null, evidence: [{ kind: "comment", summary: "会员编号", source: "ods_member.member_code", score: 0.9, data_verified: true }] },
    { field: { table: "dwd_order", column: "member_code" }, concept_id: "c1", status: "Inferred", confidence: 0.7, evidence: [{ kind: "comment", summary: "会员编号", source: "dwd_order.member_code", score: 0.8, data_verified: false }] },
    { field: { table: "ads_x", column: "create_time" }, concept_id: null, status: "Inferred", confidence: null, evidence: [{ kind: "comment", summary: "创建时间", source: "ads_x.create_time", score: 0.6, data_verified: false }] },
    { field: { table: "dwd_y", column: "create_time" }, concept_id: null, status: "Inferred", confidence: null, evidence: [{ kind: "comment", summary: "制单日期", source: "dwd_y.create_time", score: 0.6, data_verified: false }] },
    { field: { table: "dwd_z", column: "note" }, concept_id: null, status: "Inferred", confidence: null, evidence: [] },
  ],
  metrics: [],
  issues: [],
  sources: [],
  coverage: { covered_tables: [], uncovered: [], failures: [] },
};

function makeInvoke() {
  return async (command) => {
    if (command === "connection_list") return [];
    if (command === "registry_summary") {
      return {
        status: "ready", message: "", project_root: "E:/work/gov", db_type: "sqlite", has_snapshot: false,
        total_fields: 5, confirmed: 0, pending: 0, batchable: 0, must_decide: 0, low_count: 0, decision_count: 0,
        concepts_total: 1, mappings_total: 5, metrics_total: 0, issues_total: 0, actionable_total: 0, concept_groups: 0,
        hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
        coverage: { covered_tables: [], uncovered: [], failures: [] },
        sources: [],
      };
    }
    throw new Error(`unexpected command ${command}`);
  };
}

async function withApp(run) {
  const ui = await mountApp(makeInvoke());
  try {
    ui.store.registry.value = registry;
    ui.store.form.project_root = "E:/work/gov";
    await run(ui);
  } finally {
    await ui.cleanup();
  }
}

function pressKey(ui, key) {
  ui.window.dispatchEvent(new ui.window.KeyboardEvent("keydown", { key, bubbles: true }));
  return new Promise((resolve) => setTimeout(resolve, 20));
}

test("dictionary page renders field-name groups with queue facets and status markers", async () => {
  await withApp(async (ui) => {
    ui.store.activeTab.value = "dictionary";
    await new Promise((resolve) => setTimeout(resolve, 20));
    const text = ui.text();
    assert.ok(text.includes("字段名组"));
    assert.ok(text.includes("数据字典/口径"));
    assert.ok(text.includes("冲突"));
    assert.ok(text.includes("可传播"));
    assert.ok(text.includes("无依据"));
    assert.ok(text.includes("create_time"));
    assert.ok(text.includes("2 种说法 · 二选一"));
    assert.ok(ui.host.querySelector(".dict-row"));
    assert.ok(ui.host.querySelector(".dict-evidence"));
    assert.ok(text.includes("同名不同义"));
    assert.ok(text.includes("创建时间"));
    assert.ok(text.includes("制单日期"));
  });
});

test("keyboard pick propagates once and Z reverts within the undo window", async () => {
  await withApp(async (ui) => {
    ui.store.activeTab.value = "dictionary";
    await new Promise((resolve) => setTimeout(resolve, 20));
    await pressKey(ui, "1");
    let text = ui.text();
    assert.ok(text.includes("已确认"));
    assert.ok(text.includes("定义一次，传播到 2 处"));
    await pressKey(ui, "z");
    text = ui.text();
    assert.ok(text.includes("已撤销"));
    assert.ok(text.includes("冲突"));
    assert.ok(!text.includes("定义一次，传播到 2 处"));
  });
});

test("ask page answers from the dictionary or honestly defers to the todo list", async () => {
  await withApp(async (ui) => {
    ui.store.activeTab.value = "ask";
    await new Promise((resolve) => setTimeout(resolve, 20));
    const input = ui.host.querySelector(".ask-input");
    input.value = "create_time 是什么口径";
    input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await ui.clickLabel("发送");
    await new Promise((resolve) => setTimeout(resolve, 30));
    let text = ui.text();
    assert.ok(text.includes("create_time"));
    assert.ok(text.includes("出现在 2 张表"));
    assert.ok(text.includes("需要裁决"));
    input.value = "今天天气怎么样";
    input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await ui.clickLabel("发送");
    await new Promise((resolve) => setTimeout(resolve, 30));
    text = ui.text();
    assert.ok(text.includes("我不确定"));
    assert.ok(text.includes("今天天气怎么样"));
    assert.ok(ui.host.querySelector(".ask-todo-list li"));
  });
});
