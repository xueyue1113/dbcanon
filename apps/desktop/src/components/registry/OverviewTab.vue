<script setup lang="ts">
import { computed, ref } from "vue";
import EmptyState from "../ui/EmptyState.vue";
import { buildActionableIssues, buildHiddenIssues } from "../../lib/issues";
import type { ActionableIssue } from "../../lib/issues";
import type { Registry, SnapshotSummary } from "../../types";

const props = defineProps<{
  registry: Registry | null;
  snapshot: SnapshotSummary | null;
  notes: string[];
  busy: boolean;
  hasConnection: boolean;
}>();

const emit = defineEmits<{
  scan: [];
  "open-connection": [];
  "view-evidence": [issueId: string];
  "verify-issue": [issue: ActionableIssue];
}>();

const showAll = ref(false);
const showHidden = ref(false);
const actionable = computed(() => buildActionableIssues(props.registry?.issues ?? [], props.registry?.metrics ?? []));
const hidden = computed(() => buildHiddenIssues(props.registry?.issues ?? []));
const visible = computed(() => showAll.value ? actionable.value : actionable.value.slice(0, 10));
const coveredTables = computed(() => props.registry?.coverage.covered_tables.length ?? 0);
const uncoveredCount = computed(() => props.registry?.coverage.uncovered.length ?? 0);
const failureCount = computed(() => props.registry?.coverage.failures.length ?? 0);

function sourceLabel(issue: ActionableIssue): string {
  if (!issue.sourceCount) return "未记录来源";
  return `${issue.sourceCount} 个来源`;
}

function verifyLabel(issue: ActionableIssue): string {
  if (issue.sql) return "去查询验证";
  return "查看生成限制";
}
</script>

<template>
  <div v-if="busy" class="loading-state" role="status"><span class="spinner"></span>正在读取工作区…</div>
  <template v-else-if="registry">
    <section class="overview-hero">
      <div>
        <span class="eyebrow">待处理工作台</span>
        <h2>今天先处理这些</h2>
        <p class="muted">按严重度和证据多少排序；下面每条都是要你定夺的口径问题，其余信息折叠在下方。</p>
      </div>
      <button type="button" class="btn" :disabled="busy" @click="emit('scan')">重新读取</button>
    </section>

    <section class="card action-card">
      <div class="card-head">
        <h3>待处理问题</h3>
        <span class="muted">{{ actionable.length }} 项可行动 · 默认显示 10 项</span>
      </div>
      <div v-if="visible.length" class="issue-list">
        <article v-for="item in visible" :key="item.issue.id" class="issue-card">
          <div class="issue-main">
            <div class="issue-title-row">
              <h4>{{ item.title }}</h4>
              <span class="badge" :class="item.issue.severity.toLowerCase()">{{ item.issue.severity }}</span>
            </div>
            <p>{{ item.description }}</p>
            <div class="issue-meta">
              <span>{{ sourceLabel(item) }}</span>
              <span>{{ item.evidenceCount }} 条证据</span>
              <span :title="item.evidenceSummary">{{ item.evidenceSummary }}</span>
            </div>
          </div>
          <div class="issue-actions">
            <button type="button" class="btn" @click="emit('view-evidence', item.issue.id)">查看证据</button>
            <button type="button" class="btn primary" @click="emit('verify-issue', item)">{{ verifyLabel(item) }}</button>
            <span v-if="!item.sql" class="muted issue-hint">{{ item.sqlUnavailableReason }}</span>
          </div>
        </article>
      </div>
      <EmptyState
        v-else
        title="当前没有可行动的问题"
        detail="已处理问题和其他信息放在下方折叠区，不再占用主清单。"
      />
      <div v-if="actionable.length > 10" class="list-footer">
        <button type="button" class="btn link" @click="showAll = !showAll">
          {{ showAll ? "收起" : `查看更多（共 ${actionable.length} 项）` }}
        </button>
      </div>
    </section>

    <section class="card">
      <button type="button" class="disclosure-head" :aria-expanded="showHidden" @click="showHidden = !showHidden">
        <span>其他信息</span>
        <span class="muted">
          疑似同名字段 {{ hidden.ambiguousName }} · 解析未覆盖 {{ hidden.parseUncovered }} · 已处理 {{ hidden.resolved }}
        </span>
        <span>{{ showHidden ? "收起" : "展开" }}</span>
      </button>
      <div v-if="showHidden" class="disclosure-body">
        <p class="muted">这些数量只作参考，不作为待处理主问题。需要逐条查看时到“问题”页签。</p>
      </div>
    </section>

    <section class="card runtime-card">
      <div class="section-head"><h3>运行状态与覆盖范围</h3><span>辅助信息</span></div>
      <div class="runtime-line">
        <span>连接状态</span><strong>{{ hasConnection ? "已选择档案" : "未选择连接" }}</strong>
        <span>覆盖表</span><strong>{{ coveredTables }}</strong>
        <span>未覆盖 / 失败</span><strong>{{ uncoveredCount }} / {{ failureCount }}</strong>
      </div>
      <p class="muted">
        {{ snapshot ? `本次读取：${snapshot.tables} 表、${snapshot.views} 视图、${snapshot.sql_files} 个 SQL 文件。` : "当前打开的是本地语义资产，未包含本次读取的数据库快照。" }}
      </p>
      <ul v-if="notes.length" class="notice-list"><li v-for="note in notes" :key="note">{{ note }}</li></ul>
    </section>
  </template>
  <EmptyState
    v-else
    title="还没有可处理的问题"
    detail="先选择或新建连接。已有项目可以直接打开语义资产，否则读取数据库结构后再看这里。"
  >
    <div class="actions">
      <button type="button" class="btn primary" @click="emit('open-connection')">选择或新建连接</button>
      <button v-if="hasConnection" type="button" class="btn" :disabled="busy" @click="emit('scan')">读取数据库结构</button>
    </div>
  </EmptyState>
</template>
