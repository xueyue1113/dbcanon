<script setup lang="ts">
import { computed, nextTick, onActivated, onMounted, onUnmounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { consumePendingAiContext, formatContextPrompt, pendingAiContext } from "./aiBus";
import {
  SLASH_COMMANDS,
  STUDIO_PERSONAS,
  aiCancelRequest,
  aiStudioChat,
  archiveStudioSession,
  clearStudioSessionMessages,
  createStudioSession,
  deleteStudioSession,
  estimateSessionTokens,
  exportSessionMarkdown,
  extractMentionToken,
  extractSlashToken,
  filterMentionCandidates,
  forkStudioSession,
  hasTauriIpc,
  listenAiStudioStream,
  loadStorageSettings,
  loadStudioSessions,
  renameStudioSession,
  sanitizeOutboundText,
  saveStudioSessions,
  studioKbSearch,
  type AiStudioHistoryItem,
  type AiStudioKbHit,
  type MentionCandidate,
  type StudioCitation,
  type StudioMessage,
  type StudioPersonaId,
  type StudioSession,
  type YamlDiffCard,
} from "./api/studio";
import {
  annotationSave,
  evalGoldenRun,
  tableNoteSave,
  type GoldenEvalReportView,
} from "./api/catalog";
import { tauriQueryBackend } from "../api/query-backend";
import { useQueryPreset } from "./queryBus";
import {
  activeConnection,
  aiConfig,
  go,
  loadAiConfig,
  loadOverview,
  loadProjectStatus,
  openLineageForTable,
  openTable,
  overview,
  projectRoot,
  showToast,
  state,
  t,
} from "./state";

const TOKEN_BUDGET_MAX = 16000;

const sessions = ref<StudioSession[]>(loadStudioSessions());
if (!sessions.value.length) {
  sessions.value = [createStudioSession(t("studioDefaultSession"), "architect")];
  saveStudioSessions(sessions.value);
}

const activeSessionId = ref(
  (sessions.value.find((s) => !s.archived) ?? sessions.value[0]).id,
);
const sessionsOpen = ref(false);
const contextOpen = ref(false);
const evalBusy = ref(false);
const evalReport = ref<GoldenEvalReportView | null>(null);
const evalCasesOpen = ref(false);

async function runGoldenEval(): Promise<void> {
  const root = projectRoot.value;
  if (!root || evalBusy.value) return;
  evalBusy.value = true;
  try {
    const res = await evalGoldenRun({ project_root: root });
    evalReport.value = res;
    evalCasesOpen.value = false;
    showToast(
      state.lang === "en"
        ? `KB eval done: ${res.overall_score}/100 (${res.passed_cases}/${res.total_cases} passed)`
        : `知识库评测完成：${res.overall_score}/100（通过 ${res.passed_cases}/${res.total_cases} 题）`,
      { tone: "success" },
    );
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  } finally {
    evalBusy.value = false;
  }
}
const sessionFilter = ref<"active" | "archived">("active");
const sessionSearch = ref("");
const renamingSessionId = ref("");
const renamingTitle = ref("");
const confirmDeleteId = ref("");
const draft = ref("");
const composerRef = ref<HTMLTextAreaElement | null>(null);
const streamRef = ref<HTMLElement | null>(null);
const providerErrorIds = ref<Record<string, boolean>>({});
const sending = ref(false);
const editingDiffId = ref("");
const editingDiffText = ref("");
const storageSettings = ref(loadStorageSettings());
let requestSeq = 0;
let activeRequestId = "";
let activeStreamMsgId = "";
let activeStreamSessionId = "";
let activeStreamUnlisten: (() => void) | null = null;

const activeSessionCount = computed(() => sessions.value.filter((s) => !s.archived).length);
const archivedSessionCount = computed(() => sessions.value.filter((s) => Boolean(s.archived)).length);

const activeSession = computed<StudioSession>(
  () => sessions.value.find((s) => s.id === activeSessionId.value) ?? sessions.value[0],
);

const filteredSessions = computed(() => {
  const q = sessionSearch.value.trim().toLowerCase();
  return sessions.value.filter((s) => {
    const matchesTab = sessionFilter.value === "archived" ? Boolean(s.archived) : !s.archived;
    if (!matchesTab) return false;
    if (!q) return true;
    return s.title.toLowerCase().includes(q);
  });
});

const tableNames = computed<string[]>(() => {
  const rows = overview.value?.tables ?? [];
  return rows.map((row) => row.name).filter(Boolean);
});

const isAiConfigured = computed(() => {
  const cfg = aiConfig.value;
  if (!cfg || !cfg.feature_enabled) return false;
  return Boolean(cfg.kind && cfg.kind !== "disabled");
});

const mentionCandidates = computed<MentionCandidate[]>(() => {
  const items: MentionCandidate[] = [];
  for (const name of tableNames.value.slice(0, 60)) {
    items.push({ kind: "table", value: name, label: `@table:${name}`, detail: "table" });
    items.push({ kind: "lineage", value: name, label: `@lineage:${name}`, detail: "lineage" });
  }
  items.push({ kind: "patrol", value: "latest", label: "@patrol:latest", detail: "patrol" });
  return items;
});

const activeMention = computed(() => extractMentionToken(draft.value));
const activeSlash = computed(() => extractSlashToken(draft.value));

const filteredMentions = computed(() => {
  if (!activeMention.value) return [];
  return filterMentionCandidates(mentionCandidates.value, activeMention.value.query);
});

const filteredCommands = computed(() => {
  if (!activeSlash.value) return [];
  const q = activeSlash.value.toLowerCase();
  return SLASH_COMMANDS.filter((cmd) => cmd.id.toLowerCase().startsWith(q));
});

const draftPrivacy = computed(() => sanitizeOutboundText(draft.value));
const totalRedacted = computed(
  () =>
    draftPrivacy.value.totalRedacted +
    activeSession.value.messages.reduce((sum, msg) => sum + msg.redactionCount, 0),
);

const usedTokens = computed(() => estimateSessionTokens(activeSession.value));
const budgetPct = computed(() => Math.min(100, Math.round((usedTokens.value / TOKEN_BUDGET_MAX) * 100)));

function persist(): void {
  activeSession.value.updatedAt = new Date().toISOString();
  saveStudioSessions(sessions.value);
}

function ensureActiveSessionExists(): void {
  if (!sessions.value.some((s) => !s.archived)) {
    const created = createStudioSession(t("studioDefaultSession"), "architect");
    sessions.value.unshift(created);
    activeSessionId.value = created.id;
    sessionFilter.value = "active";
  } else if (!sessions.value.some((s) => s.id === activeSessionId.value)) {
    const fallback = sessions.value.find((s) => !s.archived) ?? sessions.value[0];
    activeSessionId.value = fallback.id;
  }
}

function createNewSession(): void {
  const created = createStudioSession(
    `${t("studioDefaultSession")} ${sessions.value.length + 1}`,
    activeSession.value.persona,
  );
  sessions.value.unshift(created);
  sessionFilter.value = "active";
  activeSessionId.value = created.id;
  confirmDeleteId.value = "";
  persist();
}

function forkActiveSession(): void {
  const forked = forkStudioSession(activeSession.value, t("studioForkSession"));
  sessions.value.unshift(forked);
  sessionFilter.value = "active";
  activeSessionId.value = forked.id;
  persist();
}

function startRenameSession(session: StudioSession): void {
  renamingSessionId.value = session.id;
  renamingTitle.value = session.title;
  confirmDeleteId.value = "";
}

function commitRenameSession(id: string): void {
  if (renamingSessionId.value !== id) return;
  sessions.value = renameStudioSession(sessions.value, id, renamingTitle.value);
  renamingSessionId.value = "";
  renamingTitle.value = "";
  saveStudioSessions(sessions.value);
}

function cancelRenameSession(): void {
  renamingSessionId.value = "";
  renamingTitle.value = "";
}

function toggleArchiveSession(session: StudioSession): void {
  const nextArchived = !session.archived;
  sessions.value = archiveStudioSession(sessions.value, session.id, nextArchived);
  confirmDeleteId.value = "";
  if (nextArchived && activeSessionId.value === session.id) {
    ensureActiveSessionExists();
  }
  saveStudioSessions(sessions.value);
  showToast(
    nextArchived ? t("studioSessionArchivedToast") : t("studioSessionRestoredToast"),
    { tone: "info" },
  );
}

function requestDeleteSession(id: string): void {
  if (confirmDeleteId.value !== id) {
    confirmDeleteId.value = id;
    return;
  }
  if (activeSessionId.value === id) {
    stopGeneration();
  }
  sessions.value = deleteStudioSession(sessions.value, id);
  confirmDeleteId.value = "";
  ensureActiveSessionExists();
  saveStudioSessions(sessions.value);
  showToast(t("studioSessionDeletedToast"), { tone: "info" });
}

function clearActiveMessages(): void {
  if (!activeSession.value.messages.length) return;
  stopGeneration();
  sessions.value = clearStudioSessionMessages(sessions.value, activeSession.value.id);
  saveStudioSessions(sessions.value);
  showToast(t("studioSessionClearedToast"), { tone: "info" });
}

async function copySessionMarkdown(): Promise<void> {
  const md = exportSessionMarkdown(activeSession.value);
  try {
    await navigator.clipboard.writeText(md);
    showToast(t("studioCopiedMd"), { tone: "success" });
  } catch {
    showToast(t("studioExportedMd"), { tone: "info" });
  }
}

function setPersona(id: StudioPersonaId): void {
  activeSession.value.persona = id;
  persist();
}

const starterPrompts = computed(() => {
  const sample = tableNames.value[0];
  const target = sample ? `@table:${sample}` : "";
  return [
    { id: "explain", labelKey: "studioStarterExplain", prompt: `/explain ${target}`.trim() },
    { id: "trace", labelKey: "studioStarterTrace", prompt: `/trace ${target}`.trim() },
    { id: "sql", labelKey: "studioStarterSql", prompt: `/draft-sql ${target}`.trim() },
    { id: "audit", labelKey: "studioStarterAudit", prompt: `/audit ${target}`.trim() },
  ];
});

function applySlashCommand(template: string): void {
  draft.value = template;
}

function runStarterPrompt(promptText: string): void {
  draft.value = promptText;
  if (isAiConfigured.value && !storageSettings.value.airGappedMode) {
    void sendPrompt();
  } else {
    composerRef.value?.focus();
  }
}

function onComposerKeydown(e: KeyboardEvent): void {
  if (e.isComposing) return;
  if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
    e.preventDefault();
    void sendPrompt();
    return;
  }
  if (e.key === "Enter" && !e.shiftKey) {
    e.preventDefault();
    void sendPrompt();
  }
}

function isProviderErrorMessage(msg: StudioMessage): boolean {
  if (msg.role !== "assistant") return false;
  return Boolean(providerErrorIds.value[msg.id]) || msg.content.startsWith(t("studioProviderErrorPrefix"));
}

function insertMention(item: MentionCandidate): void {
  const current = activeMention.value;
  if (!current) return;
  draft.value = draft.value.slice(0, draft.value.length - current.token.length) + `${item.label} `;
  if (!activeSession.value.pins.some((p) => p.kind === item.kind && p.value === item.value)) {
    activeSession.value.pins.push({
      id: `${item.kind}-${item.value}`,
      kind: item.kind,
      label: item.label,
      value: item.value,
    });
    persist();
  }
}

function pinActiveTable(): void {
  const first = tableNames.value[0];
  if (!first) return;
  if (activeSession.value.pins.some((p) => p.kind === "table" && p.value === first)) return;
  activeSession.value.pins.push({
    id: `table-${first}`,
    kind: "table",
    label: `@table:${first}`,
    value: first,
  });
  persist();
}

function removePin(id: string): void {
  activeSession.value.pins = activeSession.value.pins.filter((p) => p.id !== id);
  persist();
}

function clearStreamListener(): void {
  if (activeStreamUnlisten) {
    const fn = activeStreamUnlisten;
    activeStreamUnlisten = null;
    fn();
  }
}

function findActiveStreamMessage(): StudioMessage | null {
  if (!activeStreamMsgId || !activeStreamSessionId) return null;
  const targetSession = sessions.value.find((s) => s.id === activeStreamSessionId);
  if (!targetSession) return null;
  return targetSession.messages.find((m) => m.id === activeStreamMsgId) ?? null;
}

function scrollStreamToBottom(): void {
  void nextTick(() => {
    const el = streamRef.value;
    if (!el) return;
    if (typeof el.scrollTo === "function") {
      el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
    } else {
      el.scrollTop = el.scrollHeight;
    }
  });
}

function isCanceledError(message: string): boolean {
  const lower = message.toLowerCase();
  return lower.includes("canceled") || lower.includes("cancelled");
}

function finalizeStoppedMessage(): void {
  const msg = findActiveStreamMessage();
  if (msg) {
    msg.streaming = false;
    msg.stopped = true;
  }
  activeStreamMsgId = "";
  activeStreamSessionId = "";
}

function stopGeneration(): void {
  requestSeq += 1;
  const reqId = activeRequestId;
  activeRequestId = "";
  clearStreamListener();
  if (reqId) {
    void aiCancelRequest(reqId).catch(() => undefined);
  }
  finalizeStoppedMessage();
  sending.value = false;
  persist();
}

function openAiSettings(): void {
  state.settingsSection = "ai";
  state.settingsOpen = true;
}

function openSqlInQuery(sql: string): void {
  useQueryPreset(sql, "AI Draft");
  showToast(t("studioSqlDraftSent"), { tone: "info" });
  go("query");
}

async function saveSqlToQueries(sql: string): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    showToast(state.lang === "zh" ? "请先打开一个项目后再保存 SQL" : "Open a project before saving SQL", { tone: "warn" });
    return;
  }
  try {
    const conn = activeConnection.value;
    const dbTarget = conn
      ? {
          db_type: conn.type_key,
          connection_name: conn.name,
          connection_id: conn.id,
          database: conn.database ?? null,
          sqlite_path: conn.sqlite_path ?? null,
          host: conn.host ?? null,
          port: conn.port ?? null,
          username: conn.username ?? null,
        }
      : {
          db_type: "sqlite",
          connection_name: "",
          connection_id: null,
          database: null,
          sqlite_path: null,
          host: null,
          port: null,
          username: null,
        };
    await tauriQueryBackend.savedSave(root, dbTarget, sql, false, null);
    showToast(state.lang === "zh" ? "已保存为常用 SQL（queries/）" : "Saved to common SQL (queries/)", { tone: "success" });
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  }
}

function matchLocalTables(query: string): string[] {
  const tokens = query
    .toLowerCase()
    .split(/[^a-z0-9_\u4e00-\u9fff]+/)
    .filter((tok) => tok.length >= 2 && !tok.startsWith("table"));
  if (!tokens.length) return tableNames.value.slice(0, 5);
  return tableNames.value
    .filter((name) => {
      const lower = name.toLowerCase();
      return tokens.some((tok) => lower.includes(tok));
    })
    .slice(0, 8);
}

async function runLocalFallbackSearch(
  session: StudioSession,
  prompt: string,
  seq: number,
  note?: string,
): Promise<void> {
  const matchedTables = matchLocalTables(prompt);
  let kbHits: AiStudioKbHit[] = [];
  if (hasTauriIpc() && projectRoot.value) {
    try {
      const hits = await studioKbSearch(projectRoot.value, prompt, 5);
      kbHits = hits.map((hit) => ({
        source_path: hit.source_path,
        title: hit.title,
        snippet: hit.snippet,
        score: hit.score,
      }));
    } catch {
      kbHits = [];
    }
  }
  if (seq !== requestSeq) return;
  const lines: string[] = [];
  if (note) lines.push(note);
  lines.push(t("studioLocalSearchReplyIntro"));
  if (matchedTables.length) {
    lines.push(`${t("studioLocalSearchTablesTitle")}: ${matchedTables.join(", ")}`);
  }
  if (kbHits.length) {
    lines.push(`${t("studioLocalSearchKbTitle")}: ${kbHits.length}`);
  }
  if (!matchedTables.length && !kbHits.length) {
    lines.push(t("studioLocalSearchNoHits"));
  }
  const citations: StudioCitation[] = matchedTables.map((name) => ({
    id: `cit-tbl-${name}-${Date.now().toString(36)}`,
    label: `@table:${name}`,
    target: "table",
    ref: name,
  }));
  session.messages.push({
    id: `a-${Date.now().toString(36)}`,
    role: "assistant",
    content: lines.join("\n"),
    createdAt: new Date().toISOString(),
    persona: session.persona,
    traces: [],
    citations,
    diffCard: null,
    sqlCard: null,
    council: [],
    arena: null,
    redactionCount: 0,
    provider: "local-search",
    model: "catalog+kb",
    kbHits,
  });
  session.plan = session.plan.map((step) => ({ ...step, status: "done" }));
  sending.value = false;
  persist();
}

async function sendPrompt(): Promise<void> {
  const raw = draft.value.trim();
  if (!raw || sending.value) return;
  const session = activeSession.value;
  const sanitized = sanitizeOutboundText(raw);
  const history: AiStudioHistoryItem[] = session.messages.slice(-10).map((msg) => ({
    role: msg.role,
    content: msg.content,
  }));
  const pinnedTables = session.pins
    .filter((p) => p.kind === "table" || p.kind === "lineage")
    .map((p) => p.value);
  session.messages.push({
    id: `u-${Date.now().toString(36)}`,
    role: "user",
    content: sanitized.sanitized,
    createdAt: new Date().toISOString(),
    persona: session.persona,
    traces: [],
    citations: [],
    diffCard: null,
    sqlCard: null,
    council: [],
    arena: null,
    redactionCount: sanitized.totalRedacted,
  });
  draft.value = "";
  sending.value = true;
  const seq = ++requestSeq;
  persist();

  if (storageSettings.value.airGappedMode || !isAiConfigured.value || !hasTauriIpc()) {
    await runLocalFallbackSearch(session, sanitized.sanitized, seq);
    return;
  }

  const reqId = `studio-${Date.now().toString(36)}-${seq}`;
  const placeholderId = `a-${reqId}`;
  const placeholder: StudioMessage = {
    id: placeholderId,
    role: "assistant",
    content: "",
    createdAt: new Date().toISOString(),
    persona: session.persona,
    traces: [],
    citations: [],
    diffCard: null,
    sqlCard: null,
    council: [],
    arena: null,
    redactionCount: 0,
    streaming: true,
    stopped: false,
    sqlWarning: null,
  };
  session.messages.push(placeholder);
  activeRequestId = reqId;
  activeStreamMsgId = placeholderId;
  activeStreamSessionId = session.id;
  scrollStreamToBottom();

  const unlisten = await listenAiStudioStream((ev) => {
    if (seq !== requestSeq || ev.request_id !== reqId) return;
    if (ev.kind === "delta" && ev.delta) {
      placeholder.content += ev.delta;
      scrollStreamToBottom();
      return;
    }
    if (ev.kind === "cancelled") {
      activeRequestId = "";
      clearStreamListener();
      finalizeStoppedMessage();
      sending.value = false;
      persist();
    }
  });
  if (seq !== requestSeq) {
    unlisten();
    return;
  }
  activeStreamUnlisten = unlisten;

  try {
    const res = await aiStudioChat({
      project_root: projectRoot.value,
      persona: session.persona,
      prompt: sanitized.sanitized,
      history,
      pinned_tables: pinnedTables,
      allow_kb_search: true,
      request_id: reqId,
      stream: true,
    });
    if (seq !== requestSeq) return;
    activeRequestId = "";
    activeStreamMsgId = "";
    activeStreamSessionId = "";
    clearStreamListener();
    const citations: StudioCitation[] = res.citations.map((c, idx) => ({
      id: `cit-${Date.now().toString(36)}-${idx}`,
      label: c.label,
      target: c.target,
      ref: c.ref_id,
    }));
    const sqlDraft = res.sql_draft ? res.sql_draft.trim() : "";
    const sqlWarning = res.sql_warning ?? null;
    placeholder.content = res.reply;
    placeholder.citations = citations;
    placeholder.sqlCard = sqlDraft
      ? {
          id: `sql-${Date.now().toString(36)}`,
          sql: sqlDraft,
          readonlyVerified: Boolean(res.readonly_verified),
          note: "",
          warning: sqlWarning,
        }
      : null;
    placeholder.sqlWarning = sqlWarning;
    placeholder.redactionCount = res.redactions_count;
    placeholder.provider = res.provider;
    placeholder.model = res.model;
    placeholder.elapsedMs = res.elapsed_ms;
    placeholder.kbHits = res.kb_hits;
    placeholder.streaming = false;
    placeholder.stopped = false;
    session.plan = session.plan.map((step) => ({ ...step, status: "done" }));
    sending.value = false;
    persist();
    scrollStreamToBottom();
  } catch (err) {
    if (seq !== requestSeq) return;
    activeRequestId = "";
    clearStreamListener();
    const message = err instanceof Error ? err.message : String(err);
    if (isCanceledError(message)) {
      finalizeStoppedMessage();
      sending.value = false;
      persist();
      return;
    }
    const lowerMessage = message.toLowerCase();
    if (lowerMessage.includes("not_configured") || lowerMessage.includes("feature_disabled")) {
      const idx = session.messages.findIndex((m) => m.id === placeholderId);
      if (idx >= 0) session.messages.splice(idx, 1);
      activeStreamMsgId = "";
      activeStreamSessionId = "";
      await runLocalFallbackSearch(session, sanitized.sanitized, seq, t("studioConfigBannerUnconfigured"));
      return;
    }
    activeStreamMsgId = "";
    activeStreamSessionId = "";
    placeholder.streaming = false;
    placeholder.stopped = false;
    placeholder.content = `${t("studioProviderErrorPrefix")}${message}`;
    providerErrorIds.value = { ...providerErrorIds.value, [placeholderId]: true };
    sending.value = false;
    persist();
  }
}

function openCitation(citation: StudioCitation): void {
  if (citation.target === "table") {
    openTable(citation.ref);
    return;
  }
  if (citation.target === "lineage") {
    openLineageForTable(citation.ref);
    return;
  }
  go(citation.target);
}

function parseSimpleYamlField(text: string, keys: string[]): string {
  const lines = text.split(/\r?\n/);
  for (const raw of lines) {
    const line = raw.trim();
    const colonIdx = line.indexOf(":");
    if (colonIdx <= 0) continue;
    const key = line.slice(0, colonIdx).trim().toLowerCase();
    if (!keys.includes(key)) continue;
    const val = line.slice(colonIdx + 1).trim().replace(/^[\x22\x27]|[\x22\x27]$/g, "").trim();
    if (val) return val;
  }
  return "";
}

async function applyYamlDiffToProject(card: YamlDiffCard): Promise<{ applied: boolean; target?: string; reason?: string }> {
  const root = projectRoot.value;
  if (!root) {
    return {
      applied: false,
      reason: state.lang === "zh" ? "当前未打开项目，无法写入字典" : "No active project root to write dictionary",
    };
  }
  const fromPathMatch = /^catalog\/tables\/(.+)\.ya?ml$/i.exec(card.filePath.trim());
  const table = parseSimpleYamlField(card.after, ["table"]) || (fromPathMatch ? fromPathMatch[1] : "");
  if (!table) {
    return {
      applied: false,
      reason: state.lang === "zh" ? "无法从 YAML 中解析 table 名称，请点击编辑补全后重试" : "Could not parse table name from YAML; edit and retry",
    };
  }
  const column = parseSimpleYamlField(card.after, ["column", "field"]);
  const note = parseSimpleYamlField(card.after, ["note", "comment", "meaning", "description", "table_note"]);
  if (!note) {
    return {
      applied: false,
      reason: state.lang === "zh" ? "无法从 YAML 中解析 note/comment/description 注释内容，请编辑补全" : "Could not parse note/comment/description from YAML; edit and retry",
    };
  }
  if (column) {
    await annotationSave({
      project_root: root,
      table,
      column,
      note,
      actor: "ai-studio",
    });
  } else {
    await tableNoteSave({
      project_root: root,
      table,
      note,
      actor: "ai-studio",
    });
  }
  void loadOverview();
  void loadProjectStatus();
  return { applied: true, target: column ? `${table}.${column}` : table };
}

async function setDiffDecision(card: YamlDiffCard, decision: "accepted" | "rejected"): Promise<void> {
  card.decision = decision;
  persist();
  if (decision !== "accepted") return;
  try {
    const res = await applyYamlDiffToProject(card);
    if (res.applied) {
      showToast(
        state.lang === "zh" ? `已写入字典：${res.target}` : `Written to dictionary: ${res.target}`,
        { tone: "success" },
      );
    } else {
      showToast(res.reason || (state.lang === "zh" ? "未能解析 YAML 补丁" : "Could not parse YAML patch"), { tone: "error" });
    }
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  }
}

function startDiffEdit(card: YamlDiffCard): void {
  editingDiffId.value = card.id;
  editingDiffText.value = card.after;
}

async function saveDiffEdit(card: YamlDiffCard): Promise<void> {
  card.after = editingDiffText.value;
  card.decision = "edited";
  editingDiffId.value = "";
  persist();
  try {
    const res = await applyYamlDiffToProject(card);
    if (res.applied) {
      showToast(
        state.lang === "zh" ? `已写入字典：${res.target}` : `Written to dictionary: ${res.target}`,
        { tone: "success" },
      );
    } else {
      showToast(res.reason || (state.lang === "zh" ? "未能解析 YAML 补丁" : "Could not parse YAML patch"), { tone: "error" });
    }
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  }
}

function diffStatusLabel(card: YamlDiffCard): string {
  if (card.decision === "accepted") return t("studioDiffAccepted");
  if (card.decision === "edited") return t("studioDiffEdited");
  if (card.decision === "rejected") return t("studioDiffRejected");
  return "";
}

function applyIncomingContext(): void {
  const payload = consumePendingAiContext();
  if (!payload) return;
  let dirty = false;
  if (payload.persona && STUDIO_PERSONAS.some((p) => p.id === payload.persona)) {
    activeSession.value.persona = payload.persona as StudioPersonaId;
    dirty = true;
  }
  draft.value = formatContextPrompt(payload);
  if (payload.table && !activeSession.value.pins.some((p) => p.kind === "table" && p.value === payload.table)) {
    activeSession.value.pins.push({
      id: `table-${payload.table}`,
      kind: "table",
      label: `@table:${payload.table}`,
      value: payload.table,
    });
    dirty = true;
  }
  if (dirty) persist();
  if (payload.autoSend && isAiConfigured.value && !storageSettings.value.airGappedMode) {
    void sendPrompt();
  } else {
    composerRef.value?.focus();
  }
}

onUnmounted(() => {
  requestSeq += 1;
  const reqId = activeRequestId;
  activeRequestId = "";
  clearStreamListener();
  if (reqId) {
    void aiCancelRequest(reqId).catch(() => undefined);
  }
});

onMounted(() => {
  storageSettings.value = loadStorageSettings();
  void loadAiConfig();
  applyIncomingContext();
});

onActivated(() => {
  storageSettings.value = loadStorageSettings();
  void loadAiConfig();
  applyIncomingContext();
});

watch(pendingAiContext, (next) => {
  if (next) applyIncomingContext();
});

function planStepLabel(step: { id: string; role: string; title: string }): string {
  if (step.id === "p1" && step.title === "Lock schema scope & verify privacy") {
    return `${t("studioPlanStep1Role")}: ${t("studioPlanStep1Title")}`;
  }
  if (step.id === "p2" && step.title === "Inspect dictionary & lineage context") {
    return `${t("studioPlanStep2Role")}: ${t("studioPlanStep2Title")}`;
  }
  if (step.id === "p3" && step.title === "Draft grounded response & YAML diff") {
    return `${t("studioPlanStep3Role")}: ${t("studioPlanStep3Title")}`;
  }
  return `${step.role}: ${step.title}`;
}

watch(
  () => state.settingsOpen,
  (open) => {
    if (!open) {
      storageSettings.value = loadStorageSettings();
      void loadAiConfig();
    }
  },
);
</script>

<template>
  <section
    class="studio-page"
    :class="{ 'has-left': sessionsOpen, 'has-right': contextOpen }"
    :aria-label="t('studioTitle')"
  >
    <aside v-if="sessionsOpen" class="studio-col studio-col-left">
      <div class="studio-col-head">
        <span class="studio-col-title">{{ t("studioSessions") }}</span>
        <div class="studio-col-head-actions">
          <button
            type="button"
            class="btn btn-sm"
            :disabled="evalBusy || !projectRoot"
            @click="runGoldenEval"
          >
            <Icon name="barChart" :size="12" />
            <span>{{ evalBusy ? (state.lang === "en" ? "Evaluating..." : "评测中...") : (state.lang === "en" ? "Eval AI KB" : "评测 AI 知识库") }}</span>
          </button>
          <button type="button" class="btn btn-sm" @click="createNewSession">
            <Icon name="plus" :size="12" />
            <span>{{ t("studioNewSession") }}</span>
          </button>
          <button
            type="button"
            class="studio-icon-btn"
            :title="t('studioClosePanel')"
            :aria-label="t('studioClosePanel')"
            @click="sessionsOpen = false"
          >
            <Icon name="close" :size="12" />
          </button>
        </div>
      </div>
      <div class="studio-col-scroll">
        <input
          v-model="sessionSearch"
          type="text"
          class="studio-search"
          :placeholder="t('studioSearchSessions')"
        />

        <div class="studio-session-tabs" role="tablist">
          <button
            type="button"
            role="tab"
            class="studio-session-tab"
            :class="{ active: sessionFilter === 'active' }"
            :aria-selected="sessionFilter === 'active'"
            @click="sessionFilter = 'active'; confirmDeleteId = ''"
          >
            <span>{{ t("studioTabActive") }}</span>
            <span class="tabular">{{ activeSessionCount }}</span>
          </button>
          <button
            type="button"
            role="tab"
            class="studio-session-tab"
            :class="{ active: sessionFilter === 'archived' }"
            :aria-selected="sessionFilter === 'archived'"
            @click="sessionFilter = 'archived'; confirmDeleteId = ''"
          >
            <span>{{ t("studioTabArchived") }}</span>
            <span class="tabular">{{ archivedSessionCount }}</span>
          </button>
        </div>

        <div class="studio-session-list">
          <div v-if="!filteredSessions.length" class="studio-popup-detail studio-session-empty">
            {{ t("studioNoSessionsInTab") }}
          </div>
          <div
            v-for="session in filteredSessions"
            :key="session.id"
            class="studio-session-row"
            :class="{ active: session.id === activeSession.id }"
          >
            <input
              v-if="renamingSessionId === session.id"
              v-model="renamingTitle"
              type="text"
              class="studio-rename-input"
              @keydown.enter.prevent="commitRenameSession(session.id)"
              @keydown.esc.prevent="cancelRenameSession()"
              @blur="commitRenameSession(session.id)"
            />
            <button
              v-else
              type="button"
              class="studio-session-select"
              @click="activeSessionId = session.id; confirmDeleteId = ''"
            >
              <span class="studio-session-name">{{ session.title }}</span>
            </button>
            <div v-if="renamingSessionId !== session.id" class="studio-session-actions">
              <button
                type="button"
                class="studio-icon-btn"
                :title="t('studioSessionRename')"
                :aria-label="t('studioSessionRename')"
                @click.stop="startRenameSession(session)"
              >
                <Icon name="pencil" :size="12" />
              </button>
              <button
                type="button"
                class="studio-icon-btn"
                :title="session.archived ? t('studioSessionRestore') : t('studioSessionArchive')"
                :aria-label="session.archived ? t('studioSessionRestore') : t('studioSessionArchive')"
                @click.stop="toggleArchiveSession(session)"
              >
                <Icon :name="session.archived ? 'arrowLeft' : 'archive'" :size="12" />
              </button>
              <button
                type="button"
                class="studio-icon-btn"
                :class="{ danger: confirmDeleteId === session.id }"
                :title="confirmDeleteId === session.id ? t('studioSessionDeleteConfirm') : t('studioSessionDelete')"
                :aria-label="confirmDeleteId === session.id ? t('studioSessionDeleteConfirm') : t('studioSessionDelete')"
                @click.stop="requestDeleteSession(session.id)"
              >
                <span v-if="confirmDeleteId === session.id" class="studio-del-confirm">{{ t("studioSessionDeleteConfirm") }}</span>
                <Icon v-else name="trash" :size="12" />
              </button>
            </div>
          </div>
        </div>

        <div class="studio-card-actions">
          <button type="button" class="btn btn-sm" @click="forkActiveSession">{{ t("studioForkSession") }}</button>
          <button type="button" class="btn btn-sm" @click="copySessionMarkdown">{{ t("studioExportMd") }}</button>
        </div>

        <div class="studio-section-block">
          <span class="studio-section-label">{{ t("studioPersona") }}</span>
          <div class="studio-persona-grid">
            <button
              v-for="persona in STUDIO_PERSONAS"
              :key="persona.id"
              type="button"
              class="studio-persona-btn"
              :class="{ active: activeSession.persona === persona.id }"
              :title="t(persona.descKey)"
              @click="setPersona(persona.id)"
            >
              <span>{{ t(persona.labelKey) }}</span>
              <span class="studio-badge ai">{{ t(persona.badgeKey) }}</span>
            </button>
          </div>
        </div>

        <div class="studio-section-block">
          <span class="studio-section-label">{{ t("studioQuickCommands") }}</span>
          <div class="studio-chip-list">
            <button
              v-for="cmd in SLASH_COMMANDS"
              :key="cmd.id"
              type="button"
              class="studio-cmd-chip"
              :title="t(cmd.descKey)"
              @click="applySlashCommand(cmd.template)"
            >
              {{ cmd.id }}
            </button>
          </div>
        </div>
      </div>
    </aside>

    <div class="studio-col studio-col-center">
      <header class="studio-center-bar">
        <div class="studio-header-left">
          <button
            type="button"
            class="btn btn-sm studio-toggle-btn"
            :class="{ active: sessionsOpen }"
            :aria-expanded="sessionsOpen"
            @click="sessionsOpen = !sessionsOpen"
          >
            <Icon name="menu" :size="12" />
            <span>{{ t("studioSessions") }} ({{ activeSessionCount }})</span>
          </button>
          <span class="studio-header-title" :title="activeSession.title">{{ activeSession.title }}</span>
        </div>
        <div class="studio-header-right">
          <select
            class="studio-persona-select"
            :value="activeSession.persona"
            :aria-label="t('studioPersona')"
            @change="setPersona(($event.target as HTMLSelectElement).value as StudioPersonaId)"
          >
            <option v-for="persona in STUDIO_PERSONAS" :key="persona.id" :value="persona.id">
              {{ t(persona.labelKey) }}
            </option>
          </select>
          <button
            type="button"
            class="btn btn-sm"
            :disabled="evalBusy || !projectRoot"
            @click="runGoldenEval"
          >
            <Icon name="barChart" :size="12" />
            <span>{{ evalBusy ? (state.lang === "en" ? "Evaluating..." : "评测中...") : (state.lang === "en" ? "Eval AI KB" : "评测 AI 知识库") }}</span>
          </button>
          <button type="button" class="btn btn-sm" @click="createNewSession">
            <Icon name="plus" :size="12" />
            <span>{{ t("studioNewSession") }}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm studio-toggle-btn"
            :class="{ active: contextOpen }"
            :aria-expanded="contextOpen"
            @click="contextOpen = !contextOpen"
          >
            <Icon name="layers" :size="12" />
            <span>{{ t("studioContext") }}</span>
          </button>
        </div>
      </header>

      <div v-if="evalReport" class="card" style="margin: 8px 16px 0; padding: 8px 12px;">
        <div style="display:flex;flex-wrap:wrap;align-items:center;gap:8px;justify-content:space-between;">
          <div style="display:flex;flex-wrap:wrap;align-items:center;gap:6px;" class="tabular">
            <span class="chip">{{ state.lang === "en" ? `Baseline ${(evalReport.baseline_avg_recall * 100).toFixed(0)}% → dbcanon ${(evalReport.dbcanon_avg_recall * 100).toFixed(0)}% (${evalReport.recall_gain_pct >= 0 ? "+" : ""}${evalReport.recall_gain_pct.toFixed(1)}%)` : `基线召回 ${(evalReport.baseline_avg_recall * 100).toFixed(0)}% → dbcanon ${(evalReport.dbcanon_avg_recall * 100).toFixed(0)}% (${evalReport.recall_gain_pct >= 0 ? "+" : ""}${evalReport.recall_gain_pct.toFixed(1)}%)` }}</span>
            <span class="badge">{{ state.lang === "en" ? `Score ${evalReport.overall_score}/100` : `综合分 ${evalReport.overall_score}/100` }}</span>
            <span class="badge">{{ state.lang === "en" ? `Passed ${evalReport.passed_cases}/${evalReport.total_cases}` : `通过 ${evalReport.passed_cases}/${evalReport.total_cases} 题` }}</span>
          </div>
          <div style="display:flex;gap:6px;">
            <button type="button" class="btn btn-sm btn-quiet" @click="evalCasesOpen = !evalCasesOpen">
              {{ evalCasesOpen ? (state.lang === "en" ? "Hide cases" : "收起明细") : (state.lang === "en" ? "Show cases" : "展开明细") }}
            </button>
            <button type="button" class="btn btn-sm btn-quiet" @click="evalReport = null">
              <Icon name="close" :size="12" />
            </button>
          </div>
        </div>
        <div v-if="evalCasesOpen" style="margin-top:8px;display:flex;flex-direction:column;gap:4px;max-height:180px;overflow:auto;">
          <div v-for="c in evalReport.cases" :key="c.id" style="display:flex;align-items:center;gap:8px;font-size:12px;">
            <span class="badge">{{ c.passed ? "PASS" : "FAIL" }}</span>
            <span class="mono muted">{{ c.id }}</span>
            <span style="flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">{{ c.question }}</span>
            <span class="muted tabular">{{ (c.baseline_recall * 100).toFixed(0) }}% → {{ (c.dbcanon_recall * 100).toFixed(0) }}%</span>
          </div>
        </div>
      </div>

      <div v-if="storageSettings.airGappedMode || !isAiConfigured" class="studio-notice-banner">
        <span class="studio-notice-text">
          {{ storageSettings.airGappedMode ? t("studioConfigBannerAirGapped") : t("studioConfigBannerUnconfigured") }}
        </span>
        <button type="button" class="btn btn-sm btn-quiet" @click="openAiSettings">
          {{ t("studioOpenAiSettings") }}
        </button>
      </div>

      <div ref="streamRef" class="studio-stream">
        <div v-if="!activeSession.messages.length" class="studio-empty">
          <div class="studio-empty-title">{{ t("studioEmptyTitle") }}</div>
          <div class="studio-empty-desc">{{ t("studioEmptyDesc") }}</div>
          <div class="studio-starter-grid">
            <button
              v-for="item in starterPrompts"
              :key="item.id"
              type="button"
              class="studio-starter-card"
              @click="runStarterPrompt(item.prompt)"
            >
              <span class="studio-starter-title">{{ t(item.labelKey) }}</span>
              <span class="studio-starter-cmd mono">{{ item.prompt }}</span>
            </button>
          </div>
        </div>

        <article
          v-for="msg in activeSession.messages"
          :key="msg.id"
          class="studio-msg"
          :class="msg.role"
        >
          <div class="studio-msg-head">
            <span>{{ msg.role === "user" ? t("studioRoleUser") : t("studioTitle") }} · {{ msg.persona }}</span>
            <div class="studio-badges">
              <span v-if="msg.streaming" class="studio-badge ai">{{ t("studioStreamingStatus") }}</span>
              <span v-else-if="msg.stopped" class="studio-badge">{{ t("studioStoppedNotice") }}</span>
              <span v-if="msg.provider || msg.model" class="studio-badge ai mono">
                {{ [msg.provider, msg.model].filter(Boolean).join(" / ") }}
              </span>
              <span v-if="msg.elapsedMs" class="tabular">{{ msg.elapsedMs }}ms</span>
              <span v-if="msg.redactionCount > 0">{{ t("studioPrivacyRedacted", msg.redactionCount) }}</span>
            </div>
          </div>
          <div class="studio-msg-body">{{ msg.content }}<span v-if="msg.streaming" class="ai-stream-cursor" aria-hidden="true"></span><span v-else-if="msg.stopped && !msg.content" class="studio-popup-detail">{{ t("studioStoppedNotice") }}</span></div>
          <div v-if="isProviderErrorMessage(msg)" class="studio-card-actions" style="margin-top:6px;">
            <button type="button" class="btn btn-sm btn-primary" @click="openAiSettings">
              <Icon name="settings" :size="12" />
              <span>{{ state.lang === "zh" ? "打开 AI 设置" : "Open AI Settings" }}</span>
            </button>
          </div>

          <div v-if="msg.kbHits && msg.kbHits.length" class="studio-card">
            <div class="studio-card-head">{{ t("studioKbHitsTitle") }} ({{ msg.kbHits.length }})</div>
            <div class="studio-kb-list">
              <div v-for="(hit, idx) in msg.kbHits" :key="`${hit.source_path}-${idx}`" class="studio-kb-item">
                <div class="studio-kb-meta">
                  <span class="studio-kb-title">{{ hit.title || hit.source_path }}</span>
                  <span class="mono">{{ hit.source_path }} · {{ hit.score.toFixed(2) }}</span>
                </div>
                <div class="studio-kb-snippet">{{ hit.snippet }}</div>
              </div>
            </div>
          </div>

          <details v-if="msg.traces.length" class="studio-trace-box">
            <summary class="studio-trace-summary">{{ t("studioTracesTitle") }} ({{ msg.traces.length }})</summary>
            <div class="studio-trace-list">
              <div v-for="trace in msg.traces" :key="trace.id">
                <code>{{ trace.tool }}</code> · {{ trace.durationMs }}ms · {{ trace.summary }}
              </div>
            </div>
          </details>

          <div v-if="msg.council.length" class="studio-card">
            <div class="studio-card-head">{{ t("studioCouncilTitle") }}</div>
            <div class="studio-council-grid">
              <div v-for="op in msg.council" :key="op.role" class="studio-mini-card">
                <div class="studio-mini-title">{{ op.role }} · {{ op.verdict }}</div>
                <div>{{ op.detail }}</div>
              </div>
            </div>
          </div>

          <div v-if="msg.arena" class="studio-card">
            <div class="studio-card-head">{{ t("studioArenaTitle") }}</div>
            <div class="studio-arena-grid">
              <div class="studio-mini-card">
                <div class="studio-mini-title">{{ msg.arena.modelA.name }} · {{ msg.arena.modelA.latencyMs }}ms</div>
                <div>{{ msg.arena.modelA.answer }}</div>
              </div>
              <div class="studio-mini-card">
                <div class="studio-mini-title">{{ msg.arena.modelB.name }} · {{ msg.arena.modelB.latencyMs }}ms</div>
                <div>{{ msg.arena.modelB.answer }}</div>
              </div>
            </div>
          </div>

          <div v-if="msg.diffCard" class="studio-card">
            <div class="studio-card-head">
              <span>{{ t("studioDiffTitle") }} · {{ msg.diffCard.filePath }}</span>
              <span v-if="msg.diffCard.decision !== 'pending'" class="studio-badge ok">
                {{ diffStatusLabel(msg.diffCard) }}
              </span>
            </div>
            <textarea
              v-if="editingDiffId === msg.diffCard.id"
              v-model="editingDiffText"
              class="studio-diff-editor"
            ></textarea>
            <pre v-else class="studio-pre">{{ msg.diffCard.after }}</pre>
            <div class="studio-card-actions">
              <button
                v-if="editingDiffId === msg.diffCard.id"
                type="button"
                class="btn btn-sm btn-primary"
                @click="saveDiffEdit(msg.diffCard)"
              >
                {{ t("studioDiffSaveEdit") }}
              </button>
              <template v-else>
                <button type="button" class="btn btn-sm btn-primary" @click="setDiffDecision(msg.diffCard, 'accepted')">
                  {{ t("studioDiffAccept") }}
                </button>
                <button type="button" class="btn btn-sm" @click="startDiffEdit(msg.diffCard)">
                  {{ t("studioDiffEdit") }}
                </button>
                <button type="button" class="btn btn-sm" @click="setDiffDecision(msg.diffCard, 'rejected')">
                  {{ t("studioDiffReject") }}
                </button>
              </template>
            </div>
          </div>

          <div v-if="msg.sqlWarning && !msg.sqlCard" class="studio-card">
            <div class="studio-card-head">
              <span>{{ t("studioSqlBlockedHint") }}</span>
              <span class="studio-badge">{{ t("studioSqlUnverified") }}</span>
            </div>
            <div class="studio-popup-detail">{{ msg.sqlWarning }}</div>
          </div>

          <div v-if="msg.sqlCard" class="studio-card">
            <div class="studio-card-head">
              <span>{{ t("studioSqlTitle") }}</span>
              <span class="studio-badge" :class="{ ok: msg.sqlCard.readonlyVerified }">
                {{ msg.sqlCard.readonlyVerified ? t("readonly") : t("studioSqlUnverified") }}
              </span>
            </div>
            <div v-if="msg.sqlCard.warning" class="studio-popup-detail">{{ msg.sqlCard.warning }}</div>
            <pre class="studio-pre">{{ msg.sqlCard.sql }}</pre>
            <div class="studio-card-actions">
              <button type="button" class="btn btn-sm" @click="openSqlInQuery(msg.sqlCard.sql)">
                {{ t("studioSqlOpenQuery") }}
              </button>
              <button type="button" class="btn btn-sm" @click="saveSqlToQueries(msg.sqlCard.sql)">
                {{ state.lang === "zh" ? "保存为常用 SQL" : "Save SQL" }}
              </button>
            </div>
          </div>

          <div v-if="msg.citations.length" class="studio-citations">
            <span class="studio-section-label">{{ t("studioCitationsTitle") }}</span>
            <template v-for="cit in msg.citations" :key="cit.id">
              <button
                type="button"
                class="studio-citation-chip"
                @click="openCitation(cit)"
              >
                {{ cit.label }}
              </button>
              <button
                v-if="cit.target === 'table'"
                type="button"
                class="studio-citation-chip"
                :title="state.lang === 'zh' ? '查看血缘' : 'Open Lineage'"
                @click="openLineageForTable(cit.ref)"
              >
                <Icon name="link" :size="10" />
                <span>{{ state.lang === "zh" ? "血缘" : "Lineage" }}</span>
              </button>
            </template>
          </div>
        </article>
      </div>

      <div class="studio-composer-wrap">
        <div v-if="filteredMentions.length" class="studio-popup" role="listbox">
          <button
            v-for="item in filteredMentions"
            :key="item.label"
            type="button"
            class="studio-popup-item"
            @click="insertMention(item)"
          >
            <span>{{ item.label }}</span>
            <span class="studio-popup-detail">{{ item.detail }}</span>
          </button>
        </div>

        <div v-else-if="filteredCommands.length" class="studio-popup" role="listbox">
          <button
            v-for="cmd in filteredCommands"
            :key="cmd.id"
            type="button"
            class="studio-popup-item"
            @click="applySlashCommand(cmd.template)"
          >
            <span>{{ cmd.id }}</span>
            <span class="studio-popup-detail">{{ t(cmd.labelKey) }}</span>
          </button>
        </div>

        <div class="studio-composer-row">
          <textarea
            ref="composerRef"
            v-model="draft"
            class="studio-textarea"
            :placeholder="t('studioComposerPlaceholder')"
            @keydown="onComposerKeydown"
          ></textarea>
          <button v-if="sending" type="button" class="btn" @click="stopGeneration">
            {{ t("studioStop") }}
          </button>
          <button v-else type="button" class="btn btn-primary" :disabled="!draft.trim()" @click="sendPrompt">
            {{ t("studioSend") }}
          </button>
        </div>
        <div class="studio-composer-foot">{{ t("studioComposerHint") }}</div>
      </div>
    </div>

    <aside v-if="contextOpen" class="studio-col studio-col-right">
      <div class="studio-col-head">
        <span class="studio-col-title">{{ t("studioContext") }}</span>
        <div class="studio-col-head-actions">
          <button v-if="tableNames.length" type="button" class="btn btn-sm" @click="pinActiveTable">
            {{ t("studioPinAddTable") }}
          </button>
          <button
            type="button"
            class="studio-icon-btn"
            :title="t('studioClosePanel')"
            :aria-label="t('studioClosePanel')"
            @click="contextOpen = false"
          >
            <Icon name="close" :size="12" />
          </button>
        </div>
      </div>
      <div class="studio-col-scroll">
        <div class="studio-section-block">
          <div class="studio-badges">
            <button
              type="button"
              class="studio-badge studio-badge-btn"
              :class="{ ok: activeSession.scopeLock.enabled }"
              :title="activeSession.scopeLock.enabled ? t('studioScopeLockedHint') : t('studioScopeOpenHint')"
              @click="activeSession.scopeLock.enabled = !activeSession.scopeLock.enabled; persist()"
            >
              <Icon name="lock" :size="11" />
              <span>{{ activeSession.scopeLock.enabled ? t("studioScopeLocked") : t("studioScopeOpen") }}</span>
            </button>
            <span class="studio-badge" :class="totalRedacted > 0 ? 'warn' : 'ok'" :title="t('studioPrivacyHint')">
              <Icon name="shield" :size="11" />
              <span>{{ totalRedacted > 0 ? t("studioPrivacyRedacted", totalRedacted) : t("studioPrivacyVerified") }}</span>
            </span>
            <span v-if="storageSettings.airGappedMode" class="studio-badge ai">
              <span>{{ t("studioAirGapped") }}</span>
            </span>
          </div>
          <div class="studio-budget">
            <span>{{ t("studioTokenBudget", usedTokens, TOKEN_BUDGET_MAX) }}</span>
            <span class="studio-budget-track">
              <span class="studio-budget-fill" :style="{ width: `${budgetPct}%` }"></span>
            </span>
          </div>
          <div class="studio-card-actions">
            <button type="button" class="btn btn-sm btn-quiet" @click="go('issues')">
              {{ t("studioJumpAiRequests") }}
            </button>
            <button
              v-if="activeSession.messages.length"
              type="button"
              class="btn btn-sm btn-quiet"
              @click="clearActiveMessages"
            >
              {{ t("studioSessionClear") }}
            </button>
          </div>
        </div>

        <div class="studio-section-block">
          <span class="studio-section-label">{{ t("studioPinboardTitle") }}</span>
          <div v-if="!activeSession.pins.length" class="studio-popup-detail">
            {{ t("studioPinboardEmpty") }}
          </div>
          <div v-for="pin in activeSession.pins" :key="pin.id" class="studio-pin-item">
            <span>{{ pin.label }}</span>
            <button type="button" class="btn btn-sm" @click="removePin(pin.id)">
              {{ t("studioPinRemove") }}
            </button>
          </div>
        </div>

        <div class="studio-section-block">
          <span class="studio-section-label">{{ t("studioPrivacySummaryTitle") }}</span>
          <div class="studio-popup-detail">
            {{ totalRedacted > 0 ? t("studioPrivacySummaryRedacted", totalRedacted) : t("studioPrivacySummaryOk") }}
          </div>
        </div>

        <div class="studio-section-block">
          <span class="studio-section-label">{{ t("studioPlanTitle") }}</span>
          <div
            v-for="step in activeSession.plan"
            :key="step.id"
            class="studio-plan-step"
            :class="step.status"
          >
            <span class="studio-plan-dot"></span>
            <span>{{ planStepLabel(step) }}</span>
          </div>
        </div>
      </div>
    </aside>
  </section>
</template>

<style scoped>
.ai-stream-cursor {
  display: inline-block;
  width: 6px;
  height: 1em;
  margin-left: 2px;
  vertical-align: text-bottom;
  background: currentColor;
  opacity: 0.75;
  animation: ai-stream-blink 1s steps(1, end) infinite;
}

@keyframes ai-stream-blink {
  50% {
    opacity: 0.15;
  }
}
</style>
