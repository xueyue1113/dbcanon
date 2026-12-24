<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "./Icon.vue";
import { useModal } from "./useModal";
import { state, t } from "./state";

const sheet = ref<HTMLElement | null>(null);

const modal = useModal({
  open: computed(() => state.shortcutsOpen),
  container: sheet,
  onClose: () => {
    state.shortcutsOpen = false;
  },
});

const isMac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform || navigator.userAgent);
const modKey = isMac ? "⌘" : "Ctrl";

const navRows = computed(() => [
  { keys: [modKey, "K"], label: t("shortcutsCmdk") },
  { keys: [modKey, "B"], label: t("shortcutsRail") },
  { keys: ["Alt", "←"], label: t("shortcutsBack") },
  { keys: ["Alt", "→"], label: t("shortcutsForward") },
  { keys: ["/"], label: t("shortcutsSearchFocus") },
]);

const queryRows = computed(() => [
  { keys: [modKey, "Enter"], label: t("shortcutsQueryRun") },
  { keys: ["Shift", "Alt", "F"], label: t("shortcutsQueryFormat") },
  { keys: [modKey, "/"], label: t("shortcutsQueryComment") },
  { keys: [modKey, "Shift", "T"], label: t("shortcutsQueryNewTab") },
  { keys: ["Alt", "↑ / ↓"], label: t("shortcutsPaletteMove") },
]);

const triageRows = computed(() => [
  { keys: ["J", "K"], label: t("shortcutsTriageNav") },
  { keys: ["Enter"], label: t("shortcutsTriageFocus") },
  { keys: ["1-9"], label: t("shortcutsTriagePick") },
  { keys: ["S"], label: t("shortcutsTriageSkip") },
  { keys: ["X"], label: t("shortcutsTriageIgnore") },
]);

const actionRows = computed(() => [
  { keys: ["?"], label: t("shortcutsHelp") },
  { keys: ["U"], label: t("shortcutsToastAction") },
  { keys: ["Esc"], label: t("shortcutsEsc") },
]);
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
        <section class="shortcuts-group">
          <h3 class="shortcuts-group-title">{{ t("shortcutsGroupNav") }}</h3>
          <div v-for="row in navRows" :key="row.label" class="shortcuts-row">
            <span class="shortcuts-label">{{ row.label }}</span>
            <span class="shortcuts-keys">
              <kbd v-for="key in row.keys" :key="key" class="shortcuts-kbd">{{ key }}</kbd>
            </span>
          </div>
        </section>
        <section class="shortcuts-group">
          <h3 class="shortcuts-group-title">{{ t("shortcutsGroupQuery") }}</h3>
          <div v-for="row in queryRows" :key="row.label" class="shortcuts-row">
            <span class="shortcuts-label">{{ row.label }}</span>
            <span class="shortcuts-keys">
              <kbd v-for="key in row.keys" :key="key" class="shortcuts-kbd">{{ key }}</kbd>
            </span>
          </div>
        </section>
        <section class="shortcuts-group">
          <h3 class="shortcuts-group-title">{{ t("shortcutsGroupTriage") }}</h3>
          <div v-for="row in triageRows" :key="row.label" class="shortcuts-row">
            <span class="shortcuts-label">{{ row.label }}</span>
            <span class="shortcuts-keys">
              <kbd v-for="key in row.keys" :key="key" class="shortcuts-kbd">{{ key }}</kbd>
            </span>
          </div>
        </section>
        <section class="shortcuts-group">
          <h3 class="shortcuts-group-title">{{ t("shortcutsGroupActions") }}</h3>
          <div v-for="row in actionRows" :key="row.label" class="shortcuts-row">
            <span class="shortcuts-label">{{ row.label }}</span>
            <span class="shortcuts-keys">
              <kbd v-for="key in row.keys" :key="key" class="shortcuts-kbd">{{ key }}</kbd>
            </span>
          </div>
        </section>
      </div>
    </div>
  </div>
</template>
