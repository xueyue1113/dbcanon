<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import GovSwitch from "./GovSwitch.vue";
import Icon from "./Icon.vue";
import { connectionDelete } from "../api";
import { aiRequestsList } from "./api/ai";
import { CONNECTION_COLOR_SWATCH } from "./connUrl";
import { handleHorizontalResizeKey, startHorizontalResize } from "./resize";
import { useModal } from "./useModal";
import {
  activeConnection,
  activeConnectionId,
  connectionMeta,
  connections,
  expandedGroups,
  filteredTables,
  go,
  lineageEnabled,
  loadOverview,
  openTable,
  overview,
  projectRoot,
  recentRows,
  refreshConnections,
  prefs,
  savePrefs,
  selectConnection,
  state,
  t,
  tableState,
  toast,
  treeFilter,
  treeGroupBy,
  treeGroups,
  treeQuery,
} from "./state";

const connMenuOpen = ref(false);
const funnelOpen = ref(false);
const prefixCaseSensitive = ref(false);
const recentOpen = ref(true);
const pinnedOpen = ref(true);
const PINNED_STORAGE_KEY = "dbcanon.v3.pinnedTables";
const treeSearchInput = ref<HTMLInputElement | null>(null);
const MAX_ITEMS = 200;

function readPinnedMap(): Record<string, string[]> {
  try {
    const raw = localStorage.getItem(PINNED_STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? (parsed as Record<string, string[]>) : {};
  } catch {
    return {};
  }
}

const pinnedMap = ref<Record<string, string[]>>(readPinnedMap());
const pinnedScopeKey = computed(() => activeConnection.value?.id || "default");
const pinnedRows = computed(() => {
  const names = pinnedMap.value[pinnedScopeKey.value] ?? [];
  if (!names.length) return [];
  const byName = new Map((overview.value?.tables ?? []).map((row) => [row.name, row]));
  return names.map((name) => byName.get(name)).filter((row): row is NonNullable<typeof row> => Boolean(row));
});

function onPinnedChanged(): void {
  pinnedMap.value = readPinnedMap();
}

function onRailKey(event: KeyboardEvent): void {
  if (event.ctrlKey || event.metaKey || event.altKey || event.key !== "/") return;
  const target = event.target as HTMLElement | null;
  const tag = target?.tagName?.toLowerCase() ?? "";
  if (tag === "input" || tag === "textarea" || tag === "select" || target?.isContentEditable) return;
  if (state.surface === "issues") return;
  event.preventDefault();
  state.railOpen = true;
  void nextTick(() => {
    treeSearchInput.value?.focus();
    treeSearchInput.value?.select();
  });
}

onMounted(() => {
  window.addEventListener("keydown", onRailKey);
  window.addEventListener("dbcanon:pinned-changed", onPinnedChanged);
  window.addEventListener("storage", onPinnedChanged);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onRailKey);
  window.removeEventListener("dbcanon:pinned-changed", onPinnedChanged);
  window.removeEventListener("storage", onPinnedChanged);
});

const issueCount = computed(() => overview.value?.counts.issues ?? 0);
const pendingAiCount = ref(0);
let aiReqSeq = 0;

async function loadPendingAiCount(): Promise<void> {
  const root = projectRoot.value;
  const seq = ++aiReqSeq;
  if (!root) {
    pendingAiCount.value = 0;
    return;
  }
  try {
    const view = await aiRequestsList({ project_root: root, status: "open" });
    if (seq !== aiReqSeq) return;
    pendingAiCount.value = view?.counts?.open ?? 0;
  } catch {
    if (seq === aiReqSeq) pendingAiCount.value = 0;
  }
}

watch(
  [projectRoot, () => overview.value?.counts.issues ?? -1],
  () => {
    void loadPendingAiCount();
  },
  { immediate: true },
);
const searching = computed(() => treeQuery.value.trim().length > 0);
const funnelActive = computed(() => treeFilter.value !== "all" || prefixCaseSensitive.value);

interface PlanGroup {
  key: string;
  label: string;
  mono: boolean;
  total: number;
  open: boolean;
  items: typeof filteredTables.value;
}

interface SourceGroup {
  key: string;
  label: string;
  mono: boolean;
  items: typeof filteredTables.value;
}

function metaColor(id: string): string {
  const meta = connectionMeta.value[id];
  return CONNECTION_COLOR_SWATCH[meta?.color ?? ""] ?? "var(--dc-text-3)";
}

function metaGroup(id: string): string {
  return connectionMeta.value[id]?.group ?? "";
}

function sourceGroups(): SourceGroup[] {
  const source = treeGroups.value;
  if (treeGroupBy.value !== "prefix" || prefixCaseSensitive.value) {
    return source.map((group) => ({ key: group.key, label: group.label, mono: group.mono, items: group.items }));
  }
  const merged: SourceGroup[] = [];
  const slots = new Map<string, number>();
  for (const group of source) {
    if (!group.key.startsWith("prefix:") || group.key === "prefix:none") {
      merged.push({ key: group.key, label: group.label, mono: group.mono, items: group.items });
      continue;
    }
    const folded = group.label.toLowerCase();
    const slot = slots.get(folded);
    if (slot === undefined) {
      slots.set(folded, merged.length);
      merged.push({ key: `prefix:ci:${folded}`, label: group.label, mono: group.mono, items: [...group.items] });
      continue;
    }
    merged[slot].items.push(...group.items);
  }
  return merged;
}

const plan = computed<{ groups: PlanGroup[]; hidden: number }>(() => {
  const groups: PlanGroup[] = [];
  let budget = MAX_ITEMS;
  let hidden = 0;
  for (const group of sourceGroups()) {
    const open = searching.value || expandedGroups[group.key] === true;
    let items: typeof filteredTables.value = [];
    if (open) {
      const take = Math.max(0, Math.min(budget, group.items.length));
      items = group.items.slice(0, take);
      budget -= items.length;
      hidden += group.items.length - items.length;
    }
    groups.push({ key: group.key, label: group.label, mono: group.mono, total: group.items.length, open, items });
  }
  return { groups, hidden: hidden + Math.max(0, budget < 0 ? -budget : 0) };
});

const allExpanded = computed(
  () => plan.value.groups.length > 0 && plan.value.groups.every((group) => expandedGroups[group.key]),
);

function toggleAll(): void {
  if (allExpanded.value) {
    for (const group of plan.value.groups) delete expandedGroups[group.key];
    return;
  }
  for (const group of plan.value.groups) expandedGroups[group.key] = true;
}

function toggleGroup(key: string): void {
  expandedGroups[key] = !expandedGroups[key];
}

function setCaseSensitive(value: boolean): void {
  prefixCaseSensitive.value = value;
}

function switchConnection(id: string): void {
  connMenuOpen.value = false;
  selectConnection(id);
}

const pendingDelete = ref<{ id: string; name: string } | null>(null);
const deleting = ref(false);
const deleteError = ref("");
const deleteSheet = ref<HTMLElement | null>(null);
const deleteCancel = ref<HTMLButtonElement | null>(null);
const deleteOpen = computed(() => pendingDelete.value !== null);

const deleteModal = useModal({
  open: deleteOpen,
  container: deleteSheet,
  busy: deleting,
  onClose: () => {
    pendingDelete.value = null;
    deleteError.value = "";
  },
});

function openEdit(id: string): void {
  state.connEditId = id;
  connMenuOpen.value = false;
  state.connOpen = true;
}

async function focusDeleteCancel(): Promise<void> {
  await nextTick();
  await nextTick();
  deleteCancel.value?.focus();
}

function askDelete(item: { id: string; name: string }): void {
  deleteError.value = "";
  pendingDelete.value = { id: item.id, name: item.name };
  void focusDeleteCancel();
}

async function confirmDelete(): Promise<void> {
  const target = pendingDelete.value;
  if (!target || deleting.value) return;
  deleting.value = true;
  deleteError.value = "";
  try {
    await connectionDelete(target.id);
    const wasActive = target.id === activeConnectionId.value;
    pendingDelete.value = null;
    connMenuOpen.value = false;
    await refreshConnections();
    if (wasActive) {
      const next = connections.value.find((item) => item.id !== target.id);
      if (next) selectConnection(next.id);
      else {
        activeConnectionId.value = "";
        localStorage.removeItem("dbcanon.v3.connection");
        void loadOverview();
      }
    }
    toast(t("connDeleted"));
  } catch (reason) {
    deleteError.value = String(reason);
  } finally {
    deleting.value = false;
  }
}

const RAIL_MIN = 180;
const RAIL_MAX = 420;
const RAIL_DEFAULT = 236;

function applyRailWidth(value: number): void {
  document.documentElement.style.setProperty("--rail-w", `${value}px`);
}

function beginRailResize(event: PointerEvent): void {
  startHorizontalResize(event, {
    start: prefs.railWidth,
    min: RAIL_MIN,
    max: RAIL_MAX,
    onMove: (value) => {
      applyRailWidth(value);
    },
    onEnd: (value) => savePrefs({ railWidth: value }),
  });
}

function keyRailResize(event: KeyboardEvent): void {
  handleHorizontalResizeKey(event, {
    value: prefs.railWidth,
    min: RAIL_MIN,
    max: RAIL_MAX,
    reset: RAIL_DEFAULT,
    onMove: (value) => {
      applyRailWidth(value);
    },
    onCommit: (value) => savePrefs({ railWidth: value }),
  });
}

function resetRailResize(): void {
  applyRailWidth(RAIL_DEFAULT);
  savePrefs({ railWidth: RAIL_DEFAULT });
}

function iconFor(kind: string): string {
  if (kind === "view") return "view";
  if (kind === "temp" || kind === "bak") return "archive";
  return "table";
}
</script>

<template>
  <aside class="rail" :class="{ 'mobile-open': state.railOpen }" aria-label="Sidebar">
    <div class="rail-brand-row">
      <div class="brand-lockup">
        <span class="brand-emblem"><img src="/logo.png" alt="" /></span>
        <span>{{ t("brand") }}</span>
      </div>
    </div>

    <div class="conn-wrap">
      <button
        class="conn-btn"
        :data-tip="activeConnection?.name ?? t('connNew')"
        :title="activeConnection?.name ?? t('connNew')"
        :aria-expanded="connMenuOpen"
        @click="connMenuOpen = !connMenuOpen"
      >
        <span class="conn-btn-left">
          <span class="conn-dot" :style="activeConnectionId ? { background: metaColor(activeConnectionId) } : undefined"></span>
          <span class="conn-name">{{ activeConnection?.name ?? t("connNew") }}</span>
        </span>
        <Icon name="chevron" :size="13" />
      </button>
      <div v-if="connMenuOpen" class="conn-menu" role="menu">
        <div v-if="connections.length" class="conn-group-label">{{ t("treeAll") }}</div>
        <div
          v-for="item in connections"
          :key="item.id"
          class="conn-menu-row"
          :class="{ active: item.id === activeConnectionId }"
        >
          <button class="conn-menu-item" :class="{ active: item.id === activeConnectionId }" @click="switchConnection(item.id)">
            <span class="conn-menu-main">
              <span class="conn-dot" :style="{ background: metaColor(item.id) }"></span>
              <span class="mono conn-menu-name">{{ item.name }}</span>
              <span v-if="metaGroup(item.id)" class="kind-mini">{{ metaGroup(item.id) }}</span>
            </span>
            <span class="conn-menu-meta">
              <span class="kind-mini">{{ item.type_key }}</span>
              <Icon v-if="item.id === activeConnectionId" name="check" :size="12" />
            </span>
          </button>
          <button class="conn-edit-btn" type="button" :title="t('connEdit')" :aria-label="t('connEdit')" @click="openEdit(item.id)">
            <Icon name="pencil" :size="13" />
          </button>
          <button class="conn-edit-btn conn-del-btn" type="button" :title="t('connDelete')" :aria-label="t('connDelete')" @click="askDelete(item)">
            <Icon name="trash" :size="13" />
          </button>
        </div>
        <div class="conn-menu-divider"></div>
        <button
          class="conn-menu-item conn-menu-create"
          @click="
            connMenuOpen = false;
            state.connEditId = '';
            state.connOpen = true;
          "
        >
          <span class="conn-menu-main">
            <Icon name="plus" :size="12" />
            <span>{{ t("connNew") }}</span>
          </span>
        </button>
      </div>
    </div>

    <button class="cmdk-trigger" :data-tip="t('searchShortcut')" :title="t('searchShortcut')" @click="state.cmdkOpen = true">
      <span class="cmdk-trigger-left">
        <Icon name="search" :size="13" />
        <span>{{ t("searchShortcut") }}</span>
      </span>
      <span class="kbd">{{ t("shortcutHint") }}</span>
    </button>

    <nav class="rail-nav" aria-label="Primary">
      <div class="rail-group">
        <span class="rail-group-label">{{ t("navGroupGovern") }}</span>
        <button class="nav-item" :class="{ active: state.surface === 'overview' }" :data-tip="t('navOverview')" :title="t('navOverview')" @click="go('overview')">
          <span class="nav-item-left"><Icon name="overview" :size="15" /><span>{{ t("navOverview") }}</span></span>
        </button>
        <button class="nav-item" :class="{ active: state.surface === 'issues' }" :data-tip="t('navIssues')" :title="t('navIssues')" @click="go('issues')">
          <span class="nav-item-left"><Icon name="issues" :size="15" /><span>{{ t("navIssues") }}</span></span>
          <span v-if="issueCount > 0 || pendingAiCount > 0" class="nav-badges">
            <span
              v-if="pendingAiCount > 0"
              class="nav-pill ai"
              :title="t('navAiPending', pendingAiCount)"
              :aria-label="t('navAiPending', pendingAiCount)"
            >{{ t("navAiBadge", pendingAiCount) }}</span>
            <span v-if="issueCount > 0" class="nav-pill issue">{{ issueCount }}</span>
          </span>
        </button>
        <button class="nav-item" :class="{ active: state.surface === 'semantic' }" :data-tip="t('navSemantic')" :title="t('navSemantic')" @click="go('semantic')">
          <span class="nav-item-left"><Icon name="semantic" :size="15" /><span>{{ t("navSemantic") }}</span></span>
        </button>
      </div>
      <div class="rail-group">
        <span class="rail-group-label">{{ t("navGroupBrowse") }}</span>
        <button class="nav-item" :class="{ active: state.surface === 'query' }" :data-tip="t('navQuery')" :title="t('navQuery')" @click="go('query')">
          <span class="nav-item-left"><Icon name="query" :size="15" /><span>{{ t("navQuery") }}</span></span>
        </button>
        <button v-if="lineageEnabled" class="nav-item" :class="{ active: state.surface === 'lineage' }" :data-tip="t('navLineage')" :title="t('navLineage')" @click="go('lineage')">
          <span class="nav-item-left"><Icon name="lineage" :size="15" /><span>{{ t("navLineage") }}</span></span>
        </button>
        <button class="nav-item" :class="{ active: state.surface === 'patrol' }" :data-tip="t('navPatrol')" :title="t('navPatrol')" @click="go('patrol')">
          <span class="nav-item-left"><Icon name="patrol" :size="15" /><span>{{ t("navPatrol") }}</span></span>
        </button>
      </div>
    </nav>

    <div class="rail-divider"></div>

    <div class="tree-header">
      <span class="tree-heading">
        <span>{{ t("treeHeading") }}</span>
        <span class="mono">{{ filteredTables.length }}</span>
      </span>
      <div class="tree-tools">
        <button
          class="tree-icon-btn"
          :class="{ 'is-active': funnelActive }"
          :aria-expanded="funnelOpen"
          :aria-label="t('treeFilters')"
          :title="t('treeFilters')"
          @click="funnelOpen = !funnelOpen"
        >
          <Icon name="filter" :size="13" />
          <span v-if="funnelActive" class="tree-filter-dot"></span>
        </button>
        <button v-if="plan.groups.length" class="tree-collapse-btn" @click="toggleAll()">
          {{ allExpanded ? t("treeCollapseAll") : t("treeExpandAll") }}
        </button>
        <template v-if="funnelOpen">
          <button class="tree-funnel-scrim" type="button" :aria-label="t('close')" @click="funnelOpen = false"></button>
          <div class="tree-funnel" role="group" :aria-label="t('treeFilters')">
            <div class="tree-funnel-group">
              <span class="tree-funnel-label">{{ t("treeFilterLabel") }}</span>
              <div class="tree-filter-bar" role="group">
                <button class="tree-filter-btn" :class="{ active: treeFilter === 'all' }" @click="treeFilter = 'all'">{{ t("treeAll") }}</button>
                <button class="tree-filter-btn" :class="{ active: treeFilter === 'issues' }" @click="treeFilter = 'issues'">{{ t("treeIssues") }}</button>
                <button class="tree-filter-btn" :class="{ active: treeFilter === 'missing' }" @click="treeFilter = 'missing'">{{ t("treeMissing") }}</button>
              </div>
            </div>
            <div class="tree-funnel-group">
              <span class="tree-funnel-label">{{ t("treeGroupLabel") }}</span>
              <div class="tree-filter-bar" role="group">
                <button class="tree-filter-btn" :class="{ active: treeGroupBy === 'prefix' }" @click="treeGroupBy = 'prefix'">{{ t("treePrefix") }}</button>
                <button class="tree-filter-btn" :class="{ active: treeGroupBy === 'kind' }" @click="treeGroupBy = 'kind'">{{ t("treeKind") }}</button>
                <button class="tree-filter-btn" :class="{ active: treeGroupBy === 'schema' }" @click="treeGroupBy = 'schema'">{{ t("treeSchema") }}</button>
              </div>
            </div>
            <GovSwitch
              :model-value="prefixCaseSensitive"
              :label="t('treeCaseSensitive')"
              :disabled="treeGroupBy !== 'prefix'"
              @update:model-value="setCaseSensitive"
            />
          </div>
        </template>
      </div>
    </div>

    <div class="tree-search-wrap">
      <span class="tree-search-icon"><Icon name="search" :size="12" /></span>
      <input
        ref="treeSearchInput"
        v-model="treeQuery"
        class="tree-search-input"
        type="text"
        :placeholder="t('treeSearchShort')"
        :aria-label="t('treeSearchShort')"
        @keydown.esc="treeSearchInput?.blur()"
      />
      <span v-if="!searching" class="tree-search-kbd" :title="t('treeSearchShortcutHint')">/</span>
      <button v-if="searching" class="tree-search-clear" :aria-label="t('treeClearSearch')" @click="treeQuery = ''">
        <Icon name="close" :size="11" />
      </button>
    </div>

    <div class="tree-scroll" role="list">
      <div v-if="!plan.groups.length" class="tree-empty">{{ t("treeNoMatch") }}</div>
      <template v-if="pinnedRows.length && !searching">
        <button
          type="button"
          class="domain-group-btn"
          :aria-expanded="pinnedOpen"
          @click="pinnedOpen = !pinnedOpen"
        >
          <span class="domain-group-left">
            <Icon :name="pinnedOpen ? 'chevronDown' : 'chevronRight'" :size="12" />
            <span>{{ t("treePinned") }}</span>
          </span>
          <span class="mono tree-group-count">{{ pinnedRows.length }}</span>
        </button>
        <template v-if="pinnedOpen">
          <button
            v-for="table in pinnedRows"
            :key="`pinned:${table.name}`"
            class="tree-item"
            :class="{ active: state.surface === 'table' && state.table === table.name }"
            role="listitem"
            @click="openTable(table.name)"
          >
            <span class="tree-item-left">
              <Icon :name="iconFor(table.kind)" :size="13" />
              <span class="tree-name">{{ table.name }}</span>
            </span>
          </button>
        </template>
      </template>
      <template v-if="recentRows.length && !searching">
        <button
          type="button"
          class="domain-group-btn"
          :aria-expanded="recentOpen"
          @click="recentOpen = !recentOpen"
        >
          <span class="domain-group-left">
            <Icon :name="recentOpen ? 'chevronDown' : 'chevronRight'" :size="12" />
            <span>{{ t("treeRecent") }}</span>
          </span>
          <span class="mono tree-group-count">{{ recentRows.length }}</span>
        </button>
        <template v-if="recentOpen">
          <button
            v-for="table in recentRows"
            :key="`recent:${table.name}`"
            class="tree-item"
            :class="{ active: state.surface === 'table' && state.table === table.name }"
            role="listitem"
            @click="openTable(table.name)"
          >
            <span class="tree-item-left">
              <Icon :name="iconFor(table.kind)" :size="13" />
              <span class="tree-name">{{ table.name }}</span>
            </span>
            <span class="tree-badges">
              <span class="dot-indicator" :class="{ 'dot-issue': tableState(table) === 'issue', 'dot-warn': tableState(table) === 'missing' }"></span>
            </span>
          </button>
        </template>
      </template>
      <template v-for="group in plan.groups" :key="group.key">
        <button class="domain-group-btn" :aria-expanded="group.open" @click="toggleGroup(group.key)">
          <span class="tree-item-left">
            <span class="tree-group-chevron" :class="{ open: group.open }"><Icon name="chevron" :size="12" /></span>
            <span :class="{ mono: group.mono }">{{ group.label }}</span>
          </span>
          <span class="mono tree-group-count">{{ group.total }}</span>
        </button>
        <template v-if="group.open">
          <button
            v-for="table in group.items"
            :key="table.name"
            class="tree-item"
            :class="{ active: state.surface === 'table' && state.table === table.name }"
            role="listitem"
            @click="openTable(table.name)"
          >
            <span class="tree-item-left">
              <Icon :name="iconFor(table.kind)" :size="13" />
              <span class="tree-name">{{ table.name }}</span>
            </span>
            <span class="tree-badges">
              <span class="dot-indicator" :class="{ 'dot-issue': tableState(table) === 'issue', 'dot-warn': tableState(table) === 'missing' }"></span>
              <span v-if="table.kind !== 'table'" class="kind-mini">{{ table.kind.toUpperCase() }}</span>
            </span>
          </button>
        </template>
      </template>
      <p v-if="plan.hidden > 0" class="tree-note">{{ t("treeTruncated", plan.hidden) }}</p>
    </div>

    <div class="rail-footer">
      <button class="footer-action" :data-tip="t('settings')" :title="t('settings')" :aria-label="t('settings')" @click="state.settingsOpen = true">
        <Icon name="settings" :size="13" />
        <span>{{ t("settings") }}</span>
      </button>
    </div>
    <div
      class="rail-resizer"
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      :aria-label="t('layoutResizeRail')"
      :aria-valuenow="prefs.railWidth"
      :aria-valuemin="RAIL_MIN"
      :aria-valuemax="RAIL_MAX"
      :title="t('layoutResizeHint')"
      @pointerdown="beginRailResize"
      @keydown="keyRailResize"
      @dblclick="resetRailResize"
    ></div>
  </aside>

  <div v-if="pendingDelete" class="backdrop" @click.self="deleteModal.closeFromOverlay()">
    <div
      ref="deleteSheet"
      class="modal-sheet conn-delete-sheet"
      role="dialog"
      aria-modal="true"
      :aria-label="t('connDeleteTitle')"
    >
      <div class="modal-head">
        <div class="modal-title">{{ t("connDeleteTitle") }}</div>
        <button class="btn btn-sm modal-close" :aria-label="t('connCancel')" @click="deleteModal.close()"><Icon name="close" :size="15" /></button>
      </div>
      <div class="modal-body">
        <p class="conn-delete-lead">{{ t("connDeleteBody", pendingDelete.name) }}</p>
        <p class="section-note">{{ t("connDeleteHint") }}</p>
        <p v-if="deleteError" class="section-note conn-delete-error">{{ deleteError }}</p>
      </div>
      <div class="modal-foot">
        <button ref="deleteCancel" class="btn" @click="deleteModal.close()">{{ t("connCancel") }}</button>
        <button class="btn btn-danger" :disabled="deleting" @click="confirmDelete()">{{ deleting ? t("connDeleting") : t("connDeleteConfirm") }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.nav-badges {
  display: inline-flex;
  align-items: center;
  gap: var(--dc-s1);
  flex-shrink: 0;
}

.nav-pill.ai {
  background: var(--dc-accent-soft);
  color: var(--dc-accent);
  border: 1px solid var(--dc-accent-line);
}

.tree-search-kbd {
  position: absolute;
  right: var(--dc-s2);
  padding: 0 5px;
  border-radius: var(--dc-r-xs);
  border: 1px solid var(--dc-line);
  background: var(--dc-inset);
  color: var(--dc-text-3);
  font-family: var(--dc-font-mono);
  font-size: var(--dc-fs-xs);
  line-height: 16px;
  pointer-events: none;
}
</style>
