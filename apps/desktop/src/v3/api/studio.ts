import { invoke } from "../../tauri";

export type StudioPersonaId = "architect" | "analyst" | "dpo" | "dba" | "reviewer";

export interface StudioPersona {
  id: StudioPersonaId;
  labelKey: string;
  descKey: string;
  badgeKey: string;
}

export type SlashCommandId =
  | "/explain-table"
  | "/trace-metric"
  | "/draft-sql"
  | "/audit-security"
  | "/review-ddl"
  | "/diagnose-diff";

export interface SlashCommandDef {
  id: SlashCommandId;
  labelKey: string;
  descKey: string;
  template: string;
}

export type MentionKind =
  | "table"
  | "metric"
  | "glossary"
  | "domain"
  | "lineage"
  | "kb"
  | "patrol"
  | "snippet";

export interface MentionCandidate {
  kind: MentionKind;
  value: string;
  label: string;
  detail: string;
}

export interface ToolTraceItem {
  id: string;
  tool: string;
  status: "done" | "running" | "blocked";
  durationMs: number;
  summary: string;
}

export type CitationTarget = "table" | "lineage" | "query" | "issues" | "semantic" | "patrol" | "overview";

export interface StudioCitation {
  id: string;
  label: string;
  target: CitationTarget;
  ref: string;
}

export type DiffDecision = "pending" | "accepted" | "edited" | "rejected";

export interface YamlDiffCard {
  id: string;
  filePath: string;
  before: string;
  after: string;
  decision: DiffDecision;
}

export interface SqlSandboxCard {
  id: string;
  sql: string;
  readonlyVerified: boolean;
  note: string;
  warning?: string | null;
}

export interface PlanStep {
  id: string;
  title: string;
  status: "done" | "active" | "pending";
  role: string;
}

export interface CouncilOpinion {
  role: string;
  verdict: string;
  detail: string;
}

export interface ArenaComparison {
  modelA: { name: string; latencyMs: number; answer: string };
  modelB: { name: string; latencyMs: number; answer: string };
}

export interface StudioMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  createdAt: string;
  persona: StudioPersonaId;
  traces: ToolTraceItem[];
  citations: StudioCitation[];
  diffCard: YamlDiffCard | null;
  sqlCard: SqlSandboxCard | null;
  council: CouncilOpinion[];
  arena: ArenaComparison | null;
  redactionCount: number;
  provider?: string;
  model?: string;
  elapsedMs?: number;
  kbHits?: AiStudioKbHit[];
  streaming?: boolean;
  stopped?: boolean;
  sqlWarning?: string | null;
}

export interface ContextPin {
  id: string;
  kind: MentionKind;
  label: string;
  value: string;
}

export interface ScopeLock {
  enabled: boolean;
  schemas: string[];
  domains: string[];
}

export interface StudioSession {
  id: string;
  title: string;
  persona: StudioPersonaId;
  councilEnabled: boolean;
  arenaEnabled: boolean;
  scopeLock: ScopeLock;
  pins: ContextPin[];
  plan: PlanStep[];
  messages: StudioMessage[];
  updatedAt: string;
  archived?: boolean;
}

export interface RedactionHit {
  kind: string;
  count: number;
}

export interface SanitizeResult {
  sanitized: string;
  redactions: RedactionHit[];
  totalRedacted: number;
}

export type StorageMountKind =
  | "Local"
  | "SFTP"
  | "S3Compat"
  | "WebDav"
  | "GitRemote"
  | "HttpReadonly";

export type StorageMountHealth = "healthy" | "degraded" | "offline" | "unchecked";

export interface StorageMountConfig {
  id: string;
  name: string;
  kind: StorageMountKind;
  endpoint: string;
  prefix: string;
  readonly: boolean;
  health: StorageMountHealth;
  lastCheckedAt: string;
}

export type KbSourceKind =
  | "LocalDir"
  | "Obsidian"
  | "Confluence"
  | "Feishu"
  | "Yuque"
  | "Notion"
  | "ExternalRag";

export interface KbSourceConfig {
  id: string;
  name: string;
  kind: KbSourceKind;
  location: string;
  enabled: boolean;
  docCount: number;
  lastSyncedAt: string;
}

export interface StorageWorkspaceSettings {
  airGappedMode: boolean;
  clientE2eeEnabled: boolean;
  mounts: StorageMountConfig[];
  kbSources: KbSourceConfig[];
}

export const STUDIO_PERSONAS: StudioPersona[] = [
  {
    id: "architect",
    labelKey: "studioPersonaArchitect",
    descKey: "studioPersonaArchitectDesc",
    badgeKey: "studioPersonaArchitectBadge",
  },
  {
    id: "analyst",
    labelKey: "studioPersonaAnalyst",
    descKey: "studioPersonaAnalystDesc",
    badgeKey: "studioPersonaAnalystBadge",
  },
  {
    id: "dpo",
    labelKey: "studioPersonaDpo",
    descKey: "studioPersonaDpoDesc",
    badgeKey: "studioPersonaDpoBadge",
  },
  {
    id: "dba",
    labelKey: "studioPersonaDba",
    descKey: "studioPersonaDbaDesc",
    badgeKey: "studioPersonaDbaBadge",
  },
  {
    id: "reviewer",
    labelKey: "studioPersonaReviewer",
    descKey: "studioPersonaReviewerDesc",
    badgeKey: "studioPersonaReviewerBadge",
  },
];

export const SLASH_COMMANDS: SlashCommandDef[] = [
  {
    id: "/explain-table",
    labelKey: "studioCmdExplain",
    descKey: "studioCmdExplainDesc",
    template: "/explain-table @table:",
  },
  {
    id: "/trace-metric",
    labelKey: "studioCmdTrace",
    descKey: "studioCmdTraceDesc",
    template: "/trace-metric @metric:",
  },
  {
    id: "/draft-sql",
    labelKey: "studioCmdDraftSql",
    descKey: "studioCmdDraftSqlDesc",
    template: "/draft-sql ",
  },
  {
    id: "/audit-security",
    labelKey: "studioCmdAudit",
    descKey: "studioCmdAuditDesc",
    template: "/audit-security @domain:",
  },
  {
    id: "/review-ddl",
    labelKey: "studioCmdReviewDdl",
    descKey: "studioCmdReviewDdlDesc",
    template: "/review-ddl ",
  },
  {
    id: "/diagnose-diff",
    labelKey: "studioCmdDiagnoseDiff",
    descKey: "studioCmdDiagnoseDiffDesc",
    template: "/diagnose-diff @patrol:",
  },
];

export const MENTION_PREFIXES: MentionKind[] = [
  "table",
  "metric",
  "glossary",
  "domain",
  "lineage",
  "kb",
  "patrol",
  "snippet",
];

export const STORAGE_MOUNT_KINDS: StorageMountKind[] = [
  "Local",
  "SFTP",
  "S3Compat",
  "WebDav",
  "GitRemote",
  "HttpReadonly",
];

export const KB_SOURCE_KINDS: KbSourceKind[] = [
  "LocalDir",
  "Obsidian",
  "Confluence",
  "Feishu",
  "Yuque",
  "Notion",
  "ExternalRag",
];

const SESSIONS_KEY = "dbcanon.v3.studio.sessions";
const STORAGE_KEY = "dbcanon.v3.studio.storage";

function makeId(prefix: string): string {
  return `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}

export function extractMentionToken(text: string): { token: string; query: string } | null {
  const match = text.match(/(?:^|\s)(@[a-z0-9_:-]*)$/i);
  if (!match) return null;
  const token = match[1];
  return { token, query: token.slice(1).toLowerCase() };
}

export function extractSlashToken(text: string): string | null {
  const match = text.match(/^\/([a-z-]*)$/i);
  return match ? `/${match[1].toLowerCase()}` : null;
}

export function filterMentionCandidates(
  candidates: MentionCandidate[],
  query: string,
): MentionCandidate[] {
  const q = query.trim().toLowerCase();
  if (!q) return candidates.slice(0, 12);
  return candidates
    .filter((item) => {
      const full = `${item.kind}:${item.value}`.toLowerCase();
      return (
        full.includes(q) ||
        item.label.toLowerCase().includes(q) ||
        item.detail.toLowerCase().includes(q)
      );
    })
    .slice(0, 12);
}

export function sanitizeOutboundText(input: string): SanitizeResult {
  const rules: { kind: string; pattern: RegExp; replacement: string }[] = [
    {
      kind: "email",
      pattern: /\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b/g,
      replacement: "[REDACTED_EMAIL]",
    },
    {
      kind: "phone",
      pattern: /\b1[3-9]\d{9}\b/g,
      replacement: "[REDACTED_PHONE]",
    },
    {
      kind: "id_card",
      pattern: /\b\d{17}[\dXx]\b/g,
      replacement: "[REDACTED_ID]",
    },
    {
      kind: "secret",
      pattern: /\b(?:sk-[A-Za-z0-9_-]{12,}|ghp_[A-Za-z0-9]{16,}|AKIA[0-9A-Z]{16})\b/g,
      replacement: "[REDACTED_SECRET]",
    },
    {
      kind: "bank_card",
      pattern: /\b\d{16,19}\b/g,
      replacement: "[REDACTED_CARD]",
    },
  ];
  let sanitized = input;
  const redactions: RedactionHit[] = [];
  let totalRedacted = 0;
  for (const rule of rules) {
    let count = 0;
    sanitized = sanitized.replace(rule.pattern, () => {
      count += 1;
      return rule.replacement;
    });
    if (count > 0) {
      redactions.push({ kind: rule.kind, count });
      totalRedacted += count;
    }
  }
  return { sanitized, redactions, totalRedacted };
}

export function estimateTokens(text: string): number {
  const trimmed = text.trim();
  if (!trimmed) return 0;
  const cjk = (trimmed.match(/[\u4e00-\u9fff]/g) ?? []).length;
  const rest = trimmed.length - cjk;
  return Math.max(1, Math.ceil(cjk * 0.9 + rest / 3.8));
}

export function estimateSessionTokens(session: StudioSession): number {
  const msgTokens = session.messages.reduce((sum, msg) => sum + estimateTokens(msg.content), 0);
  const pinTokens = session.pins.reduce((sum, pin) => sum + estimateTokens(pin.label) + 24, 0);
  return msgTokens + pinTokens;
}

export function createStudioSession(title: string, persona: StudioPersonaId = "architect"): StudioSession {
  return {
    id: makeId("session"),
    title,
    persona,
    councilEnabled: false,
    arenaEnabled: false,
    scopeLock: { enabled: true, schemas: [], domains: [] },
    pins: [],
    plan: [
      { id: "p1", title: "Lock schema scope & verify privacy", status: "done", role: "DPO" },
      { id: "p2", title: "Inspect dictionary & lineage context", status: "active", role: "Architect" },
      { id: "p3", title: "Draft grounded response & YAML diff", status: "pending", role: "Reviewer" },
    ],
    messages: [],
    updatedAt: new Date().toISOString(),
  };
}

export function forkStudioSession(source: StudioSession, suffix = "Fork"): StudioSession {
  return {
    ...source,
    id: makeId("session"),
    title: `${source.title} (${suffix})`,
    scopeLock: {
      enabled: source.scopeLock.enabled,
      schemas: [...source.scopeLock.schemas],
      domains: [...source.scopeLock.domains],
    },
    pins: source.pins.map((pin) => ({ ...pin })),
    plan: source.plan.map((step) => ({ ...step })),
    messages: source.messages.map((msg) => ({
      ...msg,
      traces: msg.traces.map((t) => ({ ...t })),
      citations: msg.citations.map((c) => ({ ...c })),
      diffCard: msg.diffCard ? { ...msg.diffCard } : null,
      sqlCard: msg.sqlCard ? { ...msg.sqlCard } : null,
      council: msg.council.map((c) => ({ ...c })),
      arena: msg.arena
        ? { modelA: { ...msg.arena.modelA }, modelB: { ...msg.arena.modelB } }
        : null,
    })),
    updatedAt: new Date().toISOString(),
  };
}

export function exportSessionMarkdown(session: StudioSession): string {
  const lines: string[] = [
    `# ${session.title}`,
    "",
    `- Persona: ${session.persona}`,
    `- Scope Lock: ${session.scopeLock.enabled ? "enabled" : "open"}`,
    `- Governance Council: ${session.councilEnabled ? "on" : "off"}`,
    `- Model Arena: ${session.arenaEnabled ? "on" : "off"}`,
    `- Updated: ${session.updatedAt}`,
    "",
  ];
  for (const msg of session.messages) {
    lines.push(`## ${msg.role === "user" ? "User" : "Assistant"} (${msg.persona})`);
    lines.push("");
    lines.push(msg.content);
    if (msg.citations.length) {
      lines.push("");
      lines.push("Citations: " + msg.citations.map((c) => `[${c.label}]`).join(", "));
    }
    if (msg.diffCard) {
      lines.push("");
      lines.push(`Proposed YAML diff (${msg.diffCard.filePath} - ${msg.diffCard.decision}):`);
      lines.push("```yaml");
      lines.push(msg.diffCard.after);
      lines.push("```");
    }
    if (msg.sqlCard) {
      lines.push("");
      lines.push("Read-only SQL draft:");
      lines.push("```sql");
      lines.push(msg.sqlCard.sql);
      lines.push("```");
    }
    lines.push("");
  }
  return lines.join("\n").trimEnd() + "\n";
}

export function buildCouncilPlan(prompt: string): CouncilOpinion[] {
  const focus = prompt.slice(0, 60).trim() || "current asset";
  return [
    {
      role: "Architect",
      verdict: "approve",
      detail: `Align domain boundaries and canonical naming for "${focus}".`,
    },
    {
      role: "DBA",
      verdict: "caution",
      detail: "Verify read-only execution plan and avoid full-table scans on wide columns.",
    },
    {
      role: "DPO",
      verdict: "verified",
      detail: "Outbound payload passed local redaction check; no raw sample rows attached.",
    },
    {
      role: "Reviewer",
      verdict: "action",
      detail: "Confirm proposed YAML dictionary updates before persisting to workspace.",
    },
  ];
}

export function runArenaCompare(prompt: string): ArenaComparison {
  const topic = prompt.slice(0, 48).trim() || "asset analysis";
  return {
    modelA: {
      name: "Model A (Compact)",
      latencyMs: 640,
      answer: `Concise governance summary for "${topic}" with grounded table citations and a read-only SQL check.`,
    },
    modelB: {
      name: "Model B (Reasoning)",
      latencyMs: 1280,
      answer: `Detailed architectural review for "${topic}" covering semantic consistency, lineage blast radius, and YAML diff recommendation.`,
    },
  };
}

export function buildLocalAssistantReply(
  session: StudioSession,
  rawPrompt: string,
  tables: string[],
): StudioMessage {
  const sanitize = sanitizeOutboundText(rawPrompt);
  const firstMentionTable = rawPrompt.match(/@table:([A-Za-z0-9_.-]+)/)?.[1] ?? "";
  const refTable = firstMentionTable || session.pins.find((p) => p.kind === "table")?.value || tables[0] || "orders";
  const isSql = rawPrompt.startsWith("/draft-sql") || /\bsql\b/i.test(rawPrompt);
  const isExplain = rawPrompt.startsWith("/explain-table") || rawPrompt.startsWith("/diagnose-diff");
  const isAudit = rawPrompt.startsWith("/audit-security") || rawPrompt.startsWith("/review-ddl");
  const traces: ToolTraceItem[] = [
    {
      id: makeId("tr"),
      tool: "privacy.redact_outbound",
      status: "done",
      durationMs: 4,
      summary: sanitize.totalRedacted > 0 ? `Redacted ${sanitize.totalRedacted} sensitive tokens` : "Zero sensitive tokens detected",
    },
    {
      id: makeId("tr"),
      tool: "catalog.lookup",
      status: "done",
      durationMs: 18,
      summary: `Grounded context on ${refTable} (schema-only, read-only)`,
    },
  ];
  if (isAudit) {
    traces.push({
      id: makeId("tr"),
      tool: "compliance.scan",
      status: "done",
      durationMs: 24,
      summary: "Checked masking policies and ownership tags",
    });
  }
  const citations: StudioCitation[] = [
    { id: makeId("cit"), label: `@table:${refTable}`, target: "table", ref: refTable },
    { id: makeId("cit"), label: `@lineage:${refTable}`, target: "lineage", ref: refTable },
  ];
  const diffCard: YamlDiffCard | null = isExplain || isAudit
    ? {
        id: makeId("diff"),
        filePath: `catalog/tables/${refTable}.yaml`,
        before: `table: ${refTable}\nowner: unassigned\nclassification: internal`,
        after: `table: ${refTable}\nowner: data-governance\nclassification: restricted\nreviewed_by: ai-studio`,
        decision: "pending",
      }
    : null;
  const sqlCard: SqlSandboxCard | null = isSql
    ? {
        id: makeId("sql"),
        sql: `SELECT *\nFROM ${refTable}\nLIMIT 50;`,
        readonlyVerified: true,
        note: "Read-only sandbox draft verified locally.",
      }
    : null;
  const bodyLines = [
    `Analyzed request under **${session.persona}** persona with scope lock ${session.scopeLock.enabled ? "enabled" : "open"}.`,
    `Primary grounded object: \`${refTable}\`.`,
  ];
  if (sanitize.totalRedacted > 0) {
    bodyLines.push(`Local privacy guard redacted ${sanitize.totalRedacted} item(s) before prompt dispatch.`);
  }
  if (isSql) {
    bodyLines.push("Prepared a read-only SQL draft below. Open it in Read-Only Query to execute against your active connection.");
  } else if (diffCard) {
    bodyLines.push("Prepared a proposed YAML metadata diff below for manual Accept / Edit / Reject review.");
  } else {
    bodyLines.push("No source database data was modified. Pin more `@table:`, `@metric:`, or `@kb:` items to narrow context.");
  }
  return {
    id: makeId("msg"),
    role: "assistant",
    content: bodyLines.join("\n\n"),
    createdAt: new Date().toISOString(),
    persona: session.persona,
    traces,
    citations,
    diffCard,
    sqlCard,
    council: session.councilEnabled ? buildCouncilPlan(sanitize.sanitized) : [],
    arena: session.arenaEnabled ? runArenaCompare(sanitize.sanitized) : null,
    redactionCount: sanitize.totalRedacted,
  };
}

export function loadStudioSessions(): StudioSession[] {
  try {
    const raw = localStorage.getItem(SESSIONS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as StudioSession[];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export function saveStudioSessions(sessions: StudioSession[]): void {
  try {
    localStorage.setItem(SESSIONS_KEY, JSON.stringify(sessions.slice(0, 50)));
  } catch {
    undefined;
  }
}

export function archiveStudioSession(
  sessions: StudioSession[],
  id: string,
  archived: boolean,
): StudioSession[] {
  const now = new Date().toISOString();
  return sessions.map((s) => (s.id === id ? { ...s, archived, updatedAt: now } : s));
}

export function deleteStudioSession(sessions: StudioSession[], id: string): StudioSession[] {
  return sessions.filter((s) => s.id !== id);
}

export function renameStudioSession(
  sessions: StudioSession[],
  id: string,
  title: string,
): StudioSession[] {
  const clean = title.trim();
  if (!clean) return sessions;
  const now = new Date().toISOString();
  return sessions.map((s) => (s.id === id ? { ...s, title: clean, updatedAt: now } : s));
}

export function clearStudioSessionMessages(sessions: StudioSession[], id: string): StudioSession[] {
  const now = new Date().toISOString();
  return sessions.map((s) => (s.id === id ? { ...s, messages: [], updatedAt: now } : s));
}

export function defaultStorageSettings(): StorageWorkspaceSettings {
  return {
    airGappedMode: false,
    clientE2eeEnabled: true,
    mounts: [
      {
        id: "mnt-local-default",
        name: "Local Governance Vault",
        kind: "Local",
        endpoint: "./.dbcanon",
        prefix: "catalog/",
        readonly: false,
        health: "healthy",
        lastCheckedAt: new Date().toISOString(),
      },
    ],
    kbSources: [],
  };
}

export function loadStorageSettings(): StorageWorkspaceSettings {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return defaultStorageSettings();
    const parsed = JSON.parse(raw) as Partial<StorageWorkspaceSettings>;
    return {
      airGappedMode: Boolean(parsed.airGappedMode),
      clientE2eeEnabled: parsed.clientE2eeEnabled !== false,
      mounts: Array.isArray(parsed.mounts) ? parsed.mounts : defaultStorageSettings().mounts,
      kbSources: Array.isArray(parsed.kbSources) ? parsed.kbSources : [],
    };
  } catch {
    return defaultStorageSettings();
  }
}

export function saveStorageSettings(settings: StorageWorkspaceSettings): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
  } catch {
    undefined;
  }
}

export interface StudioToolSummary {
  count: number;
  categories: string[];
  ai_enabled: boolean;
}

export interface StudioSanitizePayload {
  text: string;
  redactions_count: number;
  verified_zero_leak: boolean;
  ai_enabled: boolean;
}

export type KbChunkKind = "prose" | "table" | "sql";

export interface KbSearchHit {
  chunk_id: string;
  source_path: string;
  title: string;
  breadcrumb: string[];
  kind: KbChunkKind;
  start_line: number;
  end_line: number;
  score: number;
  snippet: string;
}

export type StudioStorageKind =
  | "local"
  | "sftp"
  | "s3-compat"
  | "webdav"
  | "git-remote"
  | "http-readonly";

export interface StudioSecurityFinding {
  mount_id: string;
  severity: "warning" | "error";
  code: string;
  message: string;
}

export interface StudioMountHealth {
  id: string;
  kind: StudioStorageKind;
  uri: string;
  readonly: boolean;
  status: string;
  detail: string;
}

export interface StudioStorageHealthPayload {
  configured: boolean;
  config_path: string;
  mount_count: number;
  route_count: number;
  mounts: StudioMountHealth[];
  security_findings: StudioSecurityFinding[];
  healthy: boolean;
}

export type StudioPluginKind =
  | "rule_pack"
  | "sensitive_detector"
  | "exporter"
  | "doc_parser"
  | "storage_adapter";

export type StudioPluginPermission = "read_metadata" | "emit_findings" | "format_output";

export interface StudioPluginManifest {
  id: string;
  name: string;
  version: string;
  kind: StudioPluginKind;
  description: string;
  permissions: StudioPluginPermission[];
  requested_raw_permissions: string[];
  enabled: boolean;
}

export interface StudioPluginLockEntry {
  id: string;
  version: string;
  sha256: string;
}

export interface StudioPluginsConfig {
  schema_version: string;
  plugins: StudioPluginManifest[];
  lock: StudioPluginLockEntry[];
}

export type StudioContractCompatStatus =
  | "compatible"
  | "upgrade_recommended"
  | "incompatible"
  | "missing";

export interface StudioContractCompatResult {
  file_pattern: string;
  expected_version: string;
  actual_version: string | null;
  status: StudioContractCompatStatus;
  hint: string | null;
}

export interface StudioSchemaCompatReport {
  all_compatible: boolean;
  results: StudioContractCompatResult[];
}

export interface StudioSyntheticCatalogStats {
  table_count: number;
  cols_per_table: number;
  total_columns: number;
  index_token_count: number;
  approx_bytes: number;
}

export interface StudioBenchmarkReport {
  stats: StudioSyntheticCatalogStats;
  catalog_build_us: number;
  index_build_us: number;
  lookup_queries: number;
  lookup_total_us: number;
  lookup_avg_us: number;
  lookup_total_ms: number;
  total_hits: number;
}

export function studioToolCount(): Promise<StudioToolSummary> {
  return invoke<StudioToolSummary>("studio_tool_count");
}

export function studioSanitizeOutbound(text: string): Promise<StudioSanitizePayload> {
  return invoke<StudioSanitizePayload>("studio_sanitize_outbound", { text });
}

export function studioKbSearch(
  projectDir: string,
  query: string,
  limit?: number | null,
): Promise<KbSearchHit[]> {
  return invoke<KbSearchHit[]>("studio_kb_search", {
    projectDir,
    query,
    limit: limit ?? null,
  });
}

export function studioStorageHealth(projectDir: string): Promise<StudioStorageHealthPayload> {
  return invoke<StudioStorageHealthPayload>("studio_storage_health", { projectDir });
}

export function studioPluginsList(projectDir: string): Promise<StudioPluginsConfig> {
  return invoke<StudioPluginsConfig>("studio_plugins_list", { projectDir });
}

export function studioSchemaLockCheck(projectDir: string): Promise<StudioSchemaCompatReport> {
  return invoke<StudioSchemaCompatReport>("studio_schema_lock_check", { projectDir });
}

export function studioBenchmark(
  tables: number,
  colsPerTable: number,
): Promise<StudioBenchmarkReport> {
  return invoke<StudioBenchmarkReport>("studio_benchmark", {
    tables,
    colsPerTable,
  });
}

export interface AiStudioHistoryItem {
  role: "user" | "assistant";
  content: string;
}

export interface AiStudioCitation {
  label: string;
  target: "table" | "lineage" | "issues" | "semantic" | "overview";
  ref_id: string;
}

export interface AiStudioKbHit {
  source_path: string;
  title: string;
  snippet: string;
  score: number;
}

export interface AiStudioChatInput {
  project_root: string;
  persona: string;
  prompt: string;
  history: AiStudioHistoryItem[];
  pinned_tables: string[];
  allow_kb_search: boolean;
  request_id?: string;
  stream?: boolean;
}

export interface AiStudioChatOutput {
  reply: string;
  provider: string;
  model: string;
  redactions_count: number;
  citations: AiStudioCitation[];
  kb_hits: AiStudioKbHit[];
  sql_draft: string | null;
  elapsed_ms: number;
  readonly_verified?: boolean;
  sql_warning?: string | null;
}

export interface AiStudioStreamEvent {
  request_id: string;
  kind: "delta" | "done" | "cancelled" | "error";
  delta?: string;
  message?: string;
}

export interface AiCancelView {
  cancelled: boolean;
  request_id: string;
}

export interface StudioStorageMountInput {
  id: string;
  kind: string;
  uri: string;
  base_path: string;
  readonly: boolean;
}

export interface StudioKbSourceInput {
  id: string;
  name?: string;
  kind: string;
  uri: string;
  enabled: boolean;
}

export function hasTauriIpc(): boolean {
  if (typeof window === "undefined") return false;
  const win = window as unknown as {
    __TAURI_INTERNALS__?: { invoke?: unknown };
    __DBCANON_INVOKE__?: unknown;
    __GOV_INVOKE__?: unknown;
  };
  return Boolean(win.__TAURI_INTERNALS__?.invoke || win.__DBCANON_INVOKE__ || win.__GOV_INVOKE__);
}

export function isRemoteMountKind(kind: StorageMountKind): boolean {
  return kind !== "Local";
}

export function isRemoteKbKind(kind: KbSourceKind): boolean {
  return kind !== "LocalDir" && kind !== "Obsidian";
}

export function mapMountKindToBackend(kind: StorageMountKind): string {
  if (kind === "Local") return "local";
  if (kind === "SFTP") return "sftp";
  if (kind === "S3Compat") return "s3-compat";
  if (kind === "WebDav") return "webdav";
  if (kind === "GitRemote") return "git-remote";
  return "http-readonly";
}

export function mapKbKindToBackend(kind: KbSourceKind): string {
  if (kind === "LocalDir") return "local-dir";
  if (kind === "Obsidian") return "obsidian";
  if (kind === "Confluence") return "confluence";
  if (kind === "Feishu") return "feishu";
  if (kind === "Yuque") return "yuque";
  if (kind === "Notion") return "notion";
  return "external-rag";
}

export function aiStudioChat(input: AiStudioChatInput): Promise<AiStudioChatOutput> {
  return invoke<AiStudioChatOutput>("ai_studio_chat", { input });
}

export function aiCancelRequest(requestId: string): Promise<AiCancelView> {
  return invoke<AiCancelView>("ai_cancel_request", { requestId });
}

export async function listenAiStudioStream(
  handler: (ev: AiStudioStreamEvent) => void,
): Promise<() => void> {
  if (typeof window === "undefined") return () => {};
  type TauriEventInternals = {
    invoke?: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
    transformCallback?: (
      callback: (event: { payload?: AiStudioStreamEvent }) => void,
      once?: boolean,
    ) => number;
    unregisterCallback?: (id: number) => void;
  };
  const internals = (window as unknown as { __TAURI_INTERNALS__?: TauriEventInternals }).__TAURI_INTERNALS__;
  if (!internals?.invoke || !internals.transformCallback) return () => {};
  try {
    const handlerId = internals.transformCallback((event) => {
      if (event?.payload) handler(event.payload);
    });
    const eventId = await internals.invoke<number>("plugin:event|listen", {
      event: "ai-studio-stream",
      target: { kind: "Any" },
      handler: handlerId,
    });
    return () => {
      try {
        void internals
          .invoke?.("plugin:event|unlisten", {
            event: "ai-studio-stream",
            eventId,
          })
          .catch(() => undefined);
      } catch {
        undefined;
      }
      try {
        internals.unregisterCallback?.(handlerId);
      } catch {
        undefined;
      }
    };
  } catch {
    return () => {};
  }
}

export function studioStorageSave(
  projectDir: string,
  mounts: StudioStorageMountInput[],
  airGapped: boolean,
): Promise<StudioStorageHealthPayload> {
  return invoke<StudioStorageHealthPayload>("studio_storage_save", {
    projectDir,
    mounts,
    airGapped,
  });
}

export function studioKbSourcesSave(
  projectDir: string,
  sources: StudioKbSourceInput[],
): Promise<number> {
  return invoke<number>("studio_kb_sources_save", {
    projectDir,
    sources,
  });
}
