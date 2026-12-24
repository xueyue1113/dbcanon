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

const FED_MARKDOWN = "# Multi-Env Diff (Dev -> Prod)\n\n- Added: dws_order_day\n- Removed: tmp_legacy\n- Modified: dwd_order_detail.order_amt\n";

function makeInvoke() {
  const calls = [];
  const payloads = [];
  let splitCount = 2;
  let policyFound = false;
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
    if (command === "app_version") return { version: "0.1.15", identifier: "app.dbcanon.desktop", target: "windows" };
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
        found: policyFound,
        rules_dir: ".dbcanon/rules",
        evaluated_rules: policyFound ? 2 : 0,
        error_count: 0,
        warning_count: 0,
        info_count: 0,
        passed: true,
        violations: [],
        markdown: policyFound ? "# Policy Check\n" : "",
      };
    }
    if (command === "policy_init_rules") {
      policyFound = true;
      return {
        preset: args?.input?.preset ?? "dw",
        rules_dir: ".dbcanon/rules",
        created_files: [".dbcanon/rules/dw.yaml"],
        skipped_files: [],
      };
    }
    if (command === "governance_split_status") {
      return {
        has_single_file: true,
        single_file_path: "annotations.yaml",
        single_file_tables: 5,
        split_dir: ".dbcanon/tables",
        split_file_count: splitCount,
        split_tables: splitCount,
        conflicts: ["dwd_order_detail duplicated in annotations.yaml and .dbcanon/tables/dwd_order_detail.yaml"],
      };
    }
    if (command === "governance_split_apply") {
      splitCount = 5;
      return {
        split_dir: ".dbcanon/tables",
        written_files: 5,
        tables_exported: 5,
      };
    }
    if (command === "governance_merge_apply") {
      return {
        output_path: "annotations.yaml",
        merged_tables: 5,
        source_files: 5,
      };
    }
    if (command === "patrol_config_get") {
      return {
        enabled: false,
        interval_hours: 24,
        retain: 30,
        archive_dir: "E:/work/demo/.dbcanon/patrol",
        git_commit: false,
        git_template: "",
        policy: { send_on_new_issues: true, send_on_structural_changes: true, send_on_first_run: false },
      };
    }
    if (command === "patrol_history_list") {
      return {
        archive_dir: "E:/work/demo/.dbcanon/patrol",
        next_run_at: null,
        entries: [],
      };
    }
    if (command === "federation_diff_envs") {
      return {
        from_label: args?.input?.from_label ?? "Dev",
        to_label: args?.input?.to_label ?? "Prod",
        from_project_root: args?.input?.from_project_root ?? "E:/work/demo",
        to_project_root: args?.input?.to_project_root ?? "E:/work/demo-prod",
        added_tables: ["dws_order_day"],
        removed_tables: ["tmp_legacy"],
        modified_tables: [
          {
            table: "dwd_order_detail",
            added_columns: ["currency"],
            removed_columns: [],
            modified_columns: [
              { column: "order_amt", kind: "type", from_type: "INTEGER", to_type: "DECIMAL(18,2)" },
            ],
          },
        ],
        summary: "Added 1 table, removed 1 table, modified 1 table",
        markdown: FED_MARKDOWN,
      };
    }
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

test("field standards panel supports git-native split, merge, and policy preset init", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".rail-nav .nav-item").length >= 4);
    buttonByText(ui, "问题清单").click();
    await waitFor(() => [...ui.host.querySelectorAll("button")].some((b) => b.textContent.includes("字段规范")));
    [...ui.host.querySelectorAll("button")].find((b) => b.textContent.includes("字段规范")).click();
    await waitFor(() => invoke.count("governance_split_status") === 1);
    await waitFor(() => ui.text().includes("Git-Native 按表拆分（零冲突协作）"));
    assert.ok(ui.text().includes("单文件表数 5"));
    assert.ok(ui.text().includes("拆分文件 2"));
    assert.ok(ui.text().includes("检测到 1 项冲突"));
    assert.ok(ui.text().includes("个人敏感信息"));

    const dwBtn = buttonByText(ui, "数仓");
    assert.ok(dwBtn, "dw preset button must exist");
    dwBtn.click();
    await waitFor(() => invoke.count("policy_init_rules") === 1);
    assert.deepEqual(invoke.last("policy_init_rules"), {
      input: {
        project_root: "E:/work/demo",
        preset: "dw",
        overwrite: false,
      },
    });
    await waitFor(() => invoke.count("policy_check_rules") >= 2);

    const splitBtn = buttonByText(ui, "按表拆分");
    assert.ok(splitBtn, "split button must exist");
    splitBtn.click();
    await waitFor(() => invoke.count("governance_split_apply") === 1);
    await waitFor(() => ui.text().includes("拆分文件 5"));

    const mergeBtn = buttonByText(ui, "合并回单文件");
    assert.ok(mergeBtn, "merge button must exist");
    mergeBtn.click();
    await waitFor(() => invoke.count("governance_merge_apply") === 1);
    await waitFor(() => ui.text().includes("已合并 5 个文件"));
  } finally {
    await ui.cleanup();
  }
});

test("patrol page renders multi-environment diff and copies markdown", { timeout: 20000 }, async () => {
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
    const patrolNav = [...ui.host.querySelectorAll(".rail-nav .nav-item")].find((el) => el.textContent.includes("巡查"));
    assert.ok(patrolNav, "patrol nav item must exist");
    patrolNav.click();
    await waitFor(() => [...ui.host.querySelectorAll("button")].some((b) => b.textContent.includes("多环境对比")));
    [...ui.host.querySelectorAll("button")].find((b) => b.textContent.includes("多环境对比")).click();
    await waitFor(() => ui.host.querySelector('input[placeholder*="E:/work/demo-prod"]'));
    const targetInput = ui.host.querySelector('input[placeholder*="E:/work/demo-prod"]');
    targetInput.value = "E:/work/demo-prod";
    targetInput.dispatchEvent(new ui.window.Event("input", { bubbles: true }));
    buttonByText(ui, "开始对比").click();
    await waitFor(() => invoke.count("federation_diff_envs") === 1);
    assert.deepEqual(invoke.last("federation_diff_envs"), {
      input: {
        from_project_root: "E:/work/demo",
        to_project_root: "E:/work/demo-prod",
        from_label: "Dev",
        to_label: "Prod",
      },
    });
    await waitFor(() => ui.text().includes("dws_order_day"));
    assert.ok(ui.text().includes("tmp_legacy"));
    assert.ok(ui.text().includes("dwd_order_detail"));
    assert.ok(ui.text().includes("order_amt"));
    assert.ok(ui.text().includes("DECIMAL(18,2)"));
    const copyBtn = [...ui.host.querySelectorAll("button")].find((b) => b.textContent.includes("复制 Markdown"));
    assert.ok(copyBtn, "copy markdown button must exist");
    copyBtn.click();
    await waitFor(() => copied.length === 1);
    assert.equal(copied[0], FED_MARKDOWN);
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

test("v0115 collab and federation i18n keys stay paired without english leaks", () => {
  const keys = [
    "gsTitle",
    "gsHint",
    "gsSingleCount",
    "gsSplitCount",
    "gsSplitTables",
    "gsSplitBtn",
    "gsMergeBtn",
    "gsRefresh",
    "gsConflictsTitle",
    "gsSplitDone",
    "gsMergeDone",
    "gsNoSingleFile",
    "pcInitTitle",
    "pcInitHint",
    "pcPreset_dw",
    "pcPreset_finance",
    "pcPreset_ecommerce",
    "pcPreset_pii",
    "pcInitDone",
    "fedTitle",
    "fedHint",
    "fedToggle",
    "fedFromLabel",
    "fedToLabel",
    "fedTargetRootLabel",
    "fedTargetRootPlaceholder",
    "fedCompareBtn",
    "fedComparing",
    "fedCopyMd",
    "fedMdCopied",
    "fedAddedTables",
    "fedRemovedTables",
    "fedModifiedTables",
    "fedNoDrift",
    "fedNeedTarget",
  ];
  for (const key of keys) assert.ok(hasKey(key), `missing i18n key: ${key}`);
  assert.deepEqual(englishLeaks(), []);
});
