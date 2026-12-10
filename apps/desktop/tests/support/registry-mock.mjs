
export function makeRegistryPageMock(registry, lang = "zh") {
  return async function registryPageMock(command, args) {
    const input = args?.input ?? {};
    const view = input.view;
    const q = String(input.q ?? "").trim().toLowerCase();
    const offset = input.offset ?? 0;
    const limit = input.limit ?? 50;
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
