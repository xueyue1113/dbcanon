import assert from "node:assert/strict";
import test from "node:test";
import {
  commands,
  assetsGenerateArgs,
  assetsImportArgs,
  confirmConceptArgs,
  connectionTarget,
  describeError,
  exportReportArgs,
  loadRegistryArgs,
  nullablePort,
  scanArgs,
  queryCancelArgs,
  queryExecuteArgs,
  queryHistoryListArgs,
  savedSqlListArgs,
  savedSqlOpenArgs,
  savedSqlSaveArgs,
  validateSql,
  selectedStatement,
} from "../src/ipc.ts";

const connectionKeys = [
  "connection_id",
  "database",
  "driver",
  "host",
  "port",
  "project_root",
  "sql_directory",
  "sqlite_path",
  "username",
  "with_profile",
];

const sqliteForm = {
  project_root: " E:/work/gov ",
  driver: "sqlite",
  sqlite_path: " fixtures/messy-demo/demo.db ",
  host: "ignored.internal",
  port: 9999,
  database: "ignored",
  username: "ignored",
  sql_directory: " queries ",
  with_profile: true,
};

const dorisForm = {
  project_root: "E:/work/gov",
  driver: "DORIS",
  sqlite_path: "ignored.db",
  host: " fe.internal ",
  port: 9030,
  database: " sales ",
  username: " reader ",
  sql_directory: "",
  with_profile: false,
};

test("command names match the rust handlers", () => {
  assert.deepEqual(commands, {
    scan: "scan",
    scanProgress: "scan_progress",
    semanticAudit: "semantic_audit",
    semanticFields: "semantic_fields",
    semanticSampleFields: "semantic_sample_fields",
    semanticAuditProgress: "semantic_audit_progress",
    semanticAuditCancel: "semantic_audit_cancel",
    semanticReport: "semantic_report",
    semanticChecklistText: "semantic_checklist_text",
    semanticResolve: "semantic_resolve",
    semanticReopen: "semantic_reopen",
    semanticResolveBatch: "semantic_resolve_batch",
    semanticReopenBatch: "semantic_reopen_batch",
    appRestart: "app_restart",
    loadRegistry: "load_registry",
    confirmConcept: "confirm_concept",
    confirmMappingsBatch: "confirm_mappings_batch",
    resolveIssue: "resolve_issue",
    publishDictionary: "publish_dictionary",
    confirmContract: "confirm_contract",
    sqlDraft: "sql_draft",
    compareChanges: "compare_changes",
    scanChanges: "scan_changes",
    exportReport: "export_report",
    assetsGenerate: "assets_generate",
    assetsImportKb: "assets_import_kb",
    assetsLoad: "assets_load",
    contextPreview: "context_preview",
    bootstrapDemo: "bootstrap_demo",
    projectStatus: "project_status",
    gateStatus: "gate_status",
    patrolLedger: "patrol_ledger",
    openPath: "open_path",
    openUrl: "open_url",
    runLogTail: "run_log_tail",
    pathCheck: "path_check",
    connectionCatalog: "connection_catalog",
    connectionList: "connection_list",
    connectionSave: "connection_save",
    connectionDelete: "connection_delete",
    connectionTest: "connection_test",
    connectionTestDraft: "connection_test_draft",
    connectionImportLegacy: "connection_import_legacy",
    queryExecute: "query_execute",
    queryCancel: "query_cancel",
    queryHistoryList: "query_history_list",
    savedSqlList: "saved_sql_list",
    savedSqlSave: "saved_sql_save",
    savedSqlOpen: "saved_sql_open",
  });
});

test("scan wraps the sqlite request in the input envelope", () => {
  const args = scanArgs(sqliteForm);
  assert.deepEqual(Object.keys(args), ["input"]);
  assert.equal("project_root" in args, false);
  assert.deepEqual(args, {
    input: {
      project_root: "E:/work/gov",
      driver: "sqlite",
      sqlite_path: "fixtures/messy-demo/demo.db",
      host: null,
      port: null,
      database: null,
      username: null,
      sql_directory: "queries",
      with_profile: true,
      connection_id: null,
    },
  });
});

test("scan sends every ConnectionInput field exactly once", () => {
  const input = scanArgs(sqliteForm).input;
  assert.deepEqual(Object.keys(input).sort(), connectionKeys);
  const serialized = JSON.parse(JSON.stringify(scanArgs(sqliteForm)));
  assert.deepEqual(serialized, scanArgs(sqliteForm));
  assert.deepEqual(Object.keys(serialized.input).sort(), connectionKeys);
});

test("scan keeps doris fields and drops the sqlite path", () => {
  assert.deepEqual(scanArgs(dorisForm), {
    input: {
      project_root: "E:/work/gov",
      driver: "doris",
      sqlite_path: null,
      host: "fe.internal",
      port: 9030,
      database: "sales",
      username: "reader",
      sql_directory: null,
      with_profile: false,
      connection_id: null,
    },
  });
});

test("doris port accepts strings and rejects unusable values", () => {
  assert.equal(nullablePort(9030), 9030);
  assert.equal(nullablePort(" 9030 "), 9030);
  assert.equal(nullablePort(""), null);
  assert.equal(nullablePort(0), null);
  assert.equal(nullablePort(65536), null);
  assert.equal(nullablePort(9030.5), null);
  assert.equal(nullablePort("not-a-port"), null);
  assert.equal(scanArgs({ ...dorisForm, port: "" }).input.port, null);
  assert.equal(scanArgs({ ...dorisForm, port: 70000 }).input.port, null);
});

test("load_registry and export_report send only the project root", () => {
  const load = loadRegistryArgs(" E:/work/gov ");
  const report = exportReportArgs(" E:/work/gov ");
  assert.deepEqual(load, { input: { project_root: "E:/work/gov" } });
  assert.deepEqual(report, { input: { project_root: "E:/work/gov" } });
  assert.deepEqual(Object.keys(load), ["input"]);
  assert.deepEqual(Object.keys(report), ["input"]);
  assert.deepEqual(Object.keys(load.input), ["project_root"]);
});

test("confirm_concept sends the field mapping confirmation payload", () => {
  const args = confirmConceptArgs(" E:/work/gov ", " sales_orders ", " amount ", " concept_amount ", " 工作台人工确认 ");
  assert.deepEqual(args, {
    input: {
      project_root: "E:/work/gov",
      table: "sales_orders",
      column: "amount",
      concept_id: "concept_amount",
      note: "工作台人工确认",
    },
  });
  assert.deepEqual(Object.keys(args.input).sort(), [
    "column",
    "concept_id",
    "note",
    "project_root",
    "table",
  ]);
  assert.equal(confirmConceptArgs("E:/work/gov", "t", "c", "id", null).input.note, null);
});

test("every command shares the same project root value", () => {
  const root = " E:/work/gov ";
  assert.equal(scanArgs({ ...sqliteForm, project_root: root }).input.project_root, "E:/work/gov");
  assert.equal(loadRegistryArgs(root).input.project_root, "E:/work/gov");
  assert.equal(exportReportArgs(root).input.project_root, "E:/work/gov");
  assert.equal(confirmConceptArgs(root, "t", "c", "id", null).input.project_root, "E:/work/gov");
});

test("describeError surfaces ipc rejections as readable text", () => {
  assert.equal(describeError("command scan missing required key input"), "command scan missing required key input");
  assert.equal(describeError(new Error("invalid args `input` for command `scan`")), "invalid args `input` for command `scan`");
  assert.equal(describeError({ message: "field mapping not found: orders.amount" }), "field mapping not found: orders.amount");
  assert.equal(describeError({ code: 7 }), "{\"code\":7}");
  assert.equal(describeError(null), "null");
  assert.equal(describeError(undefined), "undefined");
  assert.equal(describeError({ message: "" }), "{\"message\":\"\"}");
});

const queryTarget = {
  db_type: "sqlite",
  connection_name: "demo.db",
  database: null,
  sqlite_path: "fixtures/demo.db",
  host: null,
  port: null,
  username: null,
};

test("query_execute sends the full input envelope with a single execution id", () => {
  const args = queryExecuteArgs(" exec-1 ", queryTarget, "SELECT 1", { max_rows: 50, timeout_seconds: 10, max_result_bytes: 2048 }, "adhoc", " E:/work/gov ", " queries/a.sql ");
  assert.deepEqual(Object.keys(args), ["input"]);
  assert.deepEqual(args.input, {
    execution_id: "exec-1",
    target: queryTarget,
    sql: "SELECT 1",
    limits: { max_rows: 50, timeout_seconds: 10, max_result_bytes: 2048 },
    source: "adhoc",
    project_root: "E:/work/gov",
    sql_file: "queries/a.sql",
  });
  const optional = queryExecuteArgs("e", queryTarget, "SELECT 1", { max_rows: 0, timeout_seconds: 0, max_result_bytes: 0 }, "adhoc");
  assert.deepEqual(optional.input.limits, { max_rows: 200, timeout_seconds: 30, max_result_bytes: 1048576 });
  assert.equal(optional.input.project_root, null);
  assert.equal(optional.input.sql_file, null);
});

test("query_cancel, history, saved_sql commands keep the input envelope", () => {
  assert.deepEqual(queryCancelArgs(" exec-1 "), { input: { execution_id: "exec-1" } });
  assert.deepEqual(queryHistoryListArgs(25, " cursor-1 "), { input: { limit: 25, cursor: "cursor-1" } });
  assert.deepEqual(queryHistoryListArgs(25), { input: { limit: 25, cursor: null } });
  assert.deepEqual(savedSqlListArgs(" E:/work/gov "), { input: { project_root: "E:/work/gov" } });
  assert.deepEqual(savedSqlOpenArgs(" E:/work/gov ", " queries/a.sql "), { input: { project_root: "E:/work/gov", path: "queries/a.sql" } });
  const save = savedSqlSaveArgs(" E:/work/gov ", queryTarget, "SELECT 1", true, " queries/a.sql ");
  assert.deepEqual(save, {
    input: {
      project_root: "E:/work/gov",
      target: queryTarget,
      path: "queries/a.sql",
      sql: "SELECT 1",
      include_in_governance: true,
    },
  });
  assert.equal(savedSqlSaveArgs("E:/work/gov", queryTarget, "SELECT 1", false).input.path, null);
});

test("validateSql rejects writes, multi statements and dangerous functions", () => {
  assert.equal(validateSql("SELECT 1").ok, true);
  assert.equal(validateSql("WITH x AS (SELECT 1) SELECT * FROM x").ok, true);
  assert.equal(validateSql("SELECT 1; SELECT 2").ok, false);
  assert.equal(validateSql("DELETE FROM orders").ok, false);
  assert.equal(validateSql("WITH x AS (SELECT 1) UPDATE t SET a=1").ok, false);
  assert.equal(validateSql("SELECT 1").statements[0], "SELECT 1");
  assert.equal(selectedStatement("SELECT 1; SELECT 2", 10, 18), "SELECT 2");
  assert.equal(selectedStatement("  ", 0, 0), "");
});

const assetsForm = {
  project_root: " E:/work/gov ",
  driver: "sqlite",
  sqlite_path: " fixtures/messy-demo/demo.db ",
  host: "ignored",
  port: 9999,
  database: "ignored",
  username: "ignored",
  sql_directory: " queries ",
  with_profile: true,
};

test("assets_generate wraps the input envelope and defaults snapshot_path to null", () => {
  const args = assetsGenerateArgs(assetsForm, " E:/work/gov/assets ");
  assert.deepEqual(Object.keys(args), ["input"]);
  assert.deepEqual(args, {
    input: {
      snapshot_path: null,
      out_dir: "E:/work/gov/assets",
      driver: "sqlite",
      sqlite_path: "fixtures/messy-demo/demo.db",
      host: null,
      port: null,
      database: null,
      username: null,
      name: null,
      sql_directory: "queries",
      with_profile: true,
      connection_id: null,
    },
  });
});

test("assets_import_kb wraps kb_dir and out_dir in the input envelope", () => {
  const args = assetsImportArgs(" E:/kb/demo ", " E:/scratch/out ");
  assert.deepEqual(Object.keys(args), ["input"]);
  assert.deepEqual(args, {
    input: {
      kb_dir: "E:/kb/demo",
      out_dir: "E:/scratch/out",
    },
  });
});

import { fallbackConnectionCatalog } from "../src/lib/connections.ts";

test("assets_generate keeps doris connection fields and drops the sqlite path", () => {
  const args = assetsGenerateArgs(
    { ...assetsForm, driver: "DORIS", host: "fe.internal", port: "9030", database: "sales", username: "reader" },
    "E:/work/gov/assets",
  );
  assert.equal(args.input.driver, "doris");
  assert.equal(args.input.host, "fe.internal");
  assert.equal(args.input.port, 9030);
  assert.equal(args.input.database, "sales");
  assert.equal(args.input.username, "reader");
  assert.equal(args.input.sqlite_path, null);
});

test("connectionTarget forwards network fields for postgres, mysql, doris, starrocks, clickhouse, and mssql", () => {
  for (const [driver, port] of [["postgres", 5432], ["mysql", 3306], ["doris", 9030], ["starrocks", 9030], ["clickhouse", 8123], ["mssql", 1433]]) {
    const target = connectionTarget({
      project_root: "E:/work/dbcanon",
      driver,
      sqlite_path: "ignored.db",
      host: "db.internal",
      port,
      database: "analytics",
      username: "reader",
      sql_directory: "",
      with_profile: false,
    });
    assert.deepEqual(target, {
      db_type: driver,
      connection_name: "analytics",
      database: "analytics",
      sqlite_path: null,
      host: "db.internal",
      port,
      username: "reader",
    });
  }
});

test("fallbackConnectionCatalog enables sqlite, postgres, mysql, doris, starrocks, clickhouse, and mssql", () => {
  const catalog = fallbackConnectionCatalog();
  const byKey = new Map(catalog.map((item) => [item.key, item]));
  assert.equal(byKey.get("sqlite")?.enabled, true);
  assert.equal(byKey.get("postgres")?.enabled, true);
  assert.equal(byKey.get("postgres")?.default_port, 5432);
  assert.equal(byKey.get("mysql")?.enabled, true);
  assert.equal(byKey.get("mysql")?.default_port, 3306);
  assert.equal(byKey.get("doris")?.enabled, true);
  assert.equal(byKey.get("doris")?.default_port, 9030);
  assert.equal(byKey.get("starrocks")?.enabled, true);
  assert.equal(byKey.get("starrocks")?.default_port, 9030);
  assert.equal(byKey.get("clickhouse")?.enabled, true);
  assert.equal(byKey.get("clickhouse")?.default_port, 8123);
  assert.equal(byKey.get("mssql")?.enabled, true);
  assert.equal(byKey.get("mssql")?.default_port, 1433);
});
