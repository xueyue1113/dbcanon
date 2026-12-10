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
  ],
  field_mappings: [
    { field: { table: "ods_member", column: "member_code" }, concept_id: "c1", status: "Confirmed", confidence: null, evidence: [{ kind: "comment", summary: "会员编号", source: "ods_member.member_code", score: 0.9, data_verified: true }] },
    { field: { table: "dwd_order", column: "member_code" }, concept_id: "c1", status: "Inferred", confidence: 0.7, evidence: [{ kind: "comment", summary: "会员编号", source: "dwd_order.member_code", score: 0.8, data_verified: false }] },
    { field: { table: "ads_x", column: "create_time" }, concept_id: null, status: "Inferred", confidence: null, evidence: [{ kind: "comment", summary: "创建时间", source: "ads_x.create_time", score: 0.6, data_verified: false }] },
    { field: { table: "dwd_y", column: "create_time" }, concept_id: null, status: "Inferred", confidence: null, evidence: [{ kind: "comment", summary: "制单日期", source: "dwd_y.create_time", score: 0.6, data_verified: false }] },
    { field: { table: "dwd_z", column: "note" }, concept_id: null, status: "Inferred", confidence: null, evidence: [{ kind: "name_tokens", summary: "note", source: "dwd_z.note", score: 0.4, data_verified: false }] },
  ],
  metrics: [],
  issues: [],
  sources: [],
  coverage: { covered_tables: [], uncovered: [], failures: [] },
};

test("buildDictionary groups fields by field name and counts tables and occurrences", () => {
  const model = buildDictionary(registry);
  assert.equal(model.totals.groups, 3);
  assert.equal(model.totals.fields, 5);
  const memberCode = findGroup(model, "member_code");
  assert.equal(memberCode.fieldCount, 2);
  assert.equal(memberCode.tableCount, 2);
  assert.deepEqual(memberCode.tables, ["dwd_order", "ods_member"]);
});

test("status keys off the source comment: shared comment is suggest, split comments are conflict, no comment is none", () => {
  const model = buildDictionary(registry);
  assert.equal(findGroup(model, "member_code").status, "suggest");
  assert.equal(findGroup(model, "create_time").status, "conflict");
  assert.equal(findGroup(model, "note").status, "none");
  const conflict = findGroup(model, "create_time");
  assert.deepEqual(conflict.meanings.map((meaning) => meaning.value), ["创建时间", "制单日期"]);
  assert.equal(findGroup(model, "member_code").caliber, "会员编号");
  assert.equal(findGroup(model, "note").caliber, "");
});

test("work queue facets split conflict, propagate, single, none and confirmed", () => {
  const model = buildDictionary(registry);
  assert.deepEqual(
    model.facets.map((facet) => [facet.key, facet.groupCount, facet.fieldCount]),
    [
      ["all", 3, 5],
      ["conflict", 1, 2],
      ["propagate", 1, 2],
      ["single", 0, 0],
      ["none", 1, 1],
      ["confirmed", 0, 0],
    ],
  );
  assert.equal(facetOf(findGroup(model, "member_code")), "propagate");
  assert.equal(facetOf(findGroup(model, "create_time")), "conflict");
});

test("filterGroups narrows by facet and by name or caliber text", () => {
  const model = buildDictionary(registry);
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
