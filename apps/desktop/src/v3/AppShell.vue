<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, ref, watch } from "vue";
import TopBar from "./TopBar.vue";
import SideRail from "./SideRail.vue";
import StatusBar from "./StatusBar.vue";
import { governanceAudit, workspaceFingerprint, type GovernanceAuditReport } from "./api";
import UpdateNotice from "./UpdateNotice.vue";
import AutoScan from "./AutoScan.vue";
import Icon from "./Icon.vue";

const OverviewPage = defineAsyncComponent(() => import("./OverviewPage.vue"));
const CommandPalette = defineAsyncComponent(() => import("./CommandPalette.vue"));
const ShortcutsModal = defineAsyncComponent(() => import("./ShortcutsModal.vue"));
const ConnWizard = defineAsyncComponent(() => import("./ConnWizard.vue"));
const PiiTriageDrawer = defineAsyncComponent(() => import("./PiiTriageDrawer.vue"));
const TablePage = defineAsyncComponent(() => import("./TablePage.vue"));
const SettingsSheet = defineAsyncComponent(() => import("./SettingsSheet.vue"));
const ExportSheet = defineAsyncComponent(() => import("./ExportSheet.vue"));
const QueryPage = defineAsyncComponent(() => import("./QueryPage.vue"));
const IssuesPage = defineAsyncComponent(() => import("./IssuesPage.vue"));
const SemanticPage = defineAsyncComponent(() => import("./SemanticPage.vue"));
const LineagePage = defineAsyncComponent(() => import("./LineagePage.vue"));
const PatrolPage = defineAsyncComponent(() => import("./PatrolPage.vue"));
const AiWorkspacePage = defineAsyncComponent(() => import("./AiWorkspacePage.vue"));
import {
  activeConnectionId,
  applyDocumentAttrs,
  applyPrefs,
  canGoBack,
  canGoForward,
  dismissScanDiff,
  go,
  goBack,
  goForward,
  lastScanDiff,
  pauseToast,
  refreshConnections,
  resolvedTheme,
  resumeToast,
  runToastAction,
  state,
  toggleRailCollapsed,
  loadAiConfig,
  describe,
  bumpAiRequests,
  loadOverview,
  loadProjectStatus,
  notifyWorkspaceSynced,
  openTable,
  projectRoot,
  showToast,
  type ToastTone,
} from "./state";
import { hasOpenModal } from "./useModal";

const TONE_ICON: Record<ToastTone, string> = {
  info: "dot",
  success: "check",
  warn: "alert",
  error: "issue",
};

const TONE_BADGE: Record<ToastTone, string> = {
  info: "",
  success: "teal",
  warn: "warn",
  error: "issue",
};

function toneIcon(tone: ToastTone): string {
  return TONE_ICON[tone] ?? TONE_ICON.info;
}

function toneBadge(tone: ToastTone): string {
  return TONE_BADGE[tone] ?? "";
}

function isEditableTarget(target: EventTarget | null): boolean {
  const element = target as HTMLElement | null;
  if (!element || typeof element.tagName !== "string") return false;
  const tag = element.tagName.toLowerCase();
  return tag === "input" || tag === "textarea" || tag === "select" || element.isContentEditable === true;
}

function onKey(event: KeyboardEvent): void {
  const meta = event.ctrlKey || event.metaKey;
  if (event.key === "Escape") {
    if (hasOpenModal()) return;
    if (state.shortcutsOpen) state.shortcutsOpen = false;
    else if (state.cmdkOpen) state.cmdkOpen = false;
    else if (state.connOpen) state.connOpen = false;
    else if (state.exportOpen) state.exportOpen = false;
    else if (state.piiTriageOpen) state.piiTriageOpen = false;
    else if (state.settingsOpen) state.settingsOpen = false;
    return;
  }
  if (meta && event.key.toLowerCase() === "b" && !isEditableTarget(event.target)) {
    event.preventDefault();
    toggleRailCollapsed();
    return;
  }
  if (meta && event.key.toLowerCase() === "k") {
    event.preventDefault();
    state.cmdkOpen = !state.cmdkOpen;
    return;
  }
  if (meta && event.key === "9" && !isEditableTarget(event.target)) {
    event.preventDefault();
    go("ai");
    return;
  }
  if (event.altKey && event.key === "ArrowLeft" && canGoBack.value) {
    event.preventDefault();
    goBack();
    return;
  }
  if (event.altKey && event.key === "ArrowRight" && canGoForward.value) {
    event.preventDefault();
    goForward();
    return;
  }
  if (!meta && !event.altKey && event.key === "?" && !isEditableTarget(event.target)) {
    if (!hasOpenModal() || state.shortcutsOpen) {
      event.preventDefault();
      state.shortcutsOpen = !state.shortcutsOpen;
      return;
    }
  }
  if (!meta && !event.altKey && event.key.toLowerCase() === "u" && !isEditableTarget(event.target)) {
    if (runToastAction()) event.preventDefault();
  }
}

let lastSyncCheckAt = 0;
let lastFingerprint = "";
let lastFingerprintRoot = "";
let syncChecking = false;

async function checkWorkspaceSync(force = false): Promise<void> {
  const root = projectRoot.value;
  if (!root || syncChecking) return;
  if (typeof document !== "undefined" && document.visibilityState === "hidden") return;
  const now = Date.now();
  if (!force && now - lastSyncCheckAt < 3000) return;
  lastSyncCheckAt = now;
  syncChecking = true;
  try {
    const snap = await workspaceFingerprint({ project_root: root });
    if (projectRoot.value !== root) return;
    if (lastFingerprintRoot !== root || !lastFingerprint) {
      lastFingerprintRoot = root;
      lastFingerprint = snap.fingerprint;
      return;
    }
    if (snap.fingerprint !== lastFingerprint) {
      lastFingerprint = snap.fingerprint;
      await Promise.allSettled([loadOverview(), loadProjectStatus()]);
      bumpAiRequests();
      notifyWorkspaceSynced(Array.isArray(snap.areas) ? snap.areas : []);
    }
  } catch {
    return;
  } finally {
    syncChecking = false;
  }
}

function onWindowFocusOrVisible(): void {
  if (document.visibilityState === "hidden") return;
  void checkWorkspaceSync(false);
}

watch(projectRoot, (next) => {
  if (next !== lastFingerprintRoot) {
    lastFingerprintRoot = "";
    lastFingerprint = "";
    if (next) void checkWorkspaceSync(true);
  }
});

onMounted(async () => {
  applyDocumentAttrs();
  applyPrefs();
  window.addEventListener("keydown", onKey);
  window.addEventListener("focus", onWindowFocusOrVisible);
  document.addEventListener("visibilitychange", onWindowFocusOrVisible);
  await refreshConnections();
  void loadAiConfig();
  await loadOverview();
  if (projectRoot.value) void checkWorkspaceSync(true);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("focus", onWindowFocusOrVisible);
  document.removeEventListener("visibilitychange", onWindowFocusOrVisible);
});

const globalPiiAudit = ref<GovernanceAuditReport | null>(null);

async function loadGlobalPiiAudit(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    globalPiiAudit.value = null;
    state.piiTriageOpen = false;
    return;
  }
  try {
    globalPiiAudit.value = await governanceAudit(root);
  } catch (reason) {
    globalPiiAudit.value = null;
    state.piiTriageOpen = false;
    showToast(describe(reason), { tone: "error" });
  }
}

function onGlobalPiiUpdated(report: GovernanceAuditReport): void {
  globalPiiAudit.value = report;
  void loadOverview();
}

watch(
  () => state.piiTriageOpen,
  (open) => {
    if (open) void loadGlobalPiiAudit();
  },
);

watch(projectRoot, () => {
  globalPiiAudit.value = null;
});

const SURFACE_COMPONENTS = {
  overview: OverviewPage,
  table: TablePage,
  query: QueryPage,
  issues: IssuesPage,
  semantic: SemanticPage,
  lineage: LineagePage,
  ai: AiWorkspacePage,
  patrol: PatrolPage,
} as const;

const activeSurfaceComponent = computed(() => SURFACE_COMPONENTS[state.surface] ?? PatrolPage);

const surfaceKey = computed(() => {
  if (state.surface === 'ai') return "ai";
  const conn = activeConnectionId.value || "none";
  if (state.surface === "table") return `${conn}:table:${state.table}`;
  return `${conn}:${state.surface}`;
});

watch(resolvedTheme, () => applyDocumentAttrs());

const scanDiffCounts = computed(() => {
  const diff = lastScanDiff.value;
  if (!diff || !diff.hadBaseline) return null;
  const added = diff.addedTables.length;
  const removed = diff.removedTables.length;
  const changed = diff.changedTables.length;
  return { added, removed, changed, total: added + removed + changed };
});

const scanDiffChips = computed(() => {
  const diff = lastScanDiff.value;
  if (!diff || !diff.hadBaseline) return [];
  const chips: Array<{ name: string; kind: "added" | "changed"; label: string }> = [];
  for (const name of diff.addedTables) {
    chips.push({ name, kind: "added", label: `+${name}` });
    if (chips.length >= 6) return chips;
  }
  for (const entry of diff.changedTables) {
    const parts: string[] = [];
    if (entry.colDelta !== 0) parts.push(`${entry.colDelta > 0 ? "+" : ""}${entry.colDelta}c`);
    if (entry.commentedDelta !== 0) parts.push(`${entry.commentedDelta > 0 ? "+" : ""}${entry.commentedDelta}d`);
    chips.push({ name: entry.name, kind: "changed", label: parts.length ? `${entry.name} (${parts.join(" ")})` : entry.name });
    if (chips.length >= 6) return chips;
  }
  return chips;
});

function openDiffTable(name: string): void {
  dismissScanDiff();
  openTable(name);
}
</script>

<template>
  <div class="app-shell dc-liquid-shell">
    <div class="app-body" :class="{ 'rail-collapsed': state.railCollapsed }">
      <SideRail />
      <div class="workspace-frame">
        <div class="workspace-sheet">
          <TopBar />
          <main class="main-scroll">
            <Transition name="dc-page" mode="out-in">
              <KeepAlive :max="6" :exclude="['TablePage']">
                <component :is="activeSurfaceComponent" :key="surfaceKey" />
              </KeepAlive>
            </Transition>
          </main>
          <StatusBar />
        </div>
      </div>
    </div>
  </div>
  <Transition name="dc-modal">
    <CommandPalette v-if="state.cmdkOpen" />
  </Transition>
  <Transition name="dc-modal">
    <ShortcutsModal v-if="state.shortcutsOpen" />
  </Transition>
  <Transition name="dc-modal">
    <SettingsSheet v-if="state.settingsOpen" />
  </Transition>
  <Transition name="dc-modal">
    <ExportSheet v-if="state.exportOpen" />
  </Transition>
  <Transition name="dc-modal">
    <ConnWizard v-if="state.connOpen" />
  </Transition>
  <Transition name="dc-drawer">
    <PiiTriageDrawer
      v-if="state.piiTriageOpen && globalPiiAudit && projectRoot"
      :project-root="projectRoot"
      :audit="globalPiiAudit"
      @close="state.piiTriageOpen = false"
      @updated="onGlobalPiiUpdated"
      @open-table="(tbl) => { state.piiTriageOpen = false; openTable(tbl); }"
    />
  </Transition>
  <UpdateNotice />
  <AutoScan />
  <Transition name="dc-toast">
    <section
      v-if="lastScanDiff && lastScanDiff.hadBaseline && scanDiffCounts"
      class="scan-diff-card"
      role="status"
      aria-live="polite"
    >
      <div class="scan-diff-head">
        <div class="scan-diff-badges">
          <template v-if="scanDiffCounts.total === 0">
            <span class="badge">{{ state.lang === "zh" ? "结构无变更" : "No schema changes" }}</span>
          </template>
          <template v-else>
            <span v-if="scanDiffCounts.added > 0" class="badge scan-diff-badge-add">
              +{{ scanDiffCounts.added }} {{ state.lang === "zh" ? "新表" : "added" }}
            </span>
            <span v-if="scanDiffCounts.removed > 0" class="badge scan-diff-badge-rem">
              -{{ scanDiffCounts.removed }} {{ state.lang === "zh" ? "删表" : "removed" }}
            </span>
            <span v-if="scanDiffCounts.changed > 0" class="badge scan-diff-badge-chg">
              {{ scanDiffCounts.changed }} {{ state.lang === "zh" ? "变更" : "changed" }}
            </span>
          </template>
        </div>
        <button
          type="button"
          class="scan-diff-close"
          :aria-label="state.lang === 'zh' ? '关闭' : 'Dismiss'"
          @click="dismissScanDiff"
        >
          <Icon name="close" :size="12" />
        </button>
      </div>
      <div v-if="scanDiffChips.length" class="scan-diff-chips">
        <button
          v-for="chip in scanDiffChips"
          :key="`${chip.kind}:${chip.name}`"
          type="button"
          class="scan-diff-chip mono"
          :class="chip.kind === 'added' ? 'is-added' : 'is-changed'"
          @click="openDiffTable(chip.name)"
        >
          {{ chip.label }}
        </button>
      </div>
    </section>
  </Transition>
  <Transition name="dc-toast">
    <div
      v-if="state.toastState"
      class="toast dc-pill-toast"
      :role="state.toastState.tone === 'error' ? 'alert' : 'status'"
      @mouseenter="pauseToast"
      @mouseleave="resumeToast"
    >
      <span class="badge" :class="toneBadge(state.toastState.tone)">
        <Icon :name="toneIcon(state.toastState.tone)" :size="12" />
      </span>
      <span>{{ state.toastState.message }}</span>
      <button
        v-if="state.toastState.action"
        type="button"
        class="btn btn-sm"
        @click="runToastAction"
      >
        {{ state.toastState.action.label }}
      </button>
    </div>
  </Transition>
</template>

<style scoped>
.scan-diff-card {
  position: fixed;
  right: 16px;
  bottom: 42px;
  z-index: 60;
  width: min(360px, calc(100vw - 32px));
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid var(--dc-line-strong);
  background: var(--dc-overlay);
  color: var(--dc-text);
  box-shadow: 0 12px 28px rgba(9, 9, 11, 0.14);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.scan-diff-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.scan-diff-badges {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.scan-diff-badge-add {
  background: var(--teal-wash);
  border-color: var(--teal-line);
  color: var(--teal);
}

.scan-diff-badge-rem {
  background: var(--issue-wash);
  border-color: var(--issue-line);
  color: var(--issue);
}

.scan-diff-badge-chg {
  background: var(--warn-wash);
  border-color: var(--warn-line);
  color: var(--warn);
}

.scan-diff-close {
  width: 22px;
  height: 22px;
  border-radius: 6px;
  border: 1px solid transparent;
  background: transparent;
  color: var(--dc-text-3);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
}

.scan-diff-close:hover {
  background: var(--dc-hover);
  color: var(--dc-text);
}

.scan-diff-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}

.scan-diff-chip {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  padding: 2px 7px;
  border-radius: 6px;
  border: 1px solid var(--dc-line);
  background: var(--dc-inset);
  color: var(--dc-text-2);
  cursor: pointer;
}

.scan-diff-chip:hover {
  border-color: var(--dc-line-strong);
  color: var(--dc-text);
  background: var(--dc-hover);
}

.scan-diff-chip.is-added {
  border-color: var(--teal-line);
  color: var(--teal);
}
</style>
