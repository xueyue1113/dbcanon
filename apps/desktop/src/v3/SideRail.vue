<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "./Icon.vue";
import {
  activeConnection,
  activeConnectionId,
  collapsedGroups,
  connections,
  go,
  openTable,
  overview,
  resolvedTheme,
  selectConnection,
  setTheme,
  state,
  t,
  tableGroups,
  tableState,
  treeFilter,
  treeGroupBy,
  treeQuery,
  visibleTables,
} from "./state";

const connMenuOpen = ref(false);

const issueCount = computed(() => overview.value?.counts.issues ?? 0);

const groups = computed(() =>
  tableGroups().map((group) => ({
    ...group,
    items: group.items.filter((table) => visibleTables().some((item) => item.name === table.name)),
  })).filter((group) => group.items.length > 0),
);

const searching = computed(() => treeQuery.value.trim().length > 0);

const allCollapsed = computed(
  () => groups.value.length > 0 && groups.value.every((group) => collapsedGroups[group.key]),
);

function toggleAll(): void {
  const next = !allCollapsed.value;
  for (const group of groups.value) collapsedGroups[group.key] = next;
}

function toggleGroup(key: string): void {
  collapsedGroups[key] = !collapsedGroups[key];
}

function switchConnection(id: string): void {
  connMenuOpen.value = false;
  selectConnection(id);
}

function toggleTheme(): void {
  setTheme(resolvedTheme.value === "dark" ? "light" : "dark");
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
        <span class="brand-emblem"><Icon name="brand" :size="13" /></span>
        <span>{{ t("brand") }}</span>
      </div>
    </div>

    <div class="conn-wrap">
      <button class="conn-btn" :aria-expanded="connMenuOpen" @click="connMenuOpen = !connMenuOpen">
        <span class="conn-btn-left">
          <span class="conn-dot"></span>
          <span class="conn-name">{{ activeConnection?.name ?? t("connNew") }}</span>
        </span>
        <Icon name="chevron" :size="13" />
      </button>
      <div v-if="connMenuOpen" class="conn-menu" role="menu">
        <div v-if="connections.length" class="conn-group-label">{{ t("treeAll") }}</div>
        <div v-for="item in connections" :key="item.id" class="conn-menu-row">
          <button
            class="conn-menu-item"
            :class="{ active: item.id === activeConnectionId }"
            @click="switchConnection(item.id)"
          >
            <span class="mono">{{ item.name }}</span>
            <span style="display: inline-flex; align-items: center; gap: 4px">
              <span class="kind-mini">{{ item.type_key }}</span>
              <Icon v-if="item.id === activeConnectionId" name="check" :size="12" />
            </span>
          </button>
        </div>
        <div class="conn-menu-divider"></div>
        <button
          class="conn-menu-item"
          @click="
            connMenuOpen = false;
            state.connOpen = true;
          "
        >
          <span>+ {{ t("connNew") }}</span>
        </button>
      </div>
    </div>

    <button class="cmdk-trigger" @click="state.cmdkOpen = true">
      <span class="cmdk-trigger-left">
        <Icon name="search" :size="13" />
        <span>{{ t("searchShortcut") }}</span>
      </span>
      <span class="kbd">{{ t("shortcutHint") }}</span>
    </button>

    <nav class="rail-nav" aria-label="Primary">
      <button class="nav-item" :class="{ active: state.surface === 'overview' }" @click="go('overview')">
        <span class="nav-item-left"><Icon name="dossier" :size="15" /><span>{{ t("navOverview") }}</span></span>
      </button>
      <button class="nav-item" :class="{ active: state.surface === 'query' }" @click="go('query')">
        <span class="nav-item-left"><Icon name="terminal" :size="15" /><span>{{ t("navQuery") }}</span></span>
      </button>
      <button class="nav-item" :class="{ active: state.surface === 'issues' }" @click="go('issues')">
        <span class="nav-item-left"><Icon name="issue" :size="15" /><span>{{ t("navIssues") }}</span></span>
        <span v-if="issueCount > 0" class="nav-pill issue">{{ issueCount }}</span>
      </button>
      <button class="nav-item" :class="{ active: state.surface === 'patrol' }" @click="go('patrol')">
        <span class="nav-item-left"><Icon name="patrol" :size="15" /><span>{{ t("navPatrol") }}</span></span>
      </button>
    </nav>

    <div class="rail-divider"></div>

    <div class="tree-header" style="flex-wrap: wrap; row-gap: 4px">
      <span style="display: inline-flex; align-items: center; gap: 4px">
        <span>{{ t("treeHeading") }}</span>
        <span class="mono">{{ visibleTables().length }}</span>
      </span>
      <div class="tree-filter-bar" role="tablist">
        <button class="tree-filter-btn" :class="{ active: treeFilter === 'all' }" @click="treeFilter = 'all'">{{ t("treeAll") }}</button>
        <button class="tree-filter-btn" :class="{ active: treeFilter === 'issues' }" @click="treeFilter = 'issues'">{{ t("treeIssues") }}</button>
        <button class="tree-filter-btn" :class="{ active: treeFilter === 'missing' }" @click="treeFilter = 'missing'">{{ t("treeMissing") }}</button>
      </div>
    </div>

    <div class="tree-group-row">
      <div class="tree-filter-bar" role="group">
        <button class="tree-filter-btn" :class="{ active: treeGroupBy === 'prefix' }" @click="treeGroupBy = 'prefix'">{{ t("treePrefix") }}</button>
        <button class="tree-filter-btn" :class="{ active: treeGroupBy === 'kind' }" @click="treeGroupBy = 'kind'">{{ t("treeKind") }}</button>
        <button class="tree-filter-btn" :class="{ active: treeGroupBy === 'schema' }" @click="treeGroupBy = 'schema'">{{ t("treeSchema") }}</button>
      </div>
      <button v-if="groups.length" class="tree-collapse-btn" @click="toggleAll()">
        {{ allCollapsed ? t("treeExpandAll") : t("treeCollapseAll") }}
      </button>
    </div>

    <div class="tree-search-wrap">
      <span class="tree-search-icon"><Icon name="search" :size="12" /></span>
      <input v-model="treeQuery" class="tree-search-input" type="text" :placeholder="t('treeSearch')" />
      <button v-if="searching" class="tree-search-clear" aria-label="Clear" @click="treeQuery = ''">×</button>
    </div>

    <div class="tree-scroll" role="list">
      <div v-if="!visibleTables().length" style="padding: 14px 8px; text-align: center; font-size: 11.5px; color: var(--ink-3)">
        {{ t("treeNoMatch") }}
      </div>
      <template v-for="group in groups" :key="group.key">
        <button class="domain-group-btn" :aria-expanded="searching || !collapsedGroups[group.key]" @click="toggleGroup(group.key)">
          <span :class="{ mono: group.mono }">{{ group.label }}</span>
          <span class="mono" style="font-size: 10px">{{ group.items.length }} {{ searching || !collapsedGroups[group.key] ? '−' : '+' }}</span>
        </button>
        <template v-if="searching || !collapsedGroups[group.key]">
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
    </div>

    <div class="rail-footer">
      <button class="footer-action" :title="t('settings')" @click="state.settingsOpen = true">
        <Icon name="settings" :size="13" />
        <span>{{ t("settings") }}</span>
      </button>
      <button class="footer-action" :title="resolvedTheme === 'dark' ? t('themeLight') : t('themeDark')" @click="toggleTheme()">
        <Icon :name="resolvedTheme === 'dark' ? 'sun' : 'moon'" :size="13" />
      </button>
    </div>
  </aside>
</template>
