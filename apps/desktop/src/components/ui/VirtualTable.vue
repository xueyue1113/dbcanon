<script setup lang="ts" generic="T extends Record<string, unknown>">
import { computed, ref, watch } from "vue";

const props = withDefaults(defineProps<{
  rows: T[];
  rowKey: (row: T) => string;
  rowHeight: number;
  height: number;
  total?: number;
  overscan?: number;
  maxRendered?: number;
}>(), {
  total: undefined,
  overscan: 4,
  maxRendered: 60,
});

const emit = defineEmits<{
  select: [row: T];
  range: [start: number, end: number];
}>();

const scrollTop = ref(0);
const start = computed(() => Math.max(0, Math.floor(scrollTop.value / props.rowHeight) - props.overscan));
const visibleCount = computed(() => Math.max(1, Math.ceil(props.height / props.rowHeight) + props.overscan * 2));
const end = computed(() => Math.min(props.rows.length, start.value + Math.min(props.maxRendered, visibleCount.value)));
const visible = computed(() => props.rows.slice(start.value, end.value));
const padTop = computed(() => start.value * props.rowHeight);
const trackCount = computed(() => props.total ?? props.rows.length);
const padBottom = computed(() => Math.max(0, trackCount.value * props.rowHeight - end.value * props.rowHeight));

function onScroll(event: Event): void {
  const target = event.target as HTMLElement;
  scrollTop.value = target.scrollTop;
  emit("range", start.value, end.value);
}

const scroller = ref<HTMLElement | null>(null);

watch(
  () => props.rows,
  () => {
    scrollTop.value = 0;
    if (scroller.value) scroller.value.scrollTop = 0;
    emit("range", 0, Math.min(props.rows.length, visibleCount.value));
  },
);
</script>

<template>
  <div ref="scroller" class="virtual-table" :style="{ height: height + 'px' }" @scroll="onScroll">
    <div class="virtual-pad" :style="{ height: padTop + 'px' }"></div>
    <div
      v-for="row in visible"
      :key="rowKey(row)"
      class="virtual-row"
      :style="{ height: rowHeight + 'px' }"
      tabindex="0"
      @click="emit('select', row)"
      @keydown.enter="emit('select', row)"
    >
      <slot :row="row"></slot>
    </div>
    <div class="virtual-pad" :style="{ height: padBottom + 'px' }"></div>
  </div>
</template>

<style scoped>
.virtual-table { overflow-y: auto; overflow-x: hidden; width: 100%; }
.virtual-row { display: flex; align-items: center; box-sizing: border-box; cursor: pointer; border-bottom: 1px solid var(--rule, #ddd); }
.virtual-row:hover { background: var(--row-hover, rgba(127, 127, 127, 0.08)); }
</style>
