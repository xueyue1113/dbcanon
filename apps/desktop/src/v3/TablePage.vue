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
  projectRoot,
  savePrefs,
  state,
  t,
  toast,
} from "./state";
import { handleHorizontalResizeKey, startHorizontalResize } from "./resize";
import { relationMark, type CatalogColumn, type RelatedTable } from "./api";
import { useQueryPreset } from "./queryBus";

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
const relationQuery = ref("");
const relationFilter = ref<"all" | "declared" | "inferred">("all");
const showIgnored = ref(false);
const relationBusy = ref(false);
const relationError = ref("");

const filteredRelated = computed(() => {
  const query = relationQuery.value.trim().toLowerCase();
  return related.value.filter((item) => {
    if (relationFilter.value === "declared" && item.source !== "declared") return false;
    if (relationFilter.value === "inferred" && item.source !== "inferred") return false;
    if (!query) return true;
    return (
      item.name.toLowerCase().includes(query) ||
      item.kind.toLowerCase().includes(query) ||
      item.shared.some((name) => name.toLowerCase().includes(query))
    );
  });
});

const issues = computed(() => detail.value?.issues ?? []);
const issueExpanded = ref(false);

watch(
  () => state.table,
  (value) => {
    fieldPage.value = 0;
    issueExpanded.value = false;
    relationQuery.value = "";
    relationFilter.value = "all";
    if (value) void loadTable(value, showIgnored.value);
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

function relationSourceLabel(item: RelatedTable): string {
  if (item.decision === "confirmed") return t("relationConfirmed");
  if (item.decision === "ignored") return t("relationIgnored");
  return item.source === "declared" ? t("relationSourceDeclared") : t("relationSourceInferred");
}

function relationDirectionLabel(item: RelatedTable): string {
  if (item.direction === "outbound") return t("relationDirectionOut");
  if (item.direction === "inbound") return t("relationDirectionIn");
  return t("relationDirectionShared");
}

async function markRelation(item: RelatedTable, status: string): Promise<void> {
  const root = projectRoot.value;
  const current = table.value;
  if (!root || !current || relationBusy.value) return;
  relationBusy.value = true;
  relationError.value = "";
  try {
    const view = await relationMark({
      project_root: root,
      table: current.name,
      other: item.name,
      status,
      include_ignored: showIgnored.value,
    });
    detail.value = view;
    toast(t("relationDecisionDone"));
  } catch (reason) {
    relationError.value = String(reason);
  } finally {
    relationBusy.value = false;
  }
}

function toggleIgnoredRelations(): void {
  showIgnored.value = !showIgnored.value;
  if (table.value) void loadTable(table.value.name, showIgnored.value);
}

async function copyRelationSql(item: RelatedTable): Promise<void> {
  const current = table.value;
  if (!current) return;
  const own = item.columns.find((column) => column.role === "own")?.name ?? item.shared[0];
  const other = item.columns.find((column) => column.role === "other")?.name ?? own;
  if (!own) return;
  const sql = `select *\nfrom ${current.name} t\njoin ${item.name} r on t.${own} = r.${other}\nlimit 100;`;
  await copyText(sql);
  toast(t("toastCopied"));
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
              <p class="issue-desc" :class="{ clamped: !issueExpanded }">{{ issues[0].summary }}</p>
              <span v-if="issues.length > 1 && !issueExpanded" class="section-note">
                {{ t("tableIssueMore", issues.length - 1) }}
              </span>
              <div v-if="issueExpanded && issues.length > 1" class="issue-expanded-list">
                <div v-for="(issue, index) in issues.slice(1)" :key="`${issue.id}:${index}`" class="issue-extra">
                  <span class="badge">{{ t(issueKindKey(issue.kind)) }}</span>
                  <span>{{ issue.summary }}</span>
                </div>
              </div>
            </div>
          </div>
          <div class="issue-actions">
            <button class="btn btn-sm" @click="issueExpanded = !issueExpanded">
              {{ issueExpanded ? t("issueCollapse") : t("issueExpand") }}
            </button>
            <button class="btn btn-sm" @click="go('issues')">{{ t("tableIssueOpen") }}</button>
            <button class="btn btn-sm" @click="verifySql()">
              <Icon name="terminal" :size="13" />
              <span>{{ t("verifySql") }}</span>
            </button>
          </div>
        </div>
      </div>

      <section class="relation-panel">
        <div class="relation-panel-head">
          <div>
            <h2 class="section-title">{{ t("relationTitle") }}</h2>
            <p class="section-note">{{ t("relationHint") }}</p>
          </div>
          <div class="relation-toolbar">
            <input
              v-model="relationQuery"
              class="input relation-search"
              type="text"
              :placeholder="t('relationSearch')"
              :aria-label="t('relationSearch')"
            />
            <div class="seg-tabs" role="group" :aria-label="t('relationTitle')">
              <button class="seg-tab" :class="{ active: relationFilter === 'all' }" @click="relationFilter = 'all'">{{ t("relationFilterAll") }}</button>
              <button class="seg-tab" :class="{ active: relationFilter === 'declared' }" @click="relationFilter = 'declared'">{{ t("relationFilterDeclared") }}</button>
              <button class="seg-tab" :class="{ active: relationFilter === 'inferred' }" @click="relationFilter = 'inferred'">{{ t("relationFilterInferred") }}</button>
            </div>
            <button class="btn btn-sm btn-quiet" :disabled="relationBusy" @click="toggleIgnoredRelations">
              {{ showIgnored ? t("relationShowIgnored") : t("relationIgnored") }}
            </button>
          </div>
        </div>
        <p v-if="detail && detail.relation_ignored" class="section-note relation-ignored-note">
          {{ t("relationIgnoredCount", detail.relation_ignored) }}
        </p>
        <p v-if="relationError" class="section-note relation-error">{{ relationError }}</p>
        <p v-if="!filteredRelated.length" class="section-note relation-empty">
          {{ t("relationEmptyFiltered") }}
        </p>
        <div v-else class="relation-list">
          <article v-for="item in filteredRelated" :key="item.name" class="relation-row" :class="{ 'is-ignored': item.decision === 'ignored' }">
            <div class="relation-main">
              <div class="relation-name-line">
                <strong class="mono relation-name">{{ item.name }}</strong>
                <span class="kind-text">{{ item.kind }}</span>
                <span class="badge" :class="item.source === 'declared' ? 'relation-declared' : 'relation-inferred'">
                  {{ relationSourceLabel(item) }}
                </span>
                <span class="section-note">{{ relationDirectionLabel(item) }}</span>
              </div>
              <div class="relation-columns">
                <span v-for="(column, index) in item.columns.slice(0, 5)" :key="`${column.name}:${column.role}:${index}`" class="relation-column">
                  <span class="mono">{{ column.name }}</span>
                  <span v-if="column.meaning" class="section-note">· {{ column.meaning }}</span>
                </span>
                <span v-if="item.columns.length > 5" class="section-note">+{{ item.columns.length - 5 }}</span>
              </div>
              <div class="relation-meta">
                <span class="section-note">{{ t("relationStrength", item.strength) }}</span>
              </div>
            </div>
            <div class="relation-actions">
              <button class="btn btn-sm" :disabled="relationBusy" @click="openTable(item.name)">{{ t("relationOpenTable") }}</button>
              <button class="btn btn-sm btn-quiet" :disabled="relationBusy" @click="copyRelationSql(item)">{{ t("relationCopySql") }}</button>
              <button
                v-if="item.decision !== 'confirmed'"
                class="btn btn-sm btn-quiet"
                :disabled="relationBusy"
                @click="markRelation(item, 'confirmed')"
              >
                {{ t("relationMarkConfirmed") }}
              </button>
              <button
                v-if="item.decision !== 'ignored'"
                class="btn btn-sm btn-quiet"
                :disabled="relationBusy"
                @click="markRelation(item, 'ignored')"
              >
                {{ t("relationMarkIgnored") }}
              </button>
              <button
                v-else
                class="btn btn-sm btn-quiet"
                :disabled="relationBusy"
                @click="markRelation(item, 'clear')"
              >
                {{ t("relationRestore") }}
              </button>
            </div>
          </article>
        </div>
      </section>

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
