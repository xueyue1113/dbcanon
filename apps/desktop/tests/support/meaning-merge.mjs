import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const coreDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../../../crates/dbcanon-core/src");

function readSource(file) {
  return fs.readFileSync(path.join(coreDir, file), "utf8");
}

function blockOf(source, pattern, label) {
  const match = pattern.exec(source);
  if (!match) {
    throw new Error(`未能从 Rust 源解析 ${label}`);
  }
  return match[1];
}

function stringArray(source, name) {
  const body = blockOf(source, new RegExp(`const ${name}: \\[&str; \\d+\\] = \\[([\\s\\S]*?)\\];`), name);
  return [...body.matchAll(/"([^"]*)"/g)].map((entry) => entry[1]);
}

function pairArray(source, name) {
  const body = blockOf(source, new RegExp(`const ${name}: \\[\\(&str, &str\\); \\d+\\] = \\[([\\s\\S]*?)\\];`), name);
  return [...body.matchAll(/\("([^"]*)",\s*"([^"]*)"\)/g)].map((entry) => [entry[1], entry[2]]);
}

function glossaryArray(source) {
  const body = blockOf(source, /const GLOSSARY: \[GlossaryEntry; \d+\] = \[([\s\S]*?)\];/, "GLOSSARY");
  return [...body.matchAll(/GlossaryEntry\s*\{\s*key:\s*"([^"]*)",\s*zh:\s*"([^"]*)",\s*verified:\s*(true|false),?\s*\}/g)].map(
    (entry) => ({ key: entry[1], zh: entry[2], verified: entry[3] === "true" })
  );
}

const conceptSource = readSource("concept.rs");
const semanticsSource = readSource("semantics.rs");

export const GENERIC_WORDS = stringArray(conceptSource, "GENERIC_WORDS");
export const GENERIC_IDENTIFIER_NAMES = stringArray(conceptSource, "GENERIC_IDENTIFIER_NAMES");
export const GENERIC_IDENTIFIER_COMMENTS = stringArray(conceptSource, "GENERIC_IDENTIFIER_COMMENTS");
export const SYNONYMS = pairArray(semanticsSource, "SYNONYMS");
export const GLOSSARY = glossaryArray(semanticsSource);

export function normalizeComment(text) {
  return [...String(text ?? "")]
    .filter((ch) => /[\p{L}\p{N}]/u.test(ch))
    .map((ch) => (/[A-Za-z]/.test(ch) ? ch.toLowerCase() : ch))
    .join("");
}

export function normalizeSemantics(text) {
  return [...String(text ?? "")]
    .filter((ch) => /[\u4e00-\u9fa5]/.test(ch) || /[0-9A-Za-z]/.test(ch))
    .map((ch) => (/[A-Za-z]/.test(ch) ? ch.toLowerCase() : ch))
    .join("");
}

export function canon(text) {
  let value = normalizeSemantics(text);
  for (const [from, to] of SYNONYMS) {
    if (value.includes(from)) {
      value = value.split(from).join(to);
    }
  }
  return value;
}

export function translate(english) {
  const key = normalizeSemantics(english);
  return GLOSSARY.find((entry) => entry.key === key) ?? null;
}

export function isVerifiedTranslationPair(left, right) {
  const leftKey = normalizeSemantics(left);
  const rightKey = normalizeSemantics(right);
  if (!leftKey || !rightKey || leftKey === rightKey) {
    return false;
  }
  const leftEntry = translate(leftKey);
  if (leftEntry && leftEntry.verified && canon(leftEntry.zh) === canon(rightKey)) {
    return true;
  }
  const rightEntry = translate(rightKey);
  if (rightEntry && rightEntry.verified && canon(rightEntry.zh) === canon(leftKey)) {
    return true;
  }
  return false;
}

export function isGenericComment(normalized) {
  return GENERIC_WORDS.includes(normalized);
}

export function isGenericIdentifierName(name) {
  const normalized = normalizeComment(name);
  return GENERIC_IDENTIFIER_NAMES.some((candidate) => normalizeComment(candidate) === normalized);
}

export function isGenericIdentifierComment(normalized) {
  return GENERIC_IDENTIFIER_COMMENTS.includes(normalized);
}

function find(parent, index) {
  let current = index;
  while (parent[current] !== current) {
    parent[current] = parent[parent[current]];
    current = parent[current];
  }
  return current;
}

function union(parent, left, right) {
  const leftRoot = find(parent, left);
  const rightRoot = find(parent, right);
  if (leftRoot !== rightRoot) {
    parent[rightRoot] = leftRoot;
  }
}

export function mergeMeanings(name, meanings) {
  const count = meanings.length;
  const parent = [...Array(count).keys()];
  const genericIdentifier = isGenericIdentifierName(name);
  for (let left = 0; left < count; left += 1) {
    for (let right = left + 1; right < count; right += 1) {
      const sameIdentifier =
        genericIdentifier &&
        isGenericIdentifierComment(meanings[left][0]) &&
        isGenericIdentifierComment(meanings[right][0]);
      if (sameIdentifier || isVerifiedTranslationPair(meanings[left][0], meanings[right][0])) {
        union(parent, left, right);
      }
    }
  }
  const merged = [];
  const rootSlot = new Map();
  meanings.forEach(([key, members], index) => {
    const root = find(parent, index);
    const slot = rootSlot.get(root);
    if (slot === undefined) {
      rootSlot.set(root, merged.length);
      merged.push([key, [...members]]);
      return;
    }
    merged[slot][1].push(...members);
  });
  return merged;
}

export function mergedMeaningGroups(name, comments) {
  const order = [];
  const buckets = new Map();
  comments.forEach((comment, index) => {
    const normalized = normalizeComment(comment);
    if (!normalized || isGenericComment(normalized)) {
      return;
    }
    if (!buckets.has(normalized)) {
      order.push(normalized);
      buckets.set(normalized, []);
    }
    buckets.get(normalized).push(index);
  });
  const meanings = order.map((key) => [key, buckets.get(key) ?? []]);
  return mergeMeanings(name, meanings).map(([key, indices]) => {
    const forms = [];
    for (const index of indices) {
      const raw = comments[index];
      if (!forms.includes(raw)) {
        forms.push(raw);
      }
    }
    return { key, forms, indices };
  });
}

export function sourceComment(mapping) {
  const hit = (mapping.evidence ?? []).find((entry) => {
    const kind = String(entry.kind ?? "").toLowerCase();
    return kind.includes("comment") || String(entry.kind ?? "").includes("注释");
  });
  const summary = String(hit?.summary ?? "").trim();
  if (!summary || summary.includes("数据特征缺失")) {
    return "";
  }
  return summary;
}

export function sourceCommentWording(mapping) {
  const draft = mapping.draft;
  if (draft && (draft.rule === "source_comment" || draft.rule === "english_echo")) {
    const text = String(draft.comment ?? "").trim();
    if (text) {
      return text;
    }
  }
  return sourceComment(mapping);
}

export function captureFieldName(summary) {
  const marker = "字段名";
  const at = String(summary ?? "").indexOf(marker);
  if (at < 0) {
    return null;
  }
  const rest = String(summary).slice(at + marker.length).replace(/^\s+/, "");
  let name = "";
  for (const ch of rest) {
    if (!/[0-9A-Za-z_-]/.test(ch)) {
      break;
    }
    name += ch;
  }
  return name.length ? name : null;
}

export function groupComment(mapping) {
  const draft = mapping.draft;
  if (draft && draft.state === "prefill") {
    const text = String(draft.comment ?? "").trim();
    if (text) {
      return text;
    }
  }
  const hit = (mapping.evidence ?? []).find((entry) => {
    const kind = String(entry.kind ?? "").toLowerCase();
    return kind.includes("comment") || String(entry.kind ?? "").includes("注释");
  });
  const summary = String(hit?.summary ?? "").trim();
  if (!summary || summary.includes("数据特征缺失")) {
    return "";
  }
  const normalized = [...summary.toLowerCase()].filter((ch) => /[0-9a-z]/.test(ch) || /[\u4e00-\u9fa5]/.test(ch)).join("");
  const columnNorm = [...String(mapping.field?.column ?? "").toLowerCase()].filter((ch) => /[0-9a-z]/.test(ch)).join("");
  if (normalized && normalized === columnNorm) {
    return "";
  }
  return summary;
}
