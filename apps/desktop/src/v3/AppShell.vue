<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, ref, watch } from "vue";
import TopBar from "./TopBar.vue";
import SideRail from "./SideRail.vue";
import StatusBar from "./StatusBar.vue";
import { governanceAudit, type GovernanceAuditReport } from "./api";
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
  go,
  goBack,
  goForward,
  pauseToast,
  refreshConnections,
  resolvedTheme,
  resumeToast,
  runToastAction,
  state,
  toggleRailCollapsed,
  loadAiConfig,
  describe,
  loadOverview,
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

onMounted(async () => {
  applyDocumentAttrs();
  applyPrefs();
  window.addEventListener("keydown", onKey);
  await refreshConnections();
  void loadAiConfig();
  await loadOverview();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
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
