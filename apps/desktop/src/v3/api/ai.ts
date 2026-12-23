import { invoke } from "../../tauri";

export type AiErrorCode =
  | "canceled"
  | "unauthorized"
  | "forbidden"
  | "not_found"
  | "rate_limited"
  | "timeout"
  | "network"
  | "bad_response"
  | "rejected"
  | "not_configured"
  | "invalid_input"
  | "feature_disabled"
  | "request_failed"
  | "internal";

export interface AiErrorPayload {
  code: AiErrorCode;
  message: string;
  hint_key: string;
}

export function parseAiError(reason: unknown): AiErrorPayload | null {
  const raw =
    typeof reason === "string" ? reason : reason instanceof Error ? reason.message : "";
  const text = raw.trim();
  if (!text.startsWith("{")) {
    return null;
  }
  try {
    const parsed = JSON.parse(text) as Partial<AiErrorPayload>;
    if (typeof parsed.code !== "string" || typeof parsed.message !== "string") {
      return null;
    }
    return {
      code: parsed.code as AiErrorCode,
      message: parsed.message,
      hint_key: typeof parsed.hint_key === "string" ? parsed.hint_key : "",
    };
  } catch {
    return null;
  }
}

export interface AiConfigView {
  feature_enabled: boolean;
  kind: string;
  base_url: string | null;
  model: string | null;
  has_key: boolean;
  key_hint: string;
  lineage_enabled: boolean;
  config_warning: string | null;
}

export function aiConfigGet(): Promise<AiConfigView> {
  return invoke<AiConfigView>("ai_config_get", {});
}

export function aiConfigSave(input: {
  kind: string;
  base_url: string | null;
  model: string | null;
  api_key: string | null;
  lineage_enabled: boolean;
}): Promise<AiConfigView> {
  return invoke<AiConfigView>("ai_config_save", { input });
}

export interface AiProbeView {
  ok: boolean;
  provider: string;
  model: string;
  latency_ms: number;
  reply: string;
}

export interface AiModelsView {
  models: string[];
  provider: string;
}

export function aiModels(): Promise<AiModelsView> {
  return invoke<AiModelsView>("ai_models", {});
}

export function aiModelsDraft(input: AiProbeDraftInput): Promise<AiModelsView> {
  return invoke<AiModelsView>("ai_models_draft", { input });
}

export function aiProbe(): Promise<AiProbeView> {
  return invoke<AiProbeView>("ai_probe", {});
}

export interface AiProbeDraftInput {
  kind: string;
  base_url: string | null;
  model: string | null;
  api_key: string | null;
}

export function aiProbeDraft(input: AiProbeDraftInput): Promise<AiProbeView> {
  return invoke<AiProbeView>("ai_probe_draft", { input });
}

export interface LineageEdgeView {
  source: string;
  target: string;
  relation: string;
  evidence: string;
  confidence: number | null;
  note: string;
}

export interface LineageNodeView {
  name: string;
  role: string;
  note: string;
}

export interface LineageFileView {
  name: string;
  chars: number;
  truncated: boolean;
}

export interface AiLineageView {
  summary: string;
  edges: LineageEdgeView[];
  nodes: LineageNodeView[];
  warnings: string[];
  files: LineageFileView[];
  truncated: boolean;
  provider: string;
  model: string;
}

export function aiLineageAnalyze(input: {
  files: { name: string; content: string }[];
}): Promise<AiLineageView> {
  return invoke<AiLineageView>("ai_lineage_analyze", { input });
}

export interface AiExplainView {
  explanation: string;
  suggested_action: string;
  confidence: number | null;
  provider: string;
  model: string;
}

export function aiExplainIssue(input: {
  project_root: string;
  field_name: string;
  kind?: string | null;
  severity?: string | null;
  issue_id?: string | null;
}): Promise<AiExplainView> {
  return invoke<AiExplainView>("ai_explain_issue", {
    input: {
      project_root: input.project_root,
      field_name: input.field_name,
      kind: input.kind ?? null,
      severity: input.severity ?? null,
      issue_id: input.issue_id ?? null,
    },
  });
}

export interface AiDraftView {
  table: string;
  column: string;
  comment: string;
  basis: string;
  confidence: number | null;
  status: string;
}

export interface AiDraftResult {
  drafts: AiDraftView[];
  skipped: number;
  provider: string;
  model: string;
  requested: number;
}

export function aiDraftComments(input: {
  project_root: string;
  table?: string | null;
  limit?: number;
}): Promise<AiDraftResult> {
  return invoke<AiDraftResult>("ai_draft_comments", {
    input: { project_root: input.project_root, table: input.table ?? null, limit: input.limit ?? 20 },
  });
}

export interface AiAcceptView {
  note: string;
  table: string;
  column: string;
}

export function aiDraftAccept(input: {
  project_root: string;
  table: string;
  column: string;
}): Promise<AiAcceptView> {
  return invoke<AiAcceptView>("ai_draft_accept", { input });
}

export interface AiAcceptBatchView {
  accepted: number;
  skipped: number;
  tables: string[];
}

export function aiDraftAcceptBatch(input: {
  project_root: string;
  table?: string | null;
  limit?: number;
}): Promise<AiAcceptBatchView> {
  return invoke<AiAcceptBatchView>("ai_draft_accept_batch", { input });
}

export function aiDraftReject(input: { project_root: string; table: string; column: string }): Promise<number> {
  return invoke<number>("ai_draft_reject", { input });
}
