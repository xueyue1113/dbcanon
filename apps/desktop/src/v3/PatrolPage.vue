<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import Icon from "./Icon.vue";
import VimViewer from "./VimViewer.vue";
import { copyText } from "./clipboard";
import {
  notifyPreviewDigest,
  patrolConfigGet,
  patrolConfigSave,
  patrolDiffEntries,
  patrolEntryDetail,
  patrolHistoryList,
  patrolPinEntry,
  patrolRunNow,
  patrolScheduleScript,
  agentEnv,
  type ArchiveEntryView,
  type DigestPreviewView,
  type PatrolDetailView,
  type PatrolHistoryView,
  type PatrolView,
} from "./api";
import { loadLedger, projectRoot, state, t, toast } from "./state";
import { patrolDecisionLabel, patrolGitLabel } from "./i18n";
import { formatStamp } from "./time";

const plan = ref<PatrolView | null>(null);
const history = ref<PatrolHistoryView | null>(null);
const planOpen = ref(false);
const busy = ref(false);
const error = ref("");
const lastRun = ref<string>("");
const detail = ref<PatrolDetailView | null>(null);
const diffText = ref("");
const diffFrom = ref("");
const diffTo = ref("");
const preview = ref<DigestPreviewView | null>(null);
const form = ref({
  enabled: false,
  interval_hours: 24,
  retain: 30,
  archive_dir: "",
  git_commit: false,
  git_template: "",
  policy: { send_on_new_issues: true, send_on_structural_changes: true, send_on_first_run: false },
});

const entries = computed<ArchiveEntryView[]>(() => history.value?.entries ?? []);

function applyPlan(view: PatrolView): void {
  plan.value = view;
  form.value = {
    enabled: view.enabled,
    interval_hours: view.interval_hours,
    retain: view.retain,
    archive_dir: view.archive_dir,
    git_commit: view.git_commit,
    git_template: view.git_template,
    policy: { ...view.policy },
  };
}

async function load(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    applyPlan(await patrolConfigGet(root));
    history.value = await patrolHistoryList(root);
    if (!diffFrom.value) diffFrom.value = history.value.entries[1]?.id ?? "";
    if (!diffTo.value) diffTo.value = history.value.entries[0]?.id ?? "";
  } catch (reason) {
    error.value = String(reason);
  }
}

async function toggleEnabled(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const next = !form.value.enabled;
  form.value.enabled = next;
  try {
    applyPlan(
      await patrolConfigSave({
        project_root: root,
        enabled: next,
        interval_hours: form.value.interval_hours,
        retain: form.value.retain,
        archive_dir: form.value.archive_dir.trim() || null,
        git_commit: form.value.git_commit,
        git_template: form.value.git_template.trim() || null,
        policy: form.value.policy,
      }),
    );
  } catch (reason) {
    form.value.enabled = !next;
    error.value = String(reason);
  }
}

async function savePlan(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  busy.value = true;
  error.value = "";
  try {
    applyPlan(
      await patrolConfigSave({
        project_root: root,
        enabled: form.value.enabled,
        interval_hours: Number(form.value.interval_hours) || 24,
        retain: Number(form.value.retain) || 30,
        archive_dir: form.value.archive_dir.trim() || null,
        git_commit: form.value.git_commit,
        git_template: form.value.git_template.trim() || null,
        policy: form.value.policy,
      }),
    );
    planOpen.value = false;
    toast(t("patrolPlanSaved"));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function runNow(): Promise<void> {
  const root = projectRoot.value;
  if (!root || busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    const result = await patrolRunNow({ project_root: root, lang: state.lang });
    lastRun.value = `${result.entry.id} · ${patrolGitLabel(state.lang, result.git)} · ${patrolDecisionLabel(state.lang, result.notify_decision)}`;
    toast(t("patrolRunDone", result.new_issues, result.structural_changes));
    await load();
    void loadLedger();
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function pin(entry: ArchiveEntryView): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    applyPlan(await patrolPinEntry({ project_root: root, id: entry.id, pinned: !entry.starred }));
    history.value = await patrolHistoryList(root);
  } catch (reason) {
    error.value = String(reason);
  }
}

async function openDetail(entry: ArchiveEntryView): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    detail.value = await patrolEntryDetail({ project_root: root, id: entry.id });
  } catch (reason) {
    error.value = String(reason);
  }
}

async function compare(): Promise<void> {
  const root = projectRoot.value;
  if (!root || !diffFrom.value || !diffTo.value) return;
  try {
    const result = await patrolDiffEntries({
      project_root: root,
      from: diffFrom.value,
      to: diffTo.value,
      lang: state.lang,
    });
    diffText.value = result.markdown;
  } catch (reason) {
    error.value = String(reason);
  }
}

async function exportScript(os: string): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  error.value = "";
  try {
    const discovered = await agentEnv({ project_root: root, allow_readonly_query: false });
    if (!discovered.cli_path) {
      error.value = t("patrolScriptNoCli");
      return;
    }
    const script = await patrolScheduleScript({
      project_root: root,
      os,
      cli_path: discovered.cli_path,
    });
    toast(t("patrolScriptSaved", script.written_path));
    void copyText(script.content).catch(() => undefined);
  } catch (reason) {
    error.value = String(reason);
  }
}

async function loadPreview(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    preview.value = await notifyPreviewDigest({ project_root: root, lang: state.lang });
  } catch (reason) {
    error.value = String(reason);
  }
}

onMounted(() => {
  void load();
});
</script>

<template>
  <div class="canvas-container reading-narrow">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("patrolTitle") }}</h1>
        <p class="page-subtitle">{{ t("patrolDesc") }}</p>
      </div>
      <div class="title-actions">
        <button class="btn btn-sm" @click="planOpen = true">{{ t("patrolPlan") }}</button>
        <button class="btn btn-sm" @click="loadPreview()">{{ t("settingNotifyPreview") }}</button>
        <button class="btn btn-sm btn-primary" :disabled="busy" @click="runNow()">
          {{ busy ? t("loading") : t("patrolRun") }}
        </button>
      </div>
    </div>

    <div class="policy-strip">
      <span class="section-note">{{ t("patrolToggle") }}</span>
      <button class="gov-switch" :class="{ active: form.enabled }" :aria-pressed="form.enabled" @click="toggleEnabled()">
        <span class="switch-track" :class="{ on: form.enabled }"><span class="switch-thumb"></span></span>
        <span>{{ form.enabled ? t("patrolEnabled") : t("patrolDisabled") }}</span>
      </button>
      <span class="policy-sep">·</span>
      <span class="mono section-note">
        {{ history?.next_run_at ? t("patrolNextRun", formatStamp(history.next_run_at, state.lang)) : t("patrolNoPlan") }}
      </span>
      <span class="policy-sep">·</span>
      <span class="mono section-note">{{ history?.archive_dir ?? plan?.archive_dir ?? "—" }}</span>
    </div>
    <p v-if="form.enabled" class="section-note" style="margin-top: 6px">{{ t("patrolInAppHint") }}</p>
    <p v-if="lastRun" class="mono section-note" style="margin-top: 6px">{{ lastRun }}</p>
    <p v-if="error" class="section-note" style="color: var(--issue)">{{ error }}</p>

    <div class="well" style="padding: 18px; margin-top: 18px">
      <div class="section-head">
        <h2 class="section-title">{{ t("patrolTimeline") }}</h2>
        <span class="badge mono">{{ t("patrolEntryCount", entries.length) }}</span>
      </div>
      <div v-if="entries.length" class="archive-timeline">
        <div v-for="entry in entries" :key="entry.id" class="policy-strip" style="gap: 12px; flex-wrap: wrap">
          <span class="mono" style="font-weight: 600">{{ formatStamp(entry.created_at, state.lang) }}</span>
          <span class="section-note">{{ t("patrolIssues") }} {{ entry.issue_count }}</span>
          <span class="section-note">{{ t("patrolStructural") }} {{ entry.change_total }}</span>
          <span class="section-note mono">{{ entry.table_count }} / {{ entry.column_count }}</span>
          <span v-if="entry.starred" class="badge mono">{{ t("patrolPin") }}</span>
          <div style="display: flex; gap: 6px; margin-left: auto">
            <button class="btn btn-sm" @click="openDetail(entry)">{{ t("patrolDetail") }}</button>
            <button class="btn btn-sm" @click="pin(entry)">{{ entry.starred ? t("patrolUnpin") : t("patrolPin") }}</button>
          </div>
        </div>
      </div>
      <div v-else class="archive-timeline">
        <div class="section-note" style="padding: 18px">{{ t("patrolEmptyTitle") }}</div>
        <p class="section-note">{{ t("patrolEmptyHint") }}</p>
      </div>
    </div>

    <div v-if="entries.length > 1" class="well" style="padding: 18px; margin-top: 14px">
      <div class="section-head">
        <h2 class="section-title">{{ t("patrolDiffTitle") }}</h2>
        <span class="section-note">{{ t("patrolCompareHint") }}</span>
      </div>
      <div style="display: flex; gap: 8px; align-items: center; flex-wrap: wrap">
        <select v-model="diffFrom" class="select" style="max-width: 220px">
          <option v-for="entry in entries" :key="entry.id" :value="entry.id">{{ formatStamp(entry.created_at, state.lang) }}</option>
        </select>
        <span class="section-note">→</span>
        <select v-model="diffTo" class="select" style="max-width: 220px">
          <option v-for="entry in entries" :key="entry.id" :value="entry.id">{{ formatStamp(entry.created_at, state.lang) }}</option>
        </select>
        <button class="btn btn-sm" @click="compare()">{{ t("patrolCompare") }}</button>
      </div>
      <VimViewer
        v-if="diffText"
        :text="diffText"
        filename="diff.patch"
        max-height="320px"
        style="margin-top: 10px"
      />
    </div>

    <div v-if="planOpen" class="backdrop drawer-backdrop" @click.self="planOpen = false">
      <aside class="drawer-sheet wide">
        <div class="modal-head">
          <div class="modal-title">{{ t("patrolPlan") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="planOpen = false"><Icon name="close" :size="14" /></button>
        </div>
        <div class="modal-body">
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPlanInterval") }}</span>
            <input v-model.number="form.interval_hours" class="input" type="number" min="1" max="720" style="width: 120px" />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPlanRetain") }}</span>
            <input v-model.number="form.retain" class="input" type="number" min="1" max="365" style="width: 120px" />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPlanArchive") }}</span>
            <input v-model="form.archive_dir" class="input mono" type="text" />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPlanGit") }}</span>
            <button class="gov-switch" :class="{ active: form.git_commit }" @click="form.git_commit = !form.git_commit">
              <span class="switch-track" :class="{ on: form.git_commit }"><span class="switch-thumb"></span></span>
            </button>
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPlanTemplate") }}</span>
            <input v-model="form.git_template" class="input mono" type="text" />
          </div>
          <div class="section-head" style="margin-top: 14px"><h2 class="section-title">{{ t("patrolPlanPolicy") }}</h2></div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPolicyNew") }}</span>
            <button class="gov-switch" @click="form.policy.send_on_new_issues = !form.policy.send_on_new_issues">
              <span class="switch-track" :class="{ on: form.policy.send_on_new_issues }"><span class="switch-thumb"></span></span>
            </button>
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPolicyStructural") }}</span>
            <button class="gov-switch" @click="form.policy.send_on_structural_changes = !form.policy.send_on_structural_changes">
              <span class="switch-track" :class="{ on: form.policy.send_on_structural_changes }"><span class="switch-thumb"></span></span>
            </button>
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPolicyFirst") }}</span>
            <button class="gov-switch" @click="form.policy.send_on_first_run = !form.policy.send_on_first_run">
              <span class="switch-track" :class="{ on: form.policy.send_on_first_run }"><span class="switch-thumb"></span></span>
            </button>
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolScriptExport") }}</span>
            <div style="display: flex; gap: 6px">
              <button class="btn btn-sm" @click="exportScript('windows')">Windows</button>
              <button class="btn btn-sm" @click="exportScript('macos')">macOS</button>
              <button class="btn btn-sm" @click="exportScript('linux')">Linux</button>
            </div>
          </div>
          <div style="display: flex; gap: 8px; margin-top: 14px">
            <button class="btn btn-teal" :disabled="busy" @click="savePlan()">{{ t("patrolPlanSave") }}</button>
            <button class="btn" @click="planOpen = false">{{ t("cancel") }}</button>
          </div>
        </div>
      </aside>
    </div>

    <div v-if="detail" class="backdrop drawer-backdrop" @click.self="detail = null">
      <aside class="drawer-sheet wide">
        <div class="modal-head">
          <div>
            <div class="modal-title mono">{{ detail.entry.id }}</div>
            <div class="section-note">{{ formatStamp(detail.entry.created_at, state.lang) }}</div>
          </div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="detail = null"><Icon name="close" :size="14" /></button>
        </div>
        <div class="modal-body">
          <div class="policy-strip" style="gap: 12px">
            <span class="section-note">{{ t("patrolIssues") }} {{ detail.entry.issue_count }}</span>
            <span class="section-note">{{ t("patrolStructural") }} {{ detail.entry.change_total }}</span>
            <span class="section-note mono">{{ detail.entry.table_count }} / {{ detail.entry.column_count }}</span>
          </div>
          <VimViewer
            :text="detail.issues_markdown"
            filename="issues.md"
            max-height="460px"
            style="margin-top: 10px"
          />
        </div>
      </aside>
    </div>

    <div v-if="preview" class="backdrop" @click.self="preview = null">
      <div class="modal-sheet" style="max-width: 680px">
        <div class="modal-head">
          <div>
            <div class="modal-title">{{ t("settingNotifyPreview") }}</div>
            <div class="section-note">{{ patrolDecisionLabel(state.lang, preview.send_decision) }}</div>
          </div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="preview = null"><Icon name="close" :size="14" /></button>
        </div>
        <div class="modal-body">
          <p class="mono" style="font-size: 13px; font-weight: 600">{{ preview.title }}</p>
          <VimViewer
            :text="preview.text"
            :filename="preview.title"
            max-height="320px"
            style="margin-top: 8px"
          />
          <p class="section-note" style="margin-top: 8px">
            {{ t("patrolNewIssues") }} {{ preview.new_issues }} · {{ t("patrolIssues") }} {{ preview.total_issues }}
          </p>
        </div>
      </div>
    </div>
  </div>
</template>
