import type { Concept, Evidence, Issue, Metric, Selection } from "../types";

export interface InspectorModel {
  title: string;
  subtitle: string;
  detail: { label: string; value: string }[];
  evidence: Evidence[];
  mappings: { table: string; column: string; conceptId: string | null; status: string }[];
  expression: string | null;
  sources: string[];
}

function confidence(value: number | null): string {
  return value === null ? "-" : value.toFixed(2);
}

function evidenceOf(items: { evidence: Evidence[] }[]): Evidence[] {
  return items.flatMap((item) => item.evidence);
}

export function buildInspector(
  selection: Selection,
  concepts: Concept[],
  metrics: Metric[],
  issues: Issue[],
  mappings: { field: { table: string; column: string }; concept_id: string | null; status: string; confidence: number | null; evidence: Evidence[] }[],
): InspectorModel {
  const empty: InspectorModel = {
    title: "依据与详情",
    subtitle: "选择一行查看证据",
    detail: [],
    evidence: [],
    mappings: [],
    expression: null,
    sources: [],
  };
  if (!selection) return empty;

  if (selection.type === "concept") {
    const concept = concepts.find((item) => item.id === selection.id);
    if (!concept) return empty;
    const related = mappings.filter((item) => item.concept_id === concept.id);
    return {
      ...empty,
      title: concept.name,
      subtitle: `概念 · ${concept.id}`,
      detail: [
        { label: "类型", value: concept.kind },
        { label: "实体", value: concept.entity ?? "-" },
        { label: "定义", value: concept.definition ?? "-" },
        { label: "别名", value: concept.aliases.join("、") || "-" },
        { label: "状态", value: concept.status },
        { label: "置信度", value: confidence(concept.confidence) },
      ],
      evidence: evidenceOf(related),
      mappings: related.map((item) => ({
        table: item.field.table,
        column: item.field.column,
        conceptId: item.concept_id,
        status: item.status,
      })),
    };
  }

  if (selection.type === "mapping") {
    const related = mappings.filter(
      (item) => item.field.table === selection.table && item.field.column === selection.column,
    );
    if (!related.length) return empty;
    const first = related[0];
    return {
      ...empty,
      title: `${selection.table}.${selection.column}`,
      subtitle: "字段映射",
      detail: [
        { label: "概念", value: first.concept_id ?? "未映射" },
        { label: "状态", value: first.status },
        { label: "置信度", value: confidence(first.confidence) },
      ],
      evidence: evidenceOf(related),
      mappings: related.map((item) => ({
        table: item.field.table,
        column: item.field.column,
        conceptId: item.concept_id,
        status: item.status,
      })),
    };
  }

  if (selection.type === "metric") {
    const metric = metrics.find((item) => item.id === selection.id);
    if (!metric) return empty;
    return {
      ...empty,
      title: metric.name,
      subtitle: `指标 · ${metric.id}`,
      detail: [
        { label: "状态", value: metric.status },
        { label: "定义", value: metric.definition ?? "-" },
        { label: "置信度", value: confidence(metric.confidence) },
      ],
      evidence: [],
      expression: metric.expression,
      sources: metric.sources,
    };
  }

  const issue = issues.find((item) => item.id === selection.id);
  if (!issue) return empty;
  return {
    ...empty,
    title: issue.kind,
    subtitle: `问题 · ${issue.id}`,
    detail: [
      { label: "严重度", value: issue.severity },
      { label: "状态", value: issue.status },
      { label: "来源", value: issue.source ?? "core" },
    ],
    evidence: issue.evidence,
  };
}
