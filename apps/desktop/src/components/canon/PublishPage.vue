<script setup lang="ts">
import { computed, ref } from "vue";
import AssetsTab from "../assets/AssetsTab.vue";
import ExportTab from "../export/ExportTab.vue";
import { sqlDraft } from "../../api";

const props = defineProps<{ workbench: any }>();

const busy = computed(() => props.workbench.busy.value !== null);
const canExport = computed(() => props.workbench.isLive.value && props.workbench.form.project_root.trim().length > 0);
const note = ref("");
const draftNote = ref("");

async function publish(): Promise<void> {
  note.value = "";
  await props.workbench.runPublish();
  note.value = "已发布到数据字典/口径目录。";
}

async function makeSqlDraft(): Promise<void> {
  note.value = "";
  try {
    const result = await sqlDraft(props.workbench.projectRoot.value);
    draftNote.value = `SQL 草稿已生成（${result.fields} 个字段，${result.dialect} 方言）：未执行 · 需人工审核。`;
  } catch {
    draftNote.value = "SQL 草稿生成没有成功，请确认已读取数据后再试。";
  }
}
</script>

<template>
  <div class="canon-page">
    <div class="canon-page-head">
      <h2>发布</h2>
      <p>生成或刷新资产，导出报告与知识库，发布字典/口径。</p>
      <div class="canon-page-actions">
        <button type="button" class="canon-btn primary" :disabled="busy" @click="workbench.runPublish()">发布字典/口径</button>
        <button type="button" class="canon-btn" :disabled="busy || !canExport" @click="workbench.runExport()">导出报告</button>
        <button type="button" class="canon-btn" :disabled="busy || !canExport" @click="makeSqlDraft">生成 SQL 草稿</button>
        <button type="button" class="canon-btn" :disabled="busy" @click="workbench.regenerateAssets()">刷新资产</button>
      </div>
      <p class="canon-note">刷新资产将写入当前连接的项目目录：<code>{{ workbench.form.project_root || "（未选择项目）" }}</code></p>
      <p v-if="draftNote" class="canon-note" role="status">{{ draftNote }}</p>
      <p v-if="note" class="canon-note" role="status">{{ note }}</p>
    </div>
    <div class="canon-page-body">
      <AssetsTab
        :assets="workbench.assets"
        :has-project="workbench.form.project_root.trim().length > 0"
        :lang="workbench.lang.value"
        :busy="busy"
        @open-connection="workbench.openConnectionDialog()"
        @run-demo="workbench.runDemo()"
      />
      <ExportTab
        :result="workbench.exportResult.value"
        :can-export="canExport"
        :busy="workbench.busy.value === 'export'"
        @export="workbench.runExport()"
      />
    </div>
  </div>
</template>
