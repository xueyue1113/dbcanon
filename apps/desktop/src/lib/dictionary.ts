import type { Concept, Evidence, FieldMapping, Registry } from "../types";

export type DictStatus = "confirmed" | "suggest" | "conflict" | "none";

export interface StatusMeta {
  label: string;
  token: string;
  mark: string;
}

export interface DictMember {
  table: string;
  column: string;
  conceptId: string | null;
  meaning: string;
  verified: boolean;
}

export interface DictMeaning {
  value: string;
  count: number;
  conceptId: string | null;
}

export interface DictGroup {
  key: string;
  name: string;
  fieldCount: number;
  tableCount: number;
  tables: string[];
  status: DictStatus;
  caliber: string;
  meanings: DictMeaning[];
  members: DictMember[];
  conceptIds: string[];
  evidence: Evidence[];
}

export type DictFacetKey = "all" | "conflict" | "propagate" | "single" | "none" | "confirmed";

export interface DictFacet {
  key: DictFacetKey;
  label: string;
  groupCount: number;
  fieldCount: number;
}

export interface DictModel {
  groups: DictGroup[];
  totals: { groups: number; fields: number };
  facets: DictFacet[];
}

const CONFIDENT = ["confirm", "resolved", "approved", "done"];
const CONFLICT = ["conflict", "ambiguous", "dispute", "multi", "多义", "冲突"];

export function statusMeta(status: DictStatus): StatusMeta {
  switch (status) {
    case "confirmed":
      return { label: "已确认", token: "var(--st-confirmed)", mark: "●" };
    case "suggest":
      return { label: "建议", token: "var(--st-suggest)", mark: "◐" };
    case "conflict":
      return { label: "冲突", token: "var(--st-conflict)", mark: "◆" };
    default:
      return { label: "无依据", token: "var(--st-none)", mark: "○" };
  }
}

export const NONE_CALIBER = "无依据 · 源库没有注释";

function commentOf(evidence: Evidence[]): string {
  const hit = evidence.find((entry) => {
    const kind = (entry.kind ?? "").toLowerCase();
    return kind.includes("comment") || entry.kind.includes("注释");
  });
  const summary = (hit?.summary ?? "").trim();
  if (!summary || /数据特征缺失/.test(summary)) return "";
  return summary;
}

function isConfirmed(mapping: FieldMapping): boolean {
  const status = (mapping.status ?? "").toLowerCase();
  return CONFIDENT.some((token) => status.includes(token));
}

function explicitConflict(mapping: FieldMapping): boolean {
  const status = (mapping.status ?? "").toLowerCase();
  return CONFLICT.some((token) => status.includes(token));
}

function meaningOf(mapping: FieldMapping, concept: Concept | null): string {
  return commentOf(mapping.evidence ?? []);
}

function buildGroup(
  name: string,
  display: string,
  members: FieldMapping[],
  concepts: Map<string, Concept>,
): DictGroup {
  const resolved: DictMember[] = members.map((mapping) => {
    const concept = mapping.concept_id ? concepts.get(mapping.concept_id) ?? null : null;
    return {
      table: mapping.field.table,
      column: mapping.field.column,
      conceptId: mapping.concept_id,
      meaning: meaningOf(mapping, concept),
      verified: (mapping.evidence ?? []).some((entry) => entry.data_verified),
    };
  });

  const meaningMap = new Map<string, { count: number; conceptId: string | null }>();
  for (const member of resolved) {
    const value = member.meaning.trim();
    if (!value) continue;
    const entry = meaningMap.get(value) ?? { count: 0, conceptId: member.conceptId };
    entry.count += 1;
    if (!entry.conceptId) entry.conceptId = member.conceptId;
    meaningMap.set(value, entry);
  }
  const meanings: DictMeaning[] = [...meaningMap.entries()]
    .map(([value, entry]) => ({ value, count: entry.count, conceptId: entry.conceptId }))
    .sort((left, right) => right.count - left.count);

  const tables = [...new Set(resolved.map((member) => member.table))].sort();
  const conceptIds = [...new Set(resolved.map((member) => member.conceptId).filter((id): id is string => Boolean(id)))];

  let status: DictStatus;
  if (meanings.length >= 2) {
    status = "conflict";
  } else if (meanings.length === 1) {
    status = members.every(isConfirmed) ? "confirmed" : "suggest";
  } else if (members.some(explicitConflict)) {
    status = "conflict";
  } else {
    status = "none";
  }

  return {
    key: name,
    name: display,
    fieldCount: members.length,
    tableCount: tables.length,
    tables,
    status,
    caliber: meanings.length === 1 ? meanings[0].value : "",
    meanings,
    members: resolved,
    conceptIds,
    evidence: members[0]?.evidence ?? [],
  };
}

export function buildDictionary(registry: Registry | null): DictModel {
  const concepts = new Map<string, Concept>();
  for (const concept of registry?.concepts ?? []) concepts.set(concept.id, concept);

  const groups = new Map<string, { display: string; members: FieldMapping[] }>();
  for (const mapping of registry?.field_mappings ?? []) {
    const name = mapping.field.column.toLowerCase();
    if (!groups.has(name)) groups.set(name, { display: mapping.field.column, members: [] });
    groups.get(name)!.members.push(mapping);
  }

  const built: DictGroup[] = [];
  for (const [name, entry] of groups) {
    built.push(buildGroup(name, entry.display, entry.members, concepts));
  }
  built.sort((left, right) => {
    if (right.fieldCount !== left.fieldCount) return right.fieldCount - left.fieldCount;
    return left.name.localeCompare(right.name);
  });

  const fields = built.reduce((sum, group) => sum + group.fieldCount, 0);

  const facetTotals = (key: DictFacetKey) => {
    const subset = built.filter((group) => facetOf(group) === key);
    return { groupCount: subset.length, fieldCount: subset.reduce((sum, group) => sum + group.fieldCount, 0) };
  };
  const facets: DictFacet[] = [
    { key: "all", label: "全部", groupCount: built.length, fieldCount: fields },
    { key: "conflict", label: "冲突", ...facetTotals("conflict") },
    { key: "propagate", label: "可传播", ...facetTotals("propagate") },
    { key: "single", label: "单字段", ...facetTotals("single") },
    { key: "none", label: "无依据", ...facetTotals("none") },
    { key: "confirmed", label: "已确认", ...facetTotals("confirmed") },
  ];
  return { groups: built, totals: { groups: built.length, fields }, facets };
}

export function facetOf(group: DictGroup): DictFacetKey {
  if (group.status === "conflict") return "conflict";
  if (group.status === "confirmed") return "confirmed";
  if (group.status === "none") return "none";
  return group.fieldCount >= 2 ? "propagate" : "single";
}

export function filterGroups(model: DictModel, query: string, facet: DictFacetKey): DictGroup[] {
  const term = query.trim().toLowerCase();
  return model.groups.filter((group) => {
    if (facet !== "all" && facetOf(group) !== facet) return false;
    if (!term) return true;
    if (group.name.toLowerCase().includes(term)) return true;
    if (group.caliber.toLowerCase().includes(term)) return true;
    return group.meanings.some((meaning) => meaning.value.toLowerCase().includes(term));
  });
}

export function findGroup(model: DictModel, key: string | null): DictGroup | null {
  if (!key) return null;
  return model.groups.find((group) => group.key === key) ?? null;
}
