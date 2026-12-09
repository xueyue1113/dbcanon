import assert from "node:assert/strict";
import test from "node:test";
import "./support/ts-loader.mjs";
import {
  AssetsTimeoutError,
  defaultAssetsOutDir,
  fieldCommentCoverage,
  filterTableDocs,
  formatBytes,
  gapKindLabel,
  gapsCopyText,
  knowledgeTree,
  manifestGapBrief,
  severityLabel,
  splitGaps,
  withTimeout,
} from "../src/lib/assets.ts";

const counts = {
  tables: 2,
  views: 1,
  fields: 10,
  commented_fields: 6,
  missing_field_comments: 4,
  commented_tables: 1,
  missing_table_comments: 1,
  distinct_field_names: 8,
  cross_table_field_names: 2,
  concepts: 3,
  metrics: 1,
  issues: 1,
  gaps: 6,
};

const files = [
  { path: "registry.yaml", bytes: 1200 },
  { path: "field-inventory.csv", bytes: 800 },
  { path: "gaps.json", bytes: 600 },
  { path: "knowledge/README.md", bytes: 300 },
  { path: "knowledge/NAVIGATION.md", bytes: 200 },
  { path: "knowledge/dictionary.md", bytes: 400 },
  { path: "knowledge/gaps.md", bytes: 500 },
  { path: "knowledge/tables/orders.md", bytes: 220 },
  { path: "knowledge/tables/customers.md", bytes: 180 },
];

const gapReport = {
  schema_version: "v0.01",
  summary: {
    missing_table_comments: 1,
    missing_column_comments: 4,
    duplicate_table_names: 0,
    cross_table_field_names: 1,
    parse_failures: 1,
    source_failures: 0,
    metric_conflicts: 0,
    semantic_issues: 0,
    total: 6,
  },
  actionable: [
    { id: "gap_missing_table_comment_1", kind: "missing_table_comment", severity: "high", actionability: "immediate", subject: "orders", detail: "对象缺少注释", count: 1, related: [] },
    { id: "gap_missing_column_comment_1", kind: "missing_column_comment", severity: "medium", actionability: "batch", subject: "orders.amount", detail: "字段缺少注释（序号 1）", count: 1, related: ["orders"] },
    { id: "gap_sql_parse_failure_1", kind: "sql_parse_failure", severity: "high", actionability: "immediate", subject: "queries/a.sql", detail: "解析失败", count: 1, related: ["issue_a"] },
  ],
  review: [
    { id: "gap_cross_table_field_name_1", kind: "cross_table_field_name", severity: "low", actionability: "review", subject: "amount", detail: "字段名出现在 2 张表中，口径需要确认", count: 2, related: ["orders", "customers"] },
  ],
};

test("defaultAssetsOutDir trims and joins the project root", () => {
  assert.equal(defaultAssetsOutDir(" E:/work/gov "), "E:/work/gov/assets");
  assert.equal(defaultAssetsOutDir("E:/work/gov/"), "E:/work/gov/assets");
  assert.equal(defaultAssetsOutDir("E:\\work\\gov\\"), "E:\\work\\gov/assets");
  assert.equal(defaultAssetsOutDir("   "), "");
});

test("fieldCommentCoverage derives counts and rounded percent", () => {
  assert.deepEqual(fieldCommentCoverage(counts), { total: 10, commented: 6, missing: 4, percent: 60 });
  assert.equal(fieldCommentCoverage({ ...counts, fields: 0, commented_fields: 0, missing_field_comments: 0 }).percent, null);
});

test("knowledgeTree separates root docs from table docs", () => {
  const tree = knowledgeTree(files);
  assert.deepEqual(tree.present, { readme: true, navigation: true, dictionary: true, gaps: true });
  assert.deepEqual(tree.docs.map((doc) => doc.name), ["NAVIGATION.md", "README.md", "dictionary.md", "gaps.md"]);
  assert.deepEqual(tree.tables.map((table) => table.name), ["customers", "orders"]);
  assert.equal(tree.tableCount, 2);
});

test("filterTableDocs matches names case-insensitively and ignores blank terms", () => {
  const tree = knowledgeTree(files);
  assert.equal(filterTableDocs(tree.tables, "").length, 2);
  assert.deepEqual(filterTableDocs(tree.tables, "ORD").map((table) => table.name), ["orders"]);
  assert.deepEqual(filterTableDocs(tree.tables, "zzz"), []);
});

test("splitGaps separates actionable and review by actionability", () => {
  const groups = splitGaps(gapReport);
  assert.equal(groups.actionableCount, 3);
  assert.equal(groups.reviewCount, 1);
  assert.equal(groups.total, 4);
  assert.deepEqual(groups.actionable.map((entry) => entry.kind).sort(), ["missing_column_comment", "missing_table_comment", "sql_parse_failure"]);
  assert.equal(groups.review[0].kind, "cross_table_field_name");
});

test("splitGaps sorts actionable entries by severity rank", () => {
  const groups = splitGaps(gapReport);
  assert.equal(groups.actionable[0].severity, "high");
  assert.equal(groups.actionable[groups.actionable.length - 1].severity, "medium");
});

test("splitGaps tolerates a missing report", () => {
  const groups = splitGaps(null);
  assert.equal(groups.actionableCount, 0);
  assert.equal(groups.reviewCount, 0);
  assert.equal(groups.total, 0);
});

test("manifestGapBrief exposes only known actionable and review counts", () => {
  assert.deepEqual(manifestGapBrief(counts), { actionableKnown: 5, reviewKnown: 2 });
});

test("gap labels and copy text are human readable", () => {
  assert.equal(gapKindLabel("missing_table_comment"), "对象缺注释");
  assert.equal(gapKindLabel("unknown_kind"), "unknown kind");
  assert.equal(severityLabel("high"), "高");
  assert.equal(severityLabel("medium"), "中");
  const text = gapsCopyText(splitGaps(gapReport).actionable);
  assert.ok(text.includes("对象缺注释"));
  assert.ok(text.includes("orders"));
  assert.ok(text.split("\n").length === 3);
});

test("formatBytes renders byte, kilobyte and megabyte sizes", () => {
  assert.equal(formatBytes(512), "512 B");
  assert.equal(formatBytes(2048), "2.0 KB");
  assert.equal(formatBytes(3 * 1024 * 1024), "3.0 MB");
  assert.equal(formatBytes(-1), "-");
});

test("withTimeout resolves fast promises and rejects on timeout", async () => {
  assert.equal(await withTimeout(Promise.resolve(7), 1000), 7);
  await assert.rejects(withTimeout(new Promise(() => {}), 5), (error) => error instanceof AssetsTimeoutError);
});
