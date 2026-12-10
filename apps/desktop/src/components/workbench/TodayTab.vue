<script setup lang="ts">
import { computed, ref } from "vue";
import { buildActionableIssues, buildHiddenIssues } from "../../lib/issues";
import type { ActionableIssue } from "../../lib/issues";
import { headingForIssue, severityText, suggestionForIssue } from "../../lib/pick";
import { translate, type UiLang } from "../../lib/i18n";
import type { Issue, Registry, ScanChangesResult, SnapshotSummary } from "../../types";

const props = defineProps<{
  registry: Registry | null;
  snapshot: SnapshotSummary | null;
  notes: string[];
  busy: boolean;
  hasConnection: boolean;
  lang?: UiLang;
  search?: string;
  changesResult?: ScanChangesResult | null;
  isDeferred?: (kind: string, key: string) => boolean;
}>();

const emit = defineEmits<{
  scan: [];
  "open-connection": [];
  "view-evidence": [issueId: string];
  "verify-issue": [issue: ActionableIssue];
  "resolve-issue": [payload: { id: string; choice: string }];
  "defer-issue": [id: string];
  "check-changes": [];
  continue: [];
}>();

const currentLang = computed<UiLang>(() => props.lang ?? "en");
const isZh = computed(() => currentLang.value === "zh");
const t = (key: string) => translate(currentLang.value, key);
const showAll = ref(false);
const expandedId = ref("");

const mappings = computed(() => props.registry?.field_mappings ?? []);
const issues = computed(() => props.registry?.issues ?? []);
const concepts = computed(() => props.registry?.concepts ?? []);
const metrics = computed(() => props.registry?.metrics ?? []);

const total = computed(() => mappings.value.length);
const confirmed = computed(() => mappings.value.filter((item) => item.status === "Confirmed").length);
const percent = computed(() => (total.value ? Math.round((confirmed.value / total.value) * 1000) / 10 : 0));

const unconfirmed = computed(() => mappings.value.filter((item) => item.status !== "Confirmed"));
const deferred = (kind: string, key: string) => (props.isDeferred ? props.isDeferred(kind, key) : false);
const openIssues = computed(() => issues.value.filter((item) => !deferred("issue", item.id)));
const batchable = computed(() =>
  unconfirmed.value.filter((item) => Boolean(item.concept_id) && item.confidence !== null && (item.confidence ?? 0) >= 0.8),
);
const pending = computed(() => unconfirmed.value.length + openIssues.value.length);
const batchableCount = computed(() => batchable.value.length);
const mustDecide = computed(() => Math.max(0, pending.value - batchableCount.value));
const fmtNum = (value: number) => value.toLocaleString("zh-CN");

const coverageLabel = computed(() => {
  const snapshot = props.snapshot;
  if (!snapshot) return "";
  return `${snapshot.tables} ${t("today.tables")} / ${snapshot.views} ${t("today.views")}`;
});

const hasContent = computed(
  () => Boolean(props.registry) && (total.value > 0 || issues.value.length > 0 || concepts.value.length > 0 || metrics.value.length > 0),
);

const actionable = computed(() =>
  buildActionableIssues(issues.value, metrics.value).filter((item) => !deferred("issue", item.issue.id)),
);
const hidden = computed(() => buildHiddenIssues(issues.value));

function headingOf(issue: Issue) {
  return headingForIssue(issue, metrics.value, concepts.value, mappings.value, isZh.value);
}

function headlineOf(issue: Issue): string {
  return headingOf(issue).title;
}

function tableOf(issue: Issue): string {
  const heading = headingOf(issue);
  if (!heading.table || heading.title.includes(heading.table)) return "";
  return heading.table;
}

function metaTextOf(issue: Issue, summary: string): string {
  const table = headingOf(issue).table.toLowerCase();
  const text = summary.trim();
  if (!table || !text.toLowerCase().startsWith(table)) return text;
  return text.slice(table.length).replace(/^[.\s·:：|/\-]+/, "").trim() || text;
}

function suggestionOf(issue: Issue): string {
  return suggestionForIssue(issue, metrics.value, concepts.value, isZh.value);
}

function severityOf(issue: Issue): string {
  return severityText(issue.severity, isZh.value);
}

const needle = computed(() => (props.search ?? "").trim().toLowerCase());
const filteredActionable = computed(() => {
  if (!needle.value) return actionable.value;
  return actionable.value.filter((item) =>
    `${headlineOf(item.issue)} ${item.evidenceSummary} ${suggestionOf(item.issue)}`.toLowerCase().includes(needle.value),
  );
});
const visible = computed(() => (showAll.value ? filteredActionable.value : filteredActionable.value.slice(0, 10)));
const canExpand = computed(() => filteredActionable.value.length > 10);

const changeLines = computed<string[]>(() => {
  const result = props.changesResult;
  if (!result) return [];
  const lines: string[] = [];
  const changes = result.changes;
  const addedTables = changes.added_tables?.length ?? 0;
  const removedTables = changes.removed_tables?.length ?? 0;
  const modifiedColumns = changes.modified_columns?.length ?? 0;
  const addedColumns = changes.added_columns?.length ?? 0;
  if (addedTables) lines.push(isZh.value ? `新增 ${addedTables} 张表` : `${addedTables} tables added`);
  if (removedTables) lines.push(isZh.value ? `移除 ${removedTables} 张表` : `${removedTables} tables removed`);
  if (modifiedColumns) lines.push(isZh.value ? `变更 ${modifiedColumns} 个字段` : `${modifiedColumns} columns changed`);
  if (addedColumns) lines.push(isZh.value ? `新增 ${addedColumns} 个字段` : `${addedColumns} columns added`);
  for (const entry of changes.entries ?? []) {
    if (entry.detail) lines.push(`${entry.subject} ${entry.detail}`.trim());
    if (lines.length >= 5) break;
  }
  if (!lines.length && changes.summary) lines.push(changes.summary);
  return lines.slice(0, 5);
});

const scanStateNotice = computed(() => (props.changesResult ? t("triage.changesEmpty") : t("today.noChangesYet")));

function severityMute(item: ActionableIssue): boolean {
  const value = item.issue.severity.toLowerCase();
  return value === "low" || value === "info";
}

function toggleEvidence(issueId: string): void {
  expandedId.value = expandedId.value === issueId ? "" : issueId;
}

function toggleMore(): void {
  showAll.value = !showAll.value;
}
</script>

<template>
  <div class="today">
    <div class="today-col">
      <div v-if="busy && !registry" class="today-empty">
        <strong>{{ isZh ? "正在读取工作区…" : "Reading workspace…" }}</strong>
      </div>

      <div v-else-if="!hasContent" class="today-empty">
        <strong>{{ isZh ? "还没有可处理的内容" : "Nothing to triage yet" }}</strong>
        <p>先选择或新建连接。已有项目可以直接打开语义资产，否则读取数据库结构后再看这里。</p>
        <div class="today-empty-actions">
          <button type="button" class="a" @click="emit('open-connection')">选择或新建连接</button>
          <button v-if="hasConnection" type="button" class="a ghost" :disabled="busy" @click="emit('scan')">
            {{ isZh ? "读取数据库结构" : "Scan database" }}
          </button>
        </div>
      </div>

      <template v-else>
        <div class="today-hero">
          <div>
            <div class="today-eyebrow">
              {{ t("today.title") }}<template v-if="coverageLabel"> · {{ coverageLabel }}</template>
            </div>
            <h1>
              <span v-if="isZh">还剩 </span><span class="num">{{ fmtNum(pending) }}</span> {{ t("today.remaining") }}
            </h1>
            <p class="today-lede">
              <template v-if="isZh">
                <template v-if="batchableCount">
                  真正需要你拍板的只有 <b>{{ fmtNum(mustDecide) }}</b> 条，其余 <b>{{ fmtNum(batchableCount) }}</b> 条可以一键确认。
                </template>
                <template v-else>这 <b>{{ fmtNum(pending) }}</b> 条都要逐条拍板，暂时没有可批量确认的。</template>
              </template>
              <template v-else>
                <template v-if="batchableCount">Only <b>{{ fmtNum(mustDecide) }}</b> really need your call; the other <b>{{ fmtNum(batchableCount) }}</b> can be confirmed in one pass.</template>
                <template v-else>All <b>{{ fmtNum(pending) }}</b> need your call one by one — nothing is batchable yet.</template>
              </template>
            </p>
          </div>
          <button type="button" class="today-cta" @click="emit('continue')">
            {{ t("today.continue") }}
            <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6">
              <path d="M2.5 8h10M9 4.5 12.5 8 9 11.5" />
            </svg>
          </button>
        </div>

        <div
          class="today-meter"
          role="progressbar"
          :aria-valuenow="percent"
          aria-valuemin="0"
          aria-valuemax="100"
          :aria-valuetext="`${percent}%`"
        >
          <i :style="{ width: percent + '%' }"></i>
        </div>
        <div class="today-meter-note">
          <span>{{ t("today.confirmed") }} <b class="num">{{ fmtNum(confirmed) }}</b> / <span class="num">{{ fmtNum(total) }}</span> · {{ percent }}%</span>
          <span>{{ t("today.mustDecide") }} <b class="num">{{ mustDecide }}</b></span>
        </div>

        <dl class="today-stats">
          <div class="today-stat">
            <dt>{{ t("today.totalFields") }}</dt>
            <dd class="num">{{ fmtNum(total) }}</dd>
            <div v-if="coverageLabel" class="sub">{{ coverageLabel }}</div>
          </div>
          <div class="today-stat">
            <dt>{{ t("today.confirmed") }}</dt>
            <dd class="num">{{ fmtNum(confirmed) }}</dd>
            <div class="sub">{{ percent }}%</div>
          </div>
          <div class="today-stat">
            <dt>{{ t("today.pending") }}</dt>
            <dd class="num">{{ fmtNum(pending) }}</dd>
            <div class="sub">{{ t("today.mustDecide") }} {{ mustDecide }} · {{ t("today.batchable") }} {{ batchableCount }}</div>
          </div>
        </dl>
        <p v-if="batchableCount" class="today-note">
          <template v-if="isZh">
            另有 <b class="num">{{ batchableCount }}</b> 条高置信度判定，无需逐条确认。
          </template>
          <template v-else>
            Another <b class="num">{{ batchableCount }}</b> high-confidence verdicts need no individual confirmation.
          </template>
        </p>

        <section class="today-section">
          <div class="today-section-head">
            <h2>{{ t("today.pickTitle") }}</h2>
            <span class="meta">待处理问题 {{ filteredActionable.length }} 项</span>
          </div>
          <p v-if="!filteredActionable.length" class="today-note">这个工作区还没有缺口清单：先「打开资产」载入已生成的报告，或跑一次「扫描数据库」生成后再回来看这里。</p>
          <div class="today-list">
            <article
              v-for="item in visible"
              :key="item.issue.id"
              class="issue-card wb-pick"
              :class="{ open: expandedId === item.issue.id }"
              @click="toggleEvidence(item.issue.id)"
            >
              <div
                class="wb-pick-main"
                role="button"
                tabindex="0"
                :aria-expanded="expandedId === item.issue.id"
                @click.stop="toggleEvidence(item.issue.id)"
                @keydown.enter.prevent="toggleEvidence(item.issue.id)"
                @keydown.space.prevent="toggleEvidence(item.issue.id)"
              >
                <div class="wb-pick-title">
                  <h4>{{ headlineOf(item.issue) }}</h4>
                  <span class="wb-sev" :class="{ mute: severityMute(item) }">{{ severityOf(item.issue) }}</span>
                </div>
                <div class="wb-pick-meta">
                  <span v-if="tableOf(item.issue)" class="tbl">{{ tableOf(item.issue) }}</span>
                  <span>{{ metaTextOf(item.issue, item.evidenceSummary) }}</span>
                </div>
                <div class="wb-pick-rec"><em>{{ t("today.recPrefix") }}</em><b>{{ suggestionOf(item.issue) }}</b></div>
              </div>
              <div class="wb-pick-actions">
                <button type="button" class="a ok" @click.stop="emit('resolve-issue', { id: item.issue.id, choice: 'first' })">
                  {{ t("gov.confirm") }}
                </button>
                <button type="button" class="a" @click.stop="emit('resolve-issue', { id: item.issue.id, choice: 'second' })">
                  {{ t("gov.swap") }}
                </button>
                <button type="button" class="a" @click.stop="emit('defer-issue', item.issue.id)">
                  {{ t("gov.skip") }}
                </button>
              </div>
              <div class="wb-pick-evidence">
                <h5>{{ t("today.basis") }}</h5>
                <ul>
                  <li v-for="(entry, index) in item.issue.evidence" :key="index">
                    <span class="k">{{ entry.source || entry.kind }}</span>
                    <span class="v">{{ entry.summary }}</span>
                  </li>
                </ul>
                <div class="wb-pick-ev">
                  <button type="button" class="a ok" @click.stop="emit('verify-issue', item)">
                    {{ item.sql ? "去查询验证" : "查看生成限制" }}
                  </button>
                </div>
              </div>
            </article>
          </div>
          <div v-if="canExpand" class="today-more">
            <button type="button" class="a" @click="toggleMore">
              {{ showAll ? "收起" : `查看更多（共 ${filteredActionable.length} 项）` }}
            </button>
          </div>
        </section>

        <div class="today-hidden">疑似同名字段 {{ hidden.ambiguousName }} · 解析未覆盖 {{ hidden.parseUncovered }} · 已处理 {{ hidden.resolved }}</div>

        <section class="today-scan">
          <div>
            <h2>{{ t("today.sinceScan") }}</h2>
            <ul v-if="changeLines.length">
              <li v-for="(line, index) in changeLines" :key="index"><span>{{ line }}</span></li>
            </ul>
            <p v-else class="today-scan-note">{{ scanStateNotice }}</p>
            <button
              v-if="!changeLines.length"
              type="button"
              class="wb-linkbtn"
              :disabled="busy"
              @click="emit('check-changes')"
            >
              {{ t("today.checkChanges") }}
            </button>
          </div>
          <dl v-if="changeLines.length && coverageLabel">
            <div><span>{{ isZh ? "覆盖" : "Coverage" }}</span><b>{{ coverageLabel }}</b></div>
          </dl>
        </section>
      </template>
    </div>
  </div>
</template>