<script setup lang="ts" generic="T extends Record<string, unknown>">
import { computed, ref, onMounted, onUnmounted } from "vue";

const props = defineProps<{
  rows: T[];
  total: number;
  rowHeight: number;
  rowKey: (row: T) => string;
  loadRange: (offset: number, limit: number) => void;
  overscan?: number;
}>();

const emit = defineEmits<{ select: [row: T] }>();

const viewport = ref<HTMLElement | null>(null);
const scrollTop = ref(0);
const height = ref(600);
const buffer = 20;
let observer: ResizeObserver | undefined;

const start = computed(() => Math.max(0, Math.floor(scrollTop.value / props.rowHeight) - (props.overscan ?? 5)));
const end = computed(() => Math.min(props.rows.length, Math.ceil((scrollTop.value + height.value) / props.rowHeight) + (props.overscan ?? 5)));
const visible = computed(() => props.rows.slice(start.value, end.value));
const totalHeight = computed(() => props.total * props.rowHeight);
const padTop = computed(() => start.value * props.rowHeight);
const padBottom = computed(() => Math.max(0, totalHeight.value - end.value * props.rowHeight));

function onScroll(event: Event): void {
  const target = event.target as HTMLElement;
  scrollTop.value = target.scrollTop;
  const needFrom = Math.max(0, start.value - buffer);
  const needTo = Math.min(props.total, end.value + buffer);
  if (needFrom >= props.rows.length || needTo > props.rows.length) {
    props.loadRange(needFrom, Math.max(50, needTo - needFrom));
  }
}

onMounted(() => {
  if (viewport.value) {
    height.value = viewport.value.clientHeight || height.value;
    observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (entry) height.value = entry.contentRect.height;
    });
    observer.observe(viewport.value);
  }
});

onUnmounted(() => observer?.disconnect());
</script>

<template>
  <div ref="viewport" class="virtual-viewport" @scroll="onScroll">
    <div class="virtual-spacer-top" :style="{ height: padTop + 'px' }"></div>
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
    <div class="virtual-spacer-bottom" :style="{ height: padBottom + 'px' }"></div>
  </div>
</template>

<style scoped>
.virtual-viewport { height: 100%; overflow-y: auto; overflow-x: hidden; }
.virtual-row { display: flex; align-items: center; box-sizing: border-box; cursor: pointer; }
.virtual-row:hover { background: var(--row-hover, rgba(127, 127, 127, 0.08)); }
</style>
