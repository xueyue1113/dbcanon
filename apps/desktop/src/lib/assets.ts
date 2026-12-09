import type { AssetCounts, AssetFile, GapEntry, GapReport } from "../types";

export const GAP_KIND_LABELS: Record<string, string> = {
  missing_table_comment: "对象缺注释",
  missing_column_comment: "字段缺注释",
  duplicate_table_name: "同名对象重复",
  cross_table_field_name: "字段名跨表同名",
  sql_parse_failure: "SQL 解析失败",
  source_failure: "来源读取失败",
  metric_conflict: "指标口径冲突",
  same_comment_different_data: "注释相同数据不同",
  same_name_different_meaning: "同名不同含义",
  other_issue: "其他问题",
};

const SEVERITY_RANK: Record<string, number> = {
  critical: 4,
  high: 3,
  medium: 2,
  warn: 2,
  low: 1,
  info: 0,
};

const SEVERITY_LABELS: Record<string, string> = {
  critical: "严重",
  high: "高",
  medium: "中",
  low: "低",
};

export function gapKindLabel(kind: string): string {
  return GAP_KIND_LABELS[kind] ?? kind.replace(/_/g, " ");
}

export function severityLabel(severity: string): string {
  return SEVERITY_LABELS[severity.toLowerCase()] ?? severity;
}

function severityRank(severity: string): number {
  return SEVERITY_RANK[severity.toLowerCase()] ?? 0;
}

export interface TableDoc {
  name: string;
  path: string;
  bytes: number;
}

export interface KnowledgeTree {
  present: { readme: boolean; navigation: boolean; dictionary: boolean; gaps: boolean };
  docs: TableDoc[];
  tables: TableDoc[];
  tableCount: number;
}

export interface GapGroups {
  actionable: GapEntry[];
  review: GapEntry[];
  actionableCount: number;
  reviewCount: number;
  total: number;
}

export interface FieldCoverage {
  total: number;
  commented: number;
  missing: number;
  percent: number | null;
}

export interface GapBrief {
  actionableKnown: number;
  reviewKnown: number;
}

export function defaultAssetsOutDir(projectRoot: string): string {
  const root = projectRoot.trim().replace(/[\\/]+$/, "");
  if (!root) return "";
  return `${root}/assets`;
}

export function fieldCommentCoverage(counts: AssetCounts): FieldCoverage {
  const total = counts.fields;
  const commented = counts.commented_fields;
  const missing = counts.missing_field_comments;
  const percent = total > 0 ? Math.round((commented / total) * 100) : null;
  return { total, commented, missing, percent };
}

export function knowledgeTree(files: AssetFile[]): KnowledgeTree {
  const docs: TableDoc[] = [];
  const tables: TableDoc[] = [];
  for (const file of files) {
    const path = file.path.replace(/\\/g, "/");
    if (!path.startsWith("knowledge/")) continue;
    const rest = path.slice("knowledge/".length);
    if (rest.startsWith("tables/") && rest.endsWith(".md")) {
      tables.push({ name: rest.slice("tables/".length, -3), path, bytes: file.bytes });
    } else if (rest.length > 0 && !rest.includes("/")) {
      docs.push({ name: rest, path, bytes: file.bytes });
    }
  }
  docs.sort((left, right) => (left.name < right.name ? -1 : left.name > right.name ? 1 : 0));
  tables.sort((left, right) => (left.name < right.name ? -1 : left.name > right.name ? 1 : 0));
  const names = new Set(docs.map((doc) => doc.name));
  return {
    present: {
      readme: names.has("README.md"),
      navigation: names.has("NAVIGATION.md"),
      dictionary: names.has("dictionary.md"),
      gaps: names.has("gaps.md"),
    },
    docs,
    tables,
    tableCount: tables.length,
  };
}

export function filterTableDocs(docs: TableDoc[], term: string): TableDoc[] {
  const needle = term.trim().toLowerCase();
  if (!needle) return docs;
  return docs.filter((doc) => doc.name.toLowerCase().includes(needle));
}

export function splitGaps(report: GapReport | null | undefined): GapGroups {
  const sortEntries = (list: GapEntry[]): GapEntry[] =>
    [...list].sort(
      (left, right) =>
        severityRank(right.severity) - severityRank(left.severity)
        || left.kind.localeCompare(right.kind)
        || left.subject.localeCompare(right.subject),
    );
  const actionable = sortEntries(report?.actionable ?? []);
  const review = sortEntries(report?.review ?? []);
  return {
    actionable,
    review,
    actionableCount: actionable.length,
    reviewCount: review.length,
    total: actionable.length + review.length,
  };
}

export function manifestGapBrief(counts: AssetCounts): GapBrief {
  return {
    actionableKnown: counts.missing_table_comments + counts.missing_field_comments,
    reviewKnown: counts.cross_table_field_names,
  };
}

export function gapsCopyText(entries: GapEntry[]): string {
  return entries
    .map((entry) => {
      const suffix = entry.count > 1 ? `（${entry.count} 项）` : "";
      return `- [${severityLabel(entry.severity)}] ${gapKindLabel(entry.kind)}｜${entry.subject}：${entry.detail}${suffix}`;
    })
    .join("\n");
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "-";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export class AssetsTimeoutError extends Error {
  constructor() {
    super("assets generation timed out");
    this.name = "AssetsTimeoutError";
  }
}

export function withTimeout<T>(promise: Promise<T>, ms: number): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new AssetsTimeoutError()), ms);
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (reason) => {
        clearTimeout(timer);
        reject(reason);
      },
    );
  });
}


export function isHumanAssetFile(path: string): boolean {
  const normalized = path.replace(/\\/g, "/").toLowerCase();
  if (normalized.startsWith("knowledge/")) return true;
  if (normalized.endsWith(".csv")) return true;
  return normalized === "gaps.md" || normalized === "field-inventory.md";
}

export function humanAssetFiles(files: AssetFile[]): AssetFile[] {
  return files.filter((file) => isHumanAssetFile(file.path));
}