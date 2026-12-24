import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import "./support/ts-loader.mjs";
import { englishLeaks, hasKey } from "../src/v3/i18n.ts";

const summary = {
  status: "ready",
  message: "",
  project_root: "E:/work/demo",
  db_type: "sqlite",
  has_snapshot: true,
  total_fields: 1,
  confirmed: 0,
  pending: 1,
  batchable: 0,
  must_decide: 0,
  low_count: 0,
  decision_count: 0,
  concepts_total: 0,
  mappings_total: 1,
  metrics_total: 0,
  issues_total: 1,
  actionable_total: 1,
  concept_groups: 0,
  hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
  coverage: { covered_tables: [], uncovered: [], failures: [] },
  sources: [],
  group_facets: {
    all_groups: 0,
    all_fields: 1,
    conflict_groups: 0,
    conflict_fields: 0,
    prefill_groups: 0,
    prefill_fields: 0,
    suggest_groups: 0,
    suggest_fields: 0,
    none_groups: 0,
    none_fields: 1,
    confirmed_groups: 0,
    confirmed_fields: 0,
  },
};

const catalog = {
  ready: true,
  message: "",
  db_type: "sqlite",
  tables: [
    { name: "dwd_order_detail", schema: "main", kind: "table", comment: "订单明细", prefix: "dwd_", column_count: 4, confirmed_count: 2, missing_count: 2, issue_count: 1 },
  ],
  counts: { tables: 1, views: 0, fields: 4, confirmed_fields: 2, covered_fields: 2, coverage_pct: 50, issues: 1, drafts_pending: 0 },
};

const POLICY_MARKDOWN = "# Policy Check\n\n- [error] dwd_order_detail.order_amt missing comment\n- [warning] dwd_order_detail table naming\n";
const WEEKLY_PREVIEW = "# 治理健康周报\n\n- 表总数：12\n- 注释覆盖率：82.5%\n- 待处理问题：4\n";

function makeInvoke() {
  const calls = [];
  const payloads = [];
  const invoke = async (command, args) => {
    calls.push(command);
    payloads.push(args);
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
          updated_at: "2026-12-24T00:00:00Z",
        },
      ];
    }
    if (command === "catalog_overview") return catalog;
    if (command === "registry_summary") return summary;
    if (command === "registry_page") return { total: 1, matched: 1, offset: 0, limit: 60, rows: [] };
    if (command === "app_version") return { version: "0.1.8", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "field_standards_audit") {
      return {
        total_tables: 1,
        total_columns: 4,
        finding_count: 0,
        score_pct: 100,
        by_rule: {},
        findings: [],
      };
    }
    if (command === "policy_check_rules") {
      return {
        found: true,
        rules_dir: ".dbcanon/rules",
        evaluated_rules: 3,
        error_count: 1,
        warning_count: 1,
        info_count: 0,
        passed: false,
        violations: [
          {
            rule_id: "dw.require_comment",
            rule_name: "核心列必须有注释",
            severity: "error",
            table: "dwd_order_detail",
            column: "order_amt",
            message: "字段缺少业务注释",
            suggestion: "补充金额口径与单位说明",
          },
          {
            rule_id: "dw.table_prefix",
            rule_name: "数仓分层前缀规范",
            severity: "warning",
            table: "dwd_order_detail",
            column: null,
            message: "建议核对主题域命名",
            suggestion: null,
          },
        ],
        markdown: POLICY_MARKDOWN,
      };
    }
    if (command === "export_status") return { directory: "E:/work/demo/report", files: [] };
    if (command === "export_prefix_groups") return [];
    if (command === "export_weekly_report") {
      return {
        output_path: "E:/work/demo/report/weekly-report.html",
        format: args?.input?.format ?? "html",
        coverage_pct: 82.5,
        total_tables: 12,
        open_issues: 4,
        preview_markdown: WEEKLY_PREVIEW,
      };
    }
    if (command === "open_path") return null;
    return null;
  };
  invoke.calls = calls;
  invoke.payloads = payloads;
  invoke.count = (command) => calls.filter((item) => item === command).length;
  invoke.last = (command) => {
    const index = calls.lastIndexOf(command);
    return index < 0 ? null : payloads[index];
  };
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

function buttonByText(ui, text) {
  return [...ui.host.querySelectorAll("button")].find((item) => item.textContent.trim() === text);
}

test("field standards panel renders policy-as-code violations and copies markdown", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  const copied = [];
  const prevExec = ui.window.document.execCommand;
  const prevClipboard = Object.getOwnPropertyDescriptor(ui.window.navigator, "clipboard");
  ui.window.document.execCommand = () => false;
  Object.defineProperty(ui.window.navigator, "clipboard", {
    configurable: true,
    value: {
      writeText: async (text) => {
        copied.push(text);
      },
    },
  });
  try {
    await waitFor(() => ui.host.querySelectorAll(".rail-nav .nav-item").length >= 4);
    buttonByText(ui, "问题清单").click();
    await waitFor(() => [...ui.host.querySelectorAll("button")].some((b) => b.textContent.includes("字段规范")));
    [...ui.host.querySelectorAll("button")].find((b) => b.textContent.includes("字段规范")).click();
    await waitFor(() => invoke.count("policy_check_rules") === 1);
    await waitFor(() => ui.text().includes("自定义规则包（Policy-as-Code）"));
    assert.ok(ui.text().includes("3 条规则"));
    assert.ok(ui.text().includes("严重 1"));
    assert.ok(ui.text().includes("告警 1"));
    assert.ok(ui.text().includes("存在违规"));
    assert.ok(ui.text().includes("dwd_order_detail"));
    assert.ok(ui.text().includes("order_amt"));
    assert.ok(ui.text().includes("补充金额口径与单位说明"));
    const copyBtn = [...ui.host.querySelectorAll("button")].find((b) => b.textContent.includes("复制 Markdown"));
    assert.ok(copyBtn, "copy markdown button must exist");
    copyBtn.click();
    await waitFor(() => copied.length === 1);
    assert.equal(copied[0], POLICY_MARKDOWN);
  } finally {
    ui.window.document.execCommand = prevExec;
    if (prevClipboard) {
      Object.defineProperty(ui.window.navigator, "clipboard", prevClipboard);
    } else {
      delete ui.window.navigator.clipboard;
    }
    await ui.cleanup();
  }
});

test("export sheet exports weekly html report and copies markdown summary", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  const copied = [];
  const prevExec = ui.window.document.execCommand;
  const prevClipboard = Object.getOwnPropertyDescriptor(ui.window.navigator, "clipboard");
  ui.window.document.execCommand = () => false;
  Object.defineProperty(ui.window.navigator, "clipboard", {
    configurable: true,
    value: {
      writeText: async (text) => {
        copied.push(text);
      },
    },
  });
  try {
    await waitFor(() => ui.host.querySelectorAll(".header-actions button").length > 0);
    buttonByText(ui, "导出").click();
    await waitFor(() => invoke.count("export_status") === 1);
    await waitFor(() => ui.text().includes("治理健康周报"));
    const htmlBtn = buttonByText(ui, "导出 HTML 周报");
    assert.ok(htmlBtn, "export html weekly button must exist");
    htmlBtn.click();
    await waitFor(() => invoke.count("export_weekly_report") === 1);
    assert.deepEqual(invoke.last("export_weekly_report"), {
      input: {
        project_root: "E:/work/demo",
        format: "html",
        lang: "zh",
        out_path: null,
      },
    });
    await waitFor(() => ui.text().includes("weekly-report.html"));
    assert.ok(ui.text().includes("82.5%"));
    const copyBtn = [...ui.host.querySelectorAll("button")].find((b) => b.textContent.includes("复制摘要"));
    assert.ok(copyBtn, "copy summary button must exist");
    copyBtn.click();
    await waitFor(() => copied.length === 1);
    assert.equal(copied[0], WEEKLY_PREVIEW);
  } finally {
    ui.window.document.execCommand = prevExec;
    if (prevClipboard) {
      Object.defineProperty(ui.window.navigator, "clipboard", prevClipboard);
    } else {
      delete ui.window.navigator.clipboard;
    }
    await ui.cleanup();
  }
});

test("v018 policy and weekly report i18n keys stay paired without english leaks", () => {
  const keys = [
    "pcTitle",
    "pcHint",
    "pcEmptyTitle",
    "pcEmptyHint",
    "pcRulesCount",
    "pcPassed",
    "pcFailed",
    "pcErrCount",
    "pcWarnCount",
    "pcInfoCount",
    "pcCopyMarkdown",
    "pcRefresh",
    "pcLoading",
    "pcNoViolations",
    "pcColSeverity",
    "pcColRule",
    "pcColTarget",
    "pcColMessage",
    "pcSev_error",
    "pcSev_warning",
    "pcSev_info",
    "exportWeeklyTitle",
    "exportWeeklyHint",
    "exportWeeklyHtml",
    "exportWeeklyMarkdown",
    "exportWeeklyDone",
    "exportWeeklySummary",
    "exportWeeklyCopyPreview",
    "exportWeeklyOpenFile",
  ];
  for (const key of keys) assert.ok(hasKey(key), `missing i18n key: ${key}`);
  assert.deepEqual(englishLeaks(), []);
});
