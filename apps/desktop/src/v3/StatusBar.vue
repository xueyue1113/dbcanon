<script setup lang="ts">
import { computed } from "vue";
import { CONNECTION_COLOR_SWATCH } from "./connUrl";
import { htmlLang } from "./i18n";
import {
  activeConnection,
  applyDocumentAttrs,
  connectionMeta,
  go,
  overview,
  persistPreferences,
  state,
  t,
  workload,
} from "./state";

const counts = computed(() => overview.value?.counts ?? null);
const driver = computed(() => activeConnection.value?.type_key ?? "—");
const decideGroups = computed(() => workload.value?.decide ?? 0);

const envDotColor = computed(() => {
  const id = activeConnection.value?.id;
  const key = id ? (connectionMeta.value[id]?.color ?? "teal") : "teal";
  return CONNECTION_COLOR_SWATCH[key] ?? "var(--dc-accent)";
});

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

const densityLabel = computed(() =>
  state.density === "compact" ? t("statusDensityCompact") : t("statusDensityComfort"),
);

function toggleDensity(): void {
  state.density = state.density === "compact" ? "comfort" : "compact";
  persistPreferences();
  applyDocumentAttrs();
}
</script>

<template>
  <footer class="desktop-statusbar dc-statusbar" :aria-label="t('statusbarLabel')">
    <div class="statusbar-group">
      <span class="status-pill status-pill-ro mono">
        <span class="dot-indicator dot-teal"></span>
        <span>{{ t("readonly") }}</span>
      </span>
      <span class="status-pill mono">
        <span class="topbar-env-dot" :style="{ background: envDotColor }"></span>
        <span>{{ activeConnection?.name ?? "—" }}</span>
        <span class="statusbar-sep">·</span>
        <span>{{ driver }}</span>
      </span>
      <button
        v-if="objects"
        type="button"
        class="status-pill status-link dc-num"
        @click="go('overview')"
      >
        {{ objects }}
      </button>
      <template v-if="fields">
        <span class="statusbar-sep">·</span>
        <span class="dc-num">{{ fields }}</span>
      </template>
    </div>
    <div class="statusbar-group">
      <button
        type="button"
        class="status-pill status-link tabular"
        :class="{ alert: decideGroups > 0 }"
        :aria-label="t('statusDecideGroups', decideGroups)"
        @click="go('issues')"
      >
        {{ decideGroups > 0 ? t("statusOpenIssues", decideGroups) : t("statusDecideGroups", decideGroups) }}
      </button>
      <button
        type="button"
        class="status-pill status-link mono"
        :title="t('statusDensityToggle')"
        :aria-label="t('statusDensityToggle')"
        @click="toggleDensity()"
      >
        {{ densityLabel }}
      </button>
      <button
        type="button"
        class="status-pill status-link"
        :title="t('searchShortcut')"
        :aria-label="t('searchShortcut')"
        @click="state.cmdkOpen = true"
      >
        {{ t("shortcutHint") }}
      </button>
      <button
        type="button"
        class="status-pill status-link mono"
        :title="t('shortcutsOpen')"
        :aria-label="t('shortcutsOpen')"
        @click="state.shortcutsOpen = true"
      >
        ?
      </button>
    </div>
  </footer>
</template>

<style scoped>
.dc-statusbar {
  font-variant-numeric: tabular-nums;
}

.status-pill {
  transition: background var(--dc-dur-fast) var(--dc-ease), color var(--dc-dur-fast) var(--dc-ease);
}

.topbar-env-dot {
  width: 6px;
  height: 6px;
  border-radius: var(--dc-r-pill);
  flex-shrink: 0;
}
</style>
