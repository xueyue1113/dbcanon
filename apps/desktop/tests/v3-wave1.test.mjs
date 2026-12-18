import assert from "node:assert/strict";
import test from "node:test";
import { mountApp } from "./support/browser.mjs";
import { makeRegistryPageMock } from "./support/registry-mock.mjs";
import "./support/ts-loader.mjs";

const summary = {
  status: "ready",
  message: "",
  project_root: "E:/work/demo",
  db_type: "sqlite",
  has_snapshot: true,
  total_fields: 2,
  confirmed: 0,
  pending: 2,
  batchable: 0,
  must_decide: 0,
  low_count: 0,
  decision_count: 0,
  concepts_total: 0,
  mappings_total: 2,
  metrics_total: 0,
  issues_total: 0,
  actionable_total: 0,
  concept_groups: 0,
  hidden: { ambiguous_name: 0, parse_uncovered: 0, resolved: 0 },
  coverage: { covered_tables: [], uncovered: [], failures: [] },
  sources: [],
  group_facets: {
    all_groups: 0,
    all_fields: 2,
    conflict_groups: 0,
    conflict_fields: 0,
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

const catalog = {
  ready: true,
  message: "",
  db_type: "sqlite",
  tables: [
    {
      name: "orders",
      schema: "main",
      kind: "table",
      comment: "订单",
      prefix: "",
      column_count: 2,
      confirmed_count: 0,
      missing_count: 1,
      issue_count: 0,
    },
  ],
  counts: { tables: 1, views: 0, fields: 2, confirmed_fields: 0, covered_fields: 1, coverage_pct: 50, issues: 0, drafts_pending: 0 },
};

const columns = [
  {
    table: "orders",
    schema: "main",
    table_kind: "table",
    name: "id",
    data_type: "bigint",
    nullable: false,
    primary_key: true,
    unique: true,
    source_comment: "订单主键",
    comment_source: "database",
    concept_id: "concept-order-id",
    concept_name: "订单主键",
    status: "confirmed",
    draft_state: "none",
    draft_comment: null,
    confirmed_note: null,
    meaning: "订单主键",
    missing: false,
  },
  {
    table: "orders",
    schema: "main",
    table_kind: "table",
    name: "member_code",
    data_type: "varchar",
    nullable: true,
    primary_key: false,
    unique: false,
    source_comment: null,
    comment_source: null,
    concept_id: null,
    concept_name: null,
    status: "pending",
    draft_state: "none",
    draft_comment: null,
    confirmed_note: null,
    meaning: "",
    missing: true,
  },
];

const tableDetail = {
  table: catalog.tables[0],
  columns,
  related: [],
  downstream_views: [],
  downstream_sql: [],
  issues: [],
};

const driverCatalog = [
  {
    key: "sqlite",
    label: "SQLite",
    default_port: null,
    form_kind: "file",
    runtime_mode: "file",
    support_level: "understand",
    local_file: true,
    required_fields: [],
    fields: [],
    capabilities: [],
    enabled: true,
    note: null,
  },
  {
    key: "mysql",
    label: "MySQL",
    default_port: 3306,
    form_kind: "standard",
    runtime_mode: "native",
    support_level: "understand",
    local_file: false,
    required_fields: [],
    fields: [],
    capabilities: [],
    enabled: true,
    note: null,
  },
];

function makeInvoke(options = {}) {
  const calls = [];
  const args = [];
  const relationCalls = [];
  const registry = options.registry ?? {
    schema_version: "1",
    concepts: [],
    field_mappings: [],
    metrics: [],
    issues: [],
    sources: [],
    coverage: { covered_tables: [], uncovered: [], failures: [] },
  };
  const invoke = async (command, payload) => {
    calls.push(command);
    args.push(payload);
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
          updated_at: "2026-12-11T02:00:00Z",
        },
      ];
    }
    if (command === "connection_catalog") return driverCatalog;
    if (command === "connection_save") return { connection: { id: "conn-saved", name: "draft" } };
    if (command === "connection_test") return { ok: false, status: "failed", message: "wrong path", info: null };
    if (command === "connection_test_draft") {
      return {
        ok: true,
        status: "ok",
        message: "sqlite ok",
        info: { product: "SQLite", version: "3.45.0", database: "draft.db" },
      };
    }
    if (command === "catalog_overview") return catalog;
    if (command === "catalog_fields") return { total: 2, matched: 2, offset: 0, limit: 60, rows: columns };
    if (command === "table_detail") return options.tableDetail ?? tableDetail;
    if (command === "relation_mark") {
      relationCalls.push(payload.input);
      return options.relationDetail ?? options.tableDetail ?? tableDetail;
    }
    if (command === "registry_summary") return summary;
    if (command === "registry_page") return makeRegistryPageMock(registry)(command, payload);
    if (command === "app_version") return { version: "0.0.4", identifier: "app.dbcanon.desktop", target: "windows" };
    if (command === "update_check") return { current: "0.0.4", latest: null, notes: null, published: null, available: false };
    if (command === "export_inventory") return { ready: false, message: "none", files: [] };
    if (command === "annotation_save") {
      return { note: payload.input.note, counts: { ...catalog.counts, covered_fields: 2, coverage_pct: 100 } };
    }
    return null;
  };
  invoke.calls = calls;
  invoke.args = args;
  invoke.relationCalls = relationCalls;
  invoke.count = (command) => calls.filter((item) => item === command).length;
  invoke.last = (command) => [...args].reverse().find((item, index) => calls[calls.length - 1 - index] === command);
  return invoke;
}

function setInput(window, element, value) {
  element.value = value;
  element.dispatchEvent(new window.Event("input", { bubbles: true }));
}

async function waitFor(check, timeoutMs = 4000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  throw new Error("condition not met in time");
}

test("settings update check runs the ipc once instead of recursing", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".footer-action") !== null);
    ui.host.querySelector(".footer-action").click();
    await waitFor(() => ui.text().includes("更新管理"));
    const section = [...ui.host.querySelectorAll(".settings-nav-btn")].find((item) =>
      item.textContent.trim() === "更新管理",
    );
    section.click();
    await waitFor(() => ui.text().includes("检查更新"));
    const button = [...ui.host.querySelectorAll("button")].find((item) => item.textContent.trim() === "检查更新");
    button.click();
    await waitFor(() => invoke.count("update_check") === 2);
    await new Promise((resolve) => setTimeout(resolve, 200));
    assert.equal(invoke.count("update_check"), 2);
    await waitFor(() => ui.text().includes("已是最新"));
  } finally {
    await ui.cleanup();
  }
});

test("conn wizard probes the draft without saving or closing the sheet", { timeout: 20000 }, async () => {
  const invoke = makeInvoke();
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelector(".conn-btn") !== null);
    ui.host.querySelector(".conn-btn").click();
    await waitFor(() => ui.host.querySelector(".conn-menu") !== null);
    const newItem = [...ui.host.querySelectorAll(".conn-menu-item")].find((item) =>
      item.textContent.includes("新建连接"),
    );
    newItem.click();
    await waitFor(() => ui.host.querySelector(".conn-wizard-sheet") !== null);
    await waitFor(() => ui.host.querySelectorAll(".cw-driver-card").length > 0);
    const card = [...ui.host.querySelectorAll(".cw-driver-card")].find((item) =>
      item.textContent.includes("SQLite"),
    );
    card.click();
    await new Promise((resolve) => setTimeout(resolve, 40));
    const next = [...ui.host.querySelectorAll("button")].find((item) => item.textContent.trim() === "下一步");
    next.click();
    await waitFor(() => ui.host.querySelectorAll(".cw-row input").length >= 3);

    const inputs = [...ui.host.querySelectorAll(".cw-row input")];
    setInput(ui.window, inputs[0], "本机演示库");
    setInput(ui.window, inputs[1], "E:/work/demo");
    setInput(ui.window, inputs[2], "fixtures/demo.db");
    await new Promise((resolve) => setTimeout(resolve, 40));

    const probeButton = [...ui.host.querySelectorAll("button")].find((item) => item.textContent.trim() === "测试");
    probeButton.click();
    await waitFor(() => ui.host.querySelector(".cw-probe") !== null);

    assert.equal(invoke.count("connection_save"), 0);
    assert.equal(invoke.count("connection_test"), 0);
    assert.equal(invoke.count("connection_test_draft"), 1);
    const probeArgs = invoke.last("connection_test_draft");
    assert.equal(probeArgs.input.driver, "sqlite");
    assert.equal(probeArgs.input.sqlite_path, "fixtures/demo.db");
    assert.equal(probeArgs.input.project_root, "E:/work/demo");
    assert.ok(ui.host.querySelector(".cw-probe.ok") !== null);
    assert.ok(ui.host.querySelector(".conn-wizard-sheet") !== null);
    assert.ok(ui.text().includes("连接成功"));
  } finally {
    await ui.cleanup();
  }
});

test("issue detail writes business notes through the chosen meaning only", { timeout: 20000 }, async () => {
  const registry = {
    schema_version: "1",
    concepts: [],
    field_mappings: [
      {
        field: { table: "orders", column: "member_code" },
        concept_id: null,
        status: "Inferred",
        confidence: null,
        evidence: [],
        draft: {
          state: "prefill",
          rule: "source_comment",
          comment: "会员编码",
          prefill: true,
          needs_translation: false,
        },
      },
    ],
    metrics: [],
    issues: [
      {
        id: "issue_member_code",
        kind: "same_name_different_meaning",
        severity: "medium",
        status: "Pending",
        source: null,
        evidence: [
          {
            kind: "same_name_different_meaning",
            summary: "字段名 member_code 在多张表中含义不一致",
            source: null,
            score: null,
            data_verified: false,
          },
        ],
      },
    ],
    sources: [],
    coverage: { covered_tables: [], uncovered: [], failures: [] },
  };
  const invoke = makeInvoke({ registry });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".rail-nav .nav-item").length >= 4);
    await ui.clickLabel("问题清单");
    await waitFor(() => ui.host.querySelectorAll(".triage-item").length > 0);
    ui.host.querySelector(".triage-item").click();
    await waitFor(() => ui.host.querySelectorAll(".meaning-option").length >= 2);
    assert.equal(ui.host.querySelector(".business-note-input"), null);
    assert.ok(ui.text().includes("写入组内所有字段的业务说明"));
  } finally {
    await ui.cleanup();
  }
});

test("table page shows readable issue callout and jumps to the issue list", { timeout: 20000 }, async () => {
  const summaryText =
    "字段名 ANBWA 在 4 个表里存在 2 种不同含义：「Trans.type」 3 个字段（如 BSEG.ANBWA）；「资产业务类型」 1 个字段（如 ODS_RT_FI_BSEG.ANBWA）。";
  const invoke = makeInvoke({
    tableDetail: {
      ...tableDetail,
      issues: [
        {
          id: "issue_same_name_different_meaning_4",
          kind: "same_name_different_meaning",
          severity: "medium",
          summary: summaryText,
        },
        {
          id: "issue_same_name_different_meaning_5",
          kind: "same_name_different_meaning",
          severity: "medium",
          summary: "字段名 ADRNR 在 7 个表里存在 2 种不同含义。",
        },
      ],
    },
  });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".clickable-row").length > 0);
    const row = [...ui.host.querySelectorAll(".clickable-row")].find((node) =>
      (node.textContent || "").includes("orders"),
    );
    assert.ok(row);
    row.click();
    await waitFor(() => ui.host.querySelector(".issue-callout") !== null);
    const callout = ui.host.querySelector(".issue-callout");
    assert.ok(callout.textContent.includes("同名不同含义"));
    assert.ok(callout.textContent.includes(summaryText));
    assert.ok(callout.textContent.includes("本表另有 1 条问题"));
    assert.ok(!callout.textContent.includes("same_name_different_meaning"));
    const jump = [...callout.querySelectorAll("button")].find((node) =>
      node.textContent.includes("去问题清单处理"),
    );
    assert.ok(jump);
    jump.click();
    await waitFor(() => ui.host.querySelector(".triage-split") !== null);
  } finally {
    await ui.cleanup();
  }
});

test("table page expands issue details and manages local relations", { timeout: 20000 }, async () => {
  const firstIssue = "字段名 ANBWA 在 4 个表里存在 2 种不同含义：「Trans.type」 3 个字段（如 BSEG.ANBWA）。";
  const secondIssue = "orders.order_id 样本出现重复值，请核对口径。";
  const detailWithRelations = {
    ...tableDetail,
    issues: [
      { id: "i1", kind: "same_name_different_meaning", severity: "medium", summary: firstIssue },
      { id: "i2", kind: "semantic_mismatch", severity: "low", summary: secondIssue },
    ],
    related: [
      {
        name: "members",
        kind: "table",
        shared: ["member_code", "id"],
        source: "declared",
        direction: "outbound",
        columns: [
          { name: "member_code", role: "own", declared: true, meaning: "订单会员编码" },
          { name: "id", role: "other", declared: true, meaning: "会员主键" },
        ],
        decision: "",
        strength: 2,
      },
      {
        name: "orders_view",
        kind: "view",
        shared: ["member_code"],
        source: "inferred",
        direction: "shared",
        columns: [{ name: "member_code", role: "shared", declared: false, meaning: "会员编码" }],
        decision: "",
        strength: 1,
      },
    ],
    relation_ignored: 0,
  };
  const invoke = makeInvoke({ tableDetail: detailWithRelations });
  const ui = await mountApp(invoke);
  try {
    await waitFor(() => ui.host.querySelectorAll(".clickable-row").length > 0);
    const row = [...ui.host.querySelectorAll(".clickable-row")].find((node) =>
      (node.textContent || "").includes("orders"),
    );
    row.click();
    await waitFor(() => ui.host.querySelector(".issue-callout") !== null);
    const expand = [...ui.host.querySelectorAll("button")].find((node) =>
      node.textContent.includes("展开问题明细"),
    );
    assert.ok(expand);
    assert.ok(ui.host.querySelector(".issue-desc.clamped"));
    assert.ok(!ui.text().includes(secondIssue));
    expand.click();
    await waitFor(() => ui.text().includes(secondIssue));
    const collapse = [...ui.host.querySelectorAll("button")].find((node) =>
      node.textContent.includes("收起问题明细"),
    );
    assert.ok(collapse);
    collapse.click();
    await waitFor(() => !ui.text().includes(secondIssue));

    await waitFor(() => ui.host.querySelectorAll(".relation-row").length === 2);
    assert.ok(ui.text().includes("已声明外键"));
    assert.ok(ui.text().includes("同名字段推断"));
    assert.ok(ui.text().includes("当前表 → 关联表"));
    assert.ok(ui.text().includes("订单会员编码"));
    const inferredTab = [...ui.host.querySelectorAll(".relation-toolbar .seg-tab")].find((node) =>
      node.textContent.includes("同名字段推断"),
    );
    inferredTab.click();
    await waitFor(() => ui.host.querySelectorAll(".relation-row").length === 1);
    assert.ok(ui.host.querySelector(".relation-row").textContent.includes("orders_view"));
    const allTab = [...ui.host.querySelectorAll(".relation-toolbar .seg-tab")].find((node) =>
      node.textContent.includes("全部"),
    );
    allTab.click();
    await waitFor(() => ui.host.querySelectorAll(".relation-row").length === 2);

    const membersRow = [...ui.host.querySelectorAll(".relation-row")].find((node) =>
      node.textContent.includes("members"),
    );
    const ignore = [...membersRow.querySelectorAll("button")].find(
      (node) => node.textContent.trim() === "忽略",
    );
    assert.ok(ignore);
    ignore.click();
    await waitFor(() => invoke.relationCalls.length === 1);
    assert.equal(invoke.relationCalls[0].table, "orders");
    assert.equal(invoke.relationCalls[0].other, "members");
    assert.equal(invoke.relationCalls[0].status, "ignored");
  } finally {
    await ui.cleanup();
  }
});
