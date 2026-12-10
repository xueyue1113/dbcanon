<script setup lang="ts">
import { computed, ref, watch } from "vue";
import TodayTab from "../workbench/TodayTab.vue";
import GovernanceTab from "../workbench/GovernanceTab.vue";
import type { ActionableIssue } from "../../lib/issues";
import { connectionTarget } from "../../ipc";

const props = defineProps<{ workbench: any }>();

const sub = ref<"todo" | "review">("todo");
const busy = computed(() => props.workbench.busy.value !== null);
const compareNote = ref("");
const verificationNote = computed(() => props.workbench.verifyNotice.value);

async function rescan(): Promise<void> {
  compareNote.value = "";
  await props.workbench.runScan();
  compareNote.value = "已重新读取数据库结构。";
}

async function compareChanges(): Promise<void> {
  compareNote.value = "";
  await props.workbench.runScanChanges();
  const result = props.workbench.changesResult.value;
  if (!result) {
    compareNote.value = "变更对比没有成功，请稍后重试。";
    return;
  }
  const added = result.changes.added_tables?.length ?? 0;
  const removed = result.changes.removed_tables?.length ?? 0;
  const columns = (result.changes.added_columns?.length ?? 0) + (result.changes.modified_columns?.length ?? 0);
  compareNote.value = result.has_previous
    ? `对比完成：新增表 ${added}、删除表 ${removed}、字段变化 ${columns}。新增/变化字段已进入复核队列。`
    : "这是第一次对比，下一次扫描后就能看到变化。";
}

function resolveIssue(payload: { id: string; choice: string }): void {
  void props.workbench.resolveIssue(payload.id, payload.choice, null);
}

function deferIssue(id: string): void {
  props.workbench.toggleDefer("issue", id);
}

function viewIssueEvidence(issueId: string): void {
  props.workbench.select({ type: "issue", id: issueId });
  sub.value = "review";
}

function verifyIssue(item: ActionableIssue): void {
  props.workbench.verifyNotice.value = "";
  const session = props.workbench.querySession;
  const tab = session.current.value;
  if (tab) session.setTarget(tab.id, props.workbench.form);
  if (item.sql) {
    if (tab) session.setSql(tab.id, item.sql);
    else session.newTab({ sql: item.sql, title: item.title, target: connectionTarget(props.workbench.form) });
  } else if (!tab) {
    session.newTab({ title: item.title, target: connectionTarget(props.workbench.form) });
  }
  props.workbench.setTab("query");
  session.setContextMode("evidence");
  props.workbench.verifyNotice.value = item.sqlUnavailableReason ?? "已预填可验证 SQL，请检查后执行。";
}

watch(
  () => props.workbench.activeTab.value,
  (tab) => {
    if (tab === "triage") sub.value = "review";
    else if (tab === "overview") sub.value = "todo";
  },
  { immediate: true },
);
</script>

<template>
  <div class="canon-page">
    <div class="canon-page-head">
      <h2>保鲜</h2>
      <p>重新读取结构、对比变化，把新增和变化的字段拿回复核。</p>
      <div class="canon-page-actions">
        <button type="button" class="canon-btn primary" :disabled="busy" @click="rescan">重新扫描</button>
        <button type="button" class="canon-btn" :disabled="busy" @click="compareChanges">变更对比</button>
        <button type="button" class="canon-btn" :class="{ on: sub === 'todo' }" @click="sub = 'todo'">待办</button>
        <button type="button" class="canon-btn" :class="{ on: sub === 'review' }" @click="sub = 'review'">复核</button>
      </div>
      <p v-if="compareNote" class="canon-note" role="status">{{ compareNote }}</p>
      <p v-if="verificationNote" class="canon-note" role="status">{{ verificationNote }}</p>
    </div>
    <div class="canon-page-body wb-flush">
      <TodayTab
        v-if="sub === 'todo'"
        :registry="workbench.registry.value"
        :snapshot="workbench.snapshot.value"
        :notes="workbench.notes.value"
        :busy="busy"
        :has-connection="workbench.form.project_root.trim().length > 0"
        :lang="workbench.lang.value"
        :search="''"
        :changes-result="workbench.changesResult.value"
        :is-deferred="workbench.isDeferred"
        @scan="rescan"
        @open-connection="workbench.openConnectionDialog()"
        @view-evidence="viewIssueEvidence"
        @verify-issue="verifyIssue"
        @resolve-issue="resolveIssue"
        @defer-issue="deferIssue"
        @check-changes="compareChanges"
        @continue="sub = 'review'"
      />
      <GovernanceTab v-else :workbench="workbench" />
    </div>
  </div>
</template>
