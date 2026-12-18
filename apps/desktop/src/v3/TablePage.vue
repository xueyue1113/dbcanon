<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import {
  detail,
  detailError,
  detailLoading,
  go,
  loadTable,
  openTable,
  prefs,
  savePrefs,
  state,
  t,
  toast,
} from "./state";
import { handleHorizontalResizeKey, startHorizontalResize } from "./resize";
import type { CatalogColumn } from "./api";
import { useQueryPreset } from "./queryBus";

const hop = ref<1 | 2>(1);
const drawer = ref<CatalogColumn | null>(null);
const DRAWER_MIN = 360;
const DRAWER_MAX_LIMIT = 900;
const DRAWER_DEFAULT = 540;
const drawerWidth = ref(prefs.drawerWidth);

watch(
  () => prefs.drawerWidth,
  (value) => {
    drawerWidth.value = value;
  },
);

function drawerMax(): number {
  return Math.max(DRAWER_MIN, Math.min(DRAWER_MAX_LIMIT, Math.round(window.innerWidth - 80)));
}

function beginDrawerResize(event: PointerEvent): void {
  startHorizontalResize(event, {
    start: drawerWidth.value,
    min: DRAWER_MIN,
    max: drawerMax(),
    invert: true,
    onMove: (value) => {
      drawerWidth.value = value;
    },
    onEnd: (value) => {
      drawerWidth.value = value;
      savePrefs({ drawerWidth: value });
    },
  });
}

function keyDrawerResize(event: KeyboardEvent): void {
  handleHorizontalResizeKey(event, {
    value: drawerWidth.value,
    min: DRAWER_MIN,
    max: drawerMax(),
    invert: true,
    reset: DRAWER_DEFAULT,
    onMove: (value) => {
      drawerWidth.value = value;
    },
    onCommit: (value) => {
      drawerWidth.value = value;
      savePrefs({ drawerWidth: value });
    },
  });
}

function resetDrawerResize(): void {
  drawerWidth.value = DRAWER_DEFAULT;
  savePrefs({ drawerWidth: DRAWER_DEFAULT });
}

const table = computed(() => detail.value?.table ?? null);

const columns = computed(() => detail.value?.columns ?? []);
const FIELD_PAGE = 40;
const fieldPage = ref(0);
const fieldPages = computed(() => Math.max(1, Math.ceil(columns.value.length / FIELD_PAGE)));
const pagedColumns = computed(() => {
  const start = fieldPage.value * FIELD_PAGE;
  return columns.value.slice(start, start + FIELD_PAGE);
});

const related = computed(() => detail.value?.related ?? []);

const graphNodes = computed(() => related.value.slice(0, hop.value === 1 ? 3 : 6));

const graphHeight = computed(() => Math.max(212, graphNodes.value.length * 46 + 40));

const issues = computed(() => detail.value?.issues ?? []);

watch(
  () => state.table,
  (value) => {
    fieldPage.value = 0;
    if (value) void loadTable(value);
  },
  { immediate: true },
);

function statusLabel(row: CatalogColumn): string {
  if (row.status === "confirmed") return t("statusConfirmed");
  if (row.status === "conflict") return t("statusConflict");
  if (row.status === "inferred") return t("statusInferred");
  return t("statusPending");
}

function statusClass(row: CatalogColumn): string {
  if (row.status === "confirmed") return "confirmed";
  if (row.status === "conflict") return "issue";
  return "pending";
}

function keysOf(row: CatalogColumn): string[] {
  const keys: string[] = [];
  if (row.primary_key) keys.push("PK");
  if (row.unique && !row.primary_key) keys.push("UK");
  return keys;
}

function commentOf(row: CatalogColumn): string {
  return (row.source_comment ?? "").trim() || (row.draft_comment ?? "").trim();
}

function businessOf(row: CatalogColumn): string {
  return (row.confirmed_note ?? "").trim();
}

async function copyForAi(): Promise<void> {
  const current = table.value;
  if (!current) return;
  const lines = [
    `${current.schema}.${current.name} (${current.kind})`,
    current.comment ?? "",
    "",
    ...columns.value.map(
      (row) =>
        `- ${row.name} ${row.data_type} — ${commentOf(row) || "—"}${
          businessOf(row) ? `；业务说明：${businessOf(row)}` : ""
        }`,
    ),
  ];
  await copyText(lines.join("\n"));
  toast(t("toastCopied"));
}

const ISSUE_KIND_KEYS: Record<string, string> = {
  same_name_different_meaning: "issueKindSameNameDifferentMeaning",
  same_comment_different_data: "issueKindSameCommentDifferentData",
  semantic_mismatch: "issueKindSemanticMismatch",
  metric_conflict: "issueKindMetricConflict",
  missing_mapping: "issueKindMissingMapping",
  sql_parse_failure: "issueKindSqlParseFailure",
};

function issueKindKey(kind: string): string {
  return ISSUE_KIND_KEYS[kind] ?? "issueKindOther";
}

function verifySql(): void {
  if (!table.value) return;
  const sql = `select * from ${table.value.name} limit 100`;
  useQueryPreset(sql);
  go("query");
}
</script>

<template>
  <div class="canvas-container fluid-wide">
    <div v-if="detailLoading" class="section-note" style="margin-top: 24px">{{ t("loading") }}</div>
    <div v-else-if="detailError" class="well" style="padding: 18px">
      <p class="section-note">{{ detailError }}</p>
      <button class="btn" @click="state.surface = 'overview'">{{ t("retry") }}</button>
    </div>
    <template v-else-if="table">
      <div class="page-title-row">
        <div class="page-title-main">
          <div class="title-line">
            <h1 class="page-h1 mono">{{ table.schema }}.{{ table.name }}</h1>
            <span class="kind-text">{{ table.kind }}</span>
            <span class="section-note tabular">{{ table.column_count }} {{ t("tablePart") }}</span>
          </div>
          <p class="page-subtitle">{{ table.comment ?? t("tableMissing") }}</p>
        </div>
        <div class="title-actions">
          <button class="btn" @click="copyForAi()">
            <Icon name="copy" :size="13" />
            <span>{{ t("copyForAi") }}</span>
          </button>
        </div>
      </div>

      <div v-if="issues.length" class="issue-callout">
        <div class="issue-callout-top">
          <div class="issue-callout-body">
            <span class="issue-icon-wrap"><Icon name="issue" :size="16" /></span>
            <div class="issue-callout-copy">
              <div class="issue-title">{{ t(issueKindKey(issues[0].kind)) }}</div>
              <p class="issue-desc">{{ issues[0].summary }}</p>
              <span v-if="issues.length > 1" class="section-note">
                {{ t("tableIssueMore", issues.length - 1) }}
              </span>
            </div>
          </div>
          <div class="issue-actions">
            <button class="btn btn-sm" @click="go('issues')">{{ t("tableIssueOpen") }}</button>
            <button class="btn btn-sm" @click="verifySql()">
              <Icon name="terminal" :size="13" />
              <span>{{ t("verifySql") }}</span>
            </button>
          </div>
        </div>
      </div>

      <div class="well graph-well">
        <div class="graph-toolbar">
          <div class="graph-legend">
            <strong style="font-size: 12.5px">{{ t("relationTitle") }}</strong>
            <span class="legend-item"><span class="legend-line dashed"></span><span>{{ t("relationInferred") }}</span></span>
            <span style="color: var(--ink-3)">{{ t("relationNote") }}</span>
          </div>
          <div class="seg-tabs" style="padding: 2px">
            <button class="seg-tab" :class="{ active: hop === 1 }" style="padding: 3px 9px; font-size: 11.5px" @click="hop = 1">{{ t("relationHop1") }}</button>
            <button class="seg-tab" :class="{ active: hop === 2 }" style="padding: 3px 9px; font-size: 11.5px" @click="hop = 2">{{ t("relationHop2") }}</button>
          </div>
        </div>
        <div class="graph-svg-wrap">
          <svg class="graph-svg" viewBox="0 0 760 212" role="img">
            <g v-for="(node, index) in graphNodes" :key="node.name">
              <path
                :d="`M 200 106 C 300 106, 330 ${38 + index * ((graphHeight - 60) / Math.max(1, graphNodes.length))}, 370 ${38 + index * ((graphHeight - 60) / Math.max(1, graphNodes.length))}`"
                fill="none"
                stroke="var(--ink-3)"
                stroke-width="1.4"
                stroke-dasharray="4 4"
              />
              <text
                :x="285"
                :y="34 + index * ((graphHeight - 60) / Math.max(1, graphNodes.length))"
                text-anchor="middle"
                font-size="10"
                fill="var(--ink-3)"
                font-family="var(--font-mono)"
              >
                {{ node.shared.slice(0, 2).join(", ") }}
              </text>
              <g
                class="graph-node"
                role="button"
                tabindex="0"
                :aria-label="node.name"
                @click="openTable(node.name)"
                @keydown.enter="openTable(node.name)"
                @keydown.space.prevent="openTable(node.name)"
              >
                <rect x="300" :y="16 + index * ((graphHeight - 60) / Math.max(1, graphNodes.length))" width="190" height="34" rx="7" fill="var(--bg-sheet)" stroke="var(--line-ctrl)" stroke-width="1.2" />
                <text x="312" :y="38 + index * ((graphHeight - 60) / Math.max(1, graphNodes.length))" font-size="11.5" font-weight="600" fill="var(--ink-1)" font-family="var(--font-mono)">
                  {{ node.name }}
                </text>
                <text x="478" :y="38 + index * ((graphHeight - 60) / Math.max(1, graphNodes.length))" text-anchor="end" font-size="9.5" fill="var(--ink-3)" font-family="var(--font-mono)">
                  {{ node.kind }}
                </text>
              </g>
            </g>
            <rect x="40" y="84" width="162" height="44" rx="8" fill="var(--teal-wash)" stroke="var(--teal)" stroke-width="1.5" />
            <text x="54" y="104" font-size="12.5" font-weight="700" fill="var(--teal)" font-family="var(--font-mono)">{{ table.name }}</text>
            <text x="54" y="119" font-size="10" fill="var(--ink-2)" font-family="var(--font-mono)">{{ table.kind }} · {{ table.column_count }}</text>
            <text v-if="!graphNodes.length" x="380" y="112" text-anchor="middle" font-size="12" fill="var(--ink-3)">{{ t("relationEmpty") }}</text>
          </svg>
        </div>
      </div>

      <div class="well downstream-well">
        <div class="downstream-row">
          <strong>{{ t("downstreamTitle") }}</strong>
          <span style="font-size: 11.5px; color: var(--ink-3)">{{ t("downstreamBoundary") }}</span>
        </div>
        <div class="downstream-row" style="justify-content: flex-start">
          <span style="color: var(--ink-3); font-size: 12px">{{ t("downstreamViews") }}:</span>
          <span v-if="detail?.downstream_views.length" class="mono" style="font-size: 12px">{{ detail.downstream_views.join(" · ") }}</span>
          <span v-else class="section-note">{{ t("downstreamViewsEmpty") }}</span>
        </div>
        <div v-if="detail?.downstream_sql.length" style="display: flex; flex-direction: column; gap: 4px">
          <div v-for="ref in detail.downstream_sql" :key="`${ref.path}:${ref.line}`" class="downstream-row" style="justify-content: flex-start">
            <span style="display: inline-flex; align-items: center; gap: 6px">
              <Icon name="file" :size="13" />
              <span class="mono" style="font-size: 12px">{{ ref.path }}:{{ ref.line }}</span>
            </span>
            <span style="font-size: 12px; color: var(--ink-2)">{{ ref.snippet }}</span>
          </div>
        </div>
        <div v-else class="section-note">{{ t("downstreamEmpty") }}</div>
      </div>

      <div class="table-wrap">
        <table class="precision-table">
          <thead>
            <tr>
              <th>{{ t("colName") }}</th>
              <th>{{ t("colType") }}</th>
              <th>{{ t("colComment") }}</th>
              <th>{{ t("colMeaning") }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in pagedColumns" :key="row.name" class="clickable-row" @click="drawer = row">
              <td>
                <div class="col-name-cell">
                  <div class="col-name-line">
                    <span class="col-ident">{{ row.name }}</span>
                    <span v-for="key in keysOf(row)" :key="key" class="key-tag" :class="{ pk: key === 'PK' }">{{ key }}</span>
                  </div>
                </div>
              </td>
              <td class="col-type-cell">
                <span class="mono">{{ row.data_type }}</span>
                <span class="null-constraint">{{ row.nullable ? t("nullable") : t("nonNull") }}</span>
              </td>
              <td>
                <div class="meaning-cell">
                  <div class="meaning-top">
                    <span class="meaning-text" :class="{ missing: !commentOf(row) }">
                      {{ commentOf(row) || t("statusMissing") }}
                    </span>
                  </div>
                </div>
              </td>
              <td>
                <div class="meaning-cell">
                  <div class="meaning-top">
                    <span class="meaning-text" :class="{ missing: !businessOf(row) }">
                      {{ businessOf(row) || "—" }}
                    </span>
                  </div>
                  <div class="provenance-row">
                    <span class="status-mark" :class="statusClass(row)">
                      <Icon v-if="row.status === 'confirmed'" name="check" :size="11" />
                      <span>{{ statusLabel(row) }}</span>
                    </span>
                  </div>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
    <div v-if="fieldPages > 1" class="pager-row">
      <button class="btn btn-sm" :disabled="fieldPage === 0" @click="fieldPage -= 1">{{ t("pagePrev") }}</button>
      <span class="mono tabular section-note">{{ t("pageOf", fieldPage + 1, fieldPages, pagedColumns.length) }}</span>
      <button class="btn btn-sm" :disabled="fieldPage + 1 >= fieldPages" @click="fieldPage += 1">{{ t("pageNext") }}</button>
    </div>
  </div>

  <div v-if="drawer" class="backdrop drawer-backdrop" @click.self="drawer = null">
    <aside class="drawer-sheet table-drawer" :style="{ width: `${drawerWidth}px` }">
      <div
        class="drawer-resizer"
        role="separator"
        tabindex="0"
        aria-orientation="vertical"
        :aria-label="t('layoutResizeDrawer')"
        :aria-valuenow="drawerWidth"
        :aria-valuemin="DRAWER_MIN"
        :aria-valuemax="drawerMax()"
        :title="t('layoutResizeHint')"
        @pointerdown="beginDrawerResize"
        @keydown="keyDrawerResize"
        @dblclick="resetDrawerResize"
      ></div>
      <div class="modal-head">
        <div>
          <div class="modal-title mono">{{ drawer.table }}.{{ drawer.name }}</div>
          <div class="section-note">{{ drawer.data_type }} · {{ drawer.nullable ? t("nullable") : t("nonNull") }}</div>
        </div>
        <button class="btn btn-sm" @click="drawer = null"><Icon name="close" :size="14" /></button>
      </div>
      <div class="modal-body">
        <div class="section-head"><h2 class="section-title">{{ t("colComment") }}</h2></div>
        <p style="font-size: 13px">{{ commentOf(drawer) || "—" }}</p>
        <div class="section-head"><h2 class="section-title">{{ t("colMeaning") }}</h2></div>
        <p style="font-size: 13px">{{ businessOf(drawer) || "—" }}</p>
        <p class="section-note">{{ t("businessEditHint") }}</p>
        <div class="section-head"><h2 class="section-title">{{ t("colStatus") }}</h2></div>
        <span class="status-mark" :class="statusClass(drawer)">{{ statusLabel(drawer) }}</span>
        <p v-if="drawer.concept_name" class="section-note" style="margin-top: 8px">{{ drawer.concept_name }}</p>
      </div>
    </aside>
  </div>
</template>
