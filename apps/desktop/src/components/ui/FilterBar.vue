<script setup lang="ts">
defineProps<{
  modelValue: string;
  placeholder: string;
  total: number;
  shown: number;
}>();

const emit = defineEmits<{ "update:modelValue": [value: string] }>();
</script>

<template>
  <div class="filter-bar">
    <input
      class="input"
      type="search"
      :value="modelValue"
      :placeholder="placeholder"
      :aria-label="placeholder"
      @input="emit('update:modelValue', ($event.target as HTMLInputElement).value)"
    />
    <span class="muted">{{ shown }} / {{ total }}</span>
  </div>
</template>
