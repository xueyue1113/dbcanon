import assert from "node:assert/strict";
import test from "node:test";
import {
  GENERIC_IDENTIFIER_COMMENTS,
  GENERIC_IDENTIFIER_NAMES,
  GLOSSARY,
  SYNONYMS,
  captureFieldName,
  isVerifiedTranslationPair,
  mergedMeaningGroups,
  sourceComment,
  sourceCommentWording,
} from "./support/meaning-merge.mjs";
import { makeRegistryPageMock } from "./support/registry-mock.mjs";

test("词表从 Rust 源解析完整", () => {
  assert.equal(GENERIC_IDENTIFIER_NAMES.length, 3);
  assert.equal(GENERIC_IDENTIFIER_COMMENTS.length, 11);
  assert.ok(SYNONYMS.length >= 27);
  assert.ok(GLOSSARY.length >= 76);
  assert.ok(GLOSSARY.filter((entry) => entry.verified).length >= 50);
});

test("通用标识字段的主键类注释归并为同一含义", () => {
  const groups = mergedMeaningGroups("id", ["自增id", "主键", "主键ID", "交易记录id"]);
  assert.equal(groups.length, 2);
  const merged = groups.find((group) => group.forms.length === 3);
  assert.ok(merged);
  assert.deepEqual(merged.forms, ["自增id", "主键", "主键ID"]);
  assert.equal(merged.indices.length, 3);
});

test("非通用标识字段名不归并主键类注释", () => {
  const groups = mergedMeaningGroups("order_no", ["自增id", "主键"]);
  assert.equal(groups.length, 2);
});

test("已验证译名对归并，未验证不归并", () => {
  assert.equal(isVerifiedTranslationPair("client", "客户端"), true);
  assert.equal(isVerifiedTranslationPair("bukrs", "公司代码"), false);
  const groups = mergedMeaningGroups("mandt", ["Client", "客户端"]);
  assert.equal(groups.length, 1);
});

test("源注释口径：只认注释证据，占位与缺失特征不算", () => {
  assert.equal(sourceComment({ evidence: [{ kind: "column_comment", summary: " 客户端 " }] }), "客户端");
  assert.equal(sourceComment({ evidence: [{ kind: "column_comment", summary: "数据特征缺失" }] }), "");
  assert.equal(sourceComment({ evidence: [{ kind: "profile", summary: "x" }] }), "");
});

test("写法数按源注释原文：直采与英文回声用草稿原文，其余回退注释证据", () => {
  assert.equal(
    sourceCommentWording({
      evidence: [{ kind: "comment", summary: "自增id唯一标识" }],
      draft: { state: "prefill", rule: "source_comment", comment: "自增ID（唯一标识）" },
    }),
    "自增ID（唯一标识）"
  );
  assert.equal(
    sourceCommentWording({
      evidence: [{ kind: "comment", summary: "id" }],
      draft: { state: "translation_pending", rule: "english_echo", comment: "ID" },
    }),
    "ID"
  );
  assert.equal(
    sourceCommentWording({
      evidence: [{ kind: "comment", summary: "skuid" }],
      draft: { state: "prefill", rule: "glossary_translation", comment: "商品编码" },
    }),
    "skuid"
  );
  assert.equal(
    sourceCommentWording({ evidence: [], draft: { state: "none", rule: "none", comment: null } }),
    ""
  );
});

test("字段名从冲突摘要提取时保持大小写", () => {
  assert.equal(captureFieldName("字段名 ID：3 个字段"), "ID");
  assert.equal(captureFieldName("字段名 id：3 个字段"), "id");
  assert.equal(captureFieldName("没有标记"), null);
});

test("mock 的 groups 视图与后端口径一致", async () => {
  const mapping = (table, column, comment, draft) => ({
    field: { table, column },
    status: "Pending",
    concept_id: null,
    evidence: [{ kind: "column_comment", summary: comment }],
    draft,
  });
  const registry = {
    field_mappings: [
      mapping("t1", "id", "自增id", { state: "prefill", rule: "source_comment", comment: "自增ID" }),
      mapping("t2", "id", "主键", { state: "prefill", comment: "主键" }),
      mapping("t3", "id", "交易记录id", { state: "none" }),
      mapping("t4", "id", "", { state: "none" }),
      mapping("t5", "ID", "自增id", { state: "prefill", comment: "自增id" }),
      mapping("t6", "ID", "数据id", { state: "none" }),
    ],
    issues: [
      { evidence: [{ summary: "字段名 id：4 个字段" }] },
      { evidence: [{ summary: "字段名 ID：2 个字段" }] },
    ],
    concepts: [],
  };
  const mock = makeRegistryPageMock(registry);
  const page = await mock("registry_page", { input: { view: "groups", offset: 0, limit: 50 } });
  const idRow = page.rows.find((row) => row.name === "id");
  const upperRow = page.rows.find((row) => row.name === "ID");
  assert.ok(idRow);
  assert.ok(upperRow);
  assert.notEqual(idRow.key, upperRow.key);
  assert.equal(idRow.status, "conflict");
  assert.equal(idRow.meanings, 2);
  assert.equal(idRow.meaning_forms.length, idRow.meanings);
  assert.equal(idRow.table_count, 3);
  assert.equal(idRow.field_count, 4);
  assert.equal(idRow.comment_forms, 3);
  assert.equal(upperRow.meanings, 2);
  assert.equal(upperRow.table_count, 2);
  assert.equal(upperRow.field_count, 2);
});
