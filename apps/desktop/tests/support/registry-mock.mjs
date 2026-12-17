import { captureFieldName, groupComment, mergedMeaningGroups, sourceComment, sourceCommentWording } from "./meaning-merge.mjs";

export function makeRegistryPageMock(registry, lang = "zh", options = {}) {
  const ignored = options.ignored ?? new Set();
  return async function registryPageMock(command, args) {
    const input = args?.input ?? {};
    const view = input.view;
    const q = String(input.q ?? "").trim().toLowerCase();
    const offset = input.offset ?? 0;
    const limit = input.limit ?? 50;
    if (view === "groups") {
      const groups = new Map();
      for (const item of registry.field_mappings ?? []) {
        const name = String(item.field.column ?? "").trim();
        if (!groups.has(name)) groups.set(name, { name, members: [] });
        groups.get(name).members.push(item);
      }
      const issueNames = new Set();
      for (const issue of registry.issues ?? []) {
        const captured = captureFieldName(issue.evidence?.[0]?.summary ?? "");
        if (captured) issueNames.add(captured);
      }
      const all = [...groups.values()].map((entry) => {
        const members = entry.members;
        const facts = members.filter((m) => groupComment(m) && m.draft?.state === "prefill").length;
        const pending = members.some((m) => m.draft?.state === "translation_pending");
        const suggestion = (members.find((m) => m.draft?.state === "suggestion" && m.draft.comment)?.draft?.comment ?? "").trim();
        const comments = members.map((m) => sourceComment(m));
        const merged = mergedMeaningGroups(entry.name, comments);
        const meaningForms = merged.map((group) => ({ forms: group.forms, fields: group.indices.length }));
        const commentForms = new Set(members.map((m) => sourceCommentWording(m)).filter(Boolean)).size;
        const tables = new Set(members.map((m) => m.field.table));
        const judgedTables = new Set(merged.flatMap((group) => group.indices).map((index) => members[index].field.table));
        let status = "none";
        if (members.length && members.every((m) => m.status === "Confirmed")) status = "confirmed";
        else if (ignored.has(entry.name.trim().toLowerCase())) status = "ignored";
        else if (issueNames.has(entry.name)) status = "conflict";
        else if (members.length && facts === members.length) status = "prefill";
        else if (facts > 0 || pending || suggestion) status = "suggest";
        const caliber = (members.find((m) => m.draft?.state === "prefill" && groupComment(m))?.draft?.comment ?? "").trim();
        return {
          key: entry.name, kind: "group", name: entry.name,
          status, table_count: status === "conflict" ? judgedTables.size : tables.size,
          field_count: members.length, caliber,
          translation_pending: pending && !caliber, suggestion,
          meanings: meaningForms.length, meaning_forms: meaningForms, comment_forms: commentForms,
        };
      }).sort((a, b) => b.field_count - a.field_count || a.name.localeCompare(b.name));
      const fq = String(input.q ?? "").trim().toLowerCase();
      const conceptText = new Map();
      for (const concept of registry.concepts ?? []) {
        conceptText.set(concept.id, [concept.name, ...(concept.aliases ?? [])].join(" ").toLowerCase());
      }
      const blobOf = (g) => {
        const members = groups.get(g.name)?.members ?? [];
        return [g.name, g.caliber, g.suggestion, ...members.map((m) => groupComment(m)), ...members.map((m) => (m.concept_id ? conceptText.get(m.concept_id) ?? "" : ""))].join(" ").toLowerCase();
      };
      const facet = String(input.facet ?? "").trim();
      const byFacet =
        facet && facet !== "all"
          ? all.filter((g) => g.status === facet || (facet === "prefill" && g.status === "conflict"))
          : all;
      const filtered = fq ? byFacet.filter((g) => g.name.toLowerCase().includes(fq) || blobOf(g).includes(fq)) : byFacet;
      const rows = filtered.slice(offset, offset + limit);
      return { view, offset, limit, matched: filtered.length, total: all.length, rows, lang };
    }
    if (view === "group_members") {
      const column = String(input.q ?? "").trim();
      const items = (registry.field_mappings ?? []).filter((item) => String(item.field.column ?? "").trim() === column);
      const rows = items.slice(offset, offset + limit).map((item) => ({
        key: `${item.field.table}.${item.field.column}`,
        kind: "member",
        table: item.field.table,
        column: item.field.column,
        concept_id: item.concept_id,
        status: item.status,
        confidence: item.confidence,
        evidence: item.evidence ?? [],
        draft: item.draft ?? null,
      }));
      return { view, offset, limit, matched: items.length, total: items.length, rows, lang };
    }
    const source = registry[view === "mappings" ? "field_mappings" : view] ?? [];
    const matches = (item) => {
      if (!q) return true;
      const texts = [];
      if (view === "mappings") {
        texts.push(item.field?.table, item.field?.column, item.concept_id, item.status);
        for (const entry of item.evidence ?? []) texts.push(entry.summary, entry.source);
      } else if (view === "concepts") {
        texts.push(item.name, item.id, item.kind, item.entity, item.status);
      } else if (view === "metrics") {
        texts.push(item.name, item.id, item.expression, item.status);
        for (const s of item.sources ?? []) texts.push(s);
      } else {
        texts.push(item.id, item.kind, item.severity, item.status, item.source);
        for (const entry of item.evidence ?? []) texts.push(entry.summary);
      }
      return texts.some((value) => typeof value === "string" && value.toLowerCase().includes(q));
    };
    const filtered = source.filter(matches);
    const rows = filtered.slice(offset, offset + limit).map((item) => {
      if (view === "mappings") {
        return {
          key: `${item.field.table}.${item.field.column}`, kind: "mapping",
          table: item.field.table, column: item.field.column,
          concept_id: item.concept_id, status: item.status, confidence: item.confidence,
          evidence_count: (item.evidence ?? []).length, evidence: item.evidence ?? [],
          draft: item.draft ?? null,
        };
      }
      if (view === "concepts") {
        return { id: item.id, name: item.name, kind: item.kind, kind_text: item.kind, entity: item.entity, status: item.status, confidence: item.confidence };
      }
      if (view === "metrics") {
        return { id: item.id, name: item.name, description: item.definition, expression: item.expression, sources: item.sources, status: item.status, confidence: item.confidence, evidence: [] };
      }
      return { id: item.id, key: item.id, kind: item.kind, kind_text: item.kind, severity: item.severity, sev: item.severity, status: item.status, evidence: item.evidence ?? [] };
    });
    return { view, offset, limit, matched: filtered.length, total: source.length, rows, lang };
  };
}
