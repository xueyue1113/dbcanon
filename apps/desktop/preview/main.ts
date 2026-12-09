import { createApp, h, ref } from "vue";
import EvidenceInspector from "../src/components/evidence/EvidenceInspector.vue";
import "../src/style.css";
import "./preview.css";

const concepts = [
  { id: "concept_amount", name: "订单金额" },
  { id: "concept_name", name: "客户名称" },
  { id: "concept_gmv", name: "成交总额" },
];

const conceptModel = {
  title: "订单金额",
  subtitle: "概念 · concept_amount",
  detail: [
    { label: "类型", value: "measure" },
    { label: "实体", value: "orders" },
    { label: "定义", value: "含税成交金额，已扣除退款，按支付时间归集到自然日。" },
    { label: "别名", value: "金额、订单额、GMV 明细" },
    { label: "状态", value: "suggested" },
    { label: "置信度", value: "0.80" },
  ],
  expression: null,
  sources: [],
  mappings: [
    { table: "orders", column: "amount", conceptId: "concept_amount", status: "suggested" },
    { table: "orders", column: "paid_amount", conceptId: "concept_amount", status: "confirmed" },
    { table: "refunds", column: "amount", conceptId: "concept_amount", status: "pending" },
  ],
  evidence: [
    { kind: "sql", summary: "在 12 份历史报表中被 SELECT 为销售额主指标，与 amount 列高频共现。", source: "queries/monthly_report.sql", score: 0.82, data_verified: true },
    { kind: "comment", summary: "列注释：实付金额（含税），单位：元。", source: "core", score: 0.74, data_verified: true },
    { kind: "profile", summary: "非空率 99.2%，无明显异常值，分布集中在 0–50000 区间。", source: "profile/orders.amount", score: null, data_verified: false },
  ],
};

const mappingModel = {
  title: "orders.amount",
  subtitle: "字段映射",
  detail: [
    { label: "概念", value: "concept_amount" },
    { label: "状态", value: "suggested" },
    { label: "置信度", value: "0.70" },
  ],
  expression: null,
  sources: [],
  mappings: [
    { table: "orders", column: "amount", conceptId: "concept_amount", status: "suggested" },
  ],
  evidence: [
    { kind: "sql", summary: "来自订单查询，SUM(amount) 被用作成交额口径。", source: "queries/orders.sql", score: 0.70, data_verified: true },
  ],
};

const metricModel = {
  title: "成交总额",
  subtitle: "指标 · metric_gmv",
  detail: [
    { label: "状态", value: "active" },
    { label: "定义", value: "统计周期内的成交订单金额合计，不含取消与退款订单。" },
    { label: "置信度", value: "-" },
  ],
  expression: "SUM(CASE WHEN orders.status = 'paid' THEN orders.amount ELSE 0 END) - SUM(refunds.amount)",
  sources: ["orders", "refunds", "queries/monthly_report.sql"],
  mappings: [],
  evidence: [],
};

const issueModel = {
  title: "missing_mapping",
  subtitle: "问题 · issue_missing",
  detail: [
    { label: "严重度", value: "high" },
    { label: "状态", value: "open" },
    { label: "来源", value: "core" },
  ],
  expression: null,
  sources: [],
  mappings: [],
  evidence: [
    { kind: "scan", summary: "表 dim_customer 存在 4 个未映射字段：level、tier、region_code、is_active。", source: "core", score: null, data_verified: false },
  ],
};

const emptyModel = {
  title: "依据与详情",
  subtitle: "选择一行查看证据",
  detail: [],
  expression: null,
  sources: [],
  mappings: [],
  evidence: [],
};

const confirmTarget = { table: "orders", column: "amount", conceptId: null };

function panel(subject: string, props: Record<string, unknown>) {
  return h("div", { class: "frame" }, [
    h("div", { class: "frame-cap" }, subject),
    h("div", { class: "frame-body" }, [
      h(EvidenceInspector, {
        model: props.model,
        concepts,
        draft: (props.draft as string) ?? "",
        confirmTarget: props.confirmTarget ?? null,
        busy: false,
        showConfidence: true,
        onUpdateDraft: () => undefined,
        onConfirm: () => undefined,
        onCancel: () => undefined,
        onRequestConfirm: () => undefined,
      }),
    ]),
  ]);
}

const app = createApp({
  setup() {
    return () =>
      h("div", { class: "page" }, [
        h("h1", { class: "page-title" }, "EvidenceInspector · 组件状态矩阵"),
        h("div", { class: "grid" }, [
          panel("概念选中（信息最全）", { model: conceptModel }),
          panel("字段映射", { model: mappingModel }),
          panel("指标（含表达式与来源）", { model: metricModel }),
          panel("问题证据", { model: issueModel }),
          panel("人工确认态", { model: mappingModel, confirmTarget, draft: "concept_amount" }),
          panel("空态", { model: emptyModel }),
        ]),
      ]);
  },
});

const params = new URLSearchParams(location.search);
if (params.get("theme") === "dark") {
  document.documentElement.dataset.theme = "dark";
}
app.mount("#app");
