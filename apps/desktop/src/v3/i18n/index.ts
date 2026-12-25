import { EN_COMMON, ZH_COMMON, modifierKey } from "./common.ts";
import { EN_OVERVIEW, ZH_OVERVIEW } from "./overview.ts";
import { EN_TABLE, ZH_TABLE } from "./table.ts";
import { EN_ISSUES, ZH_ISSUES } from "./issues.ts";
import { EN_LINEAGE, ZH_LINEAGE } from "./lineage.ts";
import { EN_SEMANTIC, ZH_SEMANTIC } from "./semantic.ts";
import { EN_SETTINGS, ZH_SETTINGS } from "./settings.ts";
import { EN_STUDIO, ZH_STUDIO } from "./studio.ts";

export type Lang = "zh" | "en";

export { modifierKey };

type Entry = string | ((...args: never[]) => string);
type Dict = Record<string, Entry>;

const ZH: Dict = {
  ...ZH_COMMON,
  ...ZH_OVERVIEW,
  ...ZH_TABLE,
  ...ZH_ISSUES,
  ...ZH_LINEAGE,
  ...ZH_SEMANTIC,
  ...ZH_SETTINGS,
  ...ZH_STUDIO,
};

const EN: Dict = {
  ...EN_COMMON,
  ...EN_OVERVIEW,
  ...EN_TABLE,
  ...EN_ISSUES,
  ...EN_LINEAGE,
  ...EN_SEMANTIC,
  ...EN_SETTINGS,
  ...EN_STUDIO,
};

const DICTS: Record<Lang, Dict> = { zh: ZH, en: EN };

function callEntry(entry: (...args: never[]) => string, args: unknown[]): string {
  return (entry as (...values: unknown[]) => string)(...args);
}

function formatTemplate(template: string, args: unknown[]): string {
  if (!args.length || !template.includes("{")) return template;
  return template.replace(/\{(\d+)\}/g, (match, index: string) => {
    const pos = Number(index);
    return pos < args.length && args[pos] !== undefined && args[pos] !== null
      ? String(args[pos])
      : match;
  });
}

export function translate(lang: Lang, key: string, ...args: unknown[]): string {
  const entry = DICTS[lang][key];
  if (entry === undefined) {
    const fallback = DICTS.zh[key];
    if (typeof fallback === "function") return callEntry(fallback, args);
    return fallback ? formatTemplate(fallback, args) : key;
  }
  return typeof entry === "function" ? callEntry(entry, args) : formatTemplate(entry, args);
}

export function englishLeaks(): string[] {
  const leaks: string[] = [];
  for (const [key, value] of Object.entries(EN)) {
    if (key === "settingLangZh") continue;
    const text = typeof value === "function" ? callEntry(value, [2]) : value;
    if (/[\u4e00-\u9fff]/.test(text)) leaks.push(`${key}: ${text}`);
  }
  return leaks;
}

export function hasKey(key: string): boolean {
  return key in ZH && key in EN;
}

const HTML_LANG: Record<Lang, string> = { zh: "zh-CN", en: "en" };

export function htmlLang(lang: Lang): string {
  return HTML_LANG[lang] ?? HTML_LANG.zh;
}

const ISSUE_KIND_KEYS: Record<string, string> = {
  same_name_different_meaning: "issueKindSameNameDifferentMeaning",
  same_comment_different_data: "issueKindSameCommentDifferentData",
  semantic_mismatch: "issueKindSemanticMismatch",
  metric_conflict: "issueKindMetricConflict",
  missing_mapping: "issueKindMissingMapping",
  sql_parse_failure: "issueKindSqlParseFailure",
};

export function issueKindKey(kind: string): string {
  return ISSUE_KIND_KEYS[kind] ?? "issueKindOther";
}

const OBJECT_KIND_KEYS: Record<string, string> = {
  table: "objectKind_table",
  view: "objectKind_view",
  temp: "objectKind_temp",
  bak: "objectKind_bak",
};

export function objectKindKey(kind: string): string {
  return OBJECT_KIND_KEYS[kind] ?? "objectKind_other";
}

const SEMANTIC_SKIP_KEYS: Record<string, string> = {
  primary_key: "semanticSkip_primary_key",
  uuid: "semanticSkip_uuid",
  identifier: "semanticSkip_identifier",
  time: "semanticSkip_time",
  max_tables: "semanticSkip_max_tables",
};

export function semanticSkipKey(reason: string): string {
  return SEMANTIC_SKIP_KEYS[reason] ?? "semanticSkip_other";
}

const PATROL_NOTIFY_KEYS: Record<string, string> = {
  send: "patrolNotifySend",
  sent: "patrolNotifySend",
  skip: "patrolNotifySkip",
  skipped: "patrolNotifySkip",
  none: "patrolNotifyNone",
  failed: "patrolNotifyFailed",
  error: "patrolNotifyFailed",
};

export function patrolDecisionLabel(lang: Lang, value: string): string {
  const raw = String(value ?? "").trim();
  if (!raw) return translate(lang, "patrolNotifyNone");
  const key = PATROL_NOTIFY_KEYS[raw.toLowerCase()];
  return key ? translate(lang, key) : raw;
}

export function patrolGitLabel(lang: Lang, value: string): string {
  const raw = String(value ?? "").trim();
  if (!raw) return translate(lang, "patrolGitDisabled");
  const lower = raw.toLowerCase();
  if (lower === "disabled" || lower.endsWith(": disabled")) return translate(lang, "patrolGitDisabled");
  const skipped = raw.match(/skipped\s*\((.+)\)\s*$/i);
  if (lower === "skipped" || skipped) return translate(lang, "patrolGitSkipped", skipped?.[1] ?? "");
  const committed = raw.match(/^git commit:\s*([0-9a-f]{4,})$/i);
  if (committed) return translate(lang, "patrolGitCommitted", committed[1]);
  if (lower === "committed") return translate(lang, "patrolGitCommitted", "");
  return raw;
}
