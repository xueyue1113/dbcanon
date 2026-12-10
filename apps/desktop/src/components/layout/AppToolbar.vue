<script setup lang="ts">
import { computed } from "vue";
import StatusBadge from "../ui/StatusBadge.vue";
import { translate, type UiLang } from "../../lib/i18n";

const props = defineProps<{
  title: string;
  subtitle: string;
  status: string;
  busy: boolean;
  canLoad: boolean;
  aiOpen: boolean;
  lang?: UiLang;
}>();

const emit = defineEmits<{
  load: [];
  scan: [];
  demo: [];
  "toggle-ai": [];
}>();

const currentLang = computed<UiLang>(() => props.lang ?? "en");
const t = (key: string) => translate(currentLang.value, key);
</script>

<template>
  <header class="toolbar">
    <div class="toolbar-left">
      <div class="toolbar-heading">
        <strong>{{ title }}</strong>
        <span class="mono">{{ subtitle }}</span>
      </div>
      <StatusBadge :value="status" />
    </div>
    <div class="toolbar-actions">
      <button type="button" class="btn" :disabled="busy" @click="emit('demo')">{{ t("toolbar.demo") }}</button>
      <button type="button" class="btn" :disabled="!canLoad || busy" @click="emit('load')">{{ t("toolbar.load") }}</button>
      <button type="button" class="btn primary" :disabled="busy" @click="emit('scan')">
        {{ busy ? t("toolbar.scanning") : t("toolbar.scan") }}
      </button>
      <button
        type="button"
        class="btn ai-toggle"
        :aria-pressed="aiOpen"
        @click="emit('toggle-ai')"
      >
        {{ t("toolbar.ai") }}
      </button>
    </div>
  </header>
</template>
