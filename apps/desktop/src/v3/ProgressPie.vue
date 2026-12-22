<script setup lang="ts">
import { computed } from "vue";

const props = withDefaults(
  defineProps<{
    percent: number;
    size?: number;
    tone?: "brand" | "warn" | "danger";
  }>(),
  {
    size: 20,
    tone: "brand",
  },
);

const clamped = computed(() => Math.max(0, Math.min(100, props.percent)));
const cx = computed(() => props.size / 2);
const cy = computed(() => props.size / 2);
const outerR = computed(() => props.size / 2 - 2);
const innerR = computed(() => Math.max(2, outerR.value - 2.3));

const strokeColor = computed(() => {
  if (props.tone === "danger") return "var(--dc-danger)";
  if (props.tone === "warn") return "var(--dc-warn)";
  return "var(--dc-brand)";
});

const sectorPath = computed(() => {
  const pct = clamped.value;
  if (pct <= 0 || pct >= 100) return "";
  const angle = (Math.max(2, pct) / 100) * 2 * Math.PI - Math.PI / 2;
  const x = cx.value + innerR.value * Math.cos(angle);
  const y = cy.value + innerR.value * Math.sin(angle);
  const largeArc = pct > 50 ? 1 : 0;
  return `M ${cx.value} ${cy.value} L ${cx.value} ${cy.value - innerR.value} A ${innerR.value} ${innerR.value} 0 ${largeArc} 1 ${x.toFixed(2)} ${y.toFixed(2)} Z`;
});
</script>

<template>
  <svg
    :width="size"
    :height="size"
    :viewBox="`0 0 ${size} ${size}`"
    class="dc-progress-pie"
    aria-hidden="true"
  >
    <circle
      :cx="cx"
      :cy="cy"
      :r="outerR"
      fill="none"
      :stroke="strokeColor"
      stroke-width="1.6"
      :stroke-opacity="clamped >= 100 ? 1 : 0.45"
    />
    <circle
      v-if="clamped >= 100"
      :cx="cx"
      :cy="cy"
      :r="innerR"
      :fill="strokeColor"
    />
    <path
      v-else-if="sectorPath"
      :d="sectorPath"
      :fill="strokeColor"
    />
  </svg>
</template>

<style scoped>
.dc-progress-pie {
  flex-shrink: 0;
  display: inline-block;
  vertical-align: middle;
}
</style>
