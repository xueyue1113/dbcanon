<script setup lang="ts">
defineProps<{ open: boolean }>();

const emit = defineEmits<{ close: [] }>();

const suggestions = [
  { title: "解释这个缺口", detail: "选中一条问题后，让助手说明成因与影响。" },
  { title: "建议字段口径", detail: "根据字段名、类型与证据，给出候选定义。" },
  { title: "生成治理计划", detail: "把待办整理成可执行的修复顺序。" },
];
</script>

<template>
  <aside class="ai-panel" :class="{ open }" :aria-hidden="!open" aria-label="AI 协助">
    <div class="ai-head">
      <h2>AI 协助 · 治理助手</h2>
      <button type="button" class="btn link" aria-label="收起 AI 协助" @click="emit('close')">收起</button>
    </div>
    <div class="ai-body">
      <div class="ai-state">
        <strong>AI 协助尚未接入</strong>
        <span>当前版本没有连接 AI 服务。这里保留消息、建议与输入区的位置，接入后即可使用，不会显示模拟回复。</span>
      </div>
      <div class="ai-suggestions">
        <div v-for="item in suggestions" :key="item.title" class="ai-suggestion">
          <strong>{{ item.title }}</strong>
          <span>{{ item.detail }}</span>
        </div>
      </div>
    </div>
    <div class="ai-composer">
      <textarea class="input ai-input" disabled placeholder="AI 服务接入后可用"></textarea>
      <div class="ai-composer-row">
        <span class="field-hint">尚未接入，发送不可用</span>
        <button type="button" class="btn primary" disabled>发送</button>
      </div>
    </div>
  </aside>
</template>