<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { registryConfirm, registryPage, registrySummary, registryUndo, type RegistryRow, type RegistrySummary } from "../data/registry";
import { ensureRegistry, projectRoot, state, t, toast } from "./state";

type Facet = "all" | "conflict" | "prefill" | "suggest" | "none" | "confirmed";

interface Member {
  table: string;
  column: string;
  conceptId: string | null;
  comment: string;
  state: string;
  prefill: boolean;
  evidence: { kind: string; summary: string }[];
}

const tab = ref<"open" | "remediation" | "resolved">("open");
const facet = ref<Facet>("conflict");
const summary = ref<RegistrySummary | null>(null);
const rows = ref<RegistryRow[]>([]);
const facetRows = ref<RegistryRow[]>([]);
const facetLoading = ref(false);
const matched = ref(0);
const loading = ref(false);
const error = ref("");
const cursor = ref(0);
const selected = ref<RegistryRow | null>(null);
const members = ref<Member[]>([]);
const membersBusy = ref(false);
const undoTimer = ref<number | null>(null);
const undoTarget = ref<string | null>(null);

const PAGE = 60;

const facets = computed(() => summary.value?.group_facets ?? null);

const FACETS: { key: Facet; label: string }[] = [
  { key: "all", label: "facetAll" },
  { key: "conflict", label: "facetConflict" },
  { key: "prefill", label: "facetPrefill" },
  { key: "suggest", label: "facetSuggest" },
  { key: "none", label: "facetNone" },
  { key: "confirmed", label: "facetConfirmed" },
];

function facetCount(key: Facet, kind: "groups" | "fields"): number {
  const f = facets.value;
  if (!f) return 0;
  if (key === "all") return kind === "groups" ? f.all_groups : f.all_fields;
  const record = f as unknown as Record<string, number>;
  return record[`${key}_${kind}`] ?? 0;
}

async function loadSummary(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    await ensureRegistry(root);
    summary.value = await registrySummary(root);
  } catch (reason) {
    error.value = String(reason);
  }
}

async function loadRows(reset: boolean): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  if (facet.value !== "all") {
    if (reset) await loadFacet(facet.value);
    return;
  }
  loading.value = true;
  try {
    await ensureRegistry(root);
    const page = await registryPage({
      project_root: root,
      view: "groups",
      offset: reset ? 0 : cursor.value,
      limit: PAGE,
      lang: state.lang,
    });
    rows.value = reset ? page.rows : rows.value.concat(page.rows);
    matched.value = page.matched;
    cursor.value = (reset ? 0 : cursor.value) + page.rows.length;
    if (!selected.value && rows.value[0]) void select(rows.value[0]);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    loading.value = false;
  }
}

const displayRows = computed(() => (facet.value === "all" ? rows.value : facetRows.value));

async function loadFacet(target: Facet): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  if (target === "all") return;
  facetLoading.value = true;
  try {
    await ensureRegistry(root);
    const collected: RegistryRow[] = [];
    let offset = 0;
    for (let round = 0; round < 40; round += 1) {
      const page = await registryPage({
        project_root: root,
        view: "groups",
        offset,
        limit: 500,
        lang: state.lang,
      });
      collected.push(...page.rows);
      offset += page.rows.length;
      if (offset >= page.matched || page.rows.length === 0) break;
    }
    facetRows.value = collected.filter((row) => statusKey(row.status ?? "none") === target);
    matched.value = facetRows.value.length;
    cursor.value = facetRows.value.length;
    if (facetRows.value[0]) void select(facetRows.value[0]);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    facetLoading.value = false;
  }
}

async function select(row: RegistryRow): Promise<void> {
  selected.value = row;
  members.value = [];
  const root = projectRoot.value;
  if (!root) return;
  membersBusy.value = true;
  try {
    await ensureRegistry(root);
    const page = await registryPage({
      project_root: root,
      view: "mappings",
      q: row.name ?? "",
      offset: 0,
      limit: 500,
      lang: state.lang,
    });
    members.value = page.rows
      .filter((item) => (item.column ?? "") === (row.name ?? ""))
      .map((item) => ({
        table: item.table ?? "",
        column: item.column ?? "",
        conceptId: item.concept_id ?? null,
        comment: item.draft?.comment ?? "",
        state: item.draft?.state ?? "none",
        prefill: Boolean(item.draft?.prefill),
        evidence: (item.evidence ?? []).map((entry) => ({ kind: entry.kind, summary: entry.summary })),
      }));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    membersBusy.value = false;
  }
}

const meaningOptions = computed(() => {
  const options = (selected.value?.meaning_forms ?? []).map((form) => ({
    forms: form.forms,
    fields: form.fields,
    members: [] as Member[],
  }));
  if (!options.length) {
    const grouped = new Map<string, Member[]>();
    for (const member of members.value) {
      const key = member.comment || t("statusNone");
      grouped.set(key, [...(grouped.get(key) ?? []), member]);
    }
    return [...grouped.entries()].map(([key, list]) => ({ forms: [key], fields: list.length, members: list }));
  }
  return options.map((option) => ({
    ...option,
    members: members.value.filter((member) =>
      option.forms.some((form) => form === member.comment || form === member.evidence.find((e) => e.kind.includes("comment"))?.summary),
    ),
  }));
});

async function applyDecision(option: { forms: string[]; members: Member[] }, conceptId: string | null): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const targets = option.members.length ? option.members : members.value;
  const confirmations = targets
    .map((member) => ({
      table: member.table,
      column: member.column,
      concept_id: conceptId ?? member.conceptId ?? "",
      note: option.forms[0],
    }))
    .filter((item) => item.concept_id);
  if (!confirmations.length) {
    toast(t("evidenceEmpty"));
    return;
  }
  try {
    summary.value = await registryConfirm(root, confirmations);
    undoTarget.value = confirmations.map((item) => `${item.table}.${item.column}`).join(",");
    if (undoTimer.value !== null) window.clearTimeout(undoTimer.value);
    undoTimer.value = window.setTimeout(() => {
      undoTarget.value = null;
    }, 10000);
    await loadRows(true);
    toast(t("queueFresh"));
  } catch (reason) {
    error.value = String(reason);
  }
}

async function undo(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const result = await registryUndo(root);
  if (result.ok) {
    if (result.summary) summary.value = result.summary;
    undoTarget.value = null;
    await loadRows(true);
    toast(t("undo"));
  } else {
    error.value = result.reason ?? "";
  }
}

function statusKey(value: string): Facet {
  if (value === "conflict") return "conflict";
  if (value === "prefill") return "prefill";
  if (value === "suggest") return "suggest";
  if (value === "confirmed") return "confirmed";
  return "none";
}

function statusLabel(value: string): string {
  const key = statusKey(value);
  return t(key === "none" ? "statusNone" : key === "prefill" ? "statusPrefill" : key === "suggest" ? "statusSuggest" : key === "conflict" ? "statusConflict" : "statusConfirmed");
}

function onKey(event: KeyboardEvent): void {
  const list = displayRows.value;
  if (tab.value !== "open" || !list.length) return;
  const index = selected.value ? list.indexOf(selected.value) : -1;
  if (event.key === "j") {
    const next = list[Math.min(list.length - 1, index + 1)];
    if (next) void select(next);
  } else if (event.key === "k") {
    const previous = list[Math.max(0, index - 1)];
    if (previous) void select(previous);
  } else if (event.key === "Enter" && selected.value) {
    const option = meaningOptions.value[0];
    if (option) void applyDecision(option, option.members[0]?.conceptId ?? null);
  }
}

watch(facet, (value) => {
  selected.value = null;
  if (value === "all") {
    cursor.value = 0;
    void loadRows(true);
  } else {
    void loadFacet(value);
  }
});

onMounted(() => {
  window.addEventListener("keydown", onKey);
  void loadSummary();
  void loadRows(true);
});
</script>

<template>
  <div class="canvas-container fluid-wide">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("issueTitle") }}</h1>
        <p class="page-subtitle">{{ t("issueDesc") }}</p>
      </div>
      <div class="title-actions">
        <button v-if="undoTarget" class="btn btn-sm" @click="undo()">{{ t("undo") }}</button>
        <span v-if="undoTarget" class="section-note">{{ t("undoHint") }}</span>
      </div>
    </div>

    <div class="seg-tabs" role="tablist" style="max-width: 620px">
      <button class="seg-tab" :class="{ active: tab === 'open' }" @click="tab = 'open'">{{ t("issueTabOpen") }}</button>
      <button class="seg-tab" :class="{ active: tab === 'remediation' }" @click="tab = 'remediation'">{{ t("issueTabRemediation") }}</button>
      <button class="seg-tab" :class="{ active: tab === 'resolved' }" @click="tab = 'resolved'">{{ t("issueTabResolved") }}</button>
    </div>

    <template v-if="tab === 'open'">
      <div class="query-toolbar" style="margin: 14px 0 10px">
        <div class="seg-tabs" style="padding: 2px; flex-wrap: wrap">
          <button
            v-for="item in FACETS"
            :key="item.key"
            class="seg-tab"
            :class="{ active: facet === item.key }"
            style="padding: 4px 9px; font-size: 11.5px"
            @click="facet = item.key"
          >
            {{ t(item.label) }}
            <span class="mono tabular" style="color: var(--ink-3)">{{ facetCount(item.key, "groups") }}</span>
          </button>
        </div>
        <span class="mono tabular" style="font-size: 12px; color: var(--ink-3)">
          {{ t("issueQueue") }} {{ matched }} {{ t("issueGroups") }}
        </span>
      </div>

      <div class="triage-split" style="grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr)">
        <div class="triage-list">
          <button
            v-for="row in displayRows"
            :key="row.key ?? row.name"
            class="triage-item"
            :class="{ active: selected?.key === row.key }"
            @click="select(row)"
          >
            <span style="display: flex; align-items: center; gap: 8px; min-width: 0">
              <span class="status-mark" :class="statusKey(row.status ?? 'none')">{{ statusLabel(row.status ?? "none") }}</span>
              <span class="mono" style="font-weight: 600">{{ row.name }}</span>
            </span>
            <span style="display: flex; align-items: center; gap: 10px; color: var(--ink-3); font-size: 11.5px">
              <span class="mono">{{ row.table_count ?? 0 }} {{ t("ledgerTables") }}</span>
              <span class="mono">{{ row.field_count ?? 0 }} {{ t("ledgerFields") }}</span>
              <span :title="`${row.comment_forms ?? 0}`">{{ t("colGroupForms", row.meanings ?? 0) }}</span>
            </span>
          </button>
          <div v-if="loading || facetLoading" class="section-note" style="padding: 10px">{{ t("loading") }}</div>
          <button v-if="facet === 'all' && cursor < matched" class="btn btn-sm" style="margin: 8px" @click="loadRows(false)">{{ t("retry") }}</button>
          <p v-if="error" class="section-note" style="color: var(--issue)">{{ error }}</p>
        </div>

        <div class="triage-detail">
          <h2 class="section-title" style="margin-bottom: 8px">{{ t("evidenceTitle") }}</h2>
          <template v-if="selected">
            <div class="section-note" style="margin-bottom: 10px">
              <span class="mono">{{ selected.name }}</span> · {{ selected.caliber || t("statusNone") }}
            </div>
            <div v-if="membersBusy" class="section-note">{{ t("loading") }}</div>
            <div v-for="(option, index) in meaningOptions" :key="index" class="well" style="padding: 10px; margin-bottom: 8px">
              <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px">
                <div>
                  <div style="font-size: 12.5px; font-weight: 600">{{ option.forms[0] }}</div>
                  <div class="section-note">{{ t("meaningFields", option.fields) }}</div>
                </div>
                <button class="btn btn-sm btn-teal" @click="applyDecision(option, option.members[0]?.conceptId ?? null)">
                  {{ t("confirmChoice") }}
                </button>
              </div>
              <div v-if="option.forms.length > 1" class="section-note" style="margin-top: 6px">
                {{ option.forms.join(" · ") }}
              </div>
              <div v-for="member in option.members" :key="`${member.table}.${member.column}`" class="mono" style="font-size: 11.5px; color: var(--ink-3)">
                {{ member.table }}.{{ member.column }}
              </div>
            </div>
          </template>
          <p v-else class="section-note">{{ t("evidenceEmpty") }}</p>
        </div>
      </div>
    </template>

    <div v-else-if="tab === 'remediation'" class="well" style="padding: 18px; margin-top: 18px">
      <h2 class="section-title">{{ t("issueTabRemediation") }}</h2>
      <p class="section-note">{{ t("exportNotWired") }}</p>
      <p class="section-note">{{ t("remedTarget") }}: <span class="mono">{{ projectRoot || "—" }}</span></p>
    </div>

    <div v-else class="well" style="padding: 18px; margin-top: 18px">
      <h2 class="section-title">{{ t("issueTabResolved") }}</h2>
      <p class="section-note">{{ t("patrolNotWired") }}</p>
    </div>
  </div>
</template>
