<script setup lang="ts">
import { computed } from "vue";
import { htmlLang } from "./i18n";
import { activeConnection, go, overview, state, t, workload } from "./state";

const counts = computed(() => overview.value?.counts ?? null);
const driver = computed(() => activeConnection.value?.type_key ?? "—");
const decideGroups = computed(() => workload.value?.decide ?? 0);

function formatCount(value: number): string {
  return new Intl.NumberFormat(htmlLang(state.lang)).format(value);
}

const objects = computed(() => {
  const value = counts.value;
  if (!value) return "";
  const total = value.tables + value.views;
  return t("statusObjects", formatCount(total), formatCount(value.tables), formatCount(value.views));
});

const fields = computed(() => {
  const value = counts.value;
  if (!value) return "";
  return t("statusFields", formatCount(value.fields));
});
</script>

<template>
  <footer class="desktop-statusbar dc-statusbar" :aria-label="t('statusbarLabel')">
    <div class="statusbar-group">
      <span class="dot-indicator dot-teal"></span>
      <span class="mono">{{ t("readonly") }}</span>
      <span class="statusbar-sep">·</span>
      <span class="mono">{{ activeConnection?.name ?? "—" }}</span>
      <span class="statusbar-sep">·</span>
      <span class="mono">{{ driver }}</span>
      <template v-if="objects">
        <span class="statusbar-sep">·</span>
        <span class="dc-num">{{ objects }}</span>
      </template>
      <template v-if="fields">
        <span class="statusbar-sep">·</span>
        <span class="dc-num">{{ fields }}</span>
      </template>
    </div>
    <div class="statusbar-group">
      <button
        class="status-link"
        :class="{ alert: decideGroups > 0 }"
        :aria-label="t('statusDecideGroups', decideGroups)"
        @click="go('issues')"
      >
        {{ t("statusDecideGroups", decideGroups) }}
      </button>
      <span class="statusbar-sep">·</span>
      <button
        class="status-link"
        :title="t('searchShortcut')"
        :aria-label="t('searchShortcut')"
        @click="state.cmdkOpen = true"
      >
        {{ t("shortcutHint") }}
      </button>
      <span class="statusbar-sep">·</span>
      <button
        type="button"
        class="status-link mono"
        :title="t('shortcutsOpen')"
        :aria-label="t('shortcutsOpen')"
        @click="state.shortcutsOpen = true"
      >
        ?
      </button>
    </div>
  </footer>
</template>
