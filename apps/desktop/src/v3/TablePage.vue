<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import {
  detail,
  detailError,
  detailLoading,
  go,
  loadOverview,
  loadTable,
  openTable,
  projectRoot,
  state,
  t,
  toast,
} from "./state";
import {
  aiDraftAccept,
  aiDraftAcceptBatch,
  aiDraftComments,
  aiDraftReject,
  annotationSave,
} from "./api";
import type { CatalogColumn } from "./api";
import { useQueryPreset } from "./queryBus";

const editing = ref(false);
const noteTarget = ref<string | null>(null);
const noteDraft = ref("");
const hop = ref<1 | 2>(1);
const drawer = ref<CatalogColumn | null>(null);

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

function meaningOf(row: CatalogColumn): string {
  if (row.meaning) return row.meaning;
  if (row.draft_state === "translation_pending" && row.source_comment) return row.source_comment;
  return t("statusMissing");
}

function provenanceOf(row: CatalogColumn): string {
  if (row.confirmed_note) return t("sourceManual");
  if (row.draft_comment) return t("sourceDraft");
  if (row.source_comment) return t("sourceDatabase");
  return "—";
}

function startNote(row: CatalogColumn): void {
  noteTarget.value = row.name;
  noteDraft.value = row.confirmed_note ?? row.draft_comment ?? row.source_comment ?? "";
}

async function saveNote(row: CatalogColumn): Promise<void> {
  const root = projectRoot.value;
  const current = table.value;
  if (!root || !current) return;
  const note = noteDraft.value.trim();
  try {
    const saved = await annotationSave({
      project_root: root,
      table: current.name,
      column: row.name,
      note: note ? note : null,
    });
    noteTarget.value = null;
    await loadTable(current.name);
    void loadOverview();
    toast(note ? t("noteSaved", saved.counts.coverage_pct) : t("noteCleared"));
  } catch (reason) {
    toast(String(reason));
  }
}

const drafting = ref(false);

function hasDraft(row: CatalogColumn): boolean {
  return row.draft_state === "suggestion" || row.draft_state === "prefill";
}

const acceptingAll = ref(false);
const draftCount = computed(() => columns.value.filter(hasDraft).length);

async function acceptAllDrafts(): Promise<void> {
  const root = projectRoot.value;
  const current = table.value;
  if (!root || !current || acceptingAll.value) return;
  acceptingAll.value = true;
  try {
    const result = await aiDraftAcceptBatch({ project_root: root, table: current.name });
    await loadTable(current.name);
    toast(t("aiDraftAcceptedAll", result.accepted));
  } catch (reason) {
    toast(String(reason));
  } finally {
    acceptingAll.value = false;
  }
}

async function draftWithAi(): Promise<void> {
  const root = projectRoot.value;
  const current = table.value;
  if (!root || !current || drafting.value) return;
  drafting.value = true;
  try {
    const result = await aiDraftComments({ project_root: root, table: current.name, limit: 20 });
    await loadTable(current.name);
    toast(t("aiDraftDone", result.drafts.length));
  } catch (reason) {
    toast(String(reason));
  } finally {
    drafting.value = false;
  }
}

async function acceptDraft(row: CatalogColumn): Promise<void> {
  const root = projectRoot.value;
  const current = table.value;
  if (!root || !current) return;
  try {
    await aiDraftAccept({ project_root: root, table: current.name, column: row.name });
    await loadTable(current.name);
    toast(t("aiDraftAccepted"));
  } catch (reason) {
    toast(String(reason));
  }
}

async function rejectDraft(row: CatalogColumn): Promise<void> {
  const root = projectRoot.value;
  const current = table.value;
  if (!root || !current) return;
  try {
    await aiDraftReject({ project_root: root, table: current.name, column: row.name });
    await loadTable(current.name);
    toast(t("aiDraftRejected"));
  } catch (reason) {
    toast(String(reason));
  }
}

async function clearNote(row: CatalogColumn): Promise<void> {
  noteTarget.value = row.name;
  noteDraft.value = "";
  await saveNote(row);
}

async function copyForAi(): Promise<void> {
  const current = table.value;
  if (!current) return;
  const lines = [
    `${current.schema}.${current.name} (${current.kind})`,
    current.comment ?? "",
    "",
    ...columns.value.map((row) => `- ${row.name} ${row.data_type} — ${meaningOf(row)}`),
  ];
  await copyText(lines.join("\n"));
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
            <span class="badge mono">{{ table.kind.toUpperCase() }}</span>
            <span class="badge tabular">{{ table.column_count }} {{ t("tablePart") }}</span>
            <span class="badge" style="color: var(--ink-3); border-style: dashed">{{ t("tableBadgeUnset") }}</span>
          </div>
          <p class="page-subtitle">{{ table.comment ?? t("tableMissing") }}</p>
        </div>
        <div class="title-actions">
          <button class="btn btn-teal-soft" :disabled="drafting" @click="draftWithAi()">
            <Icon name="sparkles" :size="14" />
            <span>{{ drafting ? t("aiDrafting") : t("aiDraftButton") }}</span>
          </button>
          <button
            v-if="draftCount > 0"
            class="btn btn-teal"
            :disabled="acceptingAll"
            @click="acceptAllDrafts()"
          >
            <Icon name="check" :size="14" />
            <span>{{ t("aiDraftAcceptAll", draftCount) }}</span>
          </button>
          <button class="btn btn-teal-soft" @click="copyForAi()">
            <Icon name="copy" :size="14" />
            <span>{{ t("copyForAi") }}</span>
          </button>
          <button class="gov-switch" :class="{ active: editing }" :aria-pressed="editing" @click="editing = !editing">
            <span class="switch-track" :class="{ on: editing }"><span class="switch-thumb"></span></span>
            <span>{{ editing ? t("editOn") : t("editDictionary") }}</span>
          </button>
        </div>
      </div>

      <div v-if="issues.length" class="issue-callout">
        <div class="issue-callout-top">
          <div class="issue-callout-body">
            <span class="issue-icon-wrap"><Icon name="issue" :size="16" /></span>
            <div>
              <div class="issue-title">{{ issues[0].summary.slice(0, 90) }}</div>
              <p class="issue-desc">{{ issues[0].kind }} · {{ issues[0].severity }}</p>
            </div>
          </div>
          <div class="issue-actions">
            <button class="btn btn-sm" disabled :title="t('issueExplainNote')">
              <Icon name="sparkles" :size="13" />
              <span>{{ t("issueExplain") }}</span>
            </button>
            <button class="btn btn-sm" @click="startNote(columns[0])">{{ t("recordNote") }}</button>
            <button class="btn btn-sm" @click="verifySql()">
              <Icon name="terminal" :size="13" />
              <span>{{ t("verifySql") }}</span>
            </button>
          </div>
        </div>
        <p class="section-note">{{ t("issueExplainNote") }}</p>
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
                  {{ node.kind.toUpperCase() }}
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
          <span class="section-note">{{ t("downstreamViewsEmpty") }}</span>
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
                    <span class="meaning-text" :class="{ missing: row.missing }">{{ meaningOf(row) }}</span>
                  </div>
                  <div class="provenance-row">
                    <span class="status-mark" :class="statusClass(row)">
                      <Icon v-if="row.status === 'confirmed'" name="check" :size="11" />
                      <span>{{ statusLabel(row) }}</span>
                    </span>
                    <span style="font-size: 11.5px; color: var(--ink-3)">{{ provenanceOf(row) }}</span>
                  </div>
                  <div v-if="hasDraft(row)" class="gov-inline-bar" @click.stop>
                    <span class="status-mark pending">
                      <Icon name="sparkles" :size="11" />
                      <span>{{ t("aiDraftBadge") }}</span>
                    </span>
                    <span style="font-size: 12.5px">{{ row.draft_comment }}</span>
                    <button class="btn btn-sm btn-teal" @click="acceptDraft(row)">{{ t("aiDraftAccept") }}</button>
                    <button class="btn btn-sm" @click="rejectDraft(row)">{{ t("aiDraftReject") }}</button>
                  </div>
                  <div v-if="editing" class="gov-inline-bar" @click.stop>
                    <template v-if="noteTarget === row.name">
                      <input v-model="noteDraft" class="input" style="flex: 1; min-width: 190px" type="text" :placeholder="t('notePlaceholder')" />
                      <button class="btn btn-sm btn-teal" @click="saveNote(row)">{{ t("noteSave") }}</button>
                      <button v-if="row.confirmed_note" class="btn btn-sm" @click="clearNote(row)">{{ t("noteClear") }}</button>
                      <button class="btn btn-sm" @click="noteTarget = null">{{ t("cancel") }}</button>
                    </template>
                    <template v-else>
                      <button class="btn btn-sm btn-quiet" @click="startNote(row)">{{ t("recordNote") }}</button>
                    </template>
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
    <aside class="drawer-sheet">
      <div class="modal-head">
        <div>
          <div class="modal-title mono">{{ drawer.table }}.{{ drawer.name }}</div>
          <div class="section-note">{{ drawer.data_type }} · {{ drawer.nullable ? t("nullable") : t("nonNull") }}</div>
        </div>
        <button class="btn btn-sm" @click="drawer = null"><Icon name="close" :size="14" /></button>
      </div>
      <div class="modal-body">
        <div class="section-head"><h2 class="section-title">{{ t("colSourceComment") }}</h2></div>
        <p style="font-size: 13px">{{ drawer.source_comment ?? "—" }}</p>
        <div class="section-head"><h2 class="section-title">{{ t("colNote") }}</h2></div>
        <p style="font-size: 13px">{{ meaningOf(drawer) }}</p>
        <div class="section-head"><h2 class="section-title">{{ t("colStatus") }}</h2></div>
        <span class="status-mark" :class="statusClass(drawer)">{{ statusLabel(drawer) }}</span>
        <p v-if="drawer.concept_name" class="section-note" style="margin-top: 8px">{{ drawer.concept_name }}</p>
      </div>
    </aside>
  </div>
</template>
