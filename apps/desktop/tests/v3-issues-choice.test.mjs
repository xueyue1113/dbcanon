import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import { makeRegistryPageMock } from "./support/registry-mock.mjs";
import "./support/ts-loader.mjs";

const catalog = {
  ready: true,
  message: "",
  db_type: "sqlite",
  tables: [],
  counts: { tables: 0, views: 0, fields: 0, confirmed_fields: 0, covered_fields: 0, coverage_pct: 0, issues: 0, drafts_pending: 0 },
};

const summary = {
  status: "ready",
  message: "",
  project_root: "E:/work/demo",
  db_type: "sqlite",
  has_snapshot: true,
  total_fields: 3,
  confirmed: 0,
  pending: 3,
  batchable: 0,
  must_decide: 2,
  low_count: 0,
  decision_count: 0,
  concepts_total: 0,
  mappings_total: 3,
  metrics_total: 0,
  issues_total: 1,
  actionable_total: 1,
  concept_groups: 0,
  hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
  coverage: { covered_tables: [], uncovered: [], failures: [] },
  sources: [],
  group_facets: {
    all_groups: 1,
    all_fields: 3,
    conflict_groups: 1,
    conflict_fields: 2,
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

function makeRegistry() {
  const mapping = (table, comment, status = "Inferred", evidence = []) => ({
    field: { table, column: "id" },
    concept_id: null,
    status,
    confidence: null,
    evidence,
    draft: { state: "prefill", rule: "source_comment", comment, prefill: true, needs_translation: false },
  });
  return {
    schema_version: "1",
    concepts: [],
    field_mappings: [mapping("orders", "自增长主键"), mapping("order_items", "行号")],
    metrics: [],
    issues: [
      {
        id: "issue_conflict_id",
        kind: "naming_conflict",
        severity: "medium",
        status: "Conflict",
        source: null,
        evidence: [{ kind: "naming_conflict", summary: "字段名 id 在多张表中含义不一致", source: null, score: null, data_verified: false }],
      },
    ],
    sources: [],
    coverage: { covered_tables: [], uncovered: [], failures: [] },
  };
}

function clearSemanticScope() {
  for (let index = window.localStorage.length - 1; index >= 0; index -= 1) {
    const key = window.localStorage.key(index);
    if (key && key.startsWith("dbcanon.v3.semanticScope")) window.localStorage.removeItem(key);
  }
}

function makeInvoke(options = {}) {
  clearSemanticScope();
  const calls = [];
  const confirmed = [];
  const registry = options.registry ?? makeRegistry();
  const invoke = async (command, args) => {
    calls.push(command);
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
          updated_at: "",
        },
      ];
    }
    if (command === "catalog_overview") return catalog;
    if (command === "semantic_fields") return [];
    if (command === "catalog_fields") return { total: 0, matched: 0, offset: 0, limit: 60, rows: [] };
    if (command === "registry_summary") return summary;
    if (command === "registry_page") return makeRegistryPageMock(registry)(command, args);
    if (command === "confirm_group") {
      confirmed.push({ column: args.input.column, meaning: args.input.meaning, actor: args.input.actor });
      for (const mapping of registry.field_mappings) {
        if (mapping.field.column !== args.input.column) continue;
        mapping.status = "Confirmed";
        mapping.evidence = [
          { kind: "manual_confirmation", summary: args.input.meaning, source: "manual", score: null, data_verified: false },
          { kind: "manual_confirmation_actor", summary: "测试员 · 2026-12-15T08:00:00Z", source: "manual", score: null, data_verified: false },
        ];
      }
      return summary;
    }
    if (command === "app_version") return { version: "0.0.8", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "project_status") {
      return { project_root: "E:/work/demo", has_snapshot: true, scanned_at: "2026-12-14T02:00:00Z", snapshot_bytes: 0, registry_bytes: 0, annotations_bytes: 0 };
    }
    if (command === "gate_status") return null;
    if (command === "patrol_ledger") return [];
    if (command === "update_check") return { current: "0.0.8", latest: null, notes: null, published: null, available: false };
    if (command === "export_inventory") return { ready: false, message: "none", files: [] };
    if (command === "connection_catalog") return [];
    return null;
  };
  invoke.calls = calls;
  invoke.confirmed = confirmed;
  return invoke;
}

async function waitFor(check, timeoutMs = 4000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  throw new Error("condition not met in time");
}

test("issue meaning selection locks other options and keeps the confirmed choice highlighted", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("问题清单");
    await waitFor(() => ui.text().includes("按字段名成组裁决"));
    await waitFor(() => ui.host.querySelectorAll(".meaning-option").length >= 3);
    assert.ok([...ui.host.querySelectorAll("button")].some((node) => node.textContent.includes("下一条待确认")));
    await ui.clickLabel("下一条待确认");
    await waitFor(() => ui.host.querySelector(".triage-item.active") !== null);

    const options = () => [...ui.host.querySelectorAll(".meaning-option")];
    const presets = () => options().filter((node) => !node.classList.contains("meaning-custom"));
    const custom = () => ui.host.querySelector(".meaning-custom");
    const confirm = () => ui.host.querySelector(".meaning-confirm-bar .btn");

    assert.equal(presets().length, 2);
    assert.deepEqual(
      [...presets()[0].querySelectorAll(".table-chip")].map((node) => node.textContent.trim()),
      ["orders"],
    );
    assert.deepEqual(
      [...presets()[1].querySelectorAll(".table-chip")].map((node) => node.textContent.trim()),
      ["order_items"],
    );
    assert.deepEqual(
      [...custom().querySelectorAll(".table-chip")].map((node) => node.textContent.trim()),
      ["order_items", "orders"],
    );
    assert.ok(options().every((node) => !node.classList.contains("selected")));
    assert.ok(options().every((node) => !node.querySelector(".meaning-radio").disabled));
    assert.equal(confirm().disabled, true);

    presets()[1].querySelector(".meaning-radio").click();
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.ok(presets()[1].classList.contains("selected"));
    assert.ok(presets()[0].classList.contains("muted"));
    assert.equal(presets()[0].querySelector(".meaning-radio").disabled, false);
    assert.ok(custom().classList.contains("muted"));
    assert.equal(custom().querySelector(".meaning-radio").disabled, false);
    assert.equal(confirm().disabled, false);

    confirm().click();
    await waitFor(() => invoke.confirmed.length === 1);
    assert.deepEqual(invoke.confirmed[0], { column: "id", meaning: "行号", actor: "" });
    await waitFor(() => ui.host.querySelector(".meaning-confirm-bar") === null);
    await waitFor(() => ui.host.querySelectorAll(".meaning-option").length === 0);
    assert.equal(ui.host.querySelectorAll(".triage-item").length, 0);

    const confirmedTab = [...ui.host.querySelectorAll(".query-toolbar .seg-tab")].find((node) =>
      (node.textContent || "").includes("已确认"),
    );
    assert.ok(confirmedTab);
    confirmedTab.click();
    await waitFor(() => ui.host.querySelectorAll(".meaning-option").length >= 3);
    assert.ok(presets()[1].classList.contains("selected"));
    assert.ok(presets()[1].textContent.includes("人工已确认"));
    assert.ok(presets()[0].classList.contains("muted"));
    assert.equal(presets()[0].querySelector(".meaning-radio").disabled, true);
    assert.ok(custom().classList.contains("muted"));
    assert.equal(custom().querySelector(".meaning-radio").disabled, true);
    assert.equal(ui.host.querySelector(".meaning-confirm-bar"), null);
  } finally {
    await ui.cleanup();
  }
});

test("batch confirm dialog uses padded body and right-aligned footer actions", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const prefillSummary = {
    ...summary,
    group_facets: {
      ...summary.group_facets,
      prefill_groups: 1,
      prefill_fields: 2,
      conflict_groups: 0,
      conflict_fields: 0,
    },
  };
  const invoke = async (command, args) => {
    if (command === "registry_summary") return prefillSummary;
    if (command === "confirm_prefill_batch") return { groups_done: 1, fields_done: 2, remaining: 0 };
    return base(command, args);
  };
  invoke.calls = base.calls;
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("问题清单");
    await waitFor(() => ui.text().includes("按字段名成组裁决"));
    const tabs = [...ui.host.querySelectorAll(".query-toolbar .seg-tab")];
    const prefillTab = tabs.find((node) => (node.textContent || "").includes("有依据可采纳"));
    assert.ok(prefillTab);
    prefillTab.click();
    await new Promise((resolve) => setTimeout(resolve, 60));
    const batchButton = [...ui.host.querySelectorAll("button")].find((node) =>
      (node.textContent || "").includes("采纳已有注释"),
    );
    assert.ok(batchButton);
    assert.equal(batchButton.disabled, false);
    batchButton.click();
    await waitFor(() => ui.host.querySelector(".modal-sheet.batch-sheet") !== null);
    const sheet = ui.host.querySelector(".modal-sheet.batch-sheet");
    const body = sheet.querySelector(".modal-body");
    assert.ok(body);
    assert.ok(body.querySelector(".batch-lead").textContent.includes("1 组、2 个字段"));
    assert.ok(sheet.querySelector(".modal-head .modal-title").textContent.includes("确认采纳已有注释"));
    const close = sheet.querySelector(".modal-head .modal-close");
    assert.ok(close);
    assert.ok(close.getAttribute("aria-label"));
    const foot = sheet.querySelector(".modal-foot");
    assert.ok(foot);
    const footButtons = [...foot.querySelectorAll("button")].map((node) => node.textContent.trim());
    assert.deepEqual(footButtons, ["取消", "开始采纳已有注释"]);
    const start = [...foot.querySelectorAll("button")].find((node) => node.textContent.trim() === "开始采纳已有注释");
    start.click();
    await waitFor(() => ui.host.querySelector(".modal-sheet.batch-sheet") === null);
  } finally {
    await ui.cleanup();
  }
});

test("many source tables collapse behind an expand toggle per meaning option", { timeout: 20000 }, async () => {
  const tables = Array.from({ length: 9 }, (_, index) => `metrics_${index + 1}`);
  const registry = {
    schema_version: "1",
    concepts: [],
    field_mappings: tables.map((table) => ({
      field: { table, column: "id" },
      concept_id: null,
      status: "Inferred",
      confidence: null,
      evidence: [],
      draft: { state: "prefill", rule: "source_comment", comment: "主键", prefill: true, needs_translation: false },
    })),
    metrics: [],
    issues: [
      {
        id: "issue_conflict_id",
        kind: "same_name_different_meaning",
        severity: "medium",
        status: "Pending",
        source: null,
        evidence: [{ kind: "summary", summary: "字段名 id：9 个字段、9 个表、2 种含义、1 个字段对", source: null, score: null, data_verified: false }],
      },
    ],
    sources: [],
    coverage: { covered_tables: [], uncovered: [], failures: [] },
  };
  const invoke = makeInvoke({ registry });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("问题清单");
    await waitFor(() => ui.text().includes("按字段名成组裁决"));
    await waitFor(() => ui.host.querySelectorAll(".meaning-option").length >= 2);
    const preset = ui.host.querySelector(".meaning-option:not(.meaning-custom)");
    const custom = ui.host.querySelector(".meaning-custom");
    assert.ok(preset);
    assert.equal(preset.querySelectorAll(".table-chip").length, 6);
    assert.equal(custom.querySelectorAll(".table-chip").length, 6);
    const toggle = preset.querySelector(".meaning-tables-toggle");
    assert.ok(toggle);
    assert.ok(toggle.textContent.includes("展开其余 3 张"));
    assert.equal(toggle.getAttribute("aria-expanded"), "false");
    toggle.click();
    await waitFor(() => preset.querySelectorAll(".table-chip").length === 9);
    assert.ok(toggle.textContent.includes("收起"));
    assert.equal(toggle.getAttribute("aria-expanded"), "true");
    assert.equal(preset.querySelector(".meaning-radio").checked, false);
    toggle.click();
    await waitFor(() => preset.querySelectorAll(".table-chip").length === 6);
    assert.ok(toggle.textContent.includes("展开其余 3 张"));
  } finally {
    await ui.cleanup();
  }
});

test("many source tables collapse behind an expand toggle per meaning option", { timeout: 20000 }, async () => {
  const tables = Array.from({ length: 9 }, (_, index) => `metrics_${index + 1}`);
  const registry = {
    schema_version: "1",
    concepts: [],
    field_mappings: tables.map((table) => ({
      field: { table, column: "id" },
      concept_id: null,
      status: "Inferred",
      confidence: null,
      evidence: [],
      draft: { state: "prefill", rule: "source_comment", comment: "主键", prefill: true, needs_translation: false },
    })),
    metrics: [],
    issues: [
      {
        id: "issue_conflict_id",
        kind: "same_name_different_meaning",
        severity: "medium",
        status: "Pending",
        source: null,
        evidence: [{ kind: "summary", summary: "字段名 id：9 个字段、9 个表、2 种含义、1 个字段对", source: null, score: null, data_verified: false }],
      },
    ],
    sources: [],
    coverage: { covered_tables: [], uncovered: [], failures: [] },
  };
  const invoke = makeInvoke({ registry });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("问题清单");
    await waitFor(() => ui.text().includes("按字段名成组裁决"));
    await waitFor(() => ui.host.querySelectorAll(".meaning-option").length >= 2);
    const preset = ui.host.querySelector(".meaning-option:not(.meaning-custom)");
    const custom = ui.host.querySelector(".meaning-custom");
    assert.ok(preset);
    assert.equal(preset.querySelectorAll(".table-chip").length, 6);
    assert.equal(custom.querySelectorAll(".table-chip").length, 6);
    const toggle = preset.querySelector(".meaning-tables-toggle");
    assert.ok(toggle);
    assert.ok(toggle.textContent.includes("展开其余 3 张"));
    assert.equal(toggle.getAttribute("aria-expanded"), "false");
    toggle.click();
    await waitFor(() => preset.querySelectorAll(".table-chip").length === 9);
    assert.ok(toggle.textContent.includes("收起"));
    assert.equal(toggle.getAttribute("aria-expanded"), "true");
    assert.equal(preset.querySelector(".meaning-radio").checked, false);
    toggle.click();
    await waitFor(() => preset.querySelectorAll(".table-chip").length === 6);
    assert.ok(toggle.textContent.includes("展开其余 3 张"));
  } finally {
    await ui.cleanup();
  }
});

test("semantic check tab configures sampling, shows checklist rows and copy actions", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const auditInputs = [];
  const catalogWithTables = {
    ...catalog,
    tables: [
      { name: "orders", schema: "main", kind: "table", comment: null, prefix: "", column_count: 2, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "order_items", schema: "main", kind: "table", comment: null, prefix: "", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
    ],
  };
  const audit = {
    report: {
      project_root: "E:/work/demo",
      generated_at: "2026-12-15T10:00:00Z",
      sample_rows: 200,
      max_tables: 30,
      queries: 1,
      sampled_tables: 1,
      checked_fields: 3,
      mismatch_fields: 1,
      partial_fields: 0,
      ok_fields: 1,
      info_fields: 1,
      unknown_fields: 0,
      rows: [
        {
          table: "orders",
          column: "status",
          data_type: "int",
          comment: "0:待支付 1:已支付",
          source: "schema",
          declared: [
            { value: "0", label: "待支付" },
            { value: "1", label: "已支付" },
          ],
          observed: [
            { value: "0", count: 10 },
            { value: "2", count: 2 },
          ],
          null_samples: 0,
          unexpected: ["2"],
          missing: ["1"],
          status: "mismatch",
          note: null,
          rules: ["enum"],
          rule_issues: [],
          stats: {
            sampled: 12,
            non_null: 12,
            nulls: 0,
            empty: 0,
            distinct: 2,
            duplicates: 0,
            min_value: "0",
            max_value: "2",
            min_length: 1,
            max_length: 1,
          },
        },
        {
          table: "orders",
          column: "channel",
          data_type: "varchar",
          comment: "1:线上 2:线下",
          source: "schema",
          declared: [
            { value: "1", label: "线上" },
            { value: "2", label: "线下" },
          ],
          observed: [
            { value: "1", count: 8 },
            { value: "2", count: 4 },
          ],
          null_samples: 1,
          unexpected: [],
          missing: [],
          status: "ok",
          note: null,
          rules: ["enum"],
          rule_issues: [],
          stats: {
            sampled: 12,
            non_null: 12,
            nulls: 0,
            empty: 0,
            distinct: 2,
            duplicates: 0,
            min_value: null,
            max_value: null,
            min_length: 1,
            max_length: 1,
          },
        },
        {
          table: "orders",
          column: "name",
          data_type: "varchar",
          comment: "店铺名称",
          source: "draft",
          declared: [],
          observed: [
            { value: "店铺A", count: 7 },
            { value: "店铺B", count: 5 },
          ],
          null_samples: 0,
          unexpected: [],
          missing: [],
          status: "info",
          note: null,
          rules: [],
          rule_issues: [],
          stats: {
            sampled: 12,
            non_null: 12,
            nulls: 0,
            empty: 0,
            distinct: 2,
            duplicates: 0,
            min_value: null,
            max_value: null,
            min_length: 3,
            max_length: 3,
          },
        },
      ],
    },
    markdown: "# 字段取值语义核对清单\n- orders.status",
    ai_prompt: "请帮我核对下面这些数据库字段的取值语义",
    directory: "E:/work/demo/semantic-check",
    markdown_path: "E:/work/demo/semantic-check/semantic-checklist.md",
    csv_path: "E:/work/demo/semantic-check/semantic-checklist.csv",
  };
  const invoke = async (command, args) => {
    if (command === "catalog_overview") return catalogWithTables;
    if (command === "semantic_audit") {
      auditInputs.push(args.input);
      return audit;
    }
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("设置检查范围后开始语义检查"));
    assert.equal(auditInputs.length, 0);
    assert.ok(ui.text().includes("共 2 张表"));
    await ui.clickLabel("开始语义检查");
    await waitFor(() => ui.text().includes("检查 3 个字段"));
    assert.equal(auditInputs.length, 1);
    assert.equal(auditInputs[0].project_root, "E:/work/demo");
    assert.equal(auditInputs[0].driver, "sqlite");
    assert.equal(auditInputs[0].with_profile, false);
    assert.equal(auditInputs[0].sample_rows, 200);
    assert.equal(auditInputs[0].max_tables, 2);
    assert.ok(ui.text().includes("共 2 张表，全部纳入检查"));
    assert.equal(auditInputs[0].tables, undefined);

    assert.ok(ui.text().includes("取值超出注释 1"));
    assert.ok(ui.text().includes("范围内 1"));
    assert.ok(ui.text().includes("仅采样 1"));
    assert.ok(ui.text().includes("每表最多采样 200 行"));
    const rows = [...ui.host.querySelectorAll(".semantic-row")];
    assert.equal(rows.length, 3);
    assert.ok(rows.every((row) => row.querySelector(".semantic-row-more-btn") !== null));
    const mismatch = rows[0];
    assert.ok(mismatch.classList.contains("status-mismatch"));
    assert.ok(mismatch.textContent.includes("orders.status"));
    assert.ok(mismatch.textContent.includes("0=待支付 · 1=已支付"));
    assert.ok(mismatch.textContent.includes("0 (10) · 2 (2)"));
    assert.ok(mismatch.textContent.includes("注释未列出的值：2"));
    assert.ok(mismatch.textContent.includes("样本未出现：1"));
    assert.ok(mismatch.textContent.includes("样本出现注释未列出的值"));
    assert.ok(ui.text().includes("提示规则"));
    assert.ok(mismatch.textContent.includes("枚举映射"));
    assert.ok(ui.text().includes("样本概况"));
    assert.ok(mismatch.textContent.includes("样本 12 行"));
    assert.ok(rows[1].textContent.includes("orders.channel"));
    assert.ok(rows[1].textContent.includes("样本值均在注释范围内"));
    assert.ok(rows[2].textContent.includes("orders.name"));
    assert.ok(rows[2].textContent.includes("仅采样，注释无明确规则"));
    assert.ok(rows[2].textContent.includes("长度 3~3"));
    assert.ok(!rows[2].textContent.includes("AI 草稿"));
    assert.ok(!rows[2].textContent.includes("未确认"));
    assert.ok(ui.text().includes("最近完成"));
    assert.ok(ui.text().includes("清单交给 AI 判断"));

    const filterButtons = [...ui.host.querySelectorAll(".semantic-filter-tabs button")];
    filterButtons.find((node) => node.textContent.includes("范围内")).click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-row").length === 1);
    assert.ok(ui.host.querySelector(".semantic-row").textContent.includes("orders.channel"));
    filterButtons.find((node) => node.textContent.includes("仅采样")).click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-row").length === 1);
    assert.ok(ui.host.querySelector(".semantic-row").textContent.includes("orders.name"));
    filterButtons.find((node) => node.textContent.includes("取值超出注释")).click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-row").length === 1);
    assert.ok(ui.host.querySelector(".semantic-row").textContent.includes("orders.status"));

    const buttons = [...ui.host.querySelectorAll(".semantic-export-bar button")].map((node) =>
      node.textContent.trim(),
    );
    assert.deepEqual(buttons, ["复制 Markdown", "复制 Markdown 报告", "复制 CSV", "复制给 AI 判断", "问 AI 工作台", "打开清单目录"]);
  } finally {
    await ui.cleanup();
  }
});

test("semantic check tab picks prefixes and sample rows before querying", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const auditInputs = [];
  const catalogWithTables = {
    ...catalog,
    tables: [
      { name: "ods_orders", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "ods_users", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "dwd_pay", schema: "main", kind: "table", comment: null, prefix: "dwd_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "events", schema: "main", kind: "table", comment: null, prefix: "", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
    ],
  };
  const invoke = async (command, args) => {
    if (command === "catalog_overview") return catalogWithTables;
    if (command === "semantic_audit") {
      auditInputs.push(args.input);
      return {
        report: {
          project_root: "E:/work/demo",
          generated_at: "2026-12-15T10:00:00Z",
          sample_rows: 1000,
          max_tables: 2,
          queries: 0,
          sampled_tables: 0,
          checked_fields: 0,
          mismatch_fields: 0,
          partial_fields: 0,
          ok_fields: 0,
          unknown_fields: 0,
          rows: [],
        },
        markdown: "# 字段取值语义核对清单",
        ai_prompt: "prompt",
        directory: "E:/work/demo/semantic-check",
        markdown_path: "E:/work/demo/semantic-check/semantic-checklist.md",
        csv_path: "E:/work/demo/semantic-check/semantic-checklist.csv",
      };
    }
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("共 4 张表"));
    await ui.clickLabel("选择表 / 前缀");
    await waitFor(() => ui.text().includes("已选 0 / 200 张表"));
    assert.equal(ui.host.querySelectorAll(".semantic-table-chip").length, 0);
    const prefixHead = [...ui.host.querySelectorAll(".semantic-prefix-head")].find((node) =>
      node.textContent.includes("ods_"),
    );
    assert.ok(prefixHead);
    prefixHead.querySelector(".semantic-prefix-toggle").click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-table-chip").length === 2);
    assert.equal(prefixHead.querySelector(".semantic-prefix-toggle").getAttribute("aria-expanded"), "true");
    prefixHead.querySelector(".semantic-prefix-select").click();
    await waitFor(() => ui.text().includes("已选 2 / 200 张表"));
    assert.ok(prefixHead.querySelector(".semantic-prefix-selected"));
    prefixHead.querySelector(".semantic-prefix-toggle").click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-table-chip").length === 0);
    await ui.clickLabel("展开全部");
    await waitFor(() => ui.host.querySelectorAll(".semantic-table-chip").length === 4);
    await ui.clickLabel("收起全部");
    await waitFor(() => ui.host.querySelectorAll(".semantic-table-chip").length === 0);
    const sampleButton = [...ui.host.querySelectorAll(".semantic-config-card .seg-tab")].find(
      (node) => node.textContent.trim() === "1000",
    );
    assert.ok(sampleButton);
    sampleButton.click();
    assert.equal(auditInputs.length, 0);
    await ui.clickLabel("开始语义检查");
    await waitFor(() => auditInputs.length === 1);
    assert.equal(auditInputs[0].sample_rows, 1000);
    assert.equal(auditInputs[0].max_tables, 2);
    assert.deepEqual(auditInputs[0].tables, ["ods_orders", "ods_users"]);
  } finally {
    await ui.cleanup();
  }
});

test("semantic check tab lets users pick fields per table before querying", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const auditInputs = [];
  const catalogWithTables = {
    ...catalog,
    tables: [
      { name: "ods_orders", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 2, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "ods_users", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
    ],
  };
  const fieldPreviews = [
    { table: "ods_orders", column: "name", data_type: "varchar", comment: "店铺名称", source: "schema", rules: [] },
    { table: "ods_orders", column: "status", data_type: "int", comment: "0:待支付 1:已支付", source: "schema", rules: ["enum"] },
    { table: "ods_users", column: "mobile", data_type: "varchar", comment: "手机号", source: "schema", rules: ["phone"] },
  ];
  const audit = {
    report: {
      project_root: "E:/work/demo",
      generated_at: "2026-12-15T10:00:00Z",
      sample_rows: 200,
      max_tables: 2,
      queries: 2,
      sampled_tables: 2,
      checked_fields: 0,
      mismatch_fields: 0,
      partial_fields: 0,
      ok_fields: 0,
      info_fields: 0,
      unknown_fields: 0,
      rows: [],
    },
    markdown: "# 字段取值语义核对清单",
    ai_prompt: "prompt",
    directory: "E:/work/demo/semantic-check",
    markdown_path: "E:/work/demo/semantic-check/semantic-checklist.md",
    csv_path: "E:/work/demo/semantic-check/semantic-checklist.csv",
  };
  const invoke = async (command, args) => {
    if (command === "catalog_overview") return catalogWithTables;
    if (command === "semantic_fields") return fieldPreviews;
    if (command === "semantic_audit") {
      auditInputs.push(args.input);
      return audit;
    }
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("共 2 张表"));
    await ui.clickLabel("选择表 / 前缀");
    await waitFor(() => ui.text().includes("已选 0 / 200 张表"));
    const tableGroups = ui.host.querySelector(".semantic-prefix-groups");
    tableGroups.querySelector(".semantic-prefix-select").click();
    await waitFor(() => ui.text().includes("已选 2 / 200 张表"));
    await waitFor(() => ui.text().includes("已选 3 / 3 个字段"));
    assert.ok(ui.host.querySelector(".semantic-field-section"));

    await ui.clickLabel("展开全部");
    const fieldExpand = [...ui.host.querySelectorAll(".semantic-field-section button")].find((node) =>
      node.textContent.includes("展开全部"),
    );
    assert.ok(fieldExpand);
    fieldExpand.click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip").length === 3);
    const fieldChips = [...ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip")];
    const statusChip = fieldChips.find((node) => node.textContent.includes("status"));
    assert.ok(statusChip);
    assert.ok(statusChip.textContent.includes("枚举映射"));
    statusChip.click();
    await waitFor(() => ui.text().includes("已选 2 / 3 个字段"));
    assert.ok(ui.text().includes("最多 8 条只读查询（2 张表 / 2 个字段）"));

    await ui.clickLabel("开始语义检查");
    await waitFor(() => auditInputs.length === 1);
    assert.deepEqual(auditInputs[0].tables, ["ods_orders", "ods_users"]);
    assert.equal(auditInputs[0].max_tables, 2);
    assert.deepEqual(auditInputs[0].fields, [
      { table: "ods_orders", column: "name" },
      { table: "ods_users", column: "mobile" },
    ]);

    await ui.clickLabel("仅选有校验规则的字段");
    await ui.clickLabel("重新检查");
    await waitFor(() => auditInputs.length === 2);
    assert.deepEqual(auditInputs[1].fields, [
      { table: "ods_orders", column: "status" },
      { table: "ods_users", column: "mobile" },
    ]);

    await ui.clickLabel("清空字段");
    await waitFor(() => ui.text().includes("已选 0 / 3 个字段"));
    const runButton = [...ui.host.querySelectorAll("button")].find((node) =>
      node.textContent.includes("重新检查"),
    );
    assert.ok(runButton);
    assert.equal(runButton.disabled, true);
    await ui.clickLabel("全选字段");
    await waitFor(() => ui.text().includes("已选 3 / 3 个字段"));
    assert.equal(runButton.disabled, false);
  } finally {
    await ui.cleanup();
  }
});

test("semantic check field filters narrow fields by type and rule", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const auditInputs = [];
  const catalogWithTables = {
    ...catalog,
    tables: [
      { name: "ods_orders", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 2, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "ods_users", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
    ],
  };
  const fieldPreviews = [
    { table: "ods_orders", column: "name", data_type: "varchar", comment: "店铺名称", source: "schema", rules: [] },
    { table: "ods_orders", column: "status", data_type: "int", comment: "0:待支付 1:已支付", source: "schema", rules: ["enum"] },
    { table: "ods_users", column: "mobile", data_type: "varchar(32)", comment: "手机号", source: "schema", rules: ["phone"] },
  ];
  const audit = {
    report: {
      project_root: "E:/work/demo",
      generated_at: "2026-12-15T10:00:00Z",
      sample_rows: 200,
      max_tables: 2,
      queries: 1,
      sampled_tables: 1,
      checked_fields: 0,
      mismatch_fields: 0,
      partial_fields: 0,
      ok_fields: 0,
      info_fields: 0,
      unknown_fields: 0,
      rows: [],
    },
    markdown: "# 字段语义清单",
    ai_prompt: "prompt",
    directory: "E:/work/demo/semantic-check",
    markdown_path: "E:/work/demo/semantic-check/semantic-checklist.md",
    csv_path: "E:/work/demo/semantic-check/semantic-checklist.csv",
  };
  const invoke = async (command, args) => {
    if (command === "catalog_overview") return catalogWithTables;
    if (command === "semantic_fields") return fieldPreviews;
    if (command === "semantic_audit") {
      auditInputs.push(args.input);
      return audit;
    }
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("共 2 张表"));
    await ui.clickLabel("选择表 / 前缀");
    await waitFor(() => ui.text().includes("已选 0 / 200 张表"));
    ui.host.querySelector(".semantic-prefix-groups .semantic-prefix-select").click();
    await waitFor(() => ui.text().includes("已选 2 / 200 张表"));
    await waitFor(() => ui.text().includes("已选 3 / 3 个字段"));
    const fieldExpand = [...ui.host.querySelectorAll(".semantic-field-section button")].find((node) =>
      node.textContent.includes("展开全部"),
    );
    fieldExpand.click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip").length === 3);

    const selects = [...ui.host.querySelectorAll(".semantic-field-select")];
    assert.equal(selects.length, 2);
    const [typeSelect, ruleSelect] = selects;
    const typeLabels = [...typeSelect.options].map((node) => node.textContent.trim());
    assert.ok(typeLabels.some((label) => label.startsWith("int")));
    assert.ok(typeLabels.some((label) => label.startsWith("varchar")));
    assert.ok(!typeLabels.some((label) => label.includes("varchar(32)")));

    ruleSelect.value = "enum";
    ruleSelect.dispatchEvent(new ui.window.Event("change", { bubbles: true }));
    await waitFor(() => ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip").length === 1);
    assert.ok(ui.host.querySelector(".semantic-field-groups .semantic-table-chip").textContent.includes("status"));
    await ui.clickLabel("清空字段");
    await waitFor(() => ui.text().includes("已选 0 / 3 个字段"));
    await ui.clickLabel("选中筛选结果（1）");
    await waitFor(() => ui.text().includes("已选 1 / 3 个字段"));
    await ui.clickLabel("开始语义检查");
    await waitFor(() => auditInputs.length === 1);
    assert.deepEqual(auditInputs[0].fields, [{ table: "ods_orders", column: "status" }]);

    ruleSelect.value = "all";
    ruleSelect.dispatchEvent(new ui.window.Event("change", { bubbles: true }));
    typeSelect.value = "varchar";
    typeSelect.dispatchEvent(new ui.window.Event("change", { bubbles: true }));
    await waitFor(() => ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip").length === 2);
    const visibleText = [...ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip")]
      .map((node) => node.textContent)
      .join(" ");
    assert.ok(visibleText.includes("name"));
    assert.ok(visibleText.includes("mobile"));
    assert.ok(!visibleText.includes("status"));
  } finally {
    await ui.cleanup();
  }
});

test("semantic check reports sampling progress and can be stopped", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  let canceled = false;
  const audit = {
    report: {
      project_root: "E:/work/demo",
      generated_at: "2026-12-15T10:00:00Z",
      sample_rows: 200,
      max_tables: 30,
      queries: 0,
      sampled_tables: 0,
      checked_fields: 0,
      mismatch_fields: 0,
      partial_fields: 0,
      ok_fields: 0,
      info_fields: 0,
      unknown_fields: 0,
      rows: [],
    },
    markdown: "# 清单",
    ai_prompt: "prompt",
    directory: "E:/work/demo/semantic-check",
    markdown_path: "E:/work/demo/semantic-check/semantic-checklist.md",
    csv_path: "E:/work/demo/semantic-check/semantic-checklist.csv",
  };
  const invoke = async (command, args) => {
    if (command === "catalog_overview") {
      return {
        ...catalog,
        tables: [
          { name: "ods_orders", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
        ],
      };
    }
    if (command === "semantic_audit") {
      await new Promise((resolve) => setTimeout(resolve, 250));
      if (canceled) throw new Error("semantic check canceled");
      return audit;
    }
    if (command === "semantic_audit_progress") {
      return { phase: "sample", current: 1, total: 2, percent: 50, detail: "ods_orders" };
    }
    if (command === "semantic_audit_cancel") {
      canceled = true;
      return true;
    }
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("共 1 张表"));
    await ui.clickLabel("开始语义检查");
    await waitFor(() => ui.host.querySelector(".semantic-audit-progress") !== null);
    await ui.clickLabel("停止语义检查");
    await waitFor(() => ui.text().includes("已停止语义检查"));
    assert.equal(ui.host.querySelector(".semantic-audit-progress"), null);
  } finally {
    await ui.cleanup();
  }
});

test("semantic check remembers the selected scope when reopened", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const catalogWithTables = {
    ...catalog,
    tables: [
      { name: "ods_orders", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 2, confirmed_count: 0, missing_count: 0, issue_count: 0 },
    ],
  };
  const fieldPreviews = [
    { table: "ods_orders", column: "name", data_type: "varchar", comment: "店铺名称", source: "schema", rules: [] },
    { table: "ods_orders", column: "status", data_type: "int", comment: "0:待支付 1:已支付", source: "schema", rules: ["enum"] },
  ];
  const invoke = async (command, args) => {
    if (command === "catalog_overview") return catalogWithTables;
    if (command === "semantic_fields") return fieldPreviews;
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("共 1 张表"));
    await ui.clickLabel("选择表 / 前缀");
    await waitFor(() => ui.text().includes("已选 0 / 200 张表"));
    ui.host.querySelector(".semantic-prefix-groups .semantic-prefix-select").click();
    await waitFor(() => ui.text().includes("已选 2 / 2 个字段"));
    const fieldExpand = [...ui.host.querySelectorAll(".semantic-field-section button")].find((node) =>
      node.textContent.includes("展开全部"),
    );
    fieldExpand.click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip").length === 2);
    const statusChip = [...ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip")].find(
      (node) => node.textContent.includes("status"),
    );
    statusChip.click();
    await waitFor(() => ui.text().includes("已选 1 / 2 个字段"));

    await ui.clickLabel("数据资产总览");
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("已选 1 / 2 个字段"));
    assert.ok(ui.text().includes("选择表 / 前缀"));
    const fieldExpandAgain = [...ui.host.querySelectorAll(".semantic-field-section button")].find((node) =>
      node.textContent.includes("展开全部"),
    );
    if (fieldExpandAgain) fieldExpandAgain.click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip").length === 2);
    const restored = [...ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip")].find(
      (node) => node.textContent.includes("status"),
    );
    assert.equal(restored.getAttribute("aria-pressed"), "false");
  } finally {
    await ui.cleanup();
  }
});


test("semantic findings restore from project state and resolve into handled", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const resolvedInputs = [];
  const row = (column, resolved) => ({
    table: "orders",
    column,
    data_type: "int",
    comment: "0:待支付 1:已支付",
    source: "schema",
    declared: [{ value: "0", label: "待支付" }, { value: "1", label: "已支付" }],
    observed: [{ value: "2", count: 3 }],
    null_samples: 0,
    unexpected: ["2"],
    missing: ["1"],
    status: "mismatch",
    note: null,
    rules: ["enum"],
    rule_issues: [],
    stats: { sampled: 10, non_null: 10, nulls: 0, empty: 0, distinct: 2, duplicates: 0, min_value: null, max_value: null, min_length: 1, max_length: 1 },
    issue_key: `orders.${column}`,
    signature: `sig-${column}`,
    resolved,
  });
  const makeView = (status) => ({
    report: {
      project_root: "E:/work/demo",
      generated_at: "2026-12-16T00:00:00Z",
      sample_rows: 200,
      max_tables: 30,
      queries: 1,
      sampled_tables: 1,
      checked_fields: 2,
      skipped_fields: 0,
      mismatch_fields: 2,
      resolved_fields: status === null ? 0 : 1,
      ok_fields: 0,
      info_fields: 0,
      unknown_fields: 0,
      rows: [row("status", status), row("channel", null)],
    },
    changes: { new_keys: [], gone_keys: ["orders.legacy"] },
  });
  let view = makeView(null);
  const invoke = async (command, args) => {
    if (command === "semantic_report") return view;
    if (command === "semantic_resolve") {
      resolvedInputs.push(args.input);
      view = makeView(args.input.action);
      return view;
    }
    if (command === "semantic_reopen") {
      view = makeView(null);
      return view;
    }
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.host.querySelectorAll(".semantic-row").length === 2);
    assert.ok(ui.text().includes("较上次：新增 0 个取值超出注释、已消除 1 个"));
    const first = ui.host.querySelectorAll(".semantic-row")[0];
    assert.ok(first.textContent.includes("orders.status"));
    const confirmButton = [...first.querySelectorAll(".semantic-row-primary-bar button")].find((node) =>
      node.textContent.includes("人工复核"),
    );
    assert.ok(confirmButton);
    confirmButton.click();
    await waitFor(() => resolvedInputs.length === 1);
    assert.equal(resolvedInputs[0].action, "confirmed");
    await waitFor(() => ui.host.querySelectorAll(".semantic-row.is-resolved").length === 1);
    const reopenButton = [...ui.host.querySelectorAll(".semantic-row.is-resolved .semantic-row-primary-bar button")].find((node) =>
      node.textContent.includes("恢复为待复核"),
    );
    assert.ok(reopenButton);
    reopenButton.click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-row.is-resolved").length === 0);
  } finally {
    await ui.cleanup();
  }
});


test("semantic table search accepts comma separated tables and selects matches", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const catalogWithTables = {
    ...catalog,
    tables: [
      { name: "ods_orders", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "ods_users", schema: "main", kind: "table", comment: null, prefix: "ods_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "dwd_pay", schema: "main", kind: "table", comment: null, prefix: "dwd_", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "events", schema: "main", kind: "table", comment: null, prefix: "", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
    ],
  };
  const invoke = async (command, args) => {
    if (command === "catalog_overview") return catalogWithTables;
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("共 4 张表"));
    await ui.clickLabel("选择表 / 前缀");
    await waitFor(() => ui.text().includes("已选 0 / 200 张表"));
    const input = ui.host.querySelector(".semantic-table-search");
    assert.ok(input);
    input.value = "ods_orders, dwd_pay";
    input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await waitFor(() => ui.host.querySelectorAll(".semantic-table-chip").length === 2);
    await ui.clickLabel("选中匹配（2）");
    await waitFor(() => ui.text().includes("已选 2 / 200 张表"));
    input.value = "ods_users，events";
    input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await waitFor(() => ui.host.querySelectorAll(".semantic-table-chip").length === 2);
    input.dispatchEvent(new ui.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await waitFor(() => ui.text().includes("已选 2 / 200 张表"));
  } finally {
    await ui.cleanup();
  }
});

test("semantic table search prefers exact table names over prefix lookalikes", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const catalogWithTables = {
    ...catalog,
    tables: [
      { name: "orders", schema: "main", kind: "table", comment: null, prefix: "", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "orders_archive", schema: "main", kind: "table", comment: null, prefix: "", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
      { name: "order_items", schema: "main", kind: "table", comment: null, prefix: "", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
    ],
  };
  const invoke = async (command, args) => {
    if (command === "catalog_overview") return catalogWithTables;
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("共 3 张表"));
    await ui.clickLabel("选择表 / 前缀");
    await waitFor(() => ui.text().includes("已选 0 / 200 张表"));
    const input = ui.host.querySelector(".semantic-table-search");
    input.value = "orders";
    input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await waitFor(() => ui.host.querySelectorAll(".semantic-table-chip").length === 1);
    await ui.clickLabel("选中匹配（1）");
    await waitFor(() => ui.text().includes("已选 1 / 200 张表"));
    assert.ok(ui.host.querySelector(".semantic-table-chip").textContent.includes("orders"));
    assert.ok(!ui.text().includes("orders_archive"));

    input.value = "order";
    input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await waitFor(() => ui.host.querySelectorAll(".semantic-table-chip").length === 3);
    input.dispatchEvent(new ui.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await waitFor(() => ui.text().includes("已选 3 / 200 张表"));

    input.value = "order_items";
    input.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    await waitFor(() => ui.host.querySelectorAll(".semantic-table-chip").length === 1);
    input.dispatchEvent(new ui.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await waitFor(() => ui.text().includes("已选 1 / 200 张表"));
  } finally {
    await ui.cleanup();
  }
});

test("semantic check lets users pick full-table mode and performance settings", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const catalogWithTables = {
    ...catalog,
    tables: [
      { name: "orders", schema: "main", kind: "table", comment: null, prefix: "", column_count: 1, confirmed_count: 0, missing_count: 0, issue_count: 0 },
    ],
  };
  const auditInputs = [];
  const audit = {
    report: {
      project_root: "E:/work/demo",
      generated_at: "2026-12-17T10:00:00Z",
      sample_rows: 0,
      full_table: true,
      concurrency: 2,
      timeout_seconds: 60,
      batch_columns: 40,
      pause_ms: 100,
      max_tables: 30,
      queries: 2,
      sampled_tables: 1,
      checked_fields: 1,
      skipped_fields: 0,
      mismatch_fields: 0,
      partial_fields: 0,
      ok_fields: 0,
      info_fields: 0,
      unknown_fields: 0,
      rows: [],
    },
    markdown: "# 清单",
    ai_prompt: "prompt",
    directory: "E:/work/demo/semantic-check",
    markdown_path: "E:/work/demo/semantic-check/semantic-checklist.md",
    csv_path: "E:/work/demo/semantic-check/semantic-checklist.csv",
  };
  const invoke = async (command, args) => {
    if (command === "catalog_overview") return catalogWithTables;
    if (command === "semantic_audit") {
      auditInputs.push(args.input);
      return audit;
    }
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("设置检查范围后开始语义检查"));
    await ui.clickLabel("全表去重");
    await ui.clickLabel("2 · 均衡");
    await ui.clickLabel("60 秒");
    await ui.clickLabel("40 个/查询");
    await ui.clickLabel("100 毫秒");
    await ui.clickLabel("开始语义检查");
    await waitFor(() => auditInputs.length === 1);
    assert.equal(auditInputs[0].sample_rows, 0);
    assert.equal(auditInputs[0].concurrency, 2);
    assert.equal(auditInputs[0].timeout_seconds, 60);
    assert.equal(auditInputs[0].batch_columns, 40);
    assert.equal(auditInputs[0].pause_ms, 100);
    await waitFor(() => ui.text().includes("全表去重统计"));
    assert.ok(ui.text().includes("并发 2 · 超时 60 秒 · 每批 40 字段 · 间隔 100 毫秒"));
    await ui.clickLabel("数据资产总览");
    await ui.clickLabel("语义检查");
    await waitFor(() =>
      [...ui.host.querySelectorAll(".semantic-rows-tabs .seg-tab.active")].some(
        (node) => node.textContent.trim() === "全表去重",
      ),
    );
    assert.ok(
      [...ui.host.querySelectorAll(".semantic-tuning .seg-tab.active")].some((node) =>
        node.textContent.includes("2 · 均衡"),
      ),
    );
  } finally {
    await ui.cleanup();
  }
});

test("semantic field picker skips primary key and uuid fields by default", { timeout: 20000 }, async () => {
  const base = makeInvoke();
  const catalogWithTables = {
    ...catalog,
    tables: [
      { name: "orders", schema: "main", kind: "table", comment: null, prefix: "", column_count: 3, confirmed_count: 0, missing_count: 0, issue_count: 0 },
    ],
  };
  const fieldPreviews = [
    { table: "orders", column: "id", data_type: "bigint", comment: "主键", source: "schema", rules: [], primary_key: true, skip_reason: "primary_key" },
    { table: "orders", column: "order_uuid", data_type: "varchar", comment: "订单UUID", source: "schema", rules: [], primary_key: false, skip_reason: "uuid" },
    { table: "orders", column: "status", data_type: "int", comment: "0:待支付 1:已支付", source: "schema", rules: ["enum"], primary_key: false, skip_reason: null },
  ];
  const auditInputs = [];
  const audit = {
    report: {
      project_root: "E:/work/demo",
      generated_at: "2026-12-17T10:00:00Z",
      sample_rows: 200,
      full_table: false,
      max_tables: 30,
      queries: 1,
      sampled_tables: 1,
      checked_fields: 1,
      skipped_fields: 0,
      auto_skipped_fields: 2,
      mismatch_fields: 0,
      partial_fields: 0,
      ok_fields: 0,
      info_fields: 0,
      unknown_fields: 0,
      rows: [],
    },
    markdown: "# 清单",
    ai_prompt: "prompt",
    directory: "E:/work/demo/semantic-check",
    markdown_path: "E:/work/demo/semantic-check/semantic-checklist.md",
    csv_path: "E:/work/demo/semantic-check/semantic-checklist.csv",
  };
  const invoke = async (command, args) => {
    if (command === "catalog_overview") return catalogWithTables;
    if (command === "semantic_fields") return fieldPreviews;
    if (command === "semantic_audit") {
      auditInputs.push(args.input);
      return audit;
    }
    return base(command, args);
  };
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("语义检查");
    await waitFor(() => ui.text().includes("共 1 张表"));
    await ui.clickLabel("选择表 / 前缀");
    await waitFor(() => ui.text().includes("已选 0 / 200 张表"));
    ui.host.querySelector(".semantic-prefix-groups .semantic-prefix-select").click();
    await waitFor(() => ui.text().includes("已选 1 / 3 个字段"));
    assert.ok(ui.text().includes("已默认跳过 2 个标识 / 时间字段"));
    await ui.clickLabel("开始语义检查");
    await waitFor(() => auditInputs.length === 1);
    assert.deepEqual(auditInputs[0].fields, [{ table: "orders", column: "status" }]);
    await waitFor(() => ui.text().includes("已默认跳过 2 个主键 / UUID / 时间类型字段"));

    const expand = [...ui.host.querySelectorAll(".semantic-field-section button")].find((node) =>
      node.textContent.includes("展开全部"),
    );
    expand.click();
    await waitFor(() => ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip").length === 3);
    const chips = [...ui.host.querySelectorAll(".semantic-field-groups .semantic-table-chip")];
    const idChip = chips.find((node) => node.querySelector(".mono")?.textContent === "id");
    const uuidChip = chips.find((node) => node.querySelector(".mono")?.textContent === "order_uuid");
    const statusChip = chips.find((node) => node.querySelector(".mono")?.textContent === "status");
    assert.ok(idChip.textContent.includes("主键"));
    assert.ok(uuidChip.textContent.includes("UUID"));
    assert.equal(idChip.getAttribute("aria-pressed"), "false");
    assert.equal(uuidChip.getAttribute("aria-pressed"), "false");
    assert.equal(statusChip.getAttribute("aria-pressed"), "true");

    idChip.click();
    await waitFor(() => ui.text().includes("已选 2 / 3 个字段"));
    assert.equal(idChip.getAttribute("aria-pressed"), "true");
    await ui.clickLabel("重新检查");
    await waitFor(() => auditInputs.length === 2);
    assert.deepEqual(auditInputs[1].fields, [
      { table: "orders", column: "id" },
      { table: "orders", column: "status" },
    ]);
  } finally {
    await ui.cleanup();
  }
});

test("issue detail samples missing-comment members and shows evidence", { timeout: 20000 }, async () => {
  const mapping = (table) => ({
    field: { table, column: "legacy_flag" },
    concept_id: null,
    status: "Inferred",
    confidence: null,
    evidence: [],
    draft: { state: "none", rule: "none", comment: "", prefill: false, needs_translation: false },
  });
  const registry = {
    schema_version: "1",
    concepts: [],
    field_mappings: [mapping("legacy_a"), mapping("legacy_b")],
    metrics: [],
    issues: [],
    sources: [],
    coverage: { covered_tables: [], uncovered: [], failures: [] },
  };
  const base = makeInvoke({ registry });
  const noneSummary = {
    ...summary,
    total_fields: 2,
    group_facets: {
      all_groups: 1,
      all_fields: 2,
      conflict_groups: 0,
      conflict_fields: 0,
      prefill_groups: 0,
      prefill_fields: 0,
      suggest_groups: 0,
      suggest_fields: 0,
      none_groups: 1,
      none_fields: 2,
      confirmed_groups: 0,
      confirmed_fields: 0,
    },
  };
  const row = (table, value, count) => ({
    table,
    column: "legacy_flag",
    data_type: "varchar",
    comment: "",
    source: "missing",
    declared: [],
    observed: [{ value, count }],
    null_samples: 0,
    unexpected: [],
    missing: [],
    status: "info",
    note: null,
    rules: [],
    rule_issues: [],
    stats: {
      sampled: 20,
      non_null: 20,
      nulls: 0,
      empty: 0,
      distinct: 2,
      duplicates: 0,
      min_value: null,
      max_value: null,
      min_length: 2,
      max_length: 4,
    },
    issue_key: `${table}.legacy_flag`,
    signature: "",
  });
  const sampleInputs = [];
  const invoke = async (command, args) => {
    if (command === "registry_summary") return noneSummary;
    if (command === "semantic_sample_fields") {
      sampleInputs.push(args.input);
      return [row("legacy_a", "VIP", 12), row("legacy_b", "NEW", 8)];
    }
    return base(command, args);
  };
  invoke.calls = base.calls;
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("问题清单");
    await waitFor(() => ui.host.querySelectorAll(".query-toolbar .seg-tab").length >= 5);
    const noneTab = [...ui.host.querySelectorAll(".query-toolbar .seg-tab")].find((node) =>
      (node.textContent || "").includes("无依据"),
    );
    assert.ok(noneTab);
    noneTab.click();
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 1);
    ui.host.querySelector(".triage-item").click();
    await waitFor(() => ui.host.querySelectorAll(".issue-evidence-table tbody tr").length === 2);
    await waitFor(() => ui.host.querySelector(".issue-evidence-load") !== null);
    await new Promise((resolve) => setTimeout(resolve, 50));
    assert.equal(sampleInputs.length, 0);
    assert.ok(ui.host.querySelector(".issue-evidence-load").textContent.includes("开始采样"));
    ui.host.querySelector(".issue-evidence-load").click();
    await waitFor(() => ui.text().includes("VIP (12)"));
    assert.equal(sampleInputs.length, 1);
    assert.deepEqual(sampleInputs[sampleInputs.length - 1].fields, [
      { table: "legacy_a", column: "legacy_flag" },
      { table: "legacy_b", column: "legacy_flag" },
    ]);
    const rows = [...ui.host.querySelectorAll(".issue-evidence-table tbody tr")].map(
      (node) => node.textContent || "",
    );
    assert.ok(rows.some((text) => text.includes("legacy_a.legacy_flag") && text.includes("VIP (12)")));
    assert.ok(rows.some((text) => text.includes("legacy_b.legacy_flag") && text.includes("NEW (8)")));
    assert.equal(ui.host.querySelectorAll(".meaning-option:not(.meaning-custom)").length, 0);
    const custom = ui.host.querySelector(".meaning-custom");
    assert.ok(custom);
    const input = custom.querySelector("input.input");
    assert.equal(input.disabled, false);
  } finally {
    await ui.cleanup();
  }
});

test("issue confirm chord ignores guarded keys and stops after the page unmounts", { timeout: 20000 }, async () => {
  const registry = makeRegistry();
  registry.field_mappings.push(
    {
      field: { table: "orders", column: "code" },
      concept_id: null,
      status: "Inferred",
      confidence: null,
      evidence: [],
      draft: { state: "prefill", rule: "source_comment", comment: "订单号", prefill: true, needs_translation: false },
    },
    {
      field: { table: "order_items", column: "code" },
      concept_id: null,
      status: "Inferred",
      confidence: null,
      evidence: [],
      draft: { state: "prefill", rule: "source_comment", comment: "商品编码", prefill: true, needs_translation: false },
    },
  );
  const base = makeInvoke({ registry });
  const batchable = { ...summary, group_facets: { ...summary.group_facets, prefill_groups: 1, prefill_fields: 4 } };
  const invoke = async (command, args) => (command === "registry_summary" ? batchable : base(command, args));
  invoke.confirmed = base.confirmed;
  const ui = await mountApp(invoke);
  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  try {
    await waitFor(() => ui.text().includes("数据资产总览"));
    await ui.clickLabel("问题清单");
    await waitFor(() => ui.text().includes("按字段名成组裁决"));
    const prefillTab = [...ui.host.querySelectorAll(".query-toolbar .seg-tab")].find((node) =>
      (node.textContent || "").includes("有依据可采纳"),
    );
    assert.ok(prefillTab, "the prefill queue tab must exist");
    prefillTab.click();
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 1);
    const mac = /Mac|iPhone|iPad|iPod/i.test(globalThis.navigator?.platform ?? ui.window.navigator.platform);
    const chord = mac ? { metaKey: true } : { ctrlKey: true };
    const pressEnter = (init, target = ui.window) =>
      target.dispatchEvent(
        new ui.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true, ...init }),
      );
    const radio = () => ui.host.querySelector(".meaning-option:not(.meaning-custom) .meaning-radio");
    const pickFirstPreset = async () => {
      await waitFor(radio);
      radio().click();
      await waitFor(() => ui.host.querySelector(".meaning-confirm-bar .btn")?.disabled === false);
    };

    await ui.clickLabel("下一条待确认");
    await waitFor(() => ui.host.querySelector(".triage-item.active") !== null);
    await pickFirstPreset();
    pressEnter({});
    pressEnter({ ...chord, isComposing: true });
    pressEnter(chord, radio());
    const handled = new ui.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true, ...chord });
    handled.preventDefault();
    ui.window.dispatchEvent(handled);
    await ui.clickLabel("采纳已有注释");
    await waitFor(() => ui.host.querySelector(".modal-sheet.batch-sheet") !== null);
    pressEnter(chord);
    await pause(200);
    assert.equal(invoke.confirmed.length, 0, "plain Enter, guarded keys and open dialogs must not confirm");
    await ui.clickLabel("取消");
    await waitFor(() => ui.host.querySelector(".modal-sheet.batch-sheet") === null);

    pressEnter(chord);
    await waitFor(() => invoke.confirmed.length === 1);
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 0);

    const conflictTab = [...ui.host.querySelectorAll(".query-toolbar .seg-tab")].find((node) =>
      (node.textContent || "").includes("冲突"),
    );
    assert.ok(conflictTab, "the conflict queue tab must exist");
    conflictTab.click();
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length === 1);
    await ui.clickLabel("下一条待确认");
    await waitFor(() => ui.host.querySelector(".triage-item.active") !== null);
    await pickFirstPreset();
    await ui.clickLabel("数据资产总览");
    await waitFor(() => ui.host.querySelector(".triage-item") === null);
    const before = structuredClone(invoke.confirmed);
    pressEnter(chord);
    await pause(200);
    assert.deepEqual(invoke.confirmed, before, "keydown after unmount must not confirm");
  } finally {
    await ui.cleanup();
  }
});
