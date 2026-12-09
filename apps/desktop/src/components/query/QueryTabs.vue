<script setup lang="ts">
import type { QueryTab } from "../../types";

defineProps<{
  tabs: QueryTab[];
  activeId: string | null;
}>();

const emit = defineEmits<{
  select: [id: string];
  new: [];
  close: [id: string];
}>();

function statusLabel(tab: QueryTab): string {
  const map: Record<string, string> = {
    editing: "编辑",
    validating: "校验",
    running: "执行中",
    cancelling: "取消中",
    succeeded: "成功",
    failed: "失败",
    cancelled: "已取消",
  };
  return map[tab.status] ?? tab.status;
}
</script>

<template>
  <div class="query-tabs" role="tablist" aria-label="查询页签">
    <button
      v-for="tab in tabs"
      :key="tab.id"
      type="button"
      role="tab"
      class="query-tab"
      :class="{ active: activeId === tab.id, dirty: tab.dirty, [tab.status]: true }"
      :aria-selected="activeId === tab.id"
      @click="emit('select', tab.id)"
    >
      <span class="query-tab-name">{{ tab.title }}</span>
      <span v-if="tab.dirty" class="dirty-dot" aria-label="未保存">•</span>
      <span class="query-tab-status">{{ statusLabel(tab) }}</span>
      <span class="query-tab-close" role="button" tabindex="0" aria-label="关闭页签" @click.stop="emit('close', tab.id)">×</span>
    </button>
    <button type="button" class="query-tab-add" aria-label="新建查询" @click="emit('new')">＋</button>
  </div>
</template>
