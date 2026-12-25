<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "./Icon.vue";
import { tryCopyText } from "./clipboard";
import { activeConnection, state, t, toast, showToast } from "./state";

const props = defineProps<{
  summary: string;
  detail?: string;
  title?: string;
}>();

const expanded = ref(false);
const APP_VERSION = "0.1.16";

const technicalDetail = computed(() => (props.detail ?? "").trim());
const diagTimestamp = computed(() => new Date().toISOString());
const diagDriver = computed(() => activeConnection.value?.type_key || "none");
const diagPage = computed(() => (state.surface === "table" && state.table ? `table:${state.table}` : state.surface));

const diagnosticsText = computed(() => {
  const lines = [
    "### dbcanon Diagnostic Report",
    `- **Version**: \`${APP_VERSION}\``,
    `- **Page**: \`${diagPage.value}\``,
    `- **Driver**: \`${diagDriver.value}\``,
    `- **Timestamp**: \`${diagTimestamp.value}\``,
  ];
  if (props.title?.trim()) lines.push(`- **Title**: ${props.title.trim()}`);
  lines.push(`- **Error**: ${props.summary.trim()}`);
  if (technicalDetail.value) {
    lines.push("", "```text", technicalDetail.value, "```");
  }
  return lines.join("\n");
});

async function copyDiagnostics(): Promise<void> {
  if (!diagnosticsText.value) return;
  try {
    if (!(await tryCopyText(diagnosticsText.value))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    toast(t("toastCopied"));
  } catch (reason) {
    toast(String(reason));
  }
}
</script>

<template>
  <div class="error-banner" role="alert">
    <div class="error-banner-head">
      <div class="error-banner-summary">
        <Icon name="alert" :size="14" class="error-banner-icon" />
        <div class="error-banner-copy">
          <strong v-if="title" class="error-banner-title">{{ title }}</strong>
          <span>{{ summary }}</span>
        </div>
      </div>
      <div class="error-banner-actions">
        <button
          type="button"
          class="btn btn-sm btn-quiet"
          :aria-expanded="expanded"
          @click="expanded = !expanded"
        >
          {{ expanded ? t("errorDiagToggleHide") : t("errorDiagToggleShow") }}
        </button>
        <button
          type="button"
          class="btn btn-sm"
          @click="copyDiagnostics()"
        >
          {{ t("errorDiagCopyReport") }}
        </button>
      </div>
    </div>
    <div v-if="expanded" class="error-diag-drawer">
      <div class="error-diag-meta">
        <span class="error-diag-chip"><span class="error-diag-label">{{ t("errorDiagVersion") }}</span> <code class="mono">{{ APP_VERSION }}</code></span>
        <span class="error-diag-chip"><span class="error-diag-label">{{ t("errorDiagPage") }}</span> <code class="mono">{{ diagPage }}</code></span>
        <span class="error-diag-chip"><span class="error-diag-label">{{ t("errorDiagDriver") }}</span> <code class="mono">{{ diagDriver }}</code></span>
        <span class="error-diag-chip"><span class="error-diag-label">{{ t("errorDiagTime") }}</span> <code class="mono">{{ diagTimestamp }}</code></span>
      </div>
      <pre v-if="technicalDetail" class="error-banner-detail mono">{{ technicalDetail }}</pre>
    </div>
  </div>
</template>

<style scoped>
.error-banner {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 12px;
  border: 1px solid var(--dc-danger-line, var(--dc-line));
  border-radius: var(--dc-r-sm);
  background: var(--dc-danger-soft, var(--dc-inset));
  color: var(--dc-text);
  font-size: var(--dc-fs-sm);
}
.error-banner-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px 12px;
}
.error-banner-summary {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  min-width: 0;
  flex: 1;
}
.error-banner-icon {
  color: var(--dc-danger);
  flex-shrink: 0;
  margin-top: 2px;
}
.error-banner-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  overflow-wrap: anywhere;
}
.error-banner-title {
  color: var(--dc-text);
}
.error-banner-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}
.error-banner-detail {
  margin: 0;
  padding: 8px 10px;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-sm);
  background: var(--dc-surface);
  color: var(--dc-text-2);
  font-size: var(--dc-fs-xs);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 180px;
  overflow: auto;
}
</style>
