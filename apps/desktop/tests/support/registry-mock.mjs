
export function makeRegistryPageMock(registry, lang = "zh") {
  return async function registryPageMock(command, args) {
    const input = args?.input ?? {};
    const view = input.view;
    const q = String(input.q ?? "").trim().toLowerCase();
    const offset = input.offset ?? 0;
    const limit = input.limit ?? 50;
    if (view === "groups") {
      const groups = new Map();
      for (const item of registry.field_mappings ?? []) {
        const name = item.field.column.toLowerCase();
        if (!groups.has(name)) groups.set(name, { name: item.field.column, members: [] });
        groups.get(name).members.push(item);
      }
      const issueNames = new Set();
      for (const issue of registry.issues ?? []) {
        const m = /字段名\s*([A-Za-z0-9_]+)/.exec(issue.evidence?.[0]?.summary ?? "");
        if (m) issueNames.add(m[1].toLowerCase());
      }
      const all = [...groups.values()].map((entry) => {
        const facts = entry.members.filter((m) => m.draft?.state === "prefill" && m.draft.comment).length;
        const pending = entry.members.some((m) => m.draft?.state === "translation_pending");
        const suggestion = (entry.members.find((m) => m.draft?.state === "suggestion" && m.draft.comment)?.draft?.comment ?? "").trim();
        const meaningOf = (m) => {
          if (m.draft?.state === "prefill" && m.draft.comment) return m.draft.comment.trim();
          const hit = (m.evidence ?? []).find((e) => (e.kind ?? "").toLowerCase().includes("comment") || (e.kind ?? "").includes("注释"));
          const text = (hit?.summary ?? "").trim();
          if (!text || /数据特征缺失/.test(text)) return "";
          const norm = text.toLowerCase().replace(/[^a-z0-9一-龥]/g, "");
          const col = m.field.column.toLowerCase().replace(/[^a-z0-9]/g, "");
          if (norm && norm === col) return "";
          return text;
        };
        const meanings = new Set(entry.members.map(meaningOf).filter(Boolean));
        let status = "none";
        if (issueNames.has(entry.name.toLowerCase())) status = "conflict";
        else if (facts === entry.members.length && entry.members.length) status = "confirmed";
        else if (facts || pending || suggestion) status = "suggest";
        const caliber = (entry.members.find((m) => m.draft?.state === "prefill" && m.draft.comment)?.draft?.comment ?? "").trim();
        return {
          key: entry.name.toLowerCase(), kind: "group", name: entry.name,
          status, table_count: new Set(entry.members.map((m) => m.field.table)).size,
          field_count: entry.members.length, caliber,
          translation_pending: pending && !caliber, suggestion, meanings: meanings.size,
        };
      }).sort((a, b) => b.field_count - a.field_count || a.name.localeCompare(b.name));
      const fq = String(input.q ?? "").trim().toLowerCase();
      const conceptText = new Map();
      for (const concept of registry.concepts ?? []) {
        conceptText.set(concept.id, [concept.name, ...(concept.aliases ?? [])].join(" ").toLowerCase());
      }
      const blobOf = (g) => {
        const members = groups.get(g.name.toLowerCase())?.members ?? [];
        return [g.name, g.caliber, g.suggestion, ...members.map((m) => {
          const hit = (m.evidence ?? []).find((e) => (e.kind ?? "").toLowerCase().includes("comment") || (e.kind ?? "").includes("注释"));
          return hit?.summary ?? "";
        }), ...members.map((m) => (m.concept_id ? conceptText.get(m.concept_id) ?? "" : ""))].join(" ").toLowerCase();
      };
      const filtered = fq ? all.filter((g) => blobOf(g).includes(fq)) : all;
      const rows = filtered.slice(offset, offset + limit);
      return { view, offset, limit, matched: filtered.length, total: all.length, rows, lang };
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
