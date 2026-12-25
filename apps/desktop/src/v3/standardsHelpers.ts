export interface WordRootItem {
  root: string;
  cn_name: string;
  en_name: string;
  forbidden_abbrs: string[];
}

export interface GlossaryTermItem {
  id: string;
  cn_name: string;
  en_name: string;
  abbr: string;
  roots: string[];
  definition: string;
  synonyms: string[];
  forbidden_words: string[];
  domain: string | null;
  security_level: string | null;
  status: string;
}

export interface CodeValueItem {
  code: string;
  label: string;
  active: boolean;
  deprecated_to: string | null;
}

export interface CodesetItem {
  id: string;
  name: string;
  domain: string | null;
  description: string;
  values: CodeValueItem[];
  status: string;
}

export function splitCommaList(raw: string): string[] {
  return raw
    .split(/[,，]/)
    .map((item) => item.trim())
    .filter((item) => item.length > 0);
}

export function normalizeWordRoots(raw: unknown): WordRootItem[] {
  if (!Array.isArray(raw)) return [];
  return raw.map((item) => {
    const rec = (item ?? {}) as Record<string, unknown>;
    return {
      root: String(rec.root ?? ""),
      cn_name: String(rec.cn_name ?? ""),
      en_name: String(rec.en_name ?? ""),
      forbidden_abbrs: Array.isArray(rec.forbidden_abbrs) ? rec.forbidden_abbrs.map((v) => String(v)) : [],
    };
  });
}

export function normalizeGlossaryTerms(raw: unknown): GlossaryTermItem[] {
  if (!Array.isArray(raw)) return [];
  return raw.map((item) => {
    const rec = (item ?? {}) as Record<string, unknown>;
    return {
      id: String(rec.id ?? ""),
      cn_name: String(rec.cn_name ?? ""),
      en_name: String(rec.en_name ?? ""),
      abbr: String(rec.abbr ?? ""),
      roots: Array.isArray(rec.roots) ? rec.roots.map((v) => String(v)) : [],
      definition: String(rec.definition ?? ""),
      synonyms: Array.isArray(rec.synonyms) ? rec.synonyms.map((v) => String(v)) : [],
      forbidden_words: Array.isArray(rec.forbidden_words) ? rec.forbidden_words.map((v) => String(v)) : [],
      domain: rec.domain ? String(rec.domain) : null,
      security_level: rec.security_level ? String(rec.security_level) : null,
      status: String(rec.status ?? "active"),
    };
  });
}

export function normalizeCodesets(raw: unknown): CodesetItem[] {
  if (!Array.isArray(raw)) return [];
  return raw.map((item) => {
    const rec = (item ?? {}) as Record<string, unknown>;
    const vals = Array.isArray(rec.values) ? rec.values : [];
    return {
      id: String(rec.id ?? ""),
      name: String(rec.name ?? ""),
      domain: rec.domain ? String(rec.domain) : null,
      description: String(rec.description ?? ""),
      status: String(rec.status ?? "active"),
      values: vals.map((entry) => {
        const vr = (entry ?? {}) as Record<string, unknown>;
        return {
          code: String(vr.code ?? ""),
          label: String(vr.label ?? ""),
          active: vr.active !== false,
          deprecated_to: vr.deprecated_to ? String(vr.deprecated_to) : null,
        };
      }),
    };
  });
}

export function filterRoots(items: WordRootItem[], query: string): WordRootItem[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return items;
  return items.filter((item) =>
    `${item.root} ${item.cn_name} ${item.en_name} ${item.forbidden_abbrs.join(" ")}`.toLowerCase().includes(needle),
  );
}

export function filterTerms(items: GlossaryTermItem[], query: string): GlossaryTermItem[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return items;
  return items.filter((item) =>
    `${item.id} ${item.cn_name} ${item.en_name} ${item.abbr} ${item.roots.join(" ")} ${item.forbidden_words.join(" ")} ${item.domain ?? ""} ${item.definition}`
      .toLowerCase()
      .includes(needle),
  );
}

export function filterCodesets(items: CodesetItem[], query: string): CodesetItem[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return items;
  return items.filter((item) =>
    `${item.id} ${item.name} ${item.domain ?? ""} ${item.description} ${item.values.map((v) => `${v.code} ${v.label}`).join(" ")}`
      .toLowerCase()
      .includes(needle),
  );
}

export function scoreToneOf(score: number): "ok" | "warn" | "danger" {
  if (score >= 80) return "ok";
  if (score >= 55) return "warn";
  return "danger";
}

const SCORECARD_KEY_MAP: Record<string, string> = {
  documentation: "scDimDocumentation",
  standards: "scDimStandards",
  security: "scDimSecurity",
  modeling: "scDimModeling",
  lineage: "scDimLineage",
  ownership: "scDimOwnership",
};

export function scorecardDimI18nKey(key: string): string {
  return SCORECARD_KEY_MAP[key] ?? key;
}

const MODEL_ROLE_KEY_MAP: Record<string, string> = {
  fact_txn: "mdlRoleFactTxn",
  fact_snapshot: "mdlRoleFactSnapshot",
  dim: "mdlRoleDim",
  dim_scd2: "mdlRoleDimScd2",
  bridge: "mdlRoleBridge",
  other: "mdlRoleOther",
};

export function modelRoleI18nKey(role: string | null | undefined): string {
  if (!role) return "mdlRoleOther";
  return MODEL_ROLE_KEY_MAP[role] ?? "mdlRoleOther";
}

export interface BusMatrixPivot {
  dimensions: string[];
  rows: Array<{
    process: string;
    cells: Array<{ dimension: string; linked: boolean; via_column: string | null }>;
  }>;
}

export function pivotBusMatrix(
  cells: Array<{ process_or_fact: string; dimension: string; linked: boolean; via_column?: string | null }>,
): BusMatrixPivot {
  const dimSet = new Set<string>();
  const rowMap = new Map<string, Map<string, { linked: boolean; via_column: string | null }>>();
  for (const cell of cells) {
    dimSet.add(cell.dimension);
    let cols = rowMap.get(cell.process_or_fact);
    if (!cols) {
      cols = new Map();
      rowMap.set(cell.process_or_fact, cols);
    }
    cols.set(cell.dimension, { linked: cell.linked, via_column: cell.via_column ?? null });
  }
  const dimensions = [...dimSet].sort((a, b) => a.localeCompare(b));
  const rows = [...rowMap.entries()]
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([process, cols]) => ({
      process,
      cells: dimensions.map((dimension) => {
        const hit = cols.get(dimension);
        return { dimension, linked: Boolean(hit?.linked), via_column: hit?.via_column ?? null };
      }),
    }));
  return { dimensions, rows };
}

export function serializeGlossaryPayload(roots: WordRootItem[], terms: GlossaryTermItem[]): Record<string, unknown> {
  return {
    schema_version: "1.0",
    roots: roots
      .filter((r) => r.root.trim())
      .map((r) => ({
        root: r.root.trim(),
        cn_name: r.cn_name.trim(),
        en_name: r.en_name.trim(),
        forbidden_abbrs: r.forbidden_abbrs.map((v) => v.trim()).filter(Boolean),
      })),
    terms: terms
      .filter((t) => t.id.trim())
      .map((t) => ({
        id: t.id.trim(),
        cn_name: t.cn_name.trim(),
        en_name: t.en_name.trim(),
        abbr: t.abbr.trim(),
        roots: t.roots.map((v) => v.trim()).filter(Boolean),
        definition: t.definition.trim(),
        synonyms: t.synonyms.map((v) => v.trim()).filter(Boolean),
        forbidden_words: t.forbidden_words.map((v) => v.trim()).filter(Boolean),
        domain: t.domain?.trim() || null,
        security_level: t.security_level?.trim() || null,
        status: t.status?.trim() || "active",
      })),
  };
}

export function serializeCodesetsPayload(codesets: CodesetItem[]): Record<string, unknown> {
  return {
    schema_version: "1.0",
    codesets: codesets
      .filter((cs) => cs.id.trim())
      .map((cs) => ({
        id: cs.id.trim(),
        name: cs.name.trim(),
        domain: cs.domain?.trim() || null,
        description: cs.description.trim(),
        status: cs.status?.trim() || "active",
        values: cs.values
          .filter((v) => v.code.trim())
          .map((v) => ({
            code: v.code.trim(),
            label: v.label.trim(),
            active: v.active,
            deprecated_to: v.deprecated_to?.trim() || null,
          })),
      })),
  };
}
