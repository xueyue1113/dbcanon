import type { Concept, FieldMapping, Issue, Metric } from "../types";

export function matches(term: string, values: (string | null | undefined)[]): boolean {
  const needle = term.trim().toLowerCase();
  if (!needle) return true;
  return values.some((value) => (value ?? "").toLowerCase().includes(needle));
}

export function filterConcepts(concepts: Concept[], term: string): Concept[] {
  return concepts.filter((item) =>
    matches(term, [item.name, item.id, item.kind, item.entity, item.definition, item.status]),
  );
}

export function filterMappings(mappings: FieldMapping[], term: string): FieldMapping[] {
  return mappings.filter((item) =>
    matches(term, [
      item.field.table,
      item.field.column,
      item.concept_id,
      item.status,
      ...item.evidence.map((entry) => entry.summary),
    ]),
  );
}

export function filterIssues(issues: Issue[], term: string): Issue[] {
  return issues.filter((item) =>
    matches(term, [
      item.id,
      item.kind,
      item.severity,
      item.status,
      item.source,
      ...item.evidence.map((entry) => entry.summary),
    ]),
  );
}

export function filterMetrics(metrics: Metric[], term: string): Metric[] {
  return metrics.filter((item) =>
    matches(term, [item.id, item.name, item.expression, item.definition, item.status, ...item.sources]),
  );
}
