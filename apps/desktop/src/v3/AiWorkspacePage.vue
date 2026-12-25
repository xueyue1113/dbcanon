<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { consumePendingAiContext, formatContextPrompt, pendingAiContext } from "./aiBus";
import {
  SLASH_COMMANDS,
  STUDIO_PERSONAS,
  buildLocalAssistantReply,
  createStudioSession,
  estimateSessionTokens,
  exportSessionMarkdown,
  extractMentionToken,
  extractSlashToken,
  filterMentionCandidates,
  forkStudioSession,
  loadStorageSettings,
  loadStudioSessions,
  sanitizeOutboundText,
  saveStudioSessions,
  type MentionCandidate,
  type StudioCitation,
  type StudioPersonaId,
  type StudioSession,
  type YamlDiffCard,
} from "./api/studio";
import { go, openLineageForTable, openTable, overview, showToast, t } from "./state";

const TOKEN_BUDGET_MAX = 16000;

const sessions = ref<StudioSession[]>(loadStudioSessions());
if (!sessions.value.length) {
  sessions.value = [createStudioSession(t("studioDefaultSession"), "architect")];
  saveStudioSessions(sessions.value);
}

const activeSessionId = ref(sessions.value[0].id);
const sessionSearch = ref("");
const draft = ref("");
const sending = ref(false);
const editingDiffId = ref("");
const editingDiffText = ref("");
const storageSettings = ref(loadStorageSettings());
let replyTimer: number | null = null;

const activeSession = computed<StudioSession>(
  () => sessions.value.find((s) => s.id === activeSessionId.value) ?? sessions.value[0],
);

const filteredSessions = computed(() => {
  const q = sessionSearch.value.trim().toLowerCase();
  if (!q) return sessions.value;
  return sessions.value.filter((s) => s.title.toLowerCase().includes(q));
});

const tableNames = computed<string[]>(() => {
  const rows = overview.value?.tables ?? [];
  return rows.map((row) => row.name).filter(Boolean);
});

const mentionCandidates = computed<MentionCandidate[]>(() => {
  const items: MentionCandidate[] = [];
  for (const name of tableNames.value.slice(0, 40)) {
    items.push({ kind: "table", value: name, label: `@table:${name}`, detail: "table" });
    items.push({ kind: "lineage", value: name, label: `@lineage:${name}`, detail: "lineage" });
  }
  items.push(
    { kind: "metric", value: "gmv_daily", label: "@metric:gmv_daily", detail: "metric" },
    { kind: "glossary", value: "customer_id", label: "@glossary:customer_id", detail: "glossary" },
    { kind: "domain", value: "commerce", label: "@domain:commerce", detail: "domain" },
    { kind: "kb", value: "governance-sop", label: "@kb:governance-sop", detail: "kb" },
    { kind: "patrol", value: "latest", label: "@patrol:latest", detail: "patrol" },
    { kind: "snippet", value: "readonly-select", label: "@snippet:readonly-select", detail: "snippet" },
  );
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

function createNewSession(): void {
  const created = createStudioSession(
    `${t("studioDefaultSession")} ${sessions.value.length + 1}`,
    activeSession.value.persona,
  );
  sessions.value.unshift(created);
  activeSessionId.value = created.id;
  persist();
}

function forkActiveSession(): void {
  const forked = forkStudioSession(activeSession.value, t("studioForkSession"));
  sessions.value.unshift(forked);
  activeSessionId.value = forked.id;
  persist();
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

function applySlashCommand(template: string): void {
  draft.value = template;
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

function stopGeneration(): void {
  if (replyTimer !== null) {
    window.clearTimeout(replyTimer);
    replyTimer = null;
  }
  sending.value = false;
}

function sendPrompt(): void {
  const raw = draft.value.trim();
  if (!raw || sending.value) return;
  const session = activeSession.value;
  const sanitized = sanitizeOutboundText(raw);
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
  persist();
  replyTimer = window.setTimeout(() => {
    const reply = buildLocalAssistantReply(session, sanitized.sanitized, tableNames.value);
    session.messages.push(reply);
    session.plan = session.plan.map((step) => ({ ...step, status: "done" }));
    sending.value = false;
    replyTimer = null;
    persist();
  }, 160);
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

function setDiffDecision(card: YamlDiffCard, decision: "accepted" | "rejected"): void {
  card.decision = decision;
  persist();
}

function startDiffEdit(card: YamlDiffCard): void {
  editingDiffId.value = card.id;
  editingDiffText.value = card.after;
}

function saveDiffEdit(card: YamlDiffCard): void {
  card.after = editingDiffText.value;
  card.decision = "edited";
  editingDiffId.value = "";
  persist();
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
  draft.value = formatContextPrompt(payload);
  if (payload.table && !activeSession.value.pins.some((p) => p.kind === "table" && p.value === payload.table)) {
    activeSession.value.pins.push({
      id: `table-${payload.table}`,
      kind: "table",
      label: `@table:${payload.table}`,
      value: payload.table,
    });
    persist();
  }
}

onMounted(() => {
  storageSettings.value = loadStorageSettings();
  applyIncomingContext();
});

watch(pendingAiContext, (next) => {
  if (next) applyIncomingContext();
});
</script>

<template>
  <section class="studio-page" :aria-label="t('studioTitle')">
    <aside class="studio-col studio-col-left">
      <div class="studio-col-head">
        <span class="studio-col-title">{{ t("studioSessions") }}</span>
        <button type="button" class="btn btn-sm" @click="createNewSession">
          <Icon name="plus" :size="12" />
          <span>{{ t("studioNewSession") }}</span>
        </button>
      </div>
      <div class="studio-col-scroll">
        <input
          v-model="sessionSearch"
          type="text"
          class="studio-search"
          :placeholder="t('studioSearchSessions')"
        />

        <div class="studio-session-list">
          <button
            v-for="session in filteredSessions"
            :key="session.id"
            type="button"
            class="studio-session-item"
            :class="{ active: session.id === activeSession.id }"
            @click="activeSessionId = session.id"
          >
            <span class="studio-session-name">{{ session.title }}</span>
          </button>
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

        <div class="studio-section-block">
          <label class="studio-toggle-row">
            <span>{{ t("studioCouncilToggle") }}</span>
            <input v-model="activeSession.councilEnabled" type="checkbox" @change="persist" />
          </label>
          <label class="studio-toggle-row">
            <span>{{ t("studioArenaToggle") }}</span>
            <input v-model="activeSession.arenaEnabled" type="checkbox" @change="persist" />
          </label>
        </div>
      </div>
    </aside>

    <div class="studio-col studio-col-center">
      <div class="studio-center-bar">
        <div class="studio-badges">
          <button
            type="button"
            class="studio-badge"
            :class="{ ok: activeSession.scopeLock.enabled }"
            @click="activeSession.scopeLock.enabled = !activeSession.scopeLock.enabled; persist()"
          >
            <Icon name="lock" :size="11" />
            <span>{{ activeSession.scopeLock.enabled ? t("studioScopeLocked") : t("studioScopeOpen") }}</span>
          </button>
          <span class="studio-badge" :class="totalRedacted > 0 ? 'warn' : 'ok'">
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
      </div>

      <div class="studio-stream">
        <div v-if="!activeSession.messages.length" class="studio-empty">
          <div class="studio-empty-title">{{ t("studioEmptyTitle") }}</div>
          <div class="studio-empty-desc">{{ t("studioEmptyDesc") }}</div>
        </div>

        <article
          v-for="msg in activeSession.messages"
          :key="msg.id"
          class="studio-msg"
          :class="msg.role"
        >
          <div class="studio-msg-head">
            <span>{{ msg.role === "user" ? "User" : t("studioTitle") }} · {{ msg.persona }}</span>
            <span v-if="msg.redactionCount > 0">{{ t("studioPrivacyRedacted", msg.redactionCount) }}</span>
          </div>
          <div class="studio-msg-body">{{ msg.content }}</div>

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
                class="btn btn-sm btn-teal"
                @click="saveDiffEdit(msg.diffCard)"
              >
                {{ t("studioDiffSaveEdit") }}
              </button>
              <template v-else>
                <button type="button" class="btn btn-sm btn-teal" @click="setDiffDecision(msg.diffCard, 'accepted')">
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

          <div v-if="msg.sqlCard" class="studio-card">
            <div class="studio-card-head">
              <span>{{ t("studioSqlTitle") }}</span>
              <span class="studio-badge ok">{{ t("readonly") }}</span>
            </div>
            <pre class="studio-pre">{{ msg.sqlCard.sql }}</pre>
            <div class="studio-card-actions">
              <button type="button" class="btn btn-sm" @click="go('query')">
                {{ t("studioSqlOpenQuery") }}
              </button>
            </div>
          </div>

          <div v-if="msg.citations.length" class="studio-citations">
            <span class="studio-section-label">{{ t("studioCitationsTitle") }}</span>
            <button
              v-for="cit in msg.citations"
              :key="cit.id"
              type="button"
              class="studio-citation-chip"
              @click="openCitation(cit)"
            >
              {{ cit.label }}
            </button>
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
            v-model="draft"
            class="studio-textarea"
            :placeholder="t('studioComposerPlaceholder')"
            @keydown.ctrl.enter.prevent="sendPrompt"
            @keydown.meta.enter.prevent="sendPrompt"
          ></textarea>
          <button v-if="sending" type="button" class="btn" @click="stopGeneration">
            {{ t("studioStop") }}
          </button>
          <button v-else type="button" class="btn btn-teal" :disabled="!draft.trim()" @click="sendPrompt">
            {{ t("studioSend") }}
          </button>
        </div>
      </div>
    </div>

    <aside class="studio-col studio-col-right">
      <div class="studio-col-head">
        <span class="studio-col-title">{{ t("studioPinboardTitle") }}</span>
        <button v-if="tableNames.length" type="button" class="btn btn-sm" @click="pinActiveTable">
          {{ t("studioPinAddTable") }}
        </button>
      </div>
      <div class="studio-col-scroll">
        <div class="studio-section-block">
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
            <span>{{ step.role }}: {{ step.title }}</span>
          </div>
        </div>
      </div>
    </aside>
  </section>
</template>
