<script setup lang="ts">
import { computed } from "vue";
import { activeConnection, go, overview, state, t } from "./state";

const counts = computed(() => overview.value?.counts ?? null);

const objects = computed(() => {
  if (!counts.value) return "—";
  return `${counts.value.tables + counts.value.views} · ${counts.value.fields}`;
});

const driver = computed(() => activeConnection.value?.type_key ?? "—");
</script>

<template>
  <footer class="desktop-statusbar" aria-label="Workspace Status Bar">
    <div class="statusbar-group">
      <span class="dot-indicator dot-teal"></span>
      <span>{{ t("readonly") }}</span>
      <span>·</span>
      <span>{{ activeConnection?.name ?? "—" }} · {{ driver }}</span>
      <span>·</span>
      <span>{{ objects }}</span>
    </div>
    <div class="statusbar-group">
      <button
        class="status-link"
        :class="{ alert: (counts?.issues ?? 0) > 0 }"
        :aria-label="t('issuesShort')"
        @click="go('issues')"
      >
        {{ t("issuesShort") }}: {{ counts?.issues ?? 0 }}
      </button>
      <span>·</span>
      <button class="status-link" :aria-label="t('shortcutHint')" @click="state.cmdkOpen = true">{{ t("shortcutHint") }}</button>
    </div>
  </footer>
</template>
