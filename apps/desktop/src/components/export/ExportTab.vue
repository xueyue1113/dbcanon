<script setup lang="ts">
import EmptyState from "../ui/EmptyState.vue";
import type { ExportResult } from "../../types";

const props = defineProps<{
  result: ExportResult | null;
  canExport: boolean;
  busy: boolean;
}>();

const emit = defineEmits<{ export: [] }>();

function fileName(path: string): string {
  const parts = path.replace(/\\/g, "/").split("/");
  return parts[parts.length - 1] || path;
}
</script>

<template>
  <div v-if="busy" class="loading-state" role="status"><span class="spinner"></span>正在生成导出文件…</div>
  <template v-else-if="result">
    <div class="section-head"><h2>导出结果</h2><span>{{ result.files.length }} 个文件</span></div>
    <div class="card">
      <div class="section-head"><h3>输出目录</h3><span class="mono">{{ result.project_root }}</span></div>
      <div class="path-box">{{ result.directory }}</div>
    </div>
    <div class="card">
      <div class="section-head"><h3>文件清单</h3><span>{{ result.files.length }} 项</span></div>
      <ul class="file-list">
        <li v-for="file in result.files" :key="file" :title="file">{{ fileName(file) }}<span class="muted mono">{{ file }}</span></li>
      </ul>
    </div>
  </template>
  <EmptyState v-else :title="props.canExport ? '还没有导出文件' : '需要先打开语义资产'" :detail="props.canExport ? '点击上方“导出报告”生成。' : '先配置连接并打开语义资产或读取数据库结构，再导出。'">
    <div class="actions"><button type="button" class="btn primary" :disabled="!canExport" @click="emit('export')">导出报告</button></div>
  </EmptyState>
</template>
