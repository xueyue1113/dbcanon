<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import {
  activeConnection,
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
import { issueKindKey, objectKindKey } from "./i18n";
import type { CatalogColumn, CatalogTable } from "./api";
import { useQueryPreset } from "./queryBus";
import { useModal } from "./useModal";

const drawer = ref<CatalogColumn | null>(null);
const drawerEl = ref<HTMLElement | null>(null);
const highlightColumn = ref("");
const TABLE_FOCUS_KEY = "dbcanon.v3.tableFocus";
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

const issues = computed(() => detail.value?.issues ?? []);
const issueExpanded = ref(false);

const coveragePct = computed(() => {
  const list = columns.value;
  if (!list.length) return 0;
  const covered = list.filter(
    (row) => (row.source_comment ?? "").trim() !== "" || (row.confirmed_note ?? "").trim() !== "",
  ).length;
  return Math.round((covered / list.length) * 100);
});

const coverageFill = computed(() => {
  if (coveragePct.value >= 80) return "dc-bar__fill--ok";
  if (coveragePct.value >= 50) return "dc-bar__fill--warn";
  return "dc-bar__fill--danger";
});

const confirmedCount = computed(() => columns.value.filter((row) => row.status === "confirmed").length);
const inferredCount = computed(() => columns.value.filter((row) => row.status === "inferred").length);

const drawerOpen = computed({
  get: () => drawer.value !== null,
  set: (open: boolean) => {
    if (!open) drawer.value = null;
  },
});

const drawerModal = useModal({
  open: drawerOpen,
  container: drawerEl,
  onClose: () => {
    drawer.value = null;
  },
});

function openDrawer(row: CatalogColumn): void {
  drawer.value = row;
}

function closeDrawer(): void {
  drawerModal.close();
}

function takeFocusRequest(tableName: string): string {
  try {
    const raw = localStorage.getItem(TABLE_FOCUS_KEY);
    if (!raw) return "";
    localStorage.removeItem(TABLE_FOCUS_KEY);
    const parsed = JSON.parse(raw) as { table?: string; column?: string };
    if (parsed.table !== tableName || !parsed.column) return "";
    return parsed.column;
  } catch {
    return "";
  }
}

async function focusRequestedColumn(tableName: string): Promise<void> {
  const column = takeFocusRequest(tableName);
  if (!column) return;
  const index = columns.value.findIndex((item) => item.name === column);
  if (index < 0) return;
  fieldPage.value = Math.floor(index / FIELD_PAGE);
  highlightColumn.value = column;
  drawer.value = columns.value[index];
  await nextTick();
  const row = document.querySelector(".precision-table tbody tr.is-focused");
  row?.scrollIntoView({ block: "nearest" });
}

watch(
  () => state.table,
  async (value) => {
    drawer.value = null;
    fieldPage.value = 0;
    issueExpanded.value = false;
    highlightColumn.value = "";
    if (!value) return;
    await loadTable(value);
    await focusRequestedColumn(value);
  },
  { immediate: true },
);

function retryTable(): void {
  const name = state.table;
  if (name) void loadTable(name);
}

function statusLabel(row: CatalogColumn): string {
  if (row.status === "confirmed") return t("statusConfirmed");
  if (row.status === "conflict") return t("statusConflict");
  if (row.status === "inferred") return t("statusInferred");
  return t("statusPending");
}

function statusTone(row: CatalogColumn): string {
  if (row.status === "confirmed") return "dc-status--confirmed";
  if (row.status === "conflict") return "dc-status--conflict";
  if (row.status === "inferred") return "dc-status--draft";
  return "dc-status--pending";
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

function commentIsDraft(row: CatalogColumn): boolean {
  return !(row.source_comment ?? "").trim() && Boolean((row.draft_comment ?? "").trim());
}

function businessOf(row: CatalogColumn): string {
  return (row.confirmed_note ?? "").trim();
}

async function copyForAi(): Promise<void> {
  const current = table.value;
  if (!current) return;
  const lines = [
    `${current.schema}.${current.name} (${t(objectKindKey(current.kind))})`,
    current.comment || "",
    "",
    ...columns.value.map(
      (row) =>
        `- ${row.name} ${row.data_type} — ${commentOf(row) || "—"}${
          businessOf(row) ? t("copyForAiBusinessNote", businessOf(row)) : ""
        }`,
    ),
  ];
  await copyText(lines.join("\n"));
  toast(t("toastCopied"));
}

function quoteIdent(name: string, driver: string): string {
  if (driver === "mysql" || driver === "doris") return `\`${name.replace(/\`/g, "\`\`")}\``;
  if (driver === "sqlserver" || driver === "mssql") return `[${name.replace(/]/g, "]]")}]`;
  return `"${name.replace(/"/g, '""')}"`;
}

function previewSql(current: CatalogTable): string {
  const driver = (activeConnection.value?.type_key ?? "").toLowerCase();
  const target = `${quoteIdent(current.schema, driver)}.${quoteIdent(current.name, driver)}`;
  const limit = Math.max(1, prefs.defaultLimit || 100);
  if (driver === "sqlserver" || driver === "mssql") return `select top ${limit} * from ${target}`;
  if (driver === "oracle") return `select * from ${target} fetch first ${limit} rows only`;
  return `select * from ${target} limit ${limit}`;
}

function verifySql(): void {
  const current = table.value;
  if (!current) return;
  useQueryPreset(previewSql(current));
  go("query");
}

function openIssues(): void {
  go("issues", table.value?.name ?? "");
}
</script>

<template>
  <div class="canvas-container fluid-wide table-page">
    <div v-if="detailLoading" class="section-note table-loading">{{ t("loading") }}</div>
    <div v-else-if="detailError" class="well table-error-well" role="alert">
      <p class="section-note">{{ detailError }}</p>
      <button class="dc-btn" :disabled="!state.table" @click="retryTable()">{{ t("retry") }}</button>
      <button class="dc-btn dc-btn--ghost" @click="go('overview')">{{ t("tableBackToOverview") }}</button>
    </div>
    <template v-else-if="table">
      <header class="table-head">
        <div class="page-title-row table-head-top">
          <div class="page-title-main">
            <div class="title-line">
              <h1 class="page-h1 mono">{{ table.schema }}.{{ table.name }}</h1>
              <span class="dc-badge table-kind-badge">{{ t(objectKindKey(table.kind)) }}</span>
              <span class="section-note tabular">{{ table.column_count }} {{ t("tablePart") }}</span>
            </div>
            <p class="page-subtitle">{{ table.comment || t("tableMissing") }}</p>
          </div>
          <div class="title-actions">
            <button class="dc-btn" @click="copyForAi()">
              <Icon name="copy" :size="13" />
              <span>{{ t("copyForAi") }}</span>
            </button>
          </div>
        </div>

        <div v-if="columns.length" class="table-health">
          <div class="table-health__cell">
            <span class="table-health__label">{{ t("tableHealthFields") }}</span>
            <span class="table-health__value tabular">{{ columns.length }}</span>
          </div>
          <div class="table-health__cell table-health__cell--bar">
            <span class="table-health__label">{{ t("tableHealthCoverage") }}</span>
            <span class="dc-bar table-health__bar">
              <span class="dc-bar__fill" :class="coverageFill" :style="{ width: `${coveragePct}%` }"></span>
            </span>
            <span class="table-health__value tabular">{{ coveragePct }}%</span>
          </div>
          <div class="table-health__cell">
            <span class="table-health__label">{{ t("tableHealthConfirmed") }}</span>
            <span class="table-health__value tabular">{{ confirmedCount }}</span>
          </div>
          <div class="table-health__cell">
            <span class="table-health__label">{{ t("tableHealthInferred") }}</span>
            <span class="table-health__value tabular">{{ inferredCount }}</span>
          </div>
          <div class="table-health__cell" :class="{ 'is-alert': issues.length > 0 }">
            <span class="table-health__label">{{ t("tableHealthIssues") }}</span>
            <span class="table-health__value tabular">{{ issues.length }}</span>
          </div>
        </div>
      </header>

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
            <button class="dc-btn dc-btn--sm" @click="issueExpanded = !issueExpanded">
              {{ issueExpanded ? t("issueCollapse") : t("issueExpand") }}
            </button>
            <button class="dc-btn dc-btn--sm" @click="openIssues()">{{ t("tableIssueOpen") }}</button>
            <button class="dc-btn dc-btn--sm" @click="verifySql()">
              <Icon name="terminal" :size="13" />
              <span>{{ t("verifySql") }}</span>
            </button>
          </div>
        </div>
      </div>

      <div class="well downstream-well">
        <div class="downstream-row">
          <strong>{{ t("downstreamTitle") }}</strong>
          <span class="downstream-boundary">{{ t("downstreamBoundary") }}</span>
        </div>
        <div class="downstream-row downstream-row-start">
          <span class="downstream-label">{{ t("downstreamViews") }}:</span>
          <span v-if="detail?.downstream_views.length" class="mono downstream-value">{{
            detail.downstream_views.join(" · ")
          }}</span>
          <span v-else class="section-note">{{ t("downstreamViewsEmpty") }}</span>
        </div>
        <div v-if="detail?.downstream_sql.length" class="downstream-sql-list">
          <div
            v-for="(item, index) in detail.downstream_sql"
            :key="`${item.path}:${item.line}:${index}`"
            class="downstream-row downstream-row-start"
          >
            <span class="downstream-sql-ref">
              <Icon name="file" :size="13" />
              <span class="mono downstream-value">{{ item.path }}:{{ item.line }}</span>
            </span>
            <span class="downstream-sql-snippet">{{ item.snippet }}</span>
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
            <tr
              v-for="row in pagedColumns"
              :key="row.name"
              class="clickable-row"
              :class="{ 'is-focused': highlightColumn === row.name, 'is-selected': drawer?.name === row.name }"
              tabindex="0"
              @click="openDrawer(row)"
              @keydown.enter.prevent="openDrawer(row)"
              @keydown.space.prevent="openDrawer(row)"
            >
              <td>
                <div class="col-name-cell">
                  <div class="col-name-line">
                    <span class="col-ident">{{ row.name }}</span>
                    <span v-for="key in keysOf(row)" :key="key" class="key-tag dc-key" :class="{ pk: key === 'PK' }">{{ key }}</span>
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
                    <span v-if="commentIsDraft(row)" class="badge comment-draft-badge">
                      {{ t("sourceDraft") }}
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
                    <span class="status-mark dc-status" :class="statusTone(row)">
                      <span class="dc-status__dot"></span>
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
      <button class="dc-btn dc-btn--sm" :disabled="fieldPage === 0" @click="fieldPage -= 1">{{ t("pagePrev") }}</button>
      <span class="mono tabular section-note">{{ t("pageOf", fieldPage + 1, fieldPages, pagedColumns.length) }}</span>
      <button class="dc-btn dc-btn--sm" :disabled="fieldPage + 1 >= fieldPages" @click="fieldPage += 1">{{ t("pageNext") }}</button>
    </div>
  </div>

  <div v-if="drawer" class="backdrop drawer-backdrop" @click.self="drawerModal.closeFromOverlay()">
    <aside
      ref="drawerEl"
      class="drawer-sheet table-drawer"
      role="dialog"
      aria-modal="true"
      aria-labelledby="table-drawer-title"
      :style="{ width: `${drawerWidth}px` }"
    >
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
      <div class="modal-head table-drawer-head">
        <div class="table-drawer-ident">
          <div id="table-drawer-title" class="modal-title mono">{{ drawer.table }}.{{ drawer.name }}</div>
          <div class="section-note">{{ drawer.data_type }} · {{ drawer.nullable ? t("nullable") : t("nonNull") }}</div>
        </div>
        <button class="dc-btn dc-btn--icon dc-btn--sm" :aria-label="t('close')" @click="closeDrawer()">
          <Icon name="close" :size="14" />
        </button>
      </div>
      <div class="modal-body table-drawer-body">
        <section class="table-drawer-section">
          <div class="section-head"><h2 class="section-title">{{ t("colComment") }}</h2></div>
          <p class="drawer-copy">
            {{ commentOf(drawer) || "—" }}
            <span v-if="commentIsDraft(drawer)" class="badge comment-draft-badge">
              {{ t("sourceDraft") }}
            </span>
          </p>
        </section>
        <section class="table-drawer-section">
          <div class="section-head"><h2 class="section-title">{{ t("colMeaning") }}</h2></div>
          <p class="drawer-copy">{{ businessOf(drawer) || "—" }}</p>
          <p class="section-note">{{ t("businessEditHint") }}</p>
        </section>
        <section class="table-drawer-section">
          <div class="section-head"><h2 class="section-title">{{ t("colStatus") }}</h2></div>
          <span class="status-mark dc-status" :class="statusTone(drawer)">
            <span class="dc-status__dot"></span>
            <span>{{ statusLabel(drawer) }}</span>
          </span>
          <p v-if="drawer.concept_name" class="section-note drawer-concept">{{ drawer.concept_name }}</p>
        </section>
      </div>
    </aside>
  </div>
</template>
