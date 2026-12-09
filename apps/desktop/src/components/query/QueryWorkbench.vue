<script setup lang="ts">
import { computed, ref } from "vue";
import type { QuerySession } from "../../stores/query-session";
import type { QueryTab, SavedSqlEntry } from "../../types";
import QueryTabs from "./QueryTabs.vue";
import SqlEditor from "./SqlEditor.vue";
import ResultTable from "./ResultTable.vue";

const props = defineProps<{
  session: QuerySession;
  projectRoot: string;
}>();

const active = computed(() => props.session.current.value);
const targetLabel = computed(() => {
  const tab = active.value;
  if (!tab) return "未选择连接";
  const target = tab.target;
  return target.db_type === "doris"
    ? `doris · ${target.host ?? ""}:${target.port ?? ""} / ${target.database ?? ""}`
    : `sqlite · ${target.sqlite_path ?? "未选择文件"}`;
});
const statusText = computed(() => {
  const tab = active.value;
  if (!tab) return "无查询";
  const map: Record<string, string> = {
    editing: "编辑中",
    validating: "校验中",
    running: "执行中",
    cancelling: "取消中",
    succeeded: "执行成功",
    failed: "执行失败",
    cancelled: "已取消",
  };
  return map[tab.status] ?? tab.status;
});
const running = computed(() => active.value?.status === "running" || active.value?.status === "validating");
const selectedSavedPath = ref("");

function setSql(value: string): void {
  const tab = active.value;
  if (tab) props.session.setSql(tab.id, value);
}

function setRange(range: { start: number; end: number }): void {
  void props.session.executeSelection(range, props.projectRoot);
}

function restoreSaved(entry: SavedSqlEntry): void {
  void props.session.openSaved(props.projectRoot, entry.path);
}

function selectRow(index: number): void {
  const tab = active.value;
  if (tab) props.session.updateSelectedRow(tab.id, index);
}

function setMaxRows(event: Event): void {
  const value = Number((event.target as HTMLInputElement).value);
  if (value > 0) props.session.setLimits({ max_rows: value });
}

function setTimeout(event: Event): void {
  const value = Number((event.target as HTMLInputElement).value);
  if (value > 0) props.session.setLimits({ timeout_seconds: value });
}

function setMaxBytes(event: Event): void {
  const value = Number((event.target as HTMLInputElement).value);
  if (value > 0) props.session.setLimits({ max_result_bytes: value });
}

function cancelText(): string {
  const cancellation = active.value?.cancellation;
  if (!cancellation) return "";
  if (cancellation.database_terminal === null) return "已请求取消，数据库尚未确认是否终止。";
  if (cancellation.database_terminal === false) return "已请求取消，但数据库未终止，查询可能仍在运行。";
  return "已请求取消，数据库已确认终止。";
}
</script>

<template>
  <div class="query-workbench">
    <QueryTabs
      :tabs="session.tabs"
      :active-id="session.activeId.value"
      @select="session.selectTab($event)"
      @new="session.newTab()"
      @close="session.requestCloseTab($event)"
    />

    <div class="query-toolbar">
      <div class="query-toolbar-left">
        <span class="target-chip">{{ targetLabel }}</span>
        <span class="status-chip" :class="active?.status">{{ statusText }}</span>
        <span v-if="active?.saved_path" class="saved-chip" :title="active.saved_path">{{ active.saved_path }}</span>
      </div>
      <div class="query-toolbar-right">
        <label class="limit-field">行 <input type="number" min="1" :value="session.limits.max_rows" @change="setMaxRows" /></label>
        <label class="limit-field">秒 <input type="number" min="1" :value="session.limits.timeout_seconds" @change="setTimeout" /></label>
        <label class="limit-field">MB <input type="number" min="1" :value="Math.round(session.limits.max_result_bytes / 1048576)" @change="setMaxBytes" /></label>
        <button type="button" class="btn primary" :disabled="!session.canExecute.value" @click="session.execute({ projectRoot })">执行</button>
        <button type="button" class="btn" :disabled="!session.canCancel.value" @click="session.cancel()">取消</button>
        <button type="button" class="btn" :disabled="!active || !active.sql.trim() || !projectRoot" @click="session.saveSql(projectRoot)">保存 SQL</button>
        <label class="governance-toggle">
          <input v-model="session.includeInGovernance.value" type="checkbox" /> 纳入治理
        </label>
      </div>
    </div>

    <div class="query-main">
      <div class="query-center">
        <div class="editor-block">
          <div class="pane-label">SQL 编辑器<span class="hint">Ctrl+Enter 执行选中语句</span></div>
          <slot name="query-notice" />
          <SqlEditor :model-value="active?.sql ?? ''" :status="active?.status ?? 'editing'" @update:model-value="setSql" @run-selection="setRange" />
        </div>
        <div class="result-block">
          <div class="pane-label">结果</div>
          <div v-if="active?.error" class="query-error" role="alert">
            <strong>{{ active.error.kind }}</strong>
            <span>{{ active.error.message }}</span>
            <button type="button" class="btn link" @click="session.setSql(active.id, active.sql)">返回编辑</button>
          </div>
          <div v-if="active?.cancellation" class="query-cancel">{{ cancelText() }}</div>
          <ResultTable
            :result="active?.result ?? null"
            :selected-row="active?.selectedRow ?? null"
            :cell-text="session.cellText"
            :running="running"
            @select-row="selectRow"
          />
        </div>
      </div>

      <div class="query-side">
        <div class="context-switch" role="tablist" aria-label="右侧上下文">
          <button type="button" role="tab" :aria-selected="session.contextMode.value === 'execution'" :class="{ active: session.contextMode.value === 'execution' }" @click="session.setContextMode('execution')">执行详情</button>
          <button type="button" role="tab" :aria-selected="session.contextMode.value === 'evidence'" :class="{ active: session.contextMode.value === 'evidence' }" @click="session.setContextMode('evidence')">语义证据</button>
        </div>
        <div v-if="session.contextMode.value === 'execution'" class="context-body">
          <div class="pane-label">当前执行</div>
          <dl class="definition-list">
            <dt>执行编号</dt><dd class="mono">{{ active?.execution_id ?? "-" }}</dd>
            <dt>状态</dt><dd>{{ statusText }}</dd>
            <dt>原始 SQL</dt><dd class="mono">{{ active?.original_sql || "-" }}</dd>
            <dt>未保存修改</dt><dd>{{ active?.dirty ? "有" : "无" }}</dd>
            <dt>保存位置</dt><dd class="mono">{{ active?.saved_path ?? "-" }}</dd>
            <dt>截断</dt><dd>{{ active?.result ? (active.result.truncation === "none" ? "完整" : "已截断") : "-" }}</dd>
            <dt>耗时</dt><dd>{{ active?.result?.elapsed_ms ?? "-" }} ms</dd>
            <dt>还有更多行</dt><dd>{{ active?.result ? (active.result.has_more ? "是" : "否") : "-" }}</dd>
          </dl>
          <div v-if="active?.audit" class="audit-box">
            <div class="pane-label">审计</div>
            <div class="mono">{{ active.audit.sql_digest }}</div>
            <div>{{ active.audit.success ? "成功" : "失败" }} · {{ active.audit.db_type }} · {{ active.audit.rows_returned }} 行</div>
          </div>
          <div class="pane-label">查询历史</div>
          <div class="side-actions">
            <button type="button" class="btn" @click="session.loadHistory(50)">刷新历史</button>
          </div>
          <div v-if="session.historyError.value" class="query-error">{{ session.historyError.value }}</div>
          <ul class="side-list">
            <li v-for="entry in session.history.value" :key="entry.execution_id">
              <button type="button" @click="session.restoreHistory(entry)">
                <span class="mono">{{ entry.sql_digest.slice(-8) }}</span>
                <span>{{ entry.success ? "成功" : "失败" }} · {{ entry.rows_returned }} 行</span>
              </button>
            </li>
          </ul>
          <div class="pane-label">保存的 SQL</div>
          <div class="side-actions">
            <button type="button" class="btn" @click="session.loadSaved(projectRoot)" :disabled="!projectRoot">刷新列表</button>
          </div>
          <div v-if="session.saveError.value" class="query-error">{{ session.saveError.value }}</div>
          <ul class="side-list">
            <li v-for="entry in session.savedList.value" :key="entry.path">
              <button type="button" :class="{ selected: selectedSavedPath === entry.path }" @click="selectedSavedPath = entry.path">
                <span>{{ entry.title }}</span>
                <span class="muted mono">{{ entry.target.db_type }}</span>
              </button>
            </li>
          </ul>
          <button type="button" class="btn" :disabled="!selectedSavedPath || !projectRoot" @click="restoreSaved(session.savedList.value.find((item) => item.path === selectedSavedPath)!)">打开选中的 SQL</button>
        </div>
        <div v-else class="context-body">
          <slot name="evidence" />
        </div>
      </div>
    </div>

    <div v-if="session.pendingClose.value" class="dialog-backdrop">
      <div class="dialog confirm-dialog" role="dialog" aria-modal="true">
        <header><h2>关闭查询页签</h2></header>
        <div class="dialog-body">
          <p>「{{ session.pendingClose.value.title }}」有未保存修改或正在执行，确认关闭？</p>
          <p class="muted">草稿会被移除，结果行不会写入磁盘。</p>
        </div>
        <footer>
          <button type="button" class="btn" @click="session.cancelClose()">取消</button>
          <button type="button" class="btn primary" @click="session.confirmClose()">确认关闭</button>
        </footer>
      </div>
    </div>
  </div>
</template>