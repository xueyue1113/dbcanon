<script setup lang="ts">
import { computed, nextTick, ref } from "vue";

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

const hasActive = computed(() => props.items.some((item) => item.value === props.modelValue));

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
    :data-size="size"
    :role="mode === 'tabs' ? 'tablist' : undefined"
    :aria-label="ariaLabel || undefined"
    @keydown="onKeydown"
  >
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
