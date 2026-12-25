<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";

export interface SegmentedTabItem {
  value: string;
  label: string;
  count?: number;
  disabled?: boolean;
}

const props = withDefaults(
  defineProps<{
    modelValue: string;
    items: SegmentedTabItem[];
    mode?: "tabs" | "filter";
    size?: "sm" | "md";
    ariaLabel?: string;
  }>(),
  { mode: "tabs", size: "md", ariaLabel: "" },
);

const emit = defineEmits<{ "update:modelValue": [value: string] }>();

const root = ref<HTMLElement | null>(null);
const thumbLeft = ref(0);
const thumbWidth = ref(0);
const thumbReady = ref(false);
let resizeObserver: ResizeObserver | null = null;

const hasActive = computed(() => props.items.some((item) => item.value === props.modelValue));
const thumbStyle = computed(() => ({
  transform: `translateX(${thumbLeft.value}px)`,
  width: `${thumbWidth.value}px`,
}));

function updateThumb(): void {
  const container = root.value;
  if (!container) {
    thumbReady.value = false;
    return;
  }
  const buttons = container.querySelectorAll<HTMLElement>("button[data-value]");
  let activeButton: HTMLElement | null = null;
  for (const button of buttons) {
    if (button.dataset.value === props.modelValue) {
      activeButton = button;
      break;
    }
  }
  if (!activeButton) {
    thumbReady.value = false;
    return;
  }
  const width = activeButton.offsetWidth;
  if (width <= 0) {
    thumbReady.value = false;
    return;
  }
  thumbLeft.value = activeButton.offsetLeft;
  thumbWidth.value = width;
  thumbReady.value = true;
}

watch(
  [() => props.modelValue, () => props.items],
  () => {
    void nextTick(updateThumb);
  },
  { deep: true },
);

onMounted(() => {
  void nextTick(updateThumb);
  if (typeof ResizeObserver !== "undefined" && root.value) {
    resizeObserver = new ResizeObserver(() => {
      updateThumb();
    });
    resizeObserver.observe(root.value);
  }
});

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
  resizeObserver = null;
});

function tabindexOf(item: SegmentedTabItem): number {
  if (props.mode !== "tabs" || !hasActive.value) return 0;
  return item.value === props.modelValue ? 0 : -1;
}

function select(item: SegmentedTabItem): void {
  if (item.disabled || item.value === props.modelValue) return;
  emit("update:modelValue", item.value);
}

function enabledItems(): SegmentedTabItem[] {
  return props.items.filter((item) => !item.disabled);
}

function focusValue(value: string): void {
  const buttons = root.value?.querySelectorAll<HTMLElement>("button[data-value]") ?? [];
  for (const button of buttons) {
    if (button.dataset.value === value) {
      button.focus();
      return;
    }
  }
}

function onKeydown(event: KeyboardEvent): void {
  if (props.mode !== "tabs") return;
  if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
  const enabled = enabledItems();
  if (enabled.length === 0) return;
  event.preventDefault();
  const current = enabled.findIndex((item) => item.value === props.modelValue);
  const step = event.key === "ArrowRight" ? 1 : -1;
  const base = current < 0 ? 0 : current;
  const next = enabled[(base + step + enabled.length) % enabled.length];
  select(next);
  void nextTick(() => focusValue(next.value));
}
</script>

<template>
  <div
    ref="root"
    class="seg-tabs"
    :class="{ 'has-thumb': thumbReady }"
    :data-size="size"
    :role="mode === 'tabs' ? 'tablist' : undefined"
    :aria-label="ariaLabel || undefined"
    @keydown="onKeydown"
  >
    <span v-if="thumbReady" class="seg-thumb" aria-hidden="true" :style="thumbStyle"></span>
    <button
      v-for="item in items"
      :key="item.value"
      type="button"
      class="seg-tab"
      :class="{ active: item.value === modelValue }"
      :data-value="item.value"
      :role="mode === 'tabs' ? 'tab' : undefined"
      :aria-selected="mode === 'tabs' ? item.value === modelValue : undefined"
      :aria-pressed="mode === 'filter' ? item.value === modelValue : undefined"
      :disabled="item.disabled"
      :tabindex="tabindexOf(item)"
      @click="select(item)"
    >
      <span>{{ item.label }}</span>
      <span v-if="item.count !== undefined" class="tabular">{{ item.count }}</span>
    </button>
  </div>
</template>

<style scoped>
.seg-tabs {
  position: relative;
}

.seg-thumb {
  position: absolute;
  top: 2px;
  bottom: 2px;
  left: 0;
  border-radius: calc(var(--dc-r-sm) - 1px);
  background: var(--dc-surface);
  border: 1px solid var(--dc-line-subtle);
  box-shadow: var(--dc-shadow-pill);
  pointer-events: none;
  z-index: 0;
  transition:
    transform 240ms cubic-bezier(0.32, 0.72, 0, 1),
    width 240ms cubic-bezier(0.32, 0.72, 0, 1);
  will-change: transform, width;
}

.seg-tab {
  position: relative;
  z-index: 1;
  transition: color var(--dc-dur-fast) var(--dc-ease);
}

.seg-tabs.has-thumb .seg-tab.active {
  background: transparent;
  border-color: transparent;
  box-shadow: none;
}

@media (prefers-reduced-motion: reduce) {
  .seg-thumb {
    transition: none;
  }
}
</style>
