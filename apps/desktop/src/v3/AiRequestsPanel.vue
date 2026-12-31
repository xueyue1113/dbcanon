<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import ErrorBanner from "./ErrorBanner.vue";
import GovSwitch from "./GovSwitch.vue";
import Icon from "./Icon.vue";
import {
  aiRequestDismiss,
  aiRequestResolve,
  aiRequestsList,
  type AiGovernanceRequest,
  type AiRequestCounts,
  type AiRequestPriority,
  type AiRequestStatus,
} from "./api/ai";
import { tryCopyText } from "./clipboard";
import { bumpAiRequests, loadOverview, loadProjectStatus, projectRoot, state, t, toast, showToast } from "./state";
import { formatStamp } from "./time";

type StatusFilter = AiRequestStatus | "all";
type PriorityFilter = AiRequestPriority | "all";

const emit = defineEmits<{
  "counts-updated": [counts: AiRequestCounts];
}>();

const statusFilter = ref<StatusFilter>("open");
const priorityFilter = ref<PriorityFilter>("all");
const requestQuery = ref("");
const items = ref<AiGovernanceRequest[]>([]);

const priorityPills = computed<{ value: PriorityFilter; label: string; count: number }[]>(() => {
  const all = items.value;
  return [
    { value: "all", label: t("aiReqPrioAll"), count: all.length },
    { value: "high", label: t("aiReqPrio_high"), count: all.filter((i) => i.priority === "high").length },
    { value: "medium", label: t("aiReqPrio_medium"), count: all.filter((i) => i.priority === "medium").length },
    { value: "low", label: t("aiReqPrio_low"), count: all.filter((i) => i.priority === "low").length },
  ];
});

const visibleItems = computed(() => {
  const needle = requestQuery.value.trim().toLowerCase();
  const prio = priorityFilter.value;
  return items.value.filter((item) => {
    if (prio !== "all" && item.priority !== prio) return false;
    if (!needle) return true;
    return `${item.table ?? ""} ${item.column ?? ""} ${item.question ?? ""} ${item.id}`.toLowerCase().includes(needle);
  });
});

async function copyOpenDigest(): Promise<void> {
  const list = visibleItems.value.filter((i) => i.status === "open");
  const target = list.length ? list : visibleItems.value;
  if (!target.length) return;
  const stamp = new Date().toISOString().slice(0, 16).replace("T", " ");
  const lines = [
    `# dbcanon AI Governance Requests (${stamp})`,
    "",
    ...target.slice(0, 60).map((item) => {
      const targetName = item.column ? `${item.table}.${item.column}` : item.table || item.id;
      return `- [ ] **[${item.priority.toUpperCase()}]** \`${targetName}\` (${kindLabel(item.kind)}) — ${item.question}`;
    }),
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("aiReqOpenDigestCopied", target.length));
}

async function copySelectedRequest(): Promise<void> {
  const cur = selected.value;
  if (!cur) return;
  const target = cur.column ? `${cur.table}.${cur.column}` : cur.table || cur.id;
  const lines = [
    `## AI Governance Request: ${target}`,
    `- Status: ${cur.status} · Priority: ${cur.priority}`,
    `- Question: ${cur.question}`,
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}
const counts = ref<AiRequestCounts>({ open: 0, resolved: 0, dismissed: 0, total: 0 });
const selectedId = ref<string | null>(null);
const loading = ref(false);
const busy = ref(false);
const errorText = ref("");
const resolutionDraft = ref("");
const applyNote = ref(true);

const selected = computed<AiGovernanceRequest | null>(() => {
  const list = visibleItems.value;
  if (!list.length) return null;
  if (!selectedId.value) return list[0];
  return list.find((item) => item.id === selectedId.value) ?? list[0];
});

const statusPills = computed<{ value: StatusFilter; label: string; count: number }[]>(() => [
  { value: "open", label: t("aiReqStatusOpen"), count: counts.value.open },
  { value: "resolved", label: t("aiReqStatusResolved"), count: counts.value.resolved },
  { value: "dismissed", label: t("aiReqStatusDismissed"), count: counts.value.dismissed },
  { value: "all", label: t("aiReqStatusAll"), count: counts.value.total },
]);

function kindLabel(kind: string): string {
  const key = `aiReqKind_${kind}`;
  const value = t(key);
  return value === key ? kind : value;
}

function statusLabel(status: AiRequestStatus): string {
  const key = `aiReqStat_${status}`;
  const value = t(key);
  return value === key ? status : value;
}

function priorityLabel(priority: AiRequestPriority): string {
  const key = `aiReqPrio_${priority}`;
  const value = t(key);
  return value === key ? priority : value;
}

function fieldLabel(item: AiGovernanceRequest): string {
  return item.column ? `${item.table}.${item.column}` : item.table;
}

function syncDraftFromSelected(): void {
  const current = selected.value;
  if (!current) {
    resolutionDraft.value = "";
    applyNote.value = false;
    return;
  }
  resolutionDraft.value = current.resolution ?? "";
  applyNote.value = Boolean(current.column);
}

watch(selected, () => {
  syncDraftFromSelected();
});

let listSeq = 0;
async function loadList(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    items.value = [];
    counts.value = { open: 0, resolved: 0, dismissed: 0, total: 0 };
    selectedId.value = null;
    emit("counts-updated", counts.value);
    return;
  }
  const seq = ++listSeq;
  loading.value = true;
  errorText.value = "";
  try {
    const view = await aiRequestsList({
      project_root: root,
      status: statusFilter.value === "all" ? null : statusFilter.value,
    });
    if (seq !== listSeq) return;
    items.value = view?.items ?? [];
    counts.value = view?.counts ?? { open: 0, resolved: 0, dismissed: 0, total: 0 };
    emit("counts-updated", counts.value);
    if (selectedId.value && !items.value.some((item) => item.id === selectedId.value)) {
      selectedId.value = items.value[0]?.id ?? null;
    } else if (!selectedId.value && items.value.length) {
      selectedId.value = items.value[0].id;
    }
    syncDraftFromSelected();
  } catch (reason) {
    errorText.value = String(reason);
  } finally {
    loading.value = false;
  }
}

function selectItem(item: AiGovernanceRequest): void {
  selectedId.value = item.id;
}

function pickCandidate(candidate: string): void {
  resolutionDraft.value = candidate;
}

function changeFilter(next: StatusFilter): void {
  if (statusFilter.value === next) return;
  statusFilter.value = next;
  void loadList();
}

async function resolveCurrent(): Promise<void> {
  const root = projectRoot.value;
  const current = selected.value;
  if (!root || !current || busy.value) return;
  const resolution = resolutionDraft.value.trim();
  if (!resolution) {
    toast(t("aiReqNeedResolution"));
    return;
  }
  busy.value = true;
  errorText.value = "";
  try {
    await aiRequestResolve({
      project_root: root,
      id: current.id,
      resolution,
      resolved_by: window.localStorage.getItem("dbcanon.v3.actor")?.trim() || null,
      apply_note: Boolean(applyNote.value),
    });
    bumpAiRequests();
    if (applyNote.value) {
      void loadOverview();
      void loadProjectStatus();
    }
    toast(t("aiReqResolvedToast"));
    await loadList();
  } catch (reason) {
    errorText.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function dismissCurrent(): Promise<void> {
  const root = projectRoot.value;
  const current = selected.value;
  if (!root || !current || busy.value) return;
  busy.value = true;
  errorText.value = "";
  try {
    await aiRequestDismiss({
      project_root: root,
      id: current.id,
      reason: resolutionDraft.value.trim() || null,
      resolved_by: window.localStorage.getItem("dbcanon.v3.actor")?.trim() || null,
    });
    bumpAiRequests();
    toast(t("aiReqDismissedToast"));
    await loadList();
  } catch (reason) {
    errorText.value = String(reason);
  } finally {
    busy.value = false;
  }
}

watch(projectRoot, () => {
  void loadList();
});

onMounted(() => {
  void loadList();
});
</script>

<template>
  <div class="ai-req-panel">
    <div class="ai-req-head">
      <div class="ai-req-pills" role="tablist" :aria-label="t('aiReqTitle')">
        <button
          v-for="pill in statusPills"
          :key="pill.value"
          type="button"
          class="ai-req-pill"
          :class="{ active: statusFilter === pill.value }"
          role="tab"
          :aria-selected="statusFilter === pill.value"
          @click="changeFilter(pill.value)"
        >
          <span>{{ pill.label }}</span>
          <span class="ai-req-pill-count dc-num">{{ pill.count }}</span>
        </button>
      </div>
      <div class="ai-req-head-actions">
        <input
          v-model="requestQuery"
          type="text"
          class="input ai-req-search"
          :placeholder="t('aiReqSearchPlaceholder')"
          :aria-label="t('aiReqSearchPlaceholder')"
        />
        <button v-if="visibleItems.length" type="button" class="btn btn-sm" @click="copyOpenDigest()">
          <Icon name="export" :size="12" />
          <span>{{ t("aiReqCopyOpenDigest") }}</span>
        </button>
        <button v-if="selected" type="button" class="btn btn-sm" @click="copySelectedRequest()">
          <Icon name="copy" :size="12" />
          <span>{{ t("aiReqCopyContext") }}</span>
        </button>
        <button type="button" class="btn btn-sm" :disabled="loading || busy" @click="loadList()">
          {{ t("aiReqRefresh") }}
        </button>
      </div>
    </div>

    <div v-if="items.length" class="ai-req-prio-bar" role="group">
      <button
        v-for="pp in priorityPills"
        :key="pp.value"
        type="button"
        class="ai-req-pill"
        :class="{ active: priorityFilter === pp.value }"
        @click="priorityFilter = pp.value"
      >
        <span v-if="pp.value !== 'all'" class="ai-req-prio-dot" :class="`prio-${pp.value}`" />
        <span>{{ pp.label }}</span>
        <span class="ai-req-pill-count dc-num">{{ pp.count }}</span>
      </button>
    </div>

    <ErrorBanner v-if="errorText" :summary="errorText" />

    <div v-if="!projectRoot" class="ai-req-empty">
      <p class="section-note">{{ t("aiReqNoProject") }}</p>
    </div>

    <div v-else-if="loading && !items.length" class="ai-req-empty">
      <p class="section-note">{{ t("aiReqLoading") }}</p>
    </div>

    <div v-else-if="!items.length || !visibleItems.length" class="ai-req-empty">
      <Icon :name="!items.length && statusFilter === 'open' ? 'check' : 'filter'" :size="20" class="ai-req-empty-icon" />
      <p class="ai-req-empty-text">
        {{ !items.length && statusFilter === "open" ? t("aiReqEmpty") : t("aiReqEmptyFiltered") }}
      </p>
    </div>

    <div v-else class="ai-req-split">
      <div class="ai-req-list" role="listbox" :aria-label="t('aiReqTitle')">
        <button
          v-for="item in visibleItems"
          :key="item.id"
          type="button"
          class="ai-req-item"
          :class="{ active: selected?.id === item.id }"
          role="option"
          :aria-selected="selected?.id === item.id"
          @click="selectItem(item)"
        >
          <div class="ai-req-item-top">
            <span
              class="ai-req-prio-dot"
              :class="`prio-${item.priority}`"
              :title="priorityLabel(item.priority)"
            />
            <span class="ai-req-kind-tag">{{ kindLabel(item.kind) }}</span>
            <span class="ai-req-field dc-mono dc-truncate">{{ fieldLabel(item) }}</span>
            <span v-if="item.hit_count > 1" class="ai-req-hit-badge dc-num">×{{ item.hit_count }}</span>
          </div>
          <p class="ai-req-item-question dc-clamp-2">{{ item.question }}</p>
          <div class="ai-req-item-meta">
            <span>{{ item.requested_by }}</span>
            <span class="ai-req-status-text" :class="`stat-${item.status}`">{{ statusLabel(item.status) }}</span>
          </div>
        </button>
      </div>

      <div v-if="selected" class="ai-req-detail">
        <div class="ai-req-detail-head">
          <div class="ai-req-detail-badges">
            <span class="ai-req-prio-dot" :class="`prio-${selected.priority}`" />
            <span class="ai-req-kind-tag">{{ kindLabel(selected.kind) }}</span>
            <span class="ai-req-status-pill" :class="`stat-${selected.status}`">{{ statusLabel(selected.status) }}</span>
            <span v-if="selected.hit_count > 1" class="ai-req-hit-badge dc-num">×{{ selected.hit_count }}</span>
          </div>
          <span class="ai-req-detail-target dc-mono">{{ fieldLabel(selected) }}</span>
        </div>

        <h2 class="ai-req-question">{{ selected.question }}</h2>

        <div class="ai-req-meta-row">
          <span>{{ t("aiReqRequestedBy") }}: <strong>{{ selected.requested_by }}</strong></span>
          <span>{{ formatStamp(selected.last_seen_at || selected.created_at, state.lang) }}</span>
        </div>

        <div v-if="selected.context" class="ai-req-section">
          <div class="ai-req-section-label">{{ t("aiReqContext") }}</div>
          <div class="ai-req-context">{{ selected.context }}</div>
        </div>

        <template v-if="selected.status === 'open'">
          <div v-if="selected.candidates.length" class="ai-req-section">
            <div class="ai-req-section-label">{{ t("aiReqCandidates") }}</div>
            <div class="ai-req-candidates">
              <button
                v-for="cand in selected.candidates"
                :key="cand"
                type="button"
                class="ai-req-candidate"
                :class="{ active: resolutionDraft.trim() === cand }"
                @click="pickCandidate(cand)"
              >
                {{ cand }}
              </button>
            </div>
          </div>

          <div class="ai-req-section">
            <label class="ai-req-section-label" for="ai-req-resolution">{{ t("aiReqResolutionLabel") }}</label>
            <textarea
              id="ai-req-resolution"
              v-model="resolutionDraft"
              class="ai-req-textarea"
              rows="3"
              :placeholder="t('aiReqResolutionPlaceholder')"
            />
          </div>

          <div class="ai-req-checkbox">
            <GovSwitch
              v-model="applyNote"
              :label="
                selected.column
                  ? (state.lang === 'zh' ? '同步写入字段注释' : 'Write column note')
                  : (state.lang === 'zh' ? '同步写入表备注' : 'Write table note')
              "
            />
          </div>

          <div class="ai-req-actions">
            <button type="button" class="btn btn-primary" :disabled="busy" @click="resolveCurrent()">
              {{ t("aiReqAcceptReply") }}
            </button>
            <button type="button" class="btn" :disabled="busy" @click="dismissCurrent()">
              {{ t("aiReqDismiss") }}
            </button>
          </div>
        </template>

        <div v-else class="ai-req-section ai-req-resolved-box">
          <div class="ai-req-section-label">{{ t("aiReqResultLabel") }}</div>
          <p class="ai-req-resolved-text">{{ selected.resolution || "—" }}</p>
          <div class="ai-req-meta-row">
            <span v-if="selected.resolved_by">{{ t("aiReqResolvedBy") }}: <strong>{{ selected.resolved_by }}</strong></span>
            <span v-if="selected.resolved_at">{{ t("aiReqResolvedAt") }}: {{ formatStamp(selected.resolved_at, state.lang) }}</span>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
