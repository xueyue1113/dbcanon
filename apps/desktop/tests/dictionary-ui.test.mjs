import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import { makeRegistryPageMock } from "./support/registry-mock.mjs";

const registry = {
  schema_version: "1",
  concepts: [
    { id: "c1", name: "会员编码", kind: "dimension", entity: "member", definition: "唯一会员编号", aliases: [], status: "confirmed", confidence: null },
  ],
  field_mappings: [
    { field: { table: "ods_member", column: "member_code" }, concept_id: "c1", status: "Confirmed", confidence: null, evidence: [{ kind: "comment", summary: "会员编号", source: "ods_member.member_code", score: 0.9, data_verified: true }], draft: { state: "prefill", rule: "comment", comment: "会员编号", prefill: true, needs_translation: false } },
    { field: { table: "dwd_order", column: "member_code" }, concept_id: "c1", status: "Inferred", confidence: 0.7, evidence: [{ kind: "comment", summary: "会员编号", source: "dwd_order.member_code", score: 0.8, data_verified: false }], draft: { state: "prefill", rule: "comment", comment: "会员编号", prefill: true, needs_translation: false } },
    { field: { table: "ads_x", column: "create_time" }, concept_id: "c1", status: "Inferred", confidence: null, evidence: [{ kind: "comment", summary: "下单时间", source: "ads_x.create_time", score: 0.6, data_verified: false }], draft: { state: "prefill", rule: "comment", comment: "下单时间", prefill: true, needs_translation: false } },
    { field: { table: "dwd_y", column: "create_time" }, concept_id: "c1", status: "Inferred", confidence: null, evidence: [{ kind: "comment", summary: "制单日期", source: "dwd_y.create_time", score: 0.6, data_verified: false }], draft: { state: "prefill", rule: "comment", comment: "制单日期", prefill: true, needs_translation: false } },
    { field: { table: "dwd_z", column: "note" }, concept_id: null, status: "Inferred", confidence: null, evidence: [], draft: { state: "none", rule: "", comment: null, prefill: false, needs_translation: false } },
  ],
  metrics: [],
  issues: [
    { id: "issue_sndm_1", kind: "same_name_different_meaning", severity: "medium", status: "open", source: "create_time", evidence: [{ kind: "comment", summary: "字段名 create_time 在 ads_x 注释为 下单时间 在 dwd_y 注释为 制单日期", source: null, score: 0.6, data_verified: false }] },
  ],
  sources: [],
  coverage: { covered_tables: [], uncovered: [], failures: [] },
};

function makeInvoke() {
  const calls = [];
  const invoke = async (command, args) => {
    calls.push(command);
    if (command === "connection_list") return [];
    if (command === "registry_undo") return { ok: true };
    if (command === "registry_page") return makeRegistryPageMock(registry)(command, args);
    if (command.startsWith("registry_")) {
      return {
        status: "ready", message: "", project_root: "E:/work/gov", db_type: "sqlite", has_snapshot: false,
        total_fields: 5, confirmed: 2, pending: 0, batchable: 0, must_decide: 0, low_count: 0, decision_count: 0,
        concepts_total: 1, mappings_total: 5, metrics_total: 0, issues_total: 0, actionable_total: 0, concept_groups: 0,
        hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
        coverage: { covered_tables: [], uncovered: [], failures: [] },
        sources: [],
      };
    }
    throw new Error(`unexpected command ${command}`);
  };
  invoke.calls = calls;
  return invoke;
}

async function waitFor(ui, needle, timeoutMs = 2000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (ui.text().includes(needle)) return;
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  throw new Error(`text not found in time: ${needle}`);
}

function pressKey(ui, key) {
  ui.window.dispatchEvent(new ui.window.KeyboardEvent("keydown", { key, bubbles: true }));
  return new Promise((resolve) => setTimeout(resolve, 30));
}

async function sendAsk(ui, question) {
  const input = ui.host.querySelector(".ask-input");
  input.value = question;
  input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
  await new Promise((resolve) => setTimeout(resolve, 40));
  const form = ui.host.querySelector(".ask-composer");
  form.dispatchEvent(new ui.window.Event("submit", { bubbles: true, cancelable: true }));
  await new Promise((resolve) => setTimeout(resolve, 200));
}

test("dictionary page: render, keyboard propagate+undo, and ask answers honestly", async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    globalThis.document = ui.window.document;
    globalThis.Document = ui.window.Document ?? class Document {};
    globalThis.ShadowRoot = ui.window.ShadowRoot ?? class ShadowRoot {};
    ui.store.registry.value = registry;
    ui.store.form.project_root = "E:/work/gov";
    ui.store.activeTab.value = "dictionary";
    await waitFor(ui, "字段名组");

    const renderText = ui.text();
    assert.ok(renderText.includes("数据字典/口径"));
    assert.ok(renderText.includes("冲突"));
    assert.ok(renderText.includes("建议"));
    assert.ok(renderText.includes("无依据"));
    assert.ok(renderText.includes("create_time"));
    assert.ok(renderText.includes("2 种说法 · 二选一"));
    assert.ok(ui.host.querySelector(".virtual-row"));
    assert.ok(ui.host.querySelector(".dict-evidence"));
    assert.ok(renderText.includes("同名不同义"));
    assert.ok(renderText.includes("下单时间"));
    assert.ok(renderText.includes("制单日期"));

    const searchBox = ui.host.querySelector(".dict-search");
    searchBox.value = "会员编号";
    searchBox.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await waitFor(ui, "member_code");
    assert.ok(ui.host.querySelectorAll(".dict-vrow").length >= 1);
    searchBox.value = "";
    searchBox.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 60));
    await waitFor(ui, "同名不同义");

    const pagesBefore = invoke.calls.filter((command) => command === "registry_page").length;
    await pressKey(ui, "1");
    await waitFor(ui, "传播到 2 处");
    assert.ok(ui.text().includes("已确认"));
    assert.ok(invoke.calls.includes("registry_confirm"));
    await new Promise((resolve) => setTimeout(resolve, 150));
    const pagesAfter = invoke.calls.filter((command) => command === "registry_page").length;
    assert.ok(pagesAfter > pagesBefore);

    await pressKey(ui, "z");
    await waitFor(ui, "已撤销");
    await new Promise((resolve) => setTimeout(resolve, 300));
    const afterUndo = ui.text();
    assert.ok(afterUndo.includes("冲突"));
    assert.ok(!afterUndo.includes("10 秒内可撤销"));
    assert.ok(invoke.calls.includes("registry_undo"));

    ui.store.activeTab.value = "ask";
    await waitFor(ui, "问一句");
    await sendAsk(ui, "create_time 是什么口径");
    const asked = ui.text();
    assert.ok(asked.includes("create_time"));
    assert.ok(asked.includes("出现在 2 张表"));
    assert.ok(asked.includes("需要裁决"));

    await sendAsk(ui, "今天天气怎么样");
    const deferred = ui.text();
    assert.ok(deferred.includes("我不确定"));
    assert.ok(deferred.includes("今天天气怎么样"));
    assert.ok(ui.host.querySelector(".ask-todo-list li"));
  } finally {
    await ui.cleanup();
  }
});
