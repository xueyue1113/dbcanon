<script setup lang="ts">
import { computed, ref } from "vue";

const props = defineProps<{
  modelValue: string;
  status: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: string];
  "run-selection": [range: { start: number; end: number }];
}>();

const area = ref<HTMLTextAreaElement | null>(null);
const selectionStart = ref(0);
const selectionEnd = ref(0);

const keywordPattern = /\b(SELECT|FROM|WHERE|WITH|JOIN|LEFT|RIGHT|INNER|OUTER|ON|GROUP|BY|ORDER|HAVING|LIMIT|OFFSET|AS|AND|OR|NOT|IN|IS|NULL|LIKE|BETWEEN|DISTINCT|UNION|ALL|CASE|WHEN|THEN|ELSE|END|CAST|COUNT|SUM|AVG|MIN|MAX|ASC|DESC)\b/gi;

const lines = computed(() => props.modelValue.split("\n"));

function highlight(line: string): string {
  const escaped = line
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
  const withStrings = escaped.replace(/'(?:''|[^'])*'/g, (match) => `<span class="sql-string">${match}</span>`);
  return withStrings.replace(keywordPattern, (match) => `<span class="sql-keyword">${match}</span>`);
}

function syncSelection(): void {
  const element = area.value;
  if (!element) return;
  selectionStart.value = element.selectionStart;
  selectionEnd.value = element.selectionEnd;
}

function onInput(event: Event): void {
  emit("update:modelValue", (event.target as HTMLTextAreaElement).value);
  syncSelection();
}

function runSelection(): void {
  if (selectionStart.value !== selectionEnd.value) {
    emit("run-selection", { start: selectionStart.value, end: selectionEnd.value });
  }
}
</script>

<template>
  <div class="sql-editor" :class="`status-${status}`">
    <div class="editor-gutter" aria-hidden="true">
      <div v-for="(line, index) in lines" :key="index" class="gutter-line">{{ index + 1 }}</div>
    </div>
    <div class="editor-surface">
      <pre class="editor-highlight" aria-hidden="true"><code><span v-for="(line, index) in lines" :key="index" class="highlight-line" v-html="highlight(line) || ' '" /></code></pre>
      <textarea
        ref="area"
        class="editor-input"
        spellcheck="false"
        autocomplete="off"
        aria-label="SQL 编辑器"
        :value="modelValue"
        @input="onInput"
        @click="syncSelection"
        @keyup="syncSelection"
        @select="syncSelection"
        @keydown.ctrl.enter.prevent="runSelection()"
        @keydown.meta.enter.prevent="runSelection()"
      />
    </div>
  </div>
</template>
