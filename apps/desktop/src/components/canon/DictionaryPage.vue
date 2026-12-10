<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { registryConfirm, registryPage, registryUndo, type RegistryRow } from "../../data/registry";
import VirtualTable from "../ui/VirtualTable.vue";
import { isLatinOnly, statusMeta, NONE_CALIBER, type DictStatus } from "../../lib/dictionary";

const props = defineProps<{ workbench: any }>();

const PAGE = 50;
const GRACE = 10000;

interface GroupRowView {
  key: string;
  name: string;
  status: string;
  tableCount: number;
  fieldCount: number;
  caliber: string;
  translationPending: boolean;
  suggestion: string;
  meanings: number;
}

interface MemberRow {
  table: string;
  column: string;
  conceptId: string | null;
  meaning: string;
  draftState: string;
  evidence: { kind: string; summary: string; source: string | null; score: number | null; data_verified: boolean }[];
}

const meta = statusMeta;
const LEGEND: DictStatus[] = ["confirmed", "prefill", "suggest", "conflict", "none"];

const FACETS: { key: "all" | DictStatus; label: string }[] = [
  { key: "all", label: "全部" },
  { key: "conflict", label: "冲突" },
  { key: "prefill", label: "有依据·可预填" },
  { key: "suggest", label: "建议" },
  { key: "none", label: "无依据" },
  { key: "confirmed", label: "已确认" },
];

function facetCount(key: "all" | DictStatus, kind: "groups" | "fields"): number {
  const f = facets.value;
  if (!f) return 0;
  if (key === "all") return kind === "groups" ? f.all_groups : f.all_fields;
  const suffix = kind === "groups" ? "_groups" : "_fields";
  const record = f as unknown as Record<string, number>;
  return record[`${key}${suffix}`] ?? 0;
}

const facet = ref<"all" | DictStatus>("conflict");
const search = ref("");
const rows = ref<(GroupRowView | null)[]>([]);
const matched = ref(0);
const firstLoading = ref(false);
const firstError = ref("");
const facetLoading = ref(false);
const facetRows = ref<GroupRowView[]>([]);
const selectedKey = ref<string | null>(null);
const members = ref<MemberRow[]>([]);
const membersLoading = ref(false);
const evidenceOpen = ref(true);
const previewOpen = ref(false);
const editingKey = ref<string | null>(null);
const editDraft = ref("");
const toast = ref("");
const searchEl = ref<HTMLInputElement | null>(null);
const searchResults = ref<GroupRowView[] | null>(null);
const searching = ref(false);
let searchTimer: number | null = null;

const overrides = reactive<Record<string, { status?: DictStatus; caliber?: string }>>({});
const lastAction = ref<{ keys: string[] } | null>(null);
const undoTimer = ref<number | null>(null);
const memberCache = new Map<string, MemberRow[]>();

const summary = computed(() => props.workbench.registryView.summary.value);
const facets = computed(() => summary.value?.group_facets ?? null);
const queueRemaining = computed(() => {
  const f = facets.value;
  if (!f) return 0;
  return f.conflict_fields + f.none_fields;
});

function projectRoot(): string {
  return String(props.workbench.form.project_root ?? "").trim();
}

function toGroupRow(row: RegistryRow): GroupRowView {
  return {
    key: row.key ?? (row.name ?? "").toLowerCase(),
    name: row.name ?? "",
    status: row.status ?? "none",
    tableCount: row.table_count ?? 0,
    fieldCount: row.field_count ?? 0,
    caliber: row.caliber ?? "",
    translationPending: Boolean(row.translation_pending),
    suggestion: row.suggestion ?? "",
    meanings: row.meanings ?? 0,
  };
}

function pageOf(offset: number): number {
  return Math.floor(offset / PAGE) * PAGE;
}

const loadedPages = new Set<number>();

async function loadWindow(offset: number, limit = PAGE): Promise<void> {
  const root = projectRoot();
  if (!root) return;
  const pageStart = pageOf(offset);
  if (loadedPages.has(pageStart)) return;
  loadedPages.add(pageStart);
  try {
    const page = await registryPage({ project_root: root, view: "groups", offset: pageStart, limit: Math.max(limit, PAGE) });
    matched.value = page.matched || page.total;
    if (rows.value.length < matched.value) {
      rows.value.length = matched.value;
      for (let i = 0; i < matched.value; i += 1) {
        if (!rows.value[i]) rows.value[i] = { key: `_p${i}`, name: "", placeholder: true };
      }
    }
    page.rows.forEach((row, index) => {
      rows.value[pageStart + index] = toGroupRow(row);
    });
  } catch {
    loadedPages.delete(pageStart);
    firstError.value = "读取数据字典没有成功。请检查连接后重试，数据不会因此被改动。";
  }
}

async function loadFirst(): Promise<void> {
  firstLoading.value = true;
  firstError.value = "";
  rows.value = [];
  matched.value = 0;
  loadedPages.clear();
  try {
    await loadWindow(0, PAGE);
    if (facet.value === "all") ensureSelection();
  } finally {
    firstLoading.value = false;
  }
}

async function loadFacet(target: "all" | DictStatus): Promise<void> {
  if (target === "all") {
    facetRows.value = [];
    return;
  }
  facetLoading.value = true;
  try {
    const collected: GroupRowView[] = [];
    let offset = 0;
    for (let round = 0; round < 40; round += 1) {
      const page = await registryPage({ project_root: projectRoot(), view: "groups", offset, limit: 500 });
      for (const row of page.rows) collected.push(toGroupRow(row));
      offset += page.rows.length;
      if (offset >= page.matched || page.rows.length === 0) break;
    }
    facetRows.value = collected.filter((group) => group.status === target);
  } catch {
    facetRows.value = [];
  } finally {
    facetLoading.value = false;
  }
}

const visible = computed<GroupRowView[]>(() => {
  if (searchResults.value) return searchResults.value;
  if (facet.value === "all") {
    return rows.value as GroupRowView[];
  }
  return facetRows.value;
});

const loadedList = computed<GroupRowView[]>(() => visible.value.filter((group) => !group.placeholder && group.name));

watch(facet, (value) => {
  search.value = "";
  searchResults.value = null;
  void loadFacet(value).then(() => ensureSelection());
  selectedKey.value = null;
});

function ensureSelection(): void {
  if (selectedKey.value && visible.value.some((group) => group.key === selectedKey.value)) return;
  const first = visible.value[0];
  if (first) {
    selectedKey.value = first.key;
    void loadMembers(first.key);
  }
}

function statusOf(group: GroupRowView): DictStatus {
  if (group.placeholder) return "none";
  return (overrides[group.key]?.status ?? group.status) as DictStatus;
}

function caliberOf(group: GroupRowView): string {
  return overrides[group.key]?.caliber ?? group.caliber;
}

function rowKey(group: GroupRowView): string {
  return group.key;
}

function onRange(start: number, end: number): void {
  if (facet.value !== "all") return;
  void loadWindow(pageOf(start));
  void loadWindow(pageOf(end));
}

const selected = computed<GroupRowView | null>(() => loadedList.value.find((group) => group.key === selectedKey.value) ?? null);
const busy = computed(() => props.workbench.busy.value !== null);

function showToast(message: string): void {
  toast.value = message;
  window.clearTimeout((showToast as any)._t);
  (showToast as any)._t = window.setTimeout(() => (toast.value = ""), 3200);
}

function armUndo(keys: string[]): void {
  lastAction.value = { keys };
  if (undoTimer.value !== null) window.clearTimeout(undoTimer.value);
  undoTimer.value = window.setTimeout(() => {
    lastAction.value = null;
    undoTimer.value = null;
  }, GRACE);
}

function revertLast(): void {
  const action = lastAction.value;
  if (!action) return;
  for (const key of action.keys) delete overrides[key];
  lastAction.value = null;
  if (undoTimer.value !== null) {
    window.clearTimeout(undoTimer.value);
    undoTimer.value = null;
  }
  showToast("已撤销");
}

async function undo(): Promise<void> {
  if (!lastAction.value) {
    showToast("没有可撤销的操作");
    return;
  }
  const result = await registryUndo(projectRoot());
  if (result.ok) {
    revertLast();
    void props.workbench.registryView.loadSummary();
  } else {
    showToast(result.reason ? `撤销没有成功：${result.reason}` : "撤销没有成功，可能已超过 10 秒。");
  }
}

function stopEdit(): void {
  editingKey.value = null;
  editDraft.value = "";
}

function selectGroup(group: GroupRowView): void {
  selectedKey.value = group.key;
  evidenceOpen.value = true;
  previewOpen.value = false;
  stopEdit();
  void loadMembers(group.key);
}

async function loadMembers(name: string): Promise<void> {
  const cached = memberCache.get(name);
  if (cached) {
    members.value = cached;
    return;
  }
  membersLoading.value = true;
  try {
    const page = await registryPage({ project_root: projectRoot(), view: "mappings", q: name, offset: 0, limit: 500 });
    const list: MemberRow[] = page.rows
      .filter((row) => (row.column ?? "").toLowerCase() === name)
      .map((row) => ({
        table: row.table ?? "",
        column: row.column ?? "",
        conceptId: row.concept_id ?? null,
        meaning: memberMeaning(row),
        draftState: row.draft?.state ?? "none",
        evidence: row.evidence ?? [],
      }));
    memberCache.set(name, list);
    members.value = list;
  } catch {
    members.value = [];
  } finally {
    membersLoading.value = false;
  }
}

function memberMeaning(row: RegistryRow): string {
  if (row.draft?.state === "prefill" && row.draft.comment) return row.draft.comment.trim();
  const hit = (row.evidence ?? []).find((entry) => {
    const kind = (entry.kind ?? "").toLowerCase();
    return kind.includes("comment") || entry.kind.includes("注释");
  });
  const text = (hit?.summary ?? "").trim();
  if (!text || /数据特征缺失/.test(text)) return "";
  return text;
}

function memberOptions(name: string): { value: string; count: number }[] {
  const map = new Map<string, number>();
  for (const member of memberCache.get(name) ?? []) {
    if (!member.meaning) continue;
    map.set(member.meaning, (map.get(member.meaning) ?? 0) + 1);
  }
  return [...map.entries()]
    .map(([value, count]) => ({ value, count }))
    .sort((left, right) => right.count - left.count)
    .slice(0, 4);
}

function pendingAfter(key: string | null): string | null {
  const pending = loadedList.value.filter((group) => statusOf(group) !== "confirmed");
  if (!pending.length) return null;
  const index = pending.findIndex((group) => group.key === key);
  if (index === -1) return pending[0].key;
  return pending[(index + 1) % pending.length].key;
}

async function fetchMembersFor(names: string[]): Promise<Map<string, MemberRow[]>> {
  const result = new Map<string, MemberRow[]>();
  await Promise.all(
    names.map(async (name) => {
      if (memberCache.has(name)) {
        result.set(name, memberCache.get(name) as MemberRow[]);
        return;
      }
      try {
        const page = await registryPage({ project_root: projectRoot(), view: "mappings", q: name, offset: 0, limit: 500 });
        const list: MemberRow[] = page.rows
          .filter((row) => (row.column ?? "").toLowerCase() === name)
          .map((row) => ({
            table: row.table ?? "",
            column: row.column ?? "",
            conceptId: row.concept_id ?? null,
            meaning: memberMeaning(row),
            draftState: row.draft?.state ?? "none",
            evidence: row.evidence ?? [],
          }));
        memberCache.set(name, list);
        result.set(name, list);
      } catch {
        result.set(name, []);
      }
    }),
  );
  return result;
}

async function applyPropagate(group: GroupRowView, caliber: string): Promise<void> {
  const members = (await fetchMembersFor([group.key])).get(group.key) ?? [];
  const fallbackConcept = members.find((member) => member.conceptId)?.conceptId ?? null;
  const confirmations = members
    .filter((member) => member.conceptId || fallbackConcept)
    .map((member) => ({
      table: member.table,
      column: member.column,
      concept_id: member.conceptId ?? (fallbackConcept as string),
      note: caliber,
    }));
  const previous = overrides[group.key];
  overrides[group.key] = { status: "confirmed", caliber };
  const ok = confirmations.length === 0 ? true : await persistConfirmations(confirmations);
  if (!ok) {
    if (previous) overrides[group.key] = previous;
    else delete overrides[group.key];
    showToast("保存没有成功，请稍后重试。");
    return;
  }
  armUndo([group.key]);
  showToast(`定义一次，传播到 ${confirmations.length} 处 · 10 秒内可撤销`);
  const next = pendingAfter(group.key);
  if (next) {
    selectedKey.value = next;
    void loadMembers(next);
  }
}

async function persistConfirmations(confirmations: { table: string; column: string; concept_id: string; note?: string | null }[]): Promise<boolean> {
  try {
    await registryConfirm(projectRoot(), confirmations);
    void props.workbench.registryView.loadSummary();
    return true;
  } catch {
    return false;
  }
}

function chooseMeaning(group: GroupRowView, value: string): void {
  void applyPropagate(group, value);
}

function startDefine(group: GroupRowView): void {
  editingKey.value = group.key;
  editDraft.value = caliberOf(group);
}

function commitDefine(group: GroupRowView): void {
  const text = editDraft.value.trim();
  const current = caliberOf(group).trim();
  stopEdit();
  if (!text) {
    showToast("口径不能为空");
    return;
  }
  if (text === current) return;
  void applyPropagate(group, text);
}

async function acceptVisibleSuggestions(): Promise<void> {
  const targets = visible.value.filter((group) => statusOf(group) === "suggest").slice(0, PAGE);
  if (!targets.length) {
    showToast("没有可接受的建议");
    return;
  }
  const backups: Record<string, { status?: DictStatus; caliber?: string } | undefined> = {};
  for (const group of targets) {
    backups[group.key] = overrides[group.key];
    overrides[group.key] = { status: "confirmed", caliber: caliberOf(group) || group.suggestion };
  }
  const memberMap = await fetchMembersFor(targets.map((group) => group.key));
  const confirmations: { table: string; column: string; concept_id: string; note?: string | null }[] = [];
  for (const group of targets) {
    const fallback = (memberMap.get(group.key) ?? []).find((member) => member.conceptId)?.conceptId ?? null;
    for (const member of memberMap.get(group.key) ?? []) {
      const conceptId = member.conceptId ?? fallback;
      if (!conceptId) continue;
      confirmations.push({ table: member.table, column: member.column, concept_id: conceptId, note: caliberOf(group) || group.suggestion || null });
    }
  }
  const ok = await persistConfirmations(confirmations);
  if (!ok) {
    for (const group of targets) {
      const backup = backups[group.key];
      if (backup) overrides[group.key] = backup;
      else delete overrides[group.key];
    }
    showToast("保存没有成功，请稍后重试。");
    return;
  }
  armUndo(targets.map((group) => group.key));
  showToast(`已接受 ${targets.length} 组建议 · 10 秒内可撤销`);
}

async function publish(): Promise<void> {
  await props.workbench.runPublish();
  showToast("已发布到数据字典/口径目录");
}

function evidenceItems(group: GroupRowView | null) {
  const source = group ? (memberCache.get(group.key) ?? []) : [];
  const items: { summary: string; source: string; score: string }[] = [];
  for (const member of source.slice(0, 3)) {
    for (const entry of member.evidence) {
      const kind = (entry.kind ?? "").toLowerCase();
      if (!(kind.includes("comment") || entry.kind.includes("注释") || kind.includes("sql") || kind.includes("name_tokens"))) continue;
      items.push({
        summary: entry.summary ?? "",
        source: entry.source ?? member.table,
        score: entry.score === null || entry.score === undefined ? "" : entry.score.toFixed(2),
      });
    }
    if (items.length >= 6) break;
  }
  return items.slice(0, 6);
}

function previewMembers(name: string) {
  return (memberCache.get(name) ?? []).slice(0, 60).map((member) => ({
    table: member.table,
    column: member.column,
    meaning: member.meaning || NONE_CALIBER,
  }));
}

function onKey(event: KeyboardEvent): void {
  const target = event.target as HTMLElement | null;
  const tag = target?.tagName?.toLowerCase() ?? "";
  const typing = tag === "input" || tag === "textarea" || tag === "select" || (target?.isContentEditable ?? false);

  if (event.key === "Escape") {
    if (editingKey.value) {
      stopEdit();
      event.preventDefault();
      return;
    }
    if (typing) return;
    evidenceOpen.value = false;
    event.preventDefault();
    return;
  }
  if (typing) return;
  if (event.key === "/") {
    event.preventDefault();
    searchEl.value?.focus();
    return;
  }
  if (event.key === "z" || event.key === "Z") {
    event.preventDefault();
    void undo();
    return;
  }
  const list = loadedList.value;
  if (!list.length) return;
  const index = list.findIndex((group) => group.key === selectedKey.value);
  if (event.key === "j" || event.key === "J" || event.key === "ArrowDown") {
    event.preventDefault();
    const next = list[Math.min(list.length - 1, Math.max(0, index) + (index === -1 ? 0 : 1))];
    if (next) selectGroup(next);
    return;
  }
  if (event.key === "k" || event.key === "K" || event.key === "ArrowUp") {
    event.preventDefault();
    const next = list[Math.max(0, (index === -1 ? 0 : index) - 1)];
    if (next) selectGroup(next);
    return;
  }
  if (event.key === "Enter") {
    const group = selected.value;
    if (!group) return;
    event.preventDefault();
    if (statusOf(group) === "conflict" && group.meanings > 1) {
      const options = memberOptions(group.key);
      if (options.length) void applyPropagate(group, options[0].value);
      return;
    }
    startDefine(group);
    return;
  }
  if (/^[1-9]$/.test(event.key)) {
    const group = selected.value;
    if (!group) return;
    const options = memberOptions(group.key);
    const option = options[Number(event.key) - 1];
    if (option) {
      event.preventDefault();
      chooseMeaning(group, option.value);
    }
  }
}

onMounted(() => {
  window.addEventListener("keydown", onKey);
  if (projectRoot()) {
    void loadFirst()
      .then(() => loadFacet(facet.value))
      .then(() => ensureSelection());
  } else {
    void loadFacet(facet.value);
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  if (undoTimer.value !== null) window.clearTimeout(undoTimer.value);
});

watch(
  () => [projectRoot(), Boolean(props.workbench.isLive.value)] as const,
  ([root, live], previous) => {
    const changed = !previous || root !== previous[0] || live !== previous[1];
    if (root && live && changed && (firstError.value || rows.value.length === 0 || facetRows.value.length === 0)) {
      void loadFirst()
        .then(() => loadFacet(facet.value))
        .then(() => ensureSelection());
    }
  },
);

watch(search, () => {
  if (searchTimer !== null) window.clearTimeout(searchTimer);
  const term = search.value.trim();
  if (!term) {
    searchResults.value = null;
    searching.value = false;
    return;
  }
  searching.value = true;
  searchTimer = window.setTimeout(() => {
    void (async () => {
      try {
        const page = await registryPage({ project_root: projectRoot(), view: "groups", q: term, offset: 0, limit: 500 });
        searchResults.value = page.rows.map(toGroupRow);
      } catch {
        searchResults.value = [];
      } finally {
        searching.value = false;
      }
    })();
  }, 250);
});
</script>

<template>
  <div class="dict" :class="{ 'no-evidence': !evidenceOpen }">
    <div v-if="firstLoading" class="dict-empty">
      <div class="dict-empty-card">
        <h2>正在读取数据字典</h2>
        <p>按分页取第一个窗口的字段名组，很快就好。</p>
      </div>
    </div>
    <div v-else-if="firstError" class="dict-empty">
      <div class="dict-empty-card">
        <h2>读取没有成功</h2>
        <p>{{ firstError }}</p>
        <button type="button" class="canon-btn primary" @click="loadFirst()">重试</button>
      </div>
    </div>
    <div v-else-if="!matched" class="dict-empty">
      <div class="dict-empty-card">
        <h2>还没有可看的数据字典</h2>
        <p>先连接一个数据源并读取结构，这里会把全部字段按「字段名」归组，同名同义的定义一次、传播到所有表。</p>
        <button type="button" class="canon-btn primary" @click="workbench.openConnectionDialog()">连接数据源</button>
      </div>
    </div>

    <template v-else>
      <aside class="dict-dir" aria-label="工作队列">
        <div class="dict-dir-head">
          <input ref="searchEl" v-model="search" type="search" class="dict-search" placeholder="搜索字段名 / 口径（/）" aria-label="搜索" />
        </div>
        <div class="dict-facets">
          <button
            v-for="item in FACETS"
            :key="item.key"
            type="button"
            class="dict-facet"
            :class="{ on: facet === item.key }"
            @click="facet = item.key"
          >
            <span class="dict-facet-label">{{ item.label }}</span>
            <span class="dict-facet-counts"><b>{{ facetCount(item.key, 'groups') }}</b> 组 · {{ facetCount(item.key, 'fields') }} 字段</span>
          </button>
        </div>
        <div class="dict-dir-foot">还剩 <b>{{ queueRemaining }}</b> 个字段需要你处理</div>
      </aside>

      <section class="dict-fields" aria-label="字段名组">
        <div class="dict-fields-head">
          <h2 class="dict-fields-title">字段名组</h2>
          <span class="dict-fields-sub">当前队列 {{ visible.length }} 组 · 虚拟滚动恒定渲染</span>
        </div>
        <div class="dict-table-wrap">
          <div class="dict-grid-head" aria-hidden="true">
            <span class="hc col-name">字段名</span>
            <span class="hc col-count">出现表数</span>
            <span class="hc col-caliber">口径</span>
            <span class="hc col-status">状态</span>
          </div>
          <VirtualTable
            class="dict-vtable"
            :rows="visible"
            :total="searchResults ? searchResults.length : facet === 'all' ? matched : visible.length"
            :row-height="44"
            :height="520"
            :row-key="rowKey"
            @select="selectGroup"
            @range="onRange"
          >
            <template #default="{ row }">
              <div v-if="row.placeholder" class="dict-vrow dict-vrow-skel">
                <span class="col-name dict-skel"></span>
                <span class="col-count dict-skel"></span>
                <span class="col-caliber dict-skel"></span>
                <span class="col-status dict-skel"></span>
              </div>
              <div v-else class="dict-vrow" :class="{ on: row.key === selectedKey }">
                <span class="col-name"><span class="dict-col-name">{{ row.name }}</span></span>
                <span class="col-count"><span class="dict-count">{{ row.tableCount }}</span><span class="dict-count-sub">表 · {{ row.fieldCount }} 处</span></span>
                <span class="col-caliber">
                  <span v-if="statusOf(row) === 'conflict'" class="dict-conflict-hint">{{ row.meanings }} 种说法 · {{ row.meanings > 2 ? "选一条" : "二选一" }}</span>
                  <span v-else-if="caliberOf(row)" class="dict-caliber">{{ caliberOf(row) }}</span>
                  <span v-else-if="row.suggestion" class="dict-sug">建议：{{ row.suggestion }}</span>
                  <span v-else-if="row.translationPending" class="dict-tag">待翻译</span>
                  <span v-else class="dict-none">{{ NONE_CALIBER }}</span>
                </span>
                <span class="col-status">
                  <span class="dict-status" :style="{ color: meta(statusOf(row)).token }">
                    <span class="dict-status-mark" aria-hidden="true">{{ meta(statusOf(row)).mark }}</span>
                    {{ meta(statusOf(row)).label }}
                  </span>
                </span>
              </div>
            </template>
          </VirtualTable>
        </div>
      </section>

      <aside v-if="evidenceOpen" class="dict-evidence" aria-label="依据与传播">
        <div v-if="selected" class="dict-ev-head">
          <div class="dict-ev-kicker">字段名组 · {{ selected.fieldCount }} 处 · {{ selected.tableCount }} 表</div>
          <h2 class="dict-ev-title">{{ selected.name }}</h2>
          <span class="dict-status dict-ev-status" :style="{ color: meta(statusOf(selected)).token }">
            <span class="dict-status-mark" aria-hidden="true">{{ meta(statusOf(selected)).mark }}</span>
            {{ meta(statusOf(selected)).label }}
          </span>
        </div>

        <div v-if="selected" class="dict-ev-body">
          <div v-if="membersLoading" class="dict-ev-note">正在取该字段的逐条依据…</div>
          <template v-else>
            <section v-if="statusOf(selected) === 'conflict' && memberOptions(selected.key).length" class="dict-ev-block">
              <h3 class="dict-ev-h3">同名不同义 · 选一条并传播</h3>
              <div class="dict-meanings">
                <button
                  v-for="(option, i) in memberOptions(selected.key)"
                  :key="option.value"
                  type="button"
                  class="dict-meaning"
                  @click="chooseMeaning(selected, option.value)"
                >
                  <span class="dict-meaning-key">{{ i + 1 }}</span>
                  <span class="dict-meaning-text">{{ option.value }}</span>
                  <span class="dict-meaning-count">{{ option.count }} 处</span>
                </button>
              </div>
            </section>

            <section class="dict-ev-block">
              <h3 class="dict-ev-h3">定义口径（一次定义，传播到 {{ selected.fieldCount }} 处）</h3>
              <div v-if="editingKey === selected.key" class="dict-edit">
                <input
                  v-model="editDraft"
                  class="dict-edit-input"
                  :aria-label="`定义 ${selected.name} 的口径`"
                  @keydown.enter.stop.prevent="commitDefine(selected)"
                  @keydown.esc.stop.prevent="stopEdit"
                />
                <div class="dict-edit-actions">
                  <button type="button" class="canon-btn primary" @click="commitDefine(selected)">定义并传播</button>
                  <button type="button" class="canon-btn" @click="stopEdit">取消</button>
                </div>
              </div>
              <template v-else>
                <p class="dict-ev-caliber" :class="{ none: !caliberOf(selected) }">{{ caliberOf(selected) || NONE_CALIBER }}</p>
                <p v-if="selected.suggestion && !caliberOf(selected)" class="dict-sug">建议：{{ selected.suggestion }}</p>
                <p v-if="selected.translationPending" class="dict-sug"><span class="dict-tag">待翻译</span> 源注释是外文或缩写，确认中文口径后传播。</p>
                <div class="dict-edit-actions">
                  <button type="button" class="canon-btn primary" @click="startDefine(selected)">定义一次</button>
                  <button type="button" class="canon-btn" @click="previewOpen = !previewOpen">{{ previewOpen ? "收起影响预览" : "预览影响" }}</button>
                </div>
              </template>
            </section>

            <section v-if="previewOpen" class="dict-ev-block">
              <h3 class="dict-ev-h3">影响预览 · 前 {{ previewMembers(selected.key).length }} 处</h3>
              <ul class="dict-members">
                <li v-for="member in previewMembers(selected.key)" :key="`${member.table}.${member.column}`">
                  <code>{{ member.table }}.{{ member.column }}</code>
                  <span>{{ member.meaning }}</span>
                </li>
              </ul>
            </section>

            <section class="dict-ev-block">
              <h3 class="dict-ev-h3">关键属性</h3>
              <dl class="dict-ev-props">
                <dt>出现处数</dt><dd>{{ selected.fieldCount }}</dd>
                <dt>涉及表数</dt><dd>{{ selected.tableCount }}</dd>
                <dt>说法数</dt><dd>{{ selected.meanings }}</dd>
              </dl>
            </section>

            <section v-if="evidenceItems(selected).length" class="dict-ev-block">
              <h3 class="dict-ev-h3">依据</h3>
              <article v-for="(item, i) in evidenceItems(selected)" :key="i" class="dict-ev-item">
                <p class="dict-ev-summary">{{ item.summary }}</p>
                <div class="dict-ev-meta"><code>{{ item.source }}</code><span v-if="item.score">置信 {{ item.score }}</span></div>
              </article>
            </section>
          </template>
        </div>
        <div v-else class="dict-ev-empty">
          <p>从中间选一个字段名组，查看它的说法、依据，并把口径定义一次、传播到所有表。</p>
        </div>
      </aside>

      <footer class="dict-foot">
        <div class="dict-legend">
          <span v-for="status in LEGEND" :key="status" class="dict-legend-item" :style="{ color: meta(status).token }">
            <span class="dict-status-mark" aria-hidden="true">{{ meta(status).mark }}</span>{{ meta(status).label }}
          </span>
        </div>
        <div class="dict-foot-actions">
          <button type="button" class="canon-btn" @click="workbench.setTab('query')">只读查询</button>
          <button v-if="lastAction" type="button" class="canon-btn" @click="undo">撤销（Z）</button>
          <button
            v-if="facet === 'propagate'"
            type="button"
            class="canon-btn"
            :disabled="busy"
            @click="acceptVisibleSuggestions"
          >接受本页全部建议</button>
          <button type="button" class="canon-btn primary" :disabled="busy" @click="publish">发布字典/口径</button>
        </div>
      </footer>

      <transition name="dict-toast">
        <div v-if="toast" class="dict-toast" role="status">{{ toast }}</div>
      </transition>
    </template>
  </div>
</template>
