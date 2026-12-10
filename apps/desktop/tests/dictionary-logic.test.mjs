import assert from "node:assert/strict";
import test from "node:test";
import "./support/ts-loader.mjs";
import {
  buildDictionary,
  filterGroups,
  findGroup,
  facetOf,
  statusMeta,
} from "../src/lib/dictionary.ts";

const registry = {
  schema_version: "1",
  concepts: [
    { id: "c1", name: "会员编码", kind: "dimension", entity: "member", definition: "唯一会员编号", aliases: [], status: "confirmed", confidence: null },
    { id: "c2", name: "会员卡号", kind: "dimension", entity: "member", definition: null, aliases: [], status: "suggested", confidence: 0.7 },
  ],
  field_mappings: [
    { field: { table: "ods_member", column: "member_code" }, concept_id: "c1", status: "Confirmed", confidence: null, evidence: [{ kind: "comment", summary: "会员编号", source: "ods_member.member_code", score: 0.9, data_verified: true }], draft: { state: "prefill", rule: "comment", comment: "会员编号", prefill: true, needs_translation: false } },
    { field: { table: "dwd_order", column: "member_code" }, concept_id: "c1", status: "Inferred", confidence: 0.7, evidence: [{ kind: "comment", summary: "会员编号", source: "dwd_order.member_code", score: 0.8, data_verified: false }], draft: { state: "prefill", rule: "comment", comment: "会员编号", prefill: true, needs_translation: false } },
    { field: { table: "ads_x", column: "create_time" }, concept_id: "c1", status: "Inferred", confidence: null, evidence: [{ kind: "comment", summary: "创建时间", source: "ads_x.create_time", score: 0.6, data_verified: false }], draft: { state: "prefill", rule: "comment", comment: "创建时间", prefill: true, needs_translation: false } },
    { field: { table: "dwd_y", column: "create_time" }, concept_id: "c1", status: "Inferred", confidence: null, evidence: [{ kind: "comment", summary: "制单日期", source: "dwd_y.create_time", score: 0.6, data_verified: false }], draft: { state: "prefill", rule: "comment", comment: "制单日期", prefill: true, needs_translation: false } },
    { field: { table: "ods_member", column: "member_card_no" }, concept_id: "c2", status: "Inferred", confidence: 0.7, evidence: [], draft: { state: "suggestion", rule: "concept", comment: "会员卡号", prefill: false, needs_translation: false } },
    { field: { table: "dwd_z", column: "note" }, concept_id: null, status: "Inferred", confidence: null, evidence: [], draft: { state: "none", rule: "", comment: null, prefill: false, needs_translation: false } },
  ],
  metrics: [],
  issues: [],
  sources: [],
  coverage: { covered_tables: [], uncovered: [], failures: [] },
};

const conflictNames = new Set(["create_time"]);

test("buildDictionary groups fields by field name and counts tables and occurrences", () => {
  const model = buildDictionary(registry, conflictNames);
  assert.equal(model.totals.groups, 4);
  assert.equal(model.totals.fields, 6);
  const memberCode = findGroup(model, "member_code");
  assert.equal(memberCode.fieldCount, 2);
  assert.equal(memberCode.tableCount, 2);
  assert.deepEqual(memberCode.tables, ["dwd_order", "ods_member"]);
});

test("status keys off draft state: shared prefill is confirmed, aggregated issue names are conflict, suggestion stays suggest, none is none", () => {
  const model = buildDictionary(registry, conflictNames);
  assert.equal(findGroup(model, "member_code").status, "confirmed");
  assert.equal(findGroup(model, "create_time").status, "conflict");
  assert.equal(findGroup(model, "member_card_no").status, "suggest");
  assert.equal(findGroup(model, "note").status, "none");
  const conflict = findGroup(model, "create_time");
  assert.deepEqual(conflict.meanings.map((meaning) => meaning.value), ["创建时间", "制单日期"]);
  assert.equal(findGroup(model, "member_code").caliber, "会员编号");
  assert.equal(findGroup(model, "member_card_no").caliber, "");
  assert.equal(findGroup(model, "member_card_no").suggestion, "会员卡号");
  assert.equal(findGroup(model, "note").caliber, "");
});

test("work queue facets split conflict, propagate, single, none and confirmed", () => {
  const model = buildDictionary(registry, conflictNames);
  assert.deepEqual(
    model.facets.map((facet) => [facet.key, facet.groupCount, facet.fieldCount]),
    [
      ["all", 4, 6],
      ["conflict", 1, 2],
      ["propagate", 0, 0],
      ["single", 1, 1],
      ["none", 1, 1],
      ["confirmed", 1, 2],
    ],
  );
  assert.equal(facetOf(findGroup(model, "member_code")), "confirmed");
  assert.equal(facetOf(findGroup(model, "member_card_no")), "single");
  assert.equal(facetOf(findGroup(model, "create_time")), "conflict");
});

test("filterGroups narrows by facet and by name or caliber text", () => {
  const model = buildDictionary(registry, conflictNames);
  assert.deepEqual(filterGroups(model, "", "conflict").map((group) => group.name), ["create_time"]);
  assert.deepEqual(filterGroups(model, "会员编号", "all").map((group) => group.name), ["member_code"]);
  assert.equal(filterGroups(model, "不存在", "all").length, 0);
});

test("statusMeta keeps point, text and colour for every status", () => {
  for (const status of ["confirmed", "suggest", "conflict", "none"]) {
    const meta = statusMeta(status);
    assert.ok(meta.label.length > 0);
    assert.ok(meta.mark.length > 0);
    assert.match(meta.token, /var\(--st-/);
  }
  assert.equal(statusMeta("none").label, "无依据");
});
