import type {
  EvidenceRef,
  LineageEdge,
  LineageGraph,
  LineageReviewAction,
  LineageVerificationStatus,
} from "../api";
import type { LineageTableRow } from "./useLineageGraph";

export const MAX_FILES = 50;
export const MAX_FILE_BYTES = 10 * 1024 * 1024;
export const FALLBACK_LIMIT = 80;

export const STATUS_ICONS: Record<LineageVerificationStatus, string> = {
  parsed: "check",
  inferred: "sparkles",
  review_required: "issue",
  accepted: "check",
  rejected: "close",
  superseded: "close",
};

export const REVIEW_TITLE_KEYS: Record<LineageReviewAction, string> = {
  accept: "lineageReviewAcceptTitle",
  reject: "lineageReviewRejectTitle",
  reopen: "lineageReviewReopenTitle",
};

export const REVIEW_CONFIRM_KEYS: Record<LineageReviewAction, string> = {
  accept: "lineageReviewConfirmAccept",
  reject: "lineageReviewConfirmReject",
  reopen: "lineageReviewConfirmReopen",
};

export const REVIEW_DONE_KEYS: Record<LineageReviewAction, string> = {
  accept: "lineageReviewAccepted",
  reject: "lineageReviewRejected",
  reopen: "lineageReviewReopened",
};

export const REVIEW_BODY_KEYS: Record<LineageReviewAction, string> = {
  accept: "lineageReviewAcceptBody",
  reject: "lineageReviewRejectBody",
  reopen: "lineageReviewReopenBody",
};

export function createLineageLabels(t: (key: string, ...args: unknown[]) => string) {
  const keyOrRaw = (prefix: string, value: string | null | undefined): string => {
    const raw = (value ?? "").trim();
    if (!raw) return "—";
    const key = `${prefix}_${raw.toLowerCase()}`;
    const text = t(key);
    return text === key ? raw : text;
  };
  return {
    relationLabel: (v: string) => keyOrRaw("lineageRelation", v),
    transformLabel: (v: string | null) => keyOrRaw("lineageTransform", v ?? "unknown"),
    evidenceLabel: (v: string) => keyOrRaw("lineageEvidence", v),
    confidenceLabel: (v: string) => keyOrRaw("lineageConfidence", v),
    statusLabel: (v: LineageVerificationStatus) => keyOrRaw("lineageStatus", v),
    kindLabel: (v: string) => keyOrRaw("lineageKind", v),
    originLabel: (v: string) => keyOrRaw("lineageOrigin", v),
    severityLabel: (v: string) => keyOrRaw("lineageSeverity", v),
    statusIcon: (v: LineageVerificationStatus) => STATUS_ICONS[v] ?? "dot",
  };
}

export function formatEdgeEndLabel(
  edge: LineageEdge,
  side: "source" | "target",
  nodeNames: Map<string, string>,
): string {
  const nodeId = side === "source" ? edge.source_node_id : edge.target_node_id;
  const base = nodeNames.get(nodeId) ?? nodeId;
  const fieldId = side === "source" ? edge.source_field_id : edge.target_field_id;
  return fieldId ? `${base}.${fieldId}` : base;
}

export function formatEvidenceRefLabel(
  ref: EvidenceRef,
  fileNameById: Map<string, string>,
  t: (key: string, ...args: unknown[]) => string,
): string {
  const name = fileNameById.get(ref.file_id) ?? ref.file_id;
  if (ref.end_line > ref.start_line) {
    return t("lineageEvidenceRange", name, ref.start_line, ref.end_line);
  }
  return t("lineageEvidenceLine", name, ref.start_line);
}

export function formatIssueWhere(
  fileId: string | null,
  line: number | null,
  fileNameById: Map<string, string>,
  t: (key: string, ...args: unknown[]) => string,
): string {
  if (!fileId) return "";
  const name = fileNameById.get(fileId) ?? fileId;
  return line === null ? name : t("lineageIssueWhere", name, line);
}

export function triggerBrowserDownload(fileName: string, content: string, mime: string): void {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = fileName;
  document.body.appendChild(link);
  link.click();
  document.body.removeChild(link);
  window.setTimeout(() => URL.revokeObjectURL(url), 4000);
}

export function buildBranchesCsv(rows: LineageTableRow[]): string {
  const esc = (v: string) => `"${v.replace(/"/g, '""')}"`;
  const header = ["branch", "source_table", "source_layer", "relation", "script", "target_table", "target_layer", "status", "problems"];
  const lines = [
    header.join(","),
    ...rows.map((r) =>
      [
        r.branchLabel,
        r.sourceName,
        r.sourceLayer,
        r.edge.relation_type,
        r.scriptLabel,
        r.targetName,
        r.targetLayer,
        r.edge.verification_status,
        r.problems.join(" | "),
      ]
        .map(esc)
        .join(","),
    ),
  ];
  return "\uFEFF" + lines.join("\n");
}

export function computeBatchConfirmableEdges(
  graph: LineageGraph | null,
  canvasMode: "table" | "viewer" | "flow" | "swimlane",
  filteredTableRows: LineageTableRow[],
): LineageEdge[] {
  if (!graph) return [];
  const excluded = new Set(["accepted", "rejected", "superseded"]);
  if (canvasMode === "table") {
    return filteredTableRows
      .filter((r) => !r.problems.length && !excluded.has(r.edge.verification_status))
      .map((r) => r.edge);
  }
  const conflictIds = new Set(
    graph.issues
      .filter((i) => i.severity !== "info" && i.edge_id && /conflict|ambig|cycle/i.test(i.code))
      .map((i) => i.edge_id!),
  );
  return graph.edges.filter((e) => !conflictIds.has(e.id) && !excluded.has(e.verification_status));
}

export async function readPickedFiles(
  picked: File[],
  currentCount: number,
  t: (key: string, ...args: unknown[]) => string,
): Promise<{ added: { name: string; content: string }[]; errorMessage: string }> {
  const added: { name: string; content: string }[] = [];
  const skipped: string[] = [];
  for (const [idx, file] of picked.entries()) {
    if (currentCount + added.length >= MAX_FILES) {
      for (const rest of picked.slice(idx)) {
        skipped.push(t("lineageSkippedItem", rest.name, t("lineageSkipReasonTooMany", MAX_FILES)));
      }
      break;
    }
    if (file.size > MAX_FILE_BYTES) {
      skipped.push(t("lineageSkippedItem", file.name, t("lineageSkipReasonTooLarge")));
      continue;
    }
    let content = "";
    try {
      content = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(typeof reader.result === "string" ? reader.result : "");
        reader.onerror = () => reject(reader.error ?? new Error("read failed"));
        reader.readAsText(file);
      });
    } catch {
      skipped.push(t("lineageSkippedItem", file.name, t("lineageSkipReasonReadFailed")));
      continue;
    }
    if (!content.trim()) {
      skipped.push(t("lineageSkippedItem", file.name, t("lineageSkipReasonEmpty")));
      continue;
    }
    added.push({ name: file.name, content });
  }
  const errorMessage = skipped.length
    ? t("lineageSkippedSummary", skipped.length, skipped.join(t("lineageSkippedJoin")))
    : "";
  return { added, errorMessage };
}
