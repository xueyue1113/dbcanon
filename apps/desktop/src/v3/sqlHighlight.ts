export type SqlTokenKind = "plain" | "keyword" | "string" | "number" | "comment" | "function" | "operator" | "identifier";

export interface SqlToken {
  text: string;
  kind: SqlTokenKind;
}

export const KEYWORDS = new Set([
  "SELECT",
  "FROM",
  "WHERE",
  "GROUP",
  "BY",
  "ORDER",
  "HAVING",
  "LIMIT",
  "OFFSET",
  "FETCH",
  "FIRST",
  "NEXT",
  "ROW",
  "ROWS",
  "ONLY",
  "JOIN",
  "LEFT",
  "RIGHT",
  "FULL",
  "INNER",
  "OUTER",
  "CROSS",
  "NATURAL",
  "ON",
  "USING",
  "AS",
  "WITH",
  "RECURSIVE",
  "UNION",
  "INTERSECT",
  "EXCEPT",
  "ALL",
  "DISTINCT",
  "AND",
  "OR",
  "NOT",
  "IN",
  "IS",
  "NULL",
  "LIKE",
  "ILIKE",
  "BETWEEN",
  "EXISTS",
  "CASE",
  "WHEN",
  "THEN",
  "ELSE",
  "END",
  "OVER",
  "PARTITION",
  "WINDOW",
  "CAST",
  "ASC",
  "DESC",
  "NULLS",
  "LAST",
  "TOP",
  "VALUES",
  "INTO",
  "SET",
  "TRUE",
  "FALSE",
  "LATERAL",
  "VIEW",
  "QUALIFY",
  "PREWHERE",
  "CONNECT",
  "START",
  "PRIOR",
  "INTERVAL",
  "INSERT",
  "UPDATE",
  "DELETE",
  "CREATE",
  "DROP",
  "ALTER",
  "TABLE",
  "INDEX",
  "PRIMARY",
  "KEY",
  "FOREIGN",
  "REFERENCES",
  "DEFAULT",
  "CHECK",
  "UNIQUE",
  "IF",
  "REPLACE",
  "TEMPORARY",
  "AND",
  "ESCAPE",
  "FILTER",
  "WITHIN",
  "PERCENT",
  "TIES",
  "CURRENT",
  "DATE",
  "TIMESTAMP",
  "TIME",
  "INTEGER",
  "INT",
  "BIGINT",
  "SMALLINT",
  "DECIMAL",
  "NUMERIC",
  "VARCHAR",
  "CHAR",
  "TEXT",
  "BOOLEAN"
]);

const IDENT_START = /[A-Za-z_$]/;
const IDENT_PART = /[A-Za-z0-9_$]/;
const DIGIT = /[0-9]/;
const SPACE = /\s/;

export function tokenizeSql(sql: string): SqlToken[] {
  const tokens: SqlToken[] = [];
  let plain = "";
  const pushPlain = (): void => {
    if (plain) {
      tokens.push({ text: plain, kind: "plain" });
      plain = "";
    }
  };
  const push = (text: string, kind: SqlTokenKind): void => {
    pushPlain();
    tokens.push({ text, kind });
  };
  let index = 0;
  while (index < sql.length) {
    const char = sql[index];
    if (SPACE.test(char)) {
      plain += char;
      index += 1;
      continue;
    }
    if (char === "-" && sql[index + 1] === "-") {
      const newline = sql.indexOf("\n", index);
      const end = newline === -1 ? sql.length : newline;
      push(sql.slice(index, end), "comment");
      index = end;
      continue;
    }
    if (char === "/" && sql[index + 1] === "*") {
      const close = sql.indexOf("*/", index + 2);
      const end = close === -1 ? sql.length : close + 2;
      push(sql.slice(index, end), "comment");
      index = end;
      continue;
    }
    if (char === "'") {
      let cursor = index + 1;
      while (cursor < sql.length) {
        if (sql[cursor] === "'") {
          if (sql[cursor + 1] === "'") {
            cursor += 2;
            continue;
          }
          cursor += 1;
          break;
        }
        if (sql[cursor] === "\\" && cursor + 1 < sql.length) {
          cursor += 2;
          continue;
        }
        cursor += 1;
      }
      push(sql.slice(index, cursor), "string");
      index = cursor;
      continue;
    }
    if (char === "\"" || char === "`") {
      let cursor = index + 1;
      while (cursor < sql.length) {
        if (sql[cursor] === char) {
          if (sql[cursor + 1] === char) {
            cursor += 2;
            continue;
          }
          cursor += 1;
          break;
        }
        cursor += 1;
      }
      push(sql.slice(index, cursor), "identifier");
      index = cursor;
      continue;
    }
    if (DIGIT.test(char)) {
      let cursor = index + 1;
      while (cursor < sql.length && /[0-9.]/.test(sql[cursor])) cursor += 1;
      if (cursor < sql.length && /[eE]/.test(sql[cursor])) {
        cursor += 1;
        if (cursor < sql.length && /[+-]/.test(sql[cursor])) cursor += 1;
        while (cursor < sql.length && DIGIT.test(sql[cursor])) cursor += 1;
      }
      push(sql.slice(index, cursor), "number");
      index = cursor;
      continue;
    }
    if (IDENT_START.test(char)) {
      let cursor = index + 1;
      while (cursor < sql.length && IDENT_PART.test(sql[cursor])) cursor += 1;
      const word = sql.slice(index, cursor);
      const upper = word.toUpperCase();
      let next = cursor;
      while (next < sql.length && SPACE.test(sql[next])) next += 1;
      if (KEYWORDS.has(upper)) push(word, "keyword");
      else if (sql[next] === "(") push(word, "function");
      else push(word, "identifier");
      index = cursor;
      continue;
    }
    if ("=<>!+-*/%|~^:".includes(char)) {
      push(char, "operator");
      index += 1;
      continue;
    }
    plain += char;
    index += 1;
  }
  pushPlain();
  return tokens;
}

export function highlightText(sql: string): SqlToken[] {
  const tokens = tokenizeSql(sql);
  if (sql.endsWith("\n")) tokens.push({ text: " ", kind: "plain" });
  return tokens;
}
