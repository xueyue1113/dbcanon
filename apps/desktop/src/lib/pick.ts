import { ISSUE_KIND_LABELS } from "./issues";
import type { Concept, FieldMapping, Issue, Metric } from "../types";

const KIND_EN: Record<string, string> = {
  metric_conflict: "Metric definition conflict",
  same_comment_different_data: "Same comment, different data",
  same_name_different_meaning: "Same column name, different meaning",
  missing_mapping: "Missing field mapping",
  sql_parse_failure: "SQL parse uncovered",
};

const SEVERITY_ZH: Record<string, string> = {
  critical: "严重",
  high: "高",
  medium: "中",
  warn: "中",
  low: "低",
  info: "低",
};

const SEVERITY_EN: Record<string, string> = {
  critical: "Critical",
  high: "High",
  medium: "Medium",
  warn: "Medium",
  low: "Low",
  info: "Low",
};

export function kindText(kind: string, isZh: boolean): string {
  if (isZh) return ISSUE_KIND_LABELS[kind] ?? kind.replace(/_/g, " ");
  return KIND_EN[kind] ?? kind.replace(/_/g, " ");
}

export function severityText(severity: string, isZh: boolean): string {
  const key = severity.trim().toLowerCase();
  if (isZh) return SEVERITY_ZH[key] ?? "中";
  return SEVERITY_EN[key] ?? "Medium";
}

function tokenText(issue: Issue): string {
  const parts: string[] = [issue.source ?? "", issue.kind];
  for (const entry of issue.evidence) parts.push(entry.summary, entry.source ?? "", entry.kind);
  return parts.join(" ").toLowerCase();
}

function names(tokens: string, name: string | null | undefined, id: string): boolean {
  const label = (name ?? "").trim().toLowerCase();
  if (label.length >= 2 && tokens.includes(label)) return true;
  const ident = id.trim().toLowerCase();
  return ident.length >= 2 && tokens.includes(ident);
}

function metricFor(issue: Issue, metrics: Metric[], tokens: string): Metric | null {
  return metrics.find((item) => names(tokens, item.name, item.id)) ?? null;
}

function conceptFor(issue: Issue, concepts: Concept[], tokens: string): Concept | null {
  return concepts.find((item) => names(tokens, item.name, item.id)) ?? null;
}

function statedTableCount(issue: Issue): number {
  for (const entry of issue.evidence) {
    const found = /(\d+)\s*(?:张表|个表|tables?)/i.exec(entry.summary);
    if (!found) continue;
    const value = Number.parseInt(found[1], 10);
    if (Number.isFinite(value) && value > 0 && value < 10000) return value;
  }
  return 0;
}

export function scopeCount(issue: Issue, mappings: FieldMapping[]): number {
  const stated = statedTableCount(issue);
  if (stated) return stated;
  const tokens = tokenText(issue);
  const tables = new Set<string>();
  for (const mapping of mappings) {
    const table = mapping.field.table.trim().toLowerCase();
    const column = mapping.field.column.trim().toLowerCase();
    if (!table) continue;
    if (tokens.includes(table) || (column.length >= 3 && tokens.includes(column))) tables.add(table);
  }
  return tables.size;
}

function sourceToken(issue: Issue): string {
  const candidates = [issue.source ?? "", ...issue.evidence.map((entry) => entry.source ?? "")];
  for (const candidate of candidates) {
    const value = candidate.trim();
    if (value.length > 0 && !value.includes("/") && !value.includes(".")) return value;
  }
  for (const candidate of candidates) {
    const value = candidate.trim();
    if (value.length > 0) return value;
  }
  return "";
}

export interface IssueHeading {
  title: string;
  table: string;
}

const NAME_PARTS = /[_\-./]+/;

function nameParts(value: string): string[] {
  return value
    .trim()
    .toLowerCase()
    .split(NAME_PARTS)
    .filter((part) => part.length >= 3);
}

function issueTableTokens(issue: Issue, mappings: FieldMapping[]): string[] {
  const tokens = tokenText(issue);
  const tables = new Set<string>();
  for (const mapping of mappings) {
    const table = mapping.field.table.trim().toLowerCase();
    if (table && tokens.includes(table)) tables.add(table);
  }
  return [...tables];
}

function conceptFromTables(issue: Issue, concepts: Concept[], mappings: FieldMapping[]): Concept | null {
  const tables = issueTableTokens(issue, mappings);
  if (!tables.length) return null;
  const tokens = tokenText(issue);
  const scores = new Map<string, number>();
  for (const table of tables) {
    const tableParts = nameParts(table);
    for (const mapping of mappings) {
      if (mapping.field.table.trim().toLowerCase() !== table) continue;
      const conceptId = mapping.concept_id;
      if (!conceptId) continue;
      const concept = concepts.find((item) => item.id === conceptId);
      if (!concept) continue;
      const column = mapping.field.column.trim().toLowerCase();
      let score = scores.get(conceptId) ?? 0;
      if (column.length >= 3 && tokens.includes(column)) score += 2;
      if (nameParts(`${concept.id} ${concept.name}`).some((part) => tableParts.includes(part))) score += 2;
      scores.set(conceptId, score);
    }
  }
  let bestId = "";
  let bestScore = 0;
  let tied = false;
  for (const [id, score] of scores) {
    if (score <= 0) continue;
    if (score > bestScore) {
      bestId = id;
      bestScore = score;
      tied = false;
    } else if (score === bestScore) {
      tied = true;
    }
  }
  if (!bestId || tied) return null;
  return concepts.find((item) => item.id === bestId) ?? null;
}

export function headingForIssue(
  issue: Issue,
  metrics: Metric[],
  concepts: Concept[],
  mappings: FieldMapping[],
  isZh: boolean,
): IssueHeading {
  const tokens = tokenText(issue);
  const subject = (
    metricFor(issue, metrics, tokens)?.name.trim()
    || conceptFor(issue, concepts, tokens)?.name.trim()
    || conceptFromTables(issue, concepts, mappings)?.name.trim()
    || ""
  );
  const table = sourceToken(issue);
  const count = scopeCount(issue, mappings);
  if (subject) {
    if (count > 0) {
      return { title: isZh ? `${subject} · ${count} 张表口径不一致` : `${subject} · ${count} tables disagree`, table };
    }
    return { title: `${subject} · ${kindText(issue.kind, isZh)}`, table };
  }
  const tail = table || (isZh ? "来源待补" : "source unknown");
  return { title: `${kindText(issue.kind, isZh)} · ${tail}`, table };
}

export function headlineForIssue(
  issue: Issue,
  metrics: Metric[],
  concepts: Concept[],
  mappings: FieldMapping[],
  isZh: boolean,
): string {
  return headingForIssue(issue, metrics, concepts, mappings, isZh).title;
}

export function suggestionForIssue(
  issue: Issue,
  metrics: Metric[],
  concepts: Concept[],
  isZh: boolean,
): string {
  const tokens = tokenText(issue);
  const metric = metricFor(issue, metrics, tokens);
  const concept = conceptFor(issue, concepts, tokens);
  const definition = (metric?.definition ?? concept?.definition ?? "").trim();
  if (definition) return definition;
  const note = issue.evidence.find(
    (entry) => entry.summary.trim().length > 0 && /comment|note|annotation|注释/i.test(`${entry.kind} ${entry.summary}`),
  );
  if (note) {
    return isZh ? `以源注释为准：${note.summary.trim()}` : `Follow the source comment: ${note.summary.trim()}`;
  }
  return isZh ? "建议先核对源注释" : "Check the source comment first";
}