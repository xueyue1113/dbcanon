<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "./Icon.vue";
import { useModal } from "./useModal";
import { state, t } from "./state";

const sheet = ref<HTMLElement | null>(null);
const filter = ref("");

const modal = useModal({
  open: computed(() => state.shortcutsOpen),
  container: sheet,
  onClose: () => {
    state.shortcutsOpen = false;
  },
});

const isMac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform || navigator.userAgent);
const modKey = isMac ? "⌘" : "Ctrl";

interface ShortcutRow {
  keys: string[];
  label: string;
}

interface ShortcutGroup {
  id: string;
  title: string;
  rows: ShortcutRow[];
}

const allGroups = computed<ShortcutGroup[]>(() => [
  {
    id: "nav",
    title: t("shortcutsGroupNav"),
    rows: [
      { keys: [modKey, "K"], label: t("shortcutsCmdk") },
      { keys: [modKey, "B"], label: t("shortcutsRail") },
      { keys: ["Alt", "←"], label: t("shortcutsBack") },
      { keys: ["Alt", "→"], label: t("shortcutsForward") },
      { keys: ["/"], label: t("shortcutsSearchFocus") },
    ],
  },
  {
    id: "palette",
    title: t("shortcutsGroupPalette"),
    rows: [
      { keys: [">"], label: t("shortcutsCmdkPrefixActions") },
      { keys: ["@"], label: t("shortcutsCmdkPrefixConnections") },
      { keys: ["#"], label: t("shortcutsCmdkPrefixTables") },
      { keys: ["Alt", "↑ / ↓"], label: t("shortcutsPaletteMove") },
    ],
  },
  {
    id: "query",
    title: t("shortcutsGroupQuery"),
    rows: [
      { keys: [modKey, "Enter"], label: t("shortcutsQueryRun") },
      { keys: [modKey, "Space"], label: t("shortcutsQueryAutocomplete") },
      { keys: [modKey, "T"], label: t("shortcutsQueryNewTab") },
      { keys: [modKey, "W"], label: t("shortcutsQueryCloseTab") },
      { keys: ["Shift", "Alt", "F"], label: t("shortcutsQueryFormat") },
      { keys: [modKey, "/"], label: t("shortcutsQueryComment") },
    ],
  },
  {
    id: "triage",
    title: t("shortcutsGroupTriage"),
    rows: [
      { keys: ["J", "K"], label: t("shortcutsTriageNav") },
      { keys: ["Enter"], label: t("shortcutsTriageFocus") },
      { keys: ["1-9"], label: t("shortcutsTriagePick") },
      { keys: ["S"], label: t("shortcutsTriageSkip") },
      { keys: ["X"], label: t("shortcutsTriageIgnore") },
    ],
  },
  {
    id: "actions",
    title: t("shortcutsGroupActions"),
    rows: [
      { keys: ["?"], label: t("shortcutsHelp") },
      { keys: ["U"], label: t("shortcutsToastAction") },
      { keys: ["Esc"], label: t("shortcutsEsc") },
    ],
  },
]);

const filteredGroups = computed<ShortcutGroup[]>(() => {
  const needle = filter.value.trim().toLowerCase();
  if (!needle) return allGroups.value;
  return allGroups.value
    .map((group) => ({
      ...group,
      rows: group.rows.filter((row) => {
        const hay = `${group.title} ${row.label} ${row.keys.join(" ")}`.toLowerCase();
        return hay.includes(needle);
      }),
    }))
    .filter((group) => group.rows.length > 0);
});
</script>

<template>
  <div class="backdrop" @click.self="modal.closeFromOverlay()">
    <div
      ref="sheet"
      class="modal-sheet shortcuts-sheet"
      role="dialog"
      aria-modal="true"
      aria-labelledby="shortcuts-modal-title"
    >
      <div class="modal-head">
        <div id="shortcuts-modal-title" class="modal-title">{{ t("shortcutsTitle") }}</div>
        <button type="button" class="btn btn-sm btn-ghost" :aria-label="t('close')" @click="state.shortcutsOpen = false">
          <Icon name="close" :size="14" />
        </button>
      </div>
      <div class="modal-body shortcuts-body">
        <div class="shortcuts-search-wrap">
          <Icon name="search" :size="13" class="shortcuts-search-icon" />
          <input
            v-model="filter"
            type="text"
            class="input shortcuts-search-input"
            :placeholder="t('shortcutsSearchPlaceholder')"
            :aria-label="t('shortcutsSearchPlaceholder')"
          />
          <button
            v-if="filter"
            type="button"
            class="shortcuts-search-clear"
            :aria-label="t('treeClearSearch')"
            @click="filter = ''"
          >
            <Icon name="close" :size="11" />
          </button>
        </div>
        <section v-for="group in filteredGroups" :key="group.id" class="shortcuts-group">
          <h3 class="shortcuts-group-title">{{ group.title }}</h3>
          <div v-for="row in group.rows" :key="`${group.id}-${row.label}`" class="shortcuts-row">
            <span class="shortcuts-label">{{ row.label }}</span>
            <span class="shortcuts-keys">
              <kbd v-for="key in row.keys" :key="key" class="shortcuts-kbd">{{ key }}</kbd>
            </span>
          </div>
        </section>
        <div v-if="!filteredGroups.length" class="shortcuts-empty">{{ t("shortcutsEmpty") }}</div>
      </div>
    </div>
  </div>
</template>
