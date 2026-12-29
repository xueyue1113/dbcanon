<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import Icon from "../Icon.vue";
import VimViewer from "../VimViewer.vue";
import {
  exportArtifact,
  remediationPreview,
  remediationResolved,
  type RemediationPreview,
  type RemediationResolved,
} from "../api";
import { tryCopyText } from "../clipboard";
import { formatStamp } from "../time";
import { openTable, showToast, state, t, toast } from "../state";

function openItemTarget(table: string, column?: string | null): void {
  if (!table) return;
  if (column) {
    try {
      localStorage.setItem("dbcanon.v3.tableFocus", JSON.stringify({ table, column }));
    } catch {
      void 0;
    }
  }
  openTable(table);
}

const props = defineProps<{
  view: "remediation" | "resolved";
  projectRoot: string;
}>();

const emit = defineEmits<{
  remediationCount: [count: number];
  resolvedCount: [count: number];
}>();

const remediation = ref<RemediationPreview | null>(null);
const remediationBusy = ref(false);
const resolved = ref<RemediationResolved | null>(null);
const resolvedBusy = ref(false);
const remediationError = ref("");

function kindLabel(kind: string): string {
  return t(`remed_kind_${kind}`);
}

function actionLabel(code: string): string {
  return t(`remed_action_${code}`);
}

function reasonLabel(code: string | null): string {
  return code ? t(`remed_reason_${code}`) : "";
}

async function loadRemediation(): Promise<void> {
  const root = props.projectRoot;
  if (!root || remediationBusy.value) return;
  remediationBusy.value = true;
  remediationError.value = "";
  try {
    const next = await remediationPreview({ project_root: root, lang: state.lang });
    remediation.value = next;
    emit("remediationCount", next.total);
  } catch (reason) {
    remediationError.value = String(reason);
  } finally {
    remediationBusy.value = false;
  }
}

async function loadResolved(): Promise<void> {
  const root = props.projectRoot;
  if (!root || resolvedBusy.value) return;
  resolvedBusy.value = true;
  remediationError.value = "";
  try {
    const next = await remediationResolved({ project_root: root, lang: state.lang });
    resolved.value = next;
    emit("resolvedCount", next.items.length);
  } catch (reason) {
    remediationError.value = String(reason);
  } finally {
    resolvedBusy.value = false;
  }
}

async function exportRemediation(): Promise<void> {
  const root = props.projectRoot;
  if (!root) return;
  try {
    const info = await exportArtifact({ project_root: root, key: "remediation", lang: state.lang });
    toast(t("exportOneDone", t("artifact_remediation")));
    const next = await remediationPreview({ project_root: root, lang: state.lang });
    remediation.value = next;
    emit("remediationCount", next.total);
    if (!info.exists) toast(String(info.path));
  } catch (reason) {
    remediationError.value = String(reason);
  }
}

async function copyDraftSql(): Promise<void> {
  if (!remediation.value?.sql_draft) return;
  if (!(await tryCopyText(remediation.value.sql_draft))) {
    showToast(t("copyFailed"), { tone: "error" });
    return;
  }
  toast(t("toastCopied"));
}

function syncActiveView(): void {
  if (props.view === "remediation" && !remediation.value) void loadRemediation();
  if (props.view === "resolved" && !resolved.value) void loadResolved();
}

onMounted(syncActiveView);
watch(() => props.view, syncActiveView);
watch(
  () => props.projectRoot,
  () => {
    remediation.value = null;
    resolved.value = null;
    emit("remediationCount", 0);
    emit("resolvedCount", 0);
    syncActiveView();
  },
);
</script>

<template>
  <div v-if="view === 'remediation'" class="well panel-pad panel-gap">
    <div class="panel-head">
      <h2 class="section-title">{{ t("issueTabRemediation") }}</h2>
      <div class="panel-head-actions">
        <button class="btn btn-sm" :disabled="remediationBusy" @click="loadRemediation()">{{ t("remedRefresh") }}</button>
        <button class="btn btn-sm" :disabled="!remediation" @click="copyDraftSql()">{{ t("remedCopySql") }}</button>
        <button class="btn btn-sm" :disabled="remediationBusy" @click="exportRemediation()">{{ t("remedExport") }}</button>
      </div>
    </div>
    <p v-if="remediation" class="section-note section-gap">
      {{ t("remedSummary", remediation.total, remediation.supplement, remediation.resolutions, remediation.cleanup) }}
    </p>
    <p v-if="remediationBusy" class="section-note">{{ t("loading") }}</p>
    <p v-if="!remediation && !remediationBusy" class="section-note">
      <button class="btn btn-sm" @click="loadRemediation()">{{ t("remedGenerate") }}</button>
    </p>
    <div v-if="remediation && remediation.items.length" class="triage-list scroll-list section-gap">
      <div v-for="item in remediation.items" :key="item.id" class="triage-item">
        <div class="queue-item-main">
          <span class="status-mark pending">{{ kindLabel(item.kind) }}</span>
          <button
            type="button"
            class="mono queue-item-name"
            style="padding:0;border:0;background:transparent;color:var(--dc-accent);cursor:pointer;text-align:left;"
            @click="openItemTarget(item.table, item.column)"
          >{{ item.table }}<span v-if="item.column">.{{ item.column }}</span></button>
        </div>
        <div class="queue-item-meta">
          <span>{{ actionLabel(item.suggestion) }}</span>
          <span v-if="item.local_text" class="mono">{{ item.local_text }}</span>
        </div>
      </div>
    </div>
    <p v-else-if="remediation" class="section-note">{{ t("remedNoItems") }}</p>
    <div v-if="remediation" class="code-well section-gap">
      <div class="code-well-head export-preview-head">
        <span class="mono export-preview-title">{{ t("remedMarkdown") }}</span>
        <span class="mono tabular export-file-size">{{ formatStamp(remediation.generated_at, state.lang) }}</span>
      </div>
      <VimViewer :text="remediation.markdown" filename="remediation.md" max-height="260px" />
    </div>
    <div v-if="remediation" class="code-well section-gap">
      <div class="code-well-head export-preview-head">
        <span class="mono export-preview-title">{{ t("remedDraftSql") }}</span>
        <span class="mono section-note">{{ t("remedTarget") }}: {{ projectRoot || "—" }}</span>
      </div>
      <VimViewer :text="remediation.sql_draft" filename="draft.sql" max-height="220px" />
    </div>
  </div>

  <div v-else class="well panel-pad panel-gap">
    <div class="panel-head">
      <h2 class="section-title">{{ t("issueTabResolved") }}</h2>
      <div class="panel-head-actions">
        <button class="btn btn-sm" :disabled="resolvedBusy" @click="loadResolved()">{{ t("remedRefresh") }}</button>
      </div>
    </div>
    <p v-if="resolvedBusy" class="section-note">{{ t("loading") }}</p>
    <p v-if="resolved && !resolved.has_previous" class="section-note">{{ resolved.note }}</p>
    <p v-else-if="resolved" class="section-note section-gap">
      {{ t("remedResolvedHint", resolved.items.length) }}
    </p>
    <div v-if="resolved && resolved.items.length" class="triage-list scroll-list section-gap">
      <div v-for="item in resolved.items" :key="item.id" class="triage-item">
        <div class="queue-item-main">
          <span class="status-mark confirmed"><Icon name="check" :size="11" /><span>{{ t("statusConfirmed") }}</span></span>
          <button
            type="button"
            class="mono queue-item-name"
            style="padding:0;border:0;background:transparent;color:var(--dc-accent);cursor:pointer;text-align:left;"
            @click="openItemTarget(item.table, item.column)"
          >{{ item.table }}<span v-if="item.column">.{{ item.column }}</span></button>
        </div>
        <div class="queue-item-meta">
          <span>{{ reasonLabel(item.reason) }}</span>
          <span v-if="item.verified_at" class="mono">{{ t("remedVerifiedAt", item.verified_at) }}</span>
        </div>
      </div>
    </div>
    <p v-else-if="resolved" class="section-note">{{ t("remedResolvedEmpty") }}</p>
    <p v-if="remediationError" class="section-note issue-error-text">{{ remediationError }}</p>
    <div v-if="resolved && resolved.markdown" class="code-well section-gap">
      <div class="code-well-head export-preview-head">
        <span class="mono export-preview-title">{{ t("remedMarkdown") }}</span>
      </div>
      <VimViewer :text="resolved.markdown" filename="resolved.md" max-height="260px" />
    </div>
  </div>
</template>
