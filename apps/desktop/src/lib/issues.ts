import type { Issue, Metric } from "../types";

export const ACTIONABLE_ISSUE_KINDS = ["metric_conflict", "same_comment_different_data"] as const;

export const ISSUE_KIND_LABELS: Record<string, string> = {
  metric_conflict: "指标口径冲突",
  same_comment_different_data: "注释一致但数据不一致",
  same_name_different_meaning: "同名不同含义",
  sql_parse_failure: "解析未覆盖",
  missing_mapping: "字段缺少映射",
};

export interface ActionableIssue {
  issue: Issue;
  title: string;
  description: string;
  sourceCount: number;
  evidenceCount: number;
  evidenceSummary: string;
  severityRank: number;
  sql: string | null;
  sqlUnavailableReason: string | null;
  metricId: string | null;
}

export interface HiddenIssues {
  ambiguousName: number;
  parseUncovered: number;
  resolved: number;
}

const SEVERITY_RANK: Record<string, number> = {
  critical: 4,
  high: 3,
  medium: 2,
  warn: 2,
  low: 1,
  info: 0,
};

function titleCaseKind(kind: string): string {
  return ISSUE_KIND_LABELS[kind] ?? kind.replace(/_/g, " ");
}

function firstMeaningfulEvidence(issue: Issue): string {
  const entry = issue.evidence.find((item) => item.summary.trim().length > 0);
  return entry?.summary.trim() ?? "证据没有文字摘要";
}

function collectSources(issue: Issue): string[] {
  const sources = new Set<string>();
  issue.evidence.forEach((entry) => {
    if (entry.source?.trim()) sources.add(entry.source.trim());
  });
  if (issue.source?.trim()) sources.add(issue.source.trim());
  return [...sources];
}

function metricForIssue(issue: Issue, metrics: Metric[]): Metric | null {
  const tokens = [issue.id, issue.source ?? "", ...issue.evidence.flatMap((entry) => [entry.summary, entry.source ?? ""])]
    .join(" ")
    .toLowerCase();
  const candidates = metrics.filter((metric) => {
    const name = metric.name.trim().toLowerCase();
    const id = metric.id.trim().toLowerCase();
    return name.length > 0 && (tokens.includes(name) || tokens.includes(id));
  });
  return candidates.find((metric) => metric.expression.trim().length > 0) ?? null;
}

function sqlFromEvidence(issue: Issue): string | null {
  const entry = issue.evidence.find((item) => {
    const value = item.summary.trim();
    return /^(select|with)\b/i.test(value) && !/[；;]\s*\S/.test(value);
  });
  if (!entry) return null;
  const sql = entry.summary.trim().replace(/[；;]\s*$/, "");
  return sql.length <= 400 ? sql : null;
}

export function buildActionableIssues(issues: Issue[], metrics: Metric[]): ActionableIssue[] {
  return issues
    .filter((issue) => (ACTIONABLE_ISSUE_KINDS as readonly string[]).includes(issue.kind) && issue.status !== "resolved" && issue.status !== "ignored")
    .map((issue) => {
      const metric = metricForIssue(issue, metrics);
      const sql = sqlFromEvidence(issue) ?? (metric?.expression.trim() ? metric.expression.trim() : null);
      const evidenceSummary = firstMeaningfulEvidence(issue);
      const sources = collectSources(issue);
      const tableName = metric?.sources.find((source) => !source.includes("/") && !source.includes(".")) ?? "";
      const title = metric?.name.trim() || issue.id.replace(/^issue[_-]/, "");
      const description = issue.kind === "metric_conflict"
        ? `${title} 在不同来源中出现口径不一致，需要先确认使用哪一种定义。`
        : `${title} 的注释一致但数据表现不同，需要回到查询中比对明细。`;
      return {
        issue,
        title,
        description,
        sourceCount: sources.length,
        evidenceCount: issue.evidence.length,
        evidenceSummary,
        severityRank: SEVERITY_RANK[issue.severity.toLowerCase()] ?? 0,
        sql,
        sqlUnavailableReason: sql ? null : tableName
          ? `尚未生成可验证 SQL；可先用 ${tableName} 新建查询。`
          : "当前证据没有可生成的只读 SQL，请在查询页手动编写。",
        metricId: metric?.id ?? null,
      };
    })
    .sort((left, right) => (
      right.severityRank - left.severityRank
      || right.evidenceCount - left.evidenceCount
      || left.title.localeCompare(right.title, "zh-CN")
    ));
}

export function buildHiddenIssues(issues: Issue[]): HiddenIssues {
  return {
    ambiguousName: issues.filter((issue) => issue.kind === "same_name_different_meaning").length,
    parseUncovered: issues.filter((issue) => issue.kind === "sql_parse_failure").length,
    resolved: issues.filter((issue) => issue.status === "resolved" || issue.status === "ignored").length,
  };
}
