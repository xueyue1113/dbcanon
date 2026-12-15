import { KEYWORDS } from "./sqlHighlight.ts";

export interface SqlCatalogTable {
  name: string;
  schema?: string | null;
  kind?: string | null;
  comment?: string | null;
}

export interface SqlCatalogColumn {
  table: string;
  name: string;
  data_type?: string | null;
  comment?: string | null;
}

export interface SqlCatalog {
  tables: SqlCatalogTable[];
  columns: SqlCatalogColumn[];
}

export type SqlCompletionKind = "table" | "column" | "keyword";

export interface SqlCompletionItem {
  label: string;
  kind: SqlCompletionKind;
  detail: string;
  insert: string;
}

export interface SqlCompletionResult {
  start: number;
  end: number;
  items: SqlCompletionItem[];
}

export interface WordContext {
  start: number;
  end: number;
  word: string;
  qualifier: string | null;
}

const WORD_CHAR = /[A-Za-z0-9_$]/;
const NON_ALIAS = new Set([
  "where",
  "join",
  "left",
  "right",
  "inner",
  "outer",
  "full",
  "cross",
  "natural",
  "on",
  "using",
  "group",
  "order",
  "having",
  "limit",
  "offset",
  "fetch",
  "union",
  "intersect",
  "except",
  "set",
  "values",
  "window",
  "qualify",
  "and",
  "or",
  "not",
  "in",
  "is",
  "like",
  "between",
  "when",
  "then",
  "else",
  "end",
  "as",
  "from",
  "select",
  "with"
]);

function shortTable(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot === -1 ? name : name.slice(dot + 1);
}

export function buildSqlCatalog(
  tables: SqlCatalogTable[],
  columns: SqlCatalogColumn[],
): SqlCatalog {
  const output: SqlCatalog = { tables: [], columns: [] };
  const seenTables = new Set<string>();
  for (const table of tables ?? []) {
    if (!table || !table.name) continue;
    const key = table.name.toLowerCase();
    if (seenTables.has(key)) continue;
    seenTables.add(key);
    output.tables.push({
      name: table.name,
      schema: table.schema ?? null,
      kind: table.kind ?? null,
      comment: table.comment ?? null,
    });
  }
  const seenColumns = new Set<string>();
  for (const column of columns ?? []) {
    if (!column || !column.name) continue;
    const key = `${(column.table ?? "").toLowerCase()}.${column.name.toLowerCase()}`;
    if (seenColumns.has(key)) continue;
    seenColumns.add(key);
    output.columns.push({
      table: column.table ?? "",
      name: column.name,
      data_type: column.data_type ?? null,
      comment: column.comment ?? null,
    });
  }
  return output;
}

export function getWordContext(sql: string, caret: number): WordContext {
  const position = Math.max(0, Math.min(caret, sql.length));
  let start = position;
  while (start > 0 && WORD_CHAR.test(sql[start - 1])) start -= 1;
  let end = position;
  while (end < sql.length && WORD_CHAR.test(sql[end])) end += 1;
  let qualifier: string | null = null;
  if (start > 0 && sql[start - 1] === ".") {
    const dot = start - 1;
    let cursor = dot;
    while (cursor > 0 && WORD_CHAR.test(sql[cursor - 1])) cursor -= 1;
    if (cursor < dot) qualifier = sql.slice(cursor, dot);
  }
  return { start, end, word: sql.slice(start, position), qualifier };
}

export function extractAliases(sql: string): Map<string, string> {
  const aliases = new Map<string, string>();
  const pattern = /\b(?:from|join)\s+([A-Za-z_][A-Za-z0-9_$.]*)(?:\s+(?:as\s+)?([A-Za-z_][A-Za-z0-9_$]*))?/gi;
  let match = pattern.exec(sql);
  while (match) {
    const table = shortTable(match[1]).toLowerCase();
    aliases.set(table, table);
    const alias = match[2]?.toLowerCase();
    if (alias && !NON_ALIAS.has(alias)) aliases.set(alias, table);
    match = pattern.exec(sql);
  }
  return aliases;
}

function matchesPrefix(value: string, prefix: string): boolean {
  if (!prefix) return true;
  const lower = value.toLowerCase();
  return lower.startsWith(prefix) || shortTable(lower).startsWith(prefix);
}

function tableItem(table: SqlCatalogTable): SqlCompletionItem {
  const detail = [table.schema, table.kind].filter((part) => part && part.length > 0).join(" · ");
  return {
    label: table.name,
    kind: "table",
    detail: table.comment ? `${detail} · ${table.comment}` : detail,
    insert: table.name,
  };
}

function columnItem(column: SqlCatalogColumn, qualified: boolean): SqlCompletionItem {
  const parts = qualified ? [column.data_type] : [column.table, column.data_type];
  const detail = parts.filter((part) => part && part.length > 0).join(" · ");
  return {
    label: column.name,
    kind: "column",
    detail: column.comment ? `${detail} · ${column.comment}` : detail,
    insert: column.name,
  };
}

function keywordItem(keyword: string): SqlCompletionItem {
  return { label: keyword, kind: "keyword", detail: "", insert: keyword };
}

function uniqueItems(items: SqlCompletionItem[], limit: number): SqlCompletionItem[] {
  const seen = new Set<string>();
  const output: SqlCompletionItem[] = [];
  for (const item of items) {
    const key = `${item.kind}:${item.insert}:${item.detail}`;
    if (seen.has(key)) continue;
    seen.add(key);
    output.push(item);
    if (output.length >= limit) break;
  }
  return output;
}

export function completionCandidates(input: {
  sql: string;
  caret: number;
  catalog: SqlCatalog;
  manual?: boolean;
}): SqlCompletionResult | null {
  const { sql, caret, catalog, manual } = input;
  const context = getWordContext(sql, caret);
  const prefix = context.word.toLowerCase();
  if (!context.qualifier && !prefix && !manual) return null;
  const items: SqlCompletionItem[] = [];
  if (context.qualifier) {
    const aliases = extractAliases(sql);
    const qualifier = context.qualifier.toLowerCase();
    const target = aliases.get(qualifier) ?? shortTable(qualifier).toLowerCase();
    for (const column of catalog.columns) {
      const table = column.table.toLowerCase();
      if (table !== target && shortTable(table) !== target) continue;
      if (!prefix || column.name.toLowerCase().startsWith(prefix)) {
        items.push(columnItem(column, true));
      }
    }
  } else {
    for (const table of catalog.tables) {
      if (!prefix || matchesPrefix(table.name, prefix)) items.push(tableItem(table));
    }
    for (const column of catalog.columns) {
      if (!prefix) break;
      if (column.name.toLowerCase().startsWith(prefix)) items.push(columnItem(column, false));
    }
    for (const keyword of [...KEYWORDS].sort()) {
      if (!prefix || keyword.toLowerCase().startsWith(prefix)) items.push(keywordItem(keyword));
    }
  }
  const bounded = uniqueItems(items, 40);
  if (!bounded.length) return null;
  return { start: context.start, end: context.end, items: bounded };
}

export function applyCompletion(
  sql: string,
  start: number,
  end: number,
  insert: string,
): { sql: string; caret: number } {
  const safeStart = Math.max(0, Math.min(start, sql.length));
  const safeEnd = Math.max(safeStart, Math.min(end, sql.length));
  const next = sql.slice(0, safeStart) + insert + sql.slice(safeEnd);
  return { sql: next, caret: safeStart + insert.length };
}
