import assert from "node:assert/strict";
import test from "node:test";
import "./support/ts-loader.mjs";
import { englishLeaks, hasKey } from "../src/v3/i18n.ts";
import {
  filterCodesets,
  filterRoots,
  filterTerms,
  modelRoleI18nKey,
  normalizeCodesets,
  normalizeGlossaryTerms,
  normalizeWordRoots,
  pivotBusMatrix,
  scorecardDimI18nKey,
  scoreToneOf,
  serializeCodesetsPayload,
  serializeGlossaryPayload,
  splitCommaList,
} from "../src/v3/standardsHelpers.ts";

test("standards helpers normalize, filter, and serialize glossary & codesets", () => {
  assert.deepEqual(splitCommaList("usr, u， usr_id , "), ["usr", "u", "usr_id"]);

  const roots = normalizeWordRoots([
    { root: "amt", cn_name: "金额", en_name: "amount", forbidden_abbrs: ["amnt", "mny"] },
    { root: "usr", cn_name: "用户", en_name: "user", forbidden_abbrs: ["u"] },
  ]);
  assert.equal(filterRoots(roots, "mny").length, 1);
  assert.equal(filterRoots(roots, "mny")[0].root, "amt");

  const terms = normalizeGlossaryTerms([
    {
      id: "user_phone",
      cn_name: "手机号",
      en_name: "phone",
      roots: ["usr", "phone"],
      forbidden_words: ["tel_no"],
      security_level: "L3",
      domain: "usr",
    },
  ]);
  assert.equal(filterTerms(terms, "tel_no").length, 1);
  assert.equal(filterTerms(terms, "missing").length, 0);

  const glossaryPayload = serializeGlossaryPayload(
    [...roots, { root: " ", cn_name: "", en_name: "", forbidden_abbrs: [] }],
    terms,
  );
  assert.equal(glossaryPayload.schema_version, "1.0");
  assert.equal(glossaryPayload.roots.length, 2);
  assert.equal(glossaryPayload.terms[0].security_level, "L3");

  const codesets = normalizeCodesets([
    {
      id: "order_status",
      name: "订单状态",
      domain: "trd",
      values: [
        { code: "1", label: "待付款", active: true },
        { code: "9", label: "已废弃", active: false },
      ],
    },
  ]);
  assert.equal(filterCodesets(codesets, "待付款").length, 1);
  const csPayload = serializeCodesetsPayload(codesets);
  assert.equal(csPayload.codesets[0].values[1].active, false);
});

test("scorecard, modeling role, and bus matrix helpers map deterministically", () => {
  assert.equal(scoreToneOf(85), "ok");
  assert.equal(scoreToneOf(60), "warn");
  assert.equal(scoreToneOf(40), "danger");
  assert.equal(scorecardDimI18nKey("documentation"), "scDimDocumentation");
  assert.equal(scorecardDimI18nKey("ownership"), "scDimOwnership");
  assert.equal(modelRoleI18nKey("fact_txn"), "mdlRoleFactTxn");
  assert.equal(modelRoleI18nKey("dim_scd2"), "mdlRoleDimScd2");
  assert.equal(modelRoleI18nKey("unknown"), "mdlRoleOther");

  const pivot = pivotBusMatrix([
    { process_or_fact: "dwd_order", dimension: "dim_user", linked: true, via_column: "user_id" },
    { process_or_fact: "dwd_order", dimension: "dim_date", linked: false },
    { process_or_fact: "dwd_pay", dimension: "dim_user", linked: true, via_column: "payer_id" },
  ]);
  assert.deepEqual(pivot.dimensions, ["dim_date", "dim_user"]);
  assert.equal(pivot.rows.length, 2);
  assert.equal(pivot.rows[0].process, "dwd_order");
  assert.equal(pivot.rows[0].cells[0].linked, false);
  assert.equal(pivot.rows[0].cells[1].via_column, "user_id");
});

test("v0.1.18 i18n keys have zh/en parity and zero english leaks", () => {
  const keys = [
    "fsTabChecks",
    "fsTabGlossary",
    "fsTabCodesets",
    "stdPackWarehouse",
    "stdPackFinance",
    "stdPackEcommerce",
    "stdPackSaas",
    "stdSaveBtn",
    "scTitle",
    "scDimDocumentation",
    "scDimStandards",
    "scDimSecurity",
    "scDimModeling",
    "scDimLineage",
    "scDimOwnership",
    "whTitle",
    "whTabLayers",
    "whTabMatrix",
    "mdlRoleFactTxn",
    "mdlRoleFactSnapshot",
    "mdlRoleDim",
    "mdlRoleDimScd2",
    "mdlRoleBridge",
    "mdlRoleOther",
    "mdlExportMermaid",
    "mdlExportDbml",
    "mdlConfirmBtn",
    "mdlRejectBtn",
  ];
  for (const key of keys) {
    assert.ok(hasKey(key), `missing i18n key: ${key}`);
  }
  assert.deepEqual(englishLeaks(), []);
});
