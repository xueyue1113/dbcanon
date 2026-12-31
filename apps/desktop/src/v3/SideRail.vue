<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import GovSwitch from "./GovSwitch.vue";
import Icon from "./Icon.vue";
import { connectionDelete } from "../api";
import { aiRequestsList } from "./api/ai";
import { CONNECTION_COLOR_SWATCH } from "./connUrl";
import { handleHorizontalResizeKey, startHorizontalResize } from "./resize";
import { hasOpenModal, registerDismissable, useModal } from "./useModal";
import { useQueryPreset } from "./queryBus";
import { useVirtualList } from "./composables/useVirtualList";
import {
  activeConnection,
  activeConnectionId,
  aiConfig,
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
  resolvedTheme,
  runDemoWorkspace,
  prefs,
  savePrefs,
  selectConnection,
  setTheme,
  state,
  t,
  tableState,
  toast,
  toggleRailCollapsed,
  treeFilter,
  treeGroupBy,
  treeGroups,
  treeQuery,
} from "./state";

const connMenuOpen = ref(false);
const funnelOpen = ref(false);
const connWrapEl = ref<HTMLElement | null>(null);
registerDismissable({
  active: () => connMenuOpen.value,
  priority: 120,
  onDismiss: () => {
    connMenuOpen.value = false;
  },
});
registerDismissable({
  active: () => funnelOpen.value,
  priority: 115,
  onDismiss: () => {
    funnelOpen.value = false;
  },
});
const onConnOutsideClick = (event: MouseEvent): void => {
  if (!connMenuOpen.value) return;
  const target = event.target as Node | null;
  if (connWrapEl.value && target && !connWrapEl.value.contains(target)) {
    connMenuOpen.value = false;
  }
};
watch(connMenuOpen, (open) => {
  if (open) window.addEventListener("pointerdown", onConnOutsideClick, true);
  else window.removeEventListener("pointerdown", onConnOutsideClick, true);
});
onBeforeUnmount(() => {
  window.removeEventListener("pointerdown", onConnOutsideClick, true);
});
const prefixCaseSensitive = ref(false);
const recentOpen = ref(true);
const pinnedOpen = ref(true);
const PINNED_STORAGE_KEY = "dbcanon.v3.pinnedTables";
const treeSearchInput = ref<HTMLInputElement | null>(null);
const MAX_ITEMS = 5000;
const treeSearchText = ref(treeQuery.value);
let treeSearchTimer: ReturnType<typeof setTimeout> | null = null;
watch(treeSearchText, (val) => {
  if (treeSearchTimer !== null) {
    clearTimeout(treeSearchTimer);
    treeSearchTimer = null;
  }
  if (!val.trim() || (overview.value?.tables?.length ?? 0) < 80) {
    treeQuery.value = val.trim() ? val : "";
    return;
  }
  treeSearchTimer = setTimeout(() => {
    treeQuery.value = val;
    treeSearchTimer = null;
  }, 150);
});
watch(treeQuery, (val) => {
  if (val !== treeSearchText.value) {
    if (treeSearchTimer !== null) {
      clearTimeout(treeSearchTimer);
      treeSearchTimer = null;
    }
    treeSearchText.value = val;
  }
});
onBeforeUnmount(() => {
  if (treeSearchTimer !== null) {
    clearTimeout(treeSearchTimer);
    treeSearchTimer = null;
  }
});
function clearTreeSearch(): void {
  if (treeSearchTimer !== null) {
    clearTimeout(treeSearchTimer);
    treeSearchTimer = null;
  }
  treeSearchText.value = "";
  treeQuery.value = "";
}

const LAYER_OPTIONS = ["ALL", "ODS", "DWD", "DWS", "ADS"] as const;
type LayerOption = (typeof LAYER_OPTIONS)[number];
const layerFilter = ref<LayerOption>("ALL");

function matchesLayer(table: { name: string; schema: string; prefix: string }, layer: LayerOption): boolean {
  if (layer === "ALL") return true;
  const tag = layer.toLowerCase();
  const name = table.name.toLowerCase();
  const schema = (table.schema || "").toLowerCase();
  const prefix = (table.prefix || "").toLowerCase();
  return name.startsWith(`${tag}_`) || schema === tag || schema.startsWith(`${tag}_`) || prefix === tag || prefix.startsWith(`${tag}_`);
}

function tableCoveragePct(table: { column_count: number; missing_count: number }): number {
  if (!table.column_count) return 100;
  const covered = Math.max(0, table.column_count - table.missing_count);
  return Math.round((covered / table.column_count) * 100);
}

function coverageDotClass(table: { column_count: number; missing_count: number }): string {
  const pct = tableCoveragePct(table);
  if (pct >= 90) return "dot-cov-high";
  if (pct >= 50) return "dot-cov-mid";
  return "dot-cov-low";
}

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
const pinnedSet = computed(() => new Set(pinnedMap.value[pinnedScopeKey.value] ?? []));
const pinnedRows = computed(() => {
  const names = pinnedMap.value[pinnedScopeKey.value] ?? [];
  if (!names.length) return [];
  const byName = new Map((overview.value?.tables ?? []).map((row) => [row.name, row]));
  return names.map((name) => byName.get(name)).filter((row): row is NonNullable<typeof row> => Boolean(row));
});

function isPinned(name: string): boolean {
  return pinnedSet.value.has(name);
}

function togglePin(name: string): void {
  const scope = pinnedScopeKey.value;
  const nextMap = { ...pinnedMap.value };
  const current = [...(nextMap[scope] ?? [])];
  const idx = current.indexOf(name);
  if (idx >= 0) current.splice(idx, 1);
  else current.unshift(name);
  nextMap[scope] = current;
  pinnedMap.value = nextMap;
  try {
    localStorage.setItem(PINNED_STORAGE_KEY, JSON.stringify(nextMap));
  } catch {
    return;
  }
  window.dispatchEvent(new CustomEvent("dbcanon:pinned-changed"));
}

function openInQuery(name: string): void {
  useQueryPreset(`SELECT * FROM ${name} LIMIT 100;`, name);
  go("query");
}

function toggleTheme(): void {
  setTheme(resolvedTheme.value === "dark" ? "light" : "dark");
}

function onPinnedChanged(): void {
  pinnedMap.value = readPinnedMap();
}

function onRailKey(event: KeyboardEvent): void {
  if (event.defaultPrevented || event.isComposing || hasOpenModal()) return;
  if (event.ctrlKey || event.metaKey || event.altKey || event.key !== "/") return;
  const target = event.target as HTMLElement | null;
  const tag = target?.tagName?.toLowerCase() ?? "";
  if (tag === "input" || tag === "textarea" || tag === "select" || target?.isContentEditable) return;
  if (state.surface === "issues") return;
  event.preventDefault();
  if (state.railCollapsed) toggleRailCollapsed();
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
const aiReady = computed(() => aiConfig.value?.feature_enabled === true);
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
  [projectRoot, () => overview.value?.counts.issues ?? -1, () => state.aiRequestsVersion],
  () => {
    void loadPendingAiCount();
  },
  { immediate: true },
);
const queryActive = computed(() => treeQuery.value.trim().length > 0);
const searching = computed(() => treeSearchText.value.trim().length > 0 || queryActive.value);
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
  const activeLayer = layerFilter.value;
  for (const group of sourceGroups()) {
    const layerItems = activeLayer === "ALL" ? group.items : group.items.filter((item) => matchesLayer(item, activeLayer));
    if (activeLayer !== "ALL" && layerItems.length === 0) continue;
    const open = queryActive.value || activeLayer !== "ALL" || expandedGroups[group.key] === true;
    let items: typeof filteredTables.value = [];
    if (open) {
      const take = Math.max(0, Math.min(budget, layerItems.length));
      items = layerItems.slice(0, take);
      budget -= items.length;
      hidden += layerItems.length - items.length;
    }
    groups.push({ key: group.key, label: group.label, mono: group.mono, total: layerItems.length, open, items });
  }
  return { groups, hidden: hidden + Math.max(0, budget < 0 ? -budget : 0) };
});

const visibleTableTotal = computed(() =>
  plan.value.groups.reduce((sum, group) => sum + group.total, 0),
);

type TreeTableRow = (typeof filteredTables.value)[number];
type TreeRow =
  | { kind: "section"; key: string; section: "pinned" | "recent"; label: string; open: boolean; count: number }
  | { kind: "group"; key: string; groupKey: string; label: string; mono: boolean; open: boolean; count: number }
  | { kind: "table"; key: string; section: "pinned" | "recent" | "group"; table: TreeTableRow; showKind: boolean };

const flatTreeRows = computed<TreeRow[]>(() => {
  const rows: TreeRow[] = [];
  if (!queryActive.value && layerFilter.value === "ALL") {
    if (pinnedRows.value.length) {
      rows.push({
        kind: "section",
        key: "section:pinned",
        section: "pinned",
        label: t("treePinned"),
        open: pinnedOpen.value,
        count: pinnedRows.value.length,
      });
      if (pinnedOpen.value) {
        for (const table of pinnedRows.value) {
          rows.push({ kind: "table", key: `pinned:${table.name}`, section: "pinned", table, showKind: false });
        }
      }
    }
    if (recentRows.value.length) {
      rows.push({
        kind: "section",
        key: "section:recent",
        section: "recent",
        label: t("treeRecent"),
        open: recentOpen.value,
        count: recentRows.value.length,
      });
      if (recentOpen.value) {
        for (const table of recentRows.value) {
          rows.push({ kind: "table", key: `recent:${table.name}`, section: "recent", table, showKind: false });
        }
      }
    }
  }
  for (const group of plan.value.groups) {
    rows.push({
      kind: "group",
      key: `group:${group.key}`,
      groupKey: group.key,
      label: group.label,
      mono: group.mono,
      open: group.open,
      count: group.total,
    });
    if (group.open) {
      for (const table of group.items) {
        rows.push({ kind: "table", key: `table:${group.key}:${table.name}`, section: "group", table, showKind: true });
      }
    }
  }
  return rows;
});

const {
  containerRef: treeScrollEl,
  visibleItems: visibleTreeRows,
  topPad: treeTopPad,
  bottomPad: treeBottomPad,
  onScroll: onTreeScroll,
} = useVirtualList(flatTreeRows, {
  itemHeight: 28,
  overscan: 14,
  minVirtualizeCount: 80,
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
  const max = Math.max(RAIL_MIN, Math.min(RAIL_MAX, Math.round(window.innerWidth * 0.4)));
  startHorizontalResize(event, {
    start: prefs.railWidth,
    min: RAIL_MIN,
    max,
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
  <aside class="rail" :class="{ 'mobile-open': state.railOpen }" :aria-label="t('railSidebarLabel')">
    <div class="rail-brand-row">
      <div class="brand-lockup">
        <span class="brand-emblem"><img src="/logo.png" alt="" /></span>
        <span>{{ t("brand") }}</span>
      </div>
    </div>

    <div ref="connWrapEl" class="conn-wrap">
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
      <span v-if="!state.railCollapsed" class="kbd">{{ t("shortcutHint") }}</span>
    </button>

    <nav class="rail-nav" :aria-label="t('railPrimaryLabel')">
      <div class="rail-group">
        <span class="rail-group-label">{{ t("navGroupGovern") }}</span>
        <button class="nav-item" :class="{ active: state.surface === 'overview' }" :data-tip="t('navOverview')" :title="t('navOverview')" @click="go('overview')">
          <span class="nav-item-left"><Icon name="overview" :size="15" /><span>{{ t("navOverview") }}</span></span>
        </button>
        <button class="nav-item" :class="{ active: state.surface === 'issues' }" :data-tip="t('navIssues')" :title="t('navIssues')" @click="go('issues')">
          <span class="nav-item-left"><Icon name="issues" :size="15" /><span>{{ t("navIssues") }}</span></span>
          <span v-if="!state.railCollapsed && (issueCount > 0 || pendingAiCount > 0)" class="nav-badges">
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
        <button class="nav-item" :class="{ active: state.surface === 'ai' }" :data-tip="t('navAiStudio')" :title="t('navAiStudio')" @click="go('ai')">
          <span class="nav-item-left"><Icon name="sparkles" :size="15" /><span>{{ t("navAiStudio") }}</span></span>
          <span v-if="aiReady" class="nav-ai-dot" aria-hidden="true"></span>
        </button>
      </div>
    </nav>

    <div class="rail-divider"></div>

    <div class="tree-header">
      <span class="tree-heading">
        <span>{{ t("treeHeading") }}</span>
        <span class="mono">{{ visibleTableTotal }}</span>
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
        v-model="treeSearchText"
        class="tree-search-input"
        type="text"
        :placeholder="t('treeSearchShort')"
        :aria-label="t('treeSearchShort')"
        @keydown.esc="treeSearchInput?.blur()"
      />
      <span v-if="!searching" class="tree-search-kbd" :title="t('treeSearchShortcutHint')">/</span>
      <button v-if="searching" class="tree-search-clear" :aria-label="t('treeClearSearch')" @click="clearTreeSearch()">
        <Icon name="close" :size="11" />
      </button>
    </div>

    <div v-if="(overview?.tables?.length ?? 0) > 0" class="tree-layer-pills" role="group" :aria-label="t('treeFilterLabel')">
      <button
        v-for="layer in LAYER_OPTIONS"
        :key="layer"
        type="button"
        class="tree-layer-pill"
        :class="{ active: layerFilter === layer }"
        @click="layerFilter = layer"
      >{{ layer === 'ALL' ? t('treeLayerAll') : layer }}</button>
    </div>

    <div ref="treeScrollEl" class="tree-scroll" role="list" @scroll.passive="onTreeScroll">
      <div v-if="!plan.groups.length" class="tree-empty">
        <div>{{ (overview?.tables?.length ?? 0) === 0 ? t("emptyTitle") : t("treeNoMatch") }}</div>
        <button
          v-if="!activeConnection"
          type="button"
          class="btn btn-sm"
          style="margin-top: 8px;"
          :disabled="state.busy !== ''"
          @click="runDemoWorkspace()"
        >{{ state.lang === "en" ? "Try Built-in Warehouse Demo" : "一键体验内置数仓 Demo" }}</button>
      </div>
      <div
        v-if="treeTopPad > 0"
        class="tree-virtual-spacer"
        aria-hidden="true"
        :style="{ height: `${treeTopPad}px` }"
      ></div>
      <template v-for="entry in visibleTreeRows" :key="entry.item.key">
        <button
          v-if="entry.item.kind === 'section'"
          type="button"
          class="domain-group-btn"
          :aria-expanded="entry.item.open"
          @click="entry.item.section === 'pinned' ? (pinnedOpen = !pinnedOpen) : (recentOpen = !recentOpen)"
        >
          <span class="domain-group-left">
            <Icon :name="entry.item.open ? 'chevronDown' : 'chevronRight'" :size="12" />
            <span>{{ entry.item.label }}</span>
          </span>
          <span class="mono tree-group-count">{{ entry.item.count }}</span>
        </button>
        <button
          v-else-if="entry.item.kind === 'group'"
          class="domain-group-btn"
          :aria-expanded="entry.item.open"
          @click="toggleGroup(entry.item.groupKey)"
        >
          <span class="tree-item-left">
            <span class="tree-group-chevron" :class="{ open: entry.item.open }"><Icon name="chevron" :size="12" /></span>
            <span :class="{ mono: entry.item.mono }">{{ entry.item.label }}</span>
          </span>
          <span class="mono tree-group-count">{{ entry.item.count }}</span>
        </button>
        <div
          v-else
          class="tree-item-row"
          :class="{ active: state.surface === 'table' && state.table === entry.item.table.name }"
          role="listitem"
        >
          <button
            type="button"
            class="tree-item"
            :class="{ active: state.surface === 'table' && state.table === entry.item.table.name }"
            @click="openTable(entry.item.table.name)"
          >
            <span class="tree-item-left">
              <Icon :name="iconFor(entry.item.table.kind)" :size="13" />
              <span class="tree-name">{{ entry.item.table.name }}</span>
            </span>
            <span class="tree-badges">
              <span
                class="dot-indicator"
                :class="tableState(entry.item.table) === 'issue' ? 'dot-issue' : coverageDotClass(entry.item.table)"
                :title="t('treeCoverageTip', tableCoveragePct(entry.item.table))"
              ></span>
              <span v-if="entry.item.showKind && entry.item.table.kind !== 'table'" class="kind-mini">{{ entry.item.table.kind.toUpperCase() }}</span>
            </span>
          </button>
          <span class="tree-item-actions">
            <button
              type="button"
              class="tree-quick-btn"
              :class="{ 'is-pinned': entry.item.section === 'pinned' || isPinned(entry.item.table.name) }"
              :title="(entry.item.section === 'pinned' || isPinned(entry.item.table.name)) ? t('treeUnpinAction') : t('treePinAction')"
              :aria-label="(entry.item.section === 'pinned' || isPinned(entry.item.table.name)) ? t('treeUnpinAction') : t('treePinAction')"
              @click.stop="togglePin(entry.item.table.name)"
            >
              <Icon :name="(entry.item.section === 'pinned' || isPinned(entry.item.table.name)) ? 'check' : 'plus'" :size="11" />
            </button>
            <button
              type="button"
              class="tree-quick-btn"
              :title="t('treeOpenQueryAction')"
              :aria-label="t('treeOpenQueryAction')"
              @click.stop="openInQuery(entry.item.table.name)"
            >
              <Icon name="query" :size="11" />
            </button>
          </span>
        </div>
      </template>
      <div
        v-if="treeBottomPad > 0"
        class="tree-virtual-spacer"
        aria-hidden="true"
        :style="{ height: `${treeBottomPad}px` }"
      ></div>
      <p v-if="plan.hidden > 0" class="tree-note">{{ t("treeTruncated", plan.hidden) }}</p>
    </div>

    <div class="rail-footer">
      <button class="footer-action rail-footer-main" :data-tip="t('settings')" :title="t('settings')" :aria-label="t('settings')" @click="state.settingsOpen = true">
        <Icon name="settings" :size="13" />
        <span>{{ t("settings") }}</span>
      </button>
      <button
        type="button"
        class="footer-action rail-footer-icon"
        :data-tip="resolvedTheme === 'dark' ? t('themeLight') : t('themeDark')"
        :title="resolvedTheme === 'dark' ? t('themeLight') : t('themeDark')"
        :aria-label="resolvedTheme === 'dark' ? t('themeLight') : t('themeDark')"
        @click="toggleTheme()"
      >
        <Icon :name="resolvedTheme === 'dark' ? 'sun' : 'moon'" :size="13" />
      </button>
      <button
        type="button"
        class="footer-action rail-footer-icon mono"
        :data-tip="t('shortcutsOpen')"
        :title="t('shortcutsOpen')"
        :aria-label="t('shortcutsOpen')"
        @click="state.shortcutsOpen = true"
      >
        ?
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
  background: var(--dc-inset-2);
  color: var(--dc-text-2);
  border: 1px solid var(--dc-line);
}

.nav-ai-dot {
  width: 6px;
  height: 6px;
  border-radius: var(--dc-r-pill);
  background: var(--dc-text-3);
  flex-shrink: 0;
  opacity: 0.75;
}

.rail-footer-main {
  flex: 1 1 auto;
  min-width: 0;
}

.rail-footer-icon {
  flex: 0 0 auto;
  width: 28px;
  height: 28px;
  padding: 0;
  justify-content: center;
}

.tree-virtual-spacer {
  flex: 0 0 auto;
  width: 100%;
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
