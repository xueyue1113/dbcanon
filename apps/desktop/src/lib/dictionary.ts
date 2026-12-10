import type { Evidence } from "../types";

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
  translationPending: boolean;
  suggestion: string;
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

function normalizeToken(value: string): string {
  return value.toLowerCase().replace(/[^a-z0-9一-龥]/g, "");
}

export function isEchoOfName(comment: string, column: string): boolean {
  const a = normalizeToken(comment);
  const b = normalizeToken(column);
  return a.length > 0 && a === b;
}

export function isLatinOnly(text: string): boolean {
  return /[a-zA-Z]/.test(text) && !/[一-龥]/.test(text);
}

function isConfirmed(mapping: MappingRowLike): boolean {
  const status = (mapping.status ?? "").toLowerCase();
  return CONFIDENT.some((token) => status.includes(token));
}

function explicitConflict(mapping: MappingRowLike): boolean {
  const status = (mapping.status ?? "").toLowerCase();
  return CONFLICT.some((token) => status.includes(token));
}

function meaningOf(mapping: MappingRowLike): string {
  if (mapping.draft?.state === "prefill" && mapping.draft.comment) return mapping.draft.comment.trim();
  const comment = commentOf(mapping.evidence ?? []);
  if (!comment || isEchoOfName(comment, mapping.column)) return "";
  return comment;
}

function buildGroup(name: string, display: string, members: MappingRowLike[], conflictNames: Set<string>): DictGroup {
  const resolved: DictMember[] = members.map((mapping) => {
    return {
      table: mapping.table,
      column: mapping.column,
      conceptId: mapping.concept_id,
      meaning: meaningOf(mapping),
      verified: (mapping.evidence ?? []).some((entry) => entry.data_verified),
    };
  });

  const facts = resolved.filter((member, index) => members[index]?.draft?.state === "prefill" && member.meaning);
  const pendingTranslation = members.some((mapping) => mapping.draft?.state === "translation_pending");
  const suggestionText = (members.find((mapping) => mapping.draft?.state === "suggestion" && mapping.draft?.comment)?.draft?.comment ?? "").trim();
  const caliber = facts.length ? facts[0].meaning : "";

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
  if (conflictNames.has(name)) {
    status = "conflict";
  } else if (members.length && facts.length === members.length) {
    status = "confirmed";
  } else if (facts.length || pendingTranslation || suggestionText) {
    status = "suggest";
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
    caliber,
    translationPending: pendingTranslation && !caliber,
    suggestion: suggestionText,
    meanings,
    members: resolved,
    conceptIds,
    evidence: members[0]?.evidence ?? [],
  };
}

export interface MappingRowLike {
  table: string;
  column: string;
  concept_id: string | null;
  status: string | null;
  confidence: number | null;
  evidence: Evidence[];
  draft?: { state: string; comment: string | null } | null;
}

export function buildGroups(rows: MappingRowLike[], conflictNames: Set<string> = new Set()): DictModel {
  const groups = new Map<string, { display: string; members: MappingRowLike[] }>();
  for (const mapping of rows) {
    const name = mapping.column.toLowerCase();
    if (!groups.has(name)) groups.set(name, { display: mapping.column, members: [] });
    groups.get(name)!.members.push(mapping);
  }
  const built: DictGroup[] = [];
  for (const [name, entry] of groups) {
    built.push(buildGroup(name, entry.display, entry.members, conflictNames));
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

export function buildDictionary(registry: { field_mappings: { field: { table: string; column: string }; concept_id: string | null; status: string | null; confidence: number | null; evidence: Evidence[]; draft?: { state: string; comment: string | null } | null }[] } | null, conflictNames: Set<string> = new Set()): DictModel {
  return buildGroups((registry?.field_mappings ?? []).map((mapping) => ({
    table: mapping.field.table,
    column: mapping.field.column,
    concept_id: mapping.concept_id,
    status: mapping.status,
    confidence: mapping.confidence,
    evidence: mapping.evidence ?? [],
    draft: mapping.draft ?? null,
  })), conflictNames);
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
