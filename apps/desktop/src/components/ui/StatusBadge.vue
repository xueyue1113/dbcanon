<script setup lang="ts">
import { computed } from "vue";

const props = defineProps<{ value: string }>();

const tone = computed(() => {
  const text = props.value.toLowerCase();
  if (["confirmed", "verified", "active", "ok", "success", "covered", "loaded"].includes(text)) return "ok";
  if (["pending", "review", "warning", "partial", "suggested", "candidate"].includes(text)) return "warn";
  if (["failed", "error", "critical", "high", "blocked"].includes(text)) return "error";
  if (["auto", "info", "low", "source"].includes(text)) return "info";
  return "neutral";
});
</script>

<template>
  <span class="status-badge" :class="tone">{{ value }}</span>
</template>
