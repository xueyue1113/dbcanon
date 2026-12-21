<script setup lang="ts">
const props = withDefaults(
  defineProps<{
    modelValue: boolean;
    label: string;
    disabled?: boolean;
    ariaLabel?: string;
  }>(),
  { disabled: false },
);

const emit = defineEmits<{ "update:modelValue": [value: boolean] }>();

function toggle(): void {
  if (props.disabled) return;
  emit("update:modelValue", !props.modelValue);
}
</script>

<template>
  <button
    type="button"
    role="switch"
    class="gov-switch"
    :class="{ active: modelValue }"
    :aria-checked="modelValue"
    :aria-label="ariaLabel ?? label"
    :disabled="disabled"
    @click="toggle"
  >
    <span class="switch-track" :class="{ on: modelValue }"><span class="switch-thumb"></span></span>
    <span class="switch-label">{{ label }}</span>
  </button>
</template>
