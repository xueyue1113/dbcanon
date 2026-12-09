<script setup lang="ts">
import StatusBadge from "../ui/StatusBadge.vue";

defineProps<{
  title: string;
  subtitle: string;
  status: string;
  busy: boolean;
  canLoad: boolean;
  aiOpen: boolean;
}>();

const emit = defineEmits<{
  load: [];
  scan: [];
  "toggle-ai": [];
}>();
</script>

<template>
  <header class="toolbar">
    <div class="toolbar-left">
      <div class="toolbar-heading">
        <strong>{{ title }}</strong>
        <span>{{ subtitle }}</span>
      </div>
      <StatusBadge :value="status" />
    </div>
    <div class="toolbar-actions">
      <button type="button" class="btn" :disabled="!canLoad || busy" @click="emit('load')">打开语义资产</button>
      <button type="button" class="btn primary" :disabled="busy" @click="emit('scan')">
        {{ busy ? "处理中…" : "读取数据库结构" }}
      </button>
      <button
        type="button"
        class="btn ai-toggle"
        :aria-pressed="aiOpen"
        @click="emit('toggle-ai')"
      >
        AI 协助
      </button>
    </div>
  </header>
</template>