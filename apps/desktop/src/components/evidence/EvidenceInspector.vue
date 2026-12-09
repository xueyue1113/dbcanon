<script setup lang="ts">
import { computed } from "vue";
import StatusBadge from "../ui/StatusBadge.vue";
import type { InspectorModel } from "../../lib/evidence";

const props = defineProps<{
  model: InspectorModel;
  concepts: { id: string; name: string }[];
  draft: string;
  confirmTarget: { table: string; column: string; conceptId: string | null } | null;
  busy: boolean;
  showConfidence: boolean;
}>();

const emit = defineEmits<{
  "update:draft": [value: string];
  confirm: [];
  cancel: [];
  "request-confirm": [target: { table: string; column: string; conceptId: string | null }];
}>();

const options = computed(() => {
  const list = props.concepts.map((item) => ({ value: item.id, label: `${item.name} (${item.id})` }));
  if (props.draft && !list.some((item) => item.value === props.draft)) {
    list.unshift({ value: props.draft, label: props.draft });
  }
  return list;
});

const blank = computed(
  () =>
    props.model.detail.length === 0 &&
    props.model.evidence.length === 0 &&
    props.model.mappings.length === 0 &&
    !props.model.expression &&
    props.model.sources.length === 0,
);

const heading = computed(() => {
  const raw = props.model.subtitle ?? "";
  const index = raw.indexOf("·");
  if (index === -1) return { kicker: raw.trim(), id: "" };
  return { kicker: raw.slice(0, index).trim(), id: raw.slice(index + 1).trim() };
});

function detailValue(label: string): string | null {
  const item = props.model.detail.find((entry) => entry.label === label);
  return item ? item.value : null;
}

const definition = computed(() => {
  const value = detailValue("定义");
  return value && value !== "-" ? value : "";
});

const statusBadges = computed(() =>
  props.model.detail
    .filter((item) => item.label === "状态" || item.label === "严重度")
    .map((item) => item.value)
    .filter((value) => value && value !== "-"),
);

const confidence = computed(() => {
  if (!props.showConfidence) return "";
  const value = detailValue("置信度");
  return value && value !== "-" ? value : "";
});

const promotedLabels = ["定义", "状态", "严重度", "置信度"];
const rawDetail = computed(() => props.model.detail.filter((item) => !promotedLabels.includes(item.label)));

type Group =
  | { key: string; title: string; kind: "code"; order: number; text: string }
  | { key: string; title: string; kind: "chips"; order: number; items: string[] }
  | { key: string; title: string; kind: "mapping"; order: number; items: InspectorModel["mappings"] }
  | { key: string; title: string; kind: "evidence"; order: number; items: InspectorModel["evidence"] };

function evidenceBucket(kind: string): { key: string; title: string; order: number } {
  const text = kind.toLowerCase();
  if (text.includes("sql")) return { key: "sql", title: "来源 SQL", order: 20 };
  if (text.includes("comment") || kind.includes("注释")) return { key: "comment", title: "注释来源", order: 30 };
  if (text.includes("profile") || text.includes("sample") || text.includes("data") || text.includes("stat")) {
    return { key: "data", title: "数据画像", order: 50 };
  }
  if (text.includes("scan") || text.includes("issue") || text.includes("rule") || text.includes("check") || text.includes("problem")) {
    return { key: "issue", title: "问题证据", order: 60 };
  }
  return { key: "other", title: "其他依据", order: 70 };
}

const groups = computed<Group[]>(() => {
  const list: Group[] = [];
  if (props.model.expression) {
    list.push({ key: "expression", title: "表达式", kind: "code", order: 10, text: props.model.expression });
  }
  const buckets = new Map<string, { title: string; order: number; items: InspectorModel["evidence"] }>();
  for (const entry of props.model.evidence) {
    const meta = evidenceBucket(entry.kind);
    const bucket = buckets.get(meta.key) ?? { title: meta.title, order: meta.order, items: [] };
    bucket.items.push(entry);
    buckets.set(meta.key, bucket);
  }
  buckets.forEach((bucket, key) => {
    list.push({ key, title: bucket.title, kind: "evidence", order: bucket.order, items: bucket.items });
  });
  if (props.model.mappings.length) {
    list.push({ key: "mapping", title: "概念映射", kind: "mapping", order: 40, items: props.model.mappings });
  }
  if (props.model.sources.length) {
    list.push({ key: "sources", title: "引用来源", kind: "chips", order: 80, items: props.model.sources });
  }
  return list.sort((left, right) => left.order - right.order);
});
</script>

<template>
  <aside class="inspector-pane evidence-inspector">
    <div v-if="blank" class="ev-empty">
      <svg class="ev-empty-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <circle cx="11" cy="11" r="7" />
        <line x1="16.5" y1="16.5" x2="21" y2="21" />
      </svg>
      <h2>未选择对象</h2>
      <p>从左侧列表选择一行，查看字段依据、SQL 来源、概念映射与数据画像。</p>
    </div>

    <template v-else>
      <header class="ev-head">
        <div class="ev-eyebrow">
          <span class="ev-kicker">{{ heading.kicker || "依据与详情" }}</span>
          <span v-if="heading.id" class="ev-id mono">{{ heading.id }}</span>
        </div>
        <h2 class="ev-title">{{ model.title }}</h2>
        <div v-if="statusBadges.length || confidence" class="ev-badges">
          <StatusBadge v-for="value in statusBadges" :key="value" :value="value" />
          <span v-if="confidence" class="ev-conf">置信度 {{ confidence }}</span>
        </div>
        <p v-if="definition" class="ev-lead">{{ definition }}</p>
      </header>

      <div class="ev-body">
        <section v-if="confirmTarget" class="ev-confirm" role="group" aria-label="人工确认">
          <div class="ev-confirm-head">
            <h3>人工确认</h3>
            <span class="ev-confirm-target mono">{{ confirmTarget.table }}.{{ confirmTarget.column }} → {{ confirmTarget.conceptId ?? "未映射" }}</span>
          </div>
          <p class="ev-confirm-hint muted">给这个字段选一个正确的业务名词（系统当前猜的是右边那个）。</p>
          <div class="field">
            <label for="confirm-concept">这个字段属于哪个业务名词</label>
            <select
              id="confirm-concept"
              class="input"
              :value="draft"
              @change="emit('update:draft', ($event.target as HTMLSelectElement).value)"
            >
              <option v-for="option in options" :key="option.value" :value="option.value">{{ option.label }}</option>
            </select>
          </div>
          <div class="ev-confirm-actions">
            <button type="button" class="btn primary" :disabled="busy || !draft.trim()" @click="emit('confirm')">写入确认</button>
            <button type="button" class="btn" :disabled="busy" @click="emit('cancel')">取消</button>
          </div>
        </section>

        <p v-if="!groups.length && !rawDetail.length" class="ev-note">该对象暂无采集到的依据。</p>

        <section v-for="group in groups" :key="group.key" class="ev-group">
          <div class="ev-group-head">
            <h3>{{ group.title }}</h3>
            <span v-if="group.kind === 'evidence' && group.items.length > 1" class="ev-group-count">{{ group.items.length }}</span>
          </div>

          <div v-if="group.kind === 'code'" class="ev-code">{{ group.text }}</div>

          <ul v-else-if="group.kind === 'chips'" class="ev-chips">
            <li v-for="item in group.items" :key="item" class="ev-chip mono">{{ item }}</li>
          </ul>

          <div v-else-if="group.kind === 'mapping'" class="ev-maps">
            <div v-for="item in group.items" :key="`${item.table}.${item.column}`" class="ev-map">
              <div class="ev-map-top">
                <span class="ev-map-name mono">{{ item.table }}.{{ item.column }}</span>
                <StatusBadge :value="item.status" />
              </div>
              <div class="ev-map-bottom">
                <span class="ev-map-concept mono" :title="item.conceptId ?? '未映射'">{{ item.conceptId ?? "未映射" }}</span>
                <button
                  type="button"
                  class="btn link ev-map-cta"
                  :disabled="busy"
                  @click="emit('request-confirm', { table: item.table, column: item.column, conceptId: item.conceptId })"
                >
                  选择概念并确认
                </button>
              </div>
            </div>
          </div>

          <div v-else class="ev-evidences">
            <article v-for="(entry, index) in group.items" :key="`${entry.kind}-${index}`" class="ev-evidence">
              <div class="ev-evidence-top">
                <span class="ev-source mono" :title="entry.source ?? 'core'">{{ entry.source ?? "core" }}</span>
                <span class="ev-evidence-flags">
                  <StatusBadge :value="entry.data_verified ? 'verified' : 'pending'" />
                  <span v-if="showConfidence && entry.score !== null" class="ev-score mono">置信 {{ entry.score.toFixed(2) }}</span>
                </span>
              </div>
              <p class="ev-evidence-summary">{{ entry.summary }}</p>
            </article>
          </div>
        </section>

        <details v-if="rawDetail.length" class="ev-raw">
          <summary class="ev-raw-summary">原始详情</summary>
          <dl class="ev-raw-list">
            <template v-for="item in rawDetail" :key="item.label">
              <dt>{{ item.label }}</dt>
              <dd :title="item.value">{{ item.value }}</dd>
            </template>
          </dl>
        </details>
      </div>
    </template>
  </aside>
</template>
