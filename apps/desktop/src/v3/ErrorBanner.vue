<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import { t, toast } from "./state";

const props = defineProps<{
  summary: string;
  detail?: string;
  title?: string;
}>();

const expanded = ref(false);

const technicalDetail = computed(() => (props.detail ?? "").trim());
const diagnosticsText = computed(() => {
  const parts = [props.title?.trim(), props.summary.trim(), technicalDetail.value].filter(Boolean);
  return parts.join("\n\n");
});

async function copyDiagnostics(): Promise<void> {
  if (!diagnosticsText.value) return;
  try {
    await copyText(diagnosticsText.value);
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
          v-if="technicalDetail"
          type="button"
          class="btn btn-sm btn-quiet"
          :aria-expanded="expanded"
          @click="expanded = !expanded"
        >
          {{ expanded ? t("errorDetailsHide") : t("errorDetailsShow") }}
        </button>
        <button
          type="button"
          class="btn btn-sm"
          @click="copyDiagnostics()"
        >
          {{ t("errorCopyDiagnostics") }}
        </button>
      </div>
    </div>
    <pre v-if="technicalDetail && expanded" class="error-banner-detail mono">{{ technicalDetail }}</pre>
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
