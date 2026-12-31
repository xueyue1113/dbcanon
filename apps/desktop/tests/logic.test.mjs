import assert from "node:assert/strict";
import test from "node:test";
import "./support/ts-loader.mjs";
import { filterConcepts, filterIssues, filterMappings, filterMetrics, matches } from "../src/lib/filter.ts";
import { buildInspector } from "../src/lib/evidence.ts";
import { defaultSettings, parseSettings, resolvedTheme, serializeSettings } from "../src/lib/settings.ts";
import { parseConnectionUrl } from "../src/lib/connections.ts";

const evidence = {
  kind: "sql",
  summary: "Orders.amount 映射为金额",
  source: "queries/orders.sql",
  score: 0.82,
  data_verified: true,
};

const concepts = [
  {
    id: "concept_amount",
    name: "订单金额",
    kind: "measure",
    entity: "orders",
    definition: "含税金额",
    aliases: ["金额"],
    status: "confirmed",
    confidence: 0.9,
  },
  {
    id: "concept_customer",
    name: "客户名称",
    kind: "dimension",
    entity: "customers",
    definition: null,
    aliases: [],
    status: "suggested",
    confidence: null,
  },
];

const mappings = [
  {
    field: { table: "orders", column: "amount" },
    concept_id: "concept_amount",
    status: "confirmed",
    confidence: 0.9,
    evidence: [evidence],
  },
  {
    field: { table: "customers", column: "name" },
    concept_id: null,
    status: "unmapped",
    confidence: null,
    evidence: [],
  },
];

const metrics = [
  {
    id: "metric_gmv",
    name: "成交总额",
    definition: null,
    expression: "SUM(orders.amount)",
    sources: ["orders", "queries/orders.sql"],
    status: "active",
    confidence: 0.75,
  },
  {
    id: "metric_count",
    name: "订单数",
    definition: "订单行数",
    expression: "COUNT(*)",
    sources: ["orders"],
    status: "draft",
    confidence: null,
  },
];

const issues = [
  {
    id: "issue_missing",
    kind: "missing_mapping",
    severity: "high",
    evidence: [evidence],
    status: "open",
    source: "core",
  },
  {
    id: "issue_conflict",
    kind: "conflict",
    severity: "low",
    evidence: [],
    status: "resolved",
    source: null,
  },
];

test("matches ignores blank terms and searches all provided fields case-insensitively", () => {
  assert.equal(matches("   ", ["anything"]), true);
  assert.equal(matches("AMOUNT", ["orders", "amount"]), true);
  assert.equal(matches("missing", ["orders", null, undefined]), false);
  assert.equal(matches("null", [null, undefined]), false);
});

test("concept filter searches names, ids, kinds, entities, definitions, aliases, and status", () => {
  assert.equal(filterConcepts(concepts, "").length, 2);
  assert.deepEqual(filterConcepts(concepts, "AMOUNT").map((item) => item.id), ["concept_amount"]);
  assert.deepEqual(filterConcepts(concepts, "客户").map((item) => item.id), ["concept_customer"]);
  assert.deepEqual(filterConcepts(concepts, "measure").map((item) => item.id), ["concept_amount"]);
  assert.deepEqual(filterConcepts(concepts, "suggested").map((item) => item.id), ["concept_customer"]);
  assert.deepEqual(filterConcepts(concepts, "不存在"), []);
});

test("mapping filter covers table, column, concept, status, and evidence summaries", () => {
  assert.deepEqual(filterMappings(mappings, "orders.amount").map((item) => item.field.column), ["amount"]);
  assert.deepEqual(filterMappings(mappings, "concept_amount").map((item) => item.field.table), ["orders"]);
  assert.deepEqual(filterMappings(mappings, "unmapped").map((item) => item.field.table), ["customers"]);
  assert.deepEqual(filterMappings(mappings, "映射为金额").map((item) => item.field.column), ["amount"]);
  assert.deepEqual(filterMappings(mappings, "none"), []);
});

test("metric filter covers expression, sources, and definition", () => {
  assert.deepEqual(filterMetrics(metrics, "SUM").map((item) => item.id), ["metric_gmv"]);
  assert.deepEqual(filterMetrics(metrics, "queries/orders.sql").map((item) => item.id), ["metric_gmv"]);
  assert.deepEqual(filterMetrics(metrics, "订单行数").map((item) => item.id), ["metric_count"]);
  assert.deepEqual(filterMetrics(metrics, "AVG"), []);
});

test("issue filter covers ids, kinds, severity, status, source, and evidence", () => {
  assert.deepEqual(filterIssues(issues, "HIGH").map((item) => item.id), ["issue_missing"]);
  assert.deepEqual(filterIssues(issues, "core").map((item) => item.id), ["issue_missing"]);
  assert.deepEqual(filterIssues(issues, "resolved").map((item) => item.id), ["issue_conflict"]);
  assert.deepEqual(filterIssues(issues, "映射为金额").map((item) => item.id), ["issue_missing"]);
  assert.deepEqual(filterIssues(issues, "critical"), []);
});

test("inspector shows expression and sources for metrics without evidence arrays", () => {
  const model = buildInspector({ type: "metric", id: "metric_gmv" }, concepts, metrics, issues, mappings);
  assert.equal(model.title, "成交总额");
  assert.equal(model.expression, "SUM(orders.amount)");
  assert.deepEqual(model.sources, ["orders", "queries/orders.sql"]);
  assert.deepEqual(model.evidence, []);
});

test("inspector collects evidence and mappings for concepts and fields", () => {
  const concept = buildInspector({ type: "concept", id: "concept_amount" }, concepts, metrics, issues, mappings);
  assert.equal(concept.title, "订单金额");
  assert.deepEqual(concept.evidence, [evidence]);
  assert.deepEqual(concept.mappings, [
    { table: "orders", column: "amount", conceptId: "concept_amount", status: "confirmed" },
  ]);
  const field = buildInspector({ type: "mapping", table: "customers", column: "name" }, concepts, metrics, issues, mappings);
  assert.equal(field.title, "customers.name");
  assert.deepEqual(field.mappings, [
    { table: "customers", column: "name", conceptId: null, status: "unmapped" },
  ]);
});

test("inspector returns an empty model for missing selections", () => {
  const empty = buildInspector(null, concepts, metrics, issues, mappings);
  assert.equal(empty.evidence.length, 0);
  assert.equal(empty.detail.length, 0);
  assert.equal(buildInspector({ type: "issue", id: "not-found" }, concepts, metrics, issues, mappings).title, "依据与详情");
});

test("settings parse falls back field by field for invalid persisted values", () => {
  assert.deepEqual(parseSettings(null), defaultSettings);
  assert.deepEqual(parseSettings("not json"), defaultSettings);
  assert.deepEqual(parseSettings(JSON.stringify({
    theme: "sepia",
    density: "spacious",
    showConfidence: "yes",
    wrapLongText: true,
  })), {
    theme: "system",
    lang: "zh",
    density: "comfortable",
    showConfidence: true,
    wrapLongText: true,
  });
  assert.deepEqual(parseSettings(JSON.stringify({
    theme: "dark",
    density: "compact",
    showConfidence: false,
    wrapLongText: false,
  })), {
    theme: "dark",
    lang: "zh",
    density: "compact",
    showConfidence: false,
    wrapLongText: false,
  });
});

test("settings serialize round-trips and resolves system theme", () => {
  const settings = { theme: "system", lang: "en", density: "compact", showConfidence: false, wrapLongText: true };
  assert.deepEqual(parseSettings(serializeSettings(settings)), settings);
  assert.equal(resolvedTheme("system", true), "dark");
  assert.equal(resolvedTheme("system", false), "light");
  assert.equal(resolvedTheme("light", true), "light");
  assert.equal(resolvedTheme("dark", false), "dark");
});

test("parseConnectionUrl extracts postgres, mysql, doris, and sqlite targets", () => {
  const pg = parseConnectionUrl("postgres://reader:secret@db.internal:5432/analytics");
  assert.equal(pg?.driver, "postgres");
  assert.equal(pg?.host, "db.internal");
  assert.equal(pg?.port, 5432);
  assert.equal(pg?.database, "analytics");
  assert.equal(pg?.username, "reader");
  assert.equal(pg?.password, "secret");

  const my = parseConnectionUrl("mysql://ro@127.0.0.1/shop");
  assert.equal(my?.driver, "mysql");
  assert.equal(my?.port, 3306);
  assert.equal(my?.database, "shop");

  const sq = parseConnectionUrl("sqlite:///E:/work/demo.db");
  assert.equal(sq?.driver, "sqlite");
  assert.equal(sq?.sqlite_path, "E:/work/demo.db");

  const sr = parseConnectionUrl("starrocks://reader@fe.internal/lake");
  assert.equal(sr?.driver, "starrocks");
  assert.equal(sr?.host, "fe.internal");
  assert.equal(sr?.port, 9030);
  assert.equal(sr?.database, "lake");

  const ms = parseConnectionUrl("mssql://sa:pass@sql.internal/sales");
  assert.equal(ms?.driver, "mssql");
  assert.equal(ms?.host, "sql.internal");
  assert.equal(ms?.port, 1433);
  assert.equal(ms?.database, "sales");

  const ss = parseConnectionUrl("sqlserver://sa@sql.internal:1434/erp");
  assert.equal(ss?.driver, "mssql");
  assert.equal(ss?.port, 1434);
  assert.equal(ss?.database, "erp");

  assert.equal(parseConnectionUrl("not-a-url"), null);
});
