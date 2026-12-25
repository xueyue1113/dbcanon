<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  governanceAddPiiIgnore,
  governanceAudit,
  governanceAuditLog,
  governanceBatchTriage,
  governanceConflicts,
  governanceRemovePiiIgnore,
  type GovernanceAuditLogView,
  type GovernanceAuditReport,
  type GovernanceConflict,
} from "./api";
import { tryCopyText } from "./clipboard";
import { t, toast, showToast } from "./state";
import { useModal } from "./useModal";

const props = defineProps<{
  projectRoot: string;
  audit: GovernanceAuditReport;
}>();

const emit = defineEmits<{
  (event: "close"): void;
  (event: "updated", report: GovernanceAuditReport): void;
  (event: "openTable", table: string): void;
}>();

type DrawerTab = "pii" | "owners" | "stale" | "conflicts" | "audit";

const drawerEl = ref<HTMLElement | null>(null);
const drawerOpen = ref(true);
const activeTab = ref<DrawerTab>("pii");
const filterQuery = ref("");
const selectedPii = ref<Set<string>>(new Set());
const selectedTables = ref<Set<string>>(new Set());
const maskPolicy = ref("partial");
const securityLevel = ref("L3");
const ownerInput = ref("");
const domainInput = ref("");
const ownerLevel = ref("");
const busy = ref(false);
const drawerDirty = computed(() =>
  Boolean(ownerInput.value.trim() || domainInput.value.trim() || ignorePatternInput.value.trim()),
);
const discardPending = ref(false);
function requestCloseDrawer(): void {
  if (busy.value) return;
  if (drawerDirty.value && !discardPending.value) {
    discardPending.value = true;
    return;
  }
  discardPending.value = false;
  emit("close");
}
function confirmDiscardDrawer(): void {
  discardPending.value = false;
  emit("close");
}
const discardSheetEl = ref<HTMLElement | null>(null);
const drawerModal = useModal({
  open: drawerOpen,
  container: drawerEl,
  busy,
  dirty: () => drawerDirty.value,
  confirmDiscard: () => {
    discardPending.value = true;
    return false;
  },
  onClose: () => requestCloseDrawer(),
});
useModal({
  open: discardPending,
  container: discardSheetEl,
  onClose: () => {
    discardPending.value = false;
  },
});
let extrasSeq = 0;
const notice = ref("");
const errorText = ref("");
const conflicts = ref<GovernanceConflict[]>([]);
const auditLogView = ref<GovernanceAuditLogView>({ pii_ignore: [], audit_log: [] });
const ignorePatternInput = ref("");

async function loadGovernanceExtras(): Promise<void> {
  const seq = ++extrasSeq;
  try {
    const [cList, logView] = await Promise.all([
      governanceConflicts(props.projectRoot),
      governanceAuditLog(props.projectRoot),
    ]);
    if (seq !== extrasSeq) return;
    conflicts.value = cList;
    auditLogView.value = logView;
  } catch (err) {
    if (seq !== extrasSeq) return;
    errorText.value = String(err);
  }
}

async function addIgnorePattern(): Promise<void> {
  const pat = ignorePatternInput.value.trim();
  if (!pat) return;
  busy.value = true;
  errorText.value = "";
  try {
    auditLogView.value = await governanceAddPiiIgnore(props.projectRoot, pat);
    ignorePatternInput.value = "";
    const updatedReport = await governanceAudit(props.projectRoot);
    emit("updated", updatedReport);
    notice.value = t("piiDrawerIgnoreAdded", pat);
  } catch (err) {
    errorText.value = String(err);
  } finally {
    busy.value = false;
  }
}

async function quickIgnoreColumn(table: string, column: string): Promise<void> {
  const pat = `${table}.${column}`;
  busy.value = true;
  errorText.value = "";
  try {
    auditLogView.value = await governanceAddPiiIgnore(props.projectRoot, pat);
    const updatedReport = await governanceAudit(props.projectRoot);
    emit("updated", updatedReport);
    notice.value = t("piiDrawerIgnoreAdded", pat);
  } catch (err) {
    errorText.value = String(err);
  } finally {
    busy.value = false;
  }
}

async function quickMaskConflict(target: string): Promise<void> {
  const dot = target.lastIndexOf(".");
  if (dot <= 0) return;
  const table = target.slice(0, dot);
  const column = target.slice(dot + 1);
  busy.value = true;
  errorText.value = "";
  try {
    const res = await governanceBatchTriage({
      project_root: props.projectRoot,
      action: "confirm_pii",
      columns: [{ table, column }],
      mask_policy: "partial",
      security_level: "L3",
    });
    emit("updated", res.report);
    await loadGovernanceExtras();
    notice.value = t("piiDrawerQuickMasked", target);
  } catch (err) {
    errorText.value = String(err);
  } finally {
    busy.value = false;
  }
}

async function removeIgnorePattern(pat: string): Promise<void> {
  busy.value = true;
  errorText.value = "";
  try {
    auditLogView.value = await governanceRemovePiiIgnore(props.projectRoot, pat);
    const updatedReport = await governanceAudit(props.projectRoot);
    emit("updated", updatedReport);
    notice.value = t("piiDrawerIgnoreRemoved", pat);
  } catch (err) {
    errorText.value = String(err);
  } finally {
    busy.value = false;
  }
}

watch(activeTab, (tab) => {
  if (tab === "conflicts" || tab === "audit") {
    void loadGovernanceExtras();
  }
});

watch(
  () => props.audit,
  () => {
    void loadGovernanceExtras();
  },
  { immediate: true },
);

const staleTotal = computed(
  () => props.audit.stale_tables.length + props.audit.stale_columns.length,
);

const categoryFilter = ref<string>("all");

const categoryPills = computed(() => {
  const counts = new Map<string, number>();
  for (const item of props.audit.unconfirmed_pii) {
    const cat = (item.category || "other").trim().toLowerCase();
    counts.set(cat, (counts.get(cat) ?? 0) + 1);
  }
  return Array.from(counts.entries())
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .map(([key, count]) => ({ key, count }));
});

const levelDist = computed(() => {
  const sl = props.audit.security_levels;
  const total = sl.l1 + sl.l2 + sl.l3 + sl.l4 + sl.unclassified;
  if (total <= 0) return null;
  const pct = (n: number) => `${Math.round((n / total) * 1000) / 10}%`;
  return {
    total,
    l1: sl.l1,
    l2: sl.l2,
    l3: sl.l3,
    l4: sl.l4,
    unclassified: sl.unclassified,
    l1Pct: pct(sl.l1),
    l2Pct: pct(sl.l2),
    l3Pct: pct(sl.l3),
    l4Pct: pct(sl.l4),
    uPct: pct(sl.unclassified),
  };
});

const filteredPii = computed(() => {
  const q = filterQuery.value.trim().toLowerCase();
  const cat = categoryFilter.value;
  return props.audit.unconfirmed_pii.filter((item) => {
    const itemCat = (item.category || "other").trim().toLowerCase();
    if (cat !== "all" && itemCat !== cat) return false;
    if (!q) return true;
    const key = `${item.table}.${item.column} ${item.category ?? ""}`.toLowerCase();
    return key.includes(q);
  });
});

const filteredUnowned = computed(() => {
  const q = filterQuery.value.trim().toLowerCase();
  if (!q) return props.audit.unowned_sensitive_tables;
  return props.audit.unowned_sensitive_tables.filter((tbl) => tbl.toLowerCase().includes(q));
});

watch(
  () => props.audit,
  () => {
    const validPii = new Set(props.audit.unconfirmed_pii.map((item) => `${item.table}.${item.column}`));
    selectedPii.value = new Set([...selectedPii.value].filter((k) => validPii.has(k)));
    const validTables = new Set(props.audit.unowned_sensitive_tables);
    selectedTables.value = new Set([...selectedTables.value].filter((k) => validTables.has(k)));
  },
);

function piiKey(table: string, column: string): string {
  return `${table}.${column}`;
}

function togglePii(table: string, column: string): void {
  const key = piiKey(table, column);
  const next = new Set(selectedPii.value);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  selectedPii.value = next;
}

function selectAllPii(): void {
  const next = new Set(selectedPii.value);
  for (const item of filteredPii.value) {
    next.add(piiKey(item.table, item.column));
  }
  selectedPii.value = next;
}

function clearPii(): void {
  selectedPii.value = new Set();
}

async function copyPiiDigest(): Promise<void> {
  const list = filteredPii.value;
  if (!list.length) return;
  const stamp = new Date().toISOString().slice(0, 16).replace("T", " ");
  const lines = [
    `# dbcanon Sensitive Field Triage (${stamp})`,
    "",
    ...list.slice(0, 80).map((item) => {
      const detail = [item.category, item.mask_policy].filter(Boolean).join(" · ");
      return `- [ ] \`${item.table}.${item.column}\`${detail ? ` (${detail})` : ""}`;
    }),
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("piiDrawerDigestCopied", list.length));
}

function toggleTable(table: string): void {
  const next = new Set(selectedTables.value);
  if (next.has(table)) next.delete(table);
  else next.add(table);
  selectedTables.value = next;
}

function selectAllTables(): void {
  const next = new Set(selectedTables.value);
  for (const tbl of filteredUnowned.value) {
    next.add(tbl);
  }
  selectedTables.value = next;
}

function clearTables(): void {
  selectedTables.value = new Set();
}

async function runPiiAction(action: "confirm_pii" | "dismiss_pii"): Promise<void> {
  if (selectedPii.value.size === 0 || busy.value) return;
  busy.value = true;
  errorText.value = "";
  notice.value = "";
  try {
    const columns = props.audit.unconfirmed_pii
      .filter((item) => selectedPii.value.has(piiKey(item.table, item.column)))
      .map((item) => ({ table: item.table, column: item.column }));
    const res = await governanceBatchTriage({
      project_root: props.projectRoot,
      action,
      columns,
      security_level: action === "confirm_pii" ? securityLevel.value : undefined,
      mask_policy: action === "confirm_pii" ? maskPolicy.value : undefined,
    });
    selectedPii.value = new Set();
    notice.value = t("piiDrawerDoneCols", res.updated_columns);
    emit("updated", res.report);
  } catch (err) {
    errorText.value = String(err);
  } finally {
    busy.value = false;
  }
}

async function runAssignOwner(): Promise<void> {
  if (selectedTables.value.size === 0 || busy.value) return;
  if (!ownerInput.value.trim() && !domainInput.value.trim() && !ownerLevel.value) {
    errorText.value = t("piiDrawerOwnerRequired");
    return;
  }
  busy.value = true;
  errorText.value = "";
  notice.value = "";
  try {
    const res = await governanceBatchTriage({
      project_root: props.projectRoot,
      action: "assign_owner",
      tables: [...selectedTables.value],
      owner: ownerInput.value.trim() || undefined,
      domain: domainInput.value.trim() || undefined,
      security_level: ownerLevel.value || undefined,
    });
    selectedTables.value = new Set();
    notice.value = t("piiDrawerDoneTables", res.updated_tables);
    emit("updated", res.report);
  } catch (err) {
    errorText.value = String(err);
  } finally {
    busy.value = false;
  }
}

async function runPruneStale(): Promise<void> {
  if (staleTotal.value === 0 || busy.value) return;
  busy.value = true;
  errorText.value = "";
  notice.value = "";
  try {
    const res = await governanceBatchTriage({
      project_root: props.projectRoot,
      action: "prune_stale",
    });
    notice.value = t("piiDrawerDonePrune", res.pruned_tables + res.pruned_columns);
    emit("updated", res.report);
  } catch (err) {
    errorText.value = String(err);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div class="pii-drawer-backdrop" @click.self="drawerModal.closeFromOverlay()">
    <aside ref="drawerEl" class="pii-drawer" role="dialog" aria-modal="true">
      <header class="pii-drawer-head">
        <div>
          <h3 class="pii-drawer-title">{{ t("piiDrawerTitle") }}</h3>
          <p class="pii-drawer-sub">{{ t("piiDrawerSubtitle") }}</p>
        </div>
        <button type="button" class="dc-btn dc-btn--sm dc-btn--ghost" @click="drawerModal.close()">
          {{ t("close") }}
        </button>
      </header>

      <nav class="pii-drawer-tabs">
        <button
          type="button"
          class="pii-drawer-tab"
          :class="{ active: activeTab === 'pii' }"
          @click="activeTab = 'pii'"
        >
          {{ t("piiDrawerTabPii") }}
          <span class="pii-drawer-count tabular">{{ audit.unconfirmed_pii.length }}</span>
        </button>
        <button
          type="button"
          class="pii-drawer-tab"
          :class="{ active: activeTab === 'owners' }"
          @click="activeTab = 'owners'"
        >
          {{ t("piiDrawerTabOwners") }}
          <span class="pii-drawer-count tabular">{{ audit.unowned_sensitive_tables.length }}</span>
        </button>
        <button
          type="button"
          class="pii-drawer-tab"
          :class="{ active: activeTab === 'stale' }"
          @click="activeTab = 'stale'"
        >
          {{ t("piiDrawerTabStale") }}
          <span class="pii-drawer-count tabular">{{ staleTotal }}</span>
        </button>
        <button
          type="button"
          class="pii-drawer-tab"
          :class="{ active: activeTab === 'conflicts' }"
          @click="activeTab = 'conflicts'"
        >
          <span>{{ t("piiDrawerTabConflicts") }}</span>
          <span class="pii-drawer-count tabular">{{ conflicts.length }}</span>
        </button>
        <button
          type="button"
          class="pii-drawer-tab"
          :class="{ active: activeTab === 'audit' }"
          @click="activeTab = 'audit'"
        >
          <span>{{ t("piiDrawerTabAudit") }}</span>
          <span class="pii-drawer-count tabular">{{ auditLogView.audit_log.length }}</span>
        </button>
      </nav>

      <div v-if="notice" class="pii-drawer-banner is-ok">{{ notice }}</div>
      <div v-if="errorText" class="pii-drawer-banner is-err">{{ errorText }}</div>

      <div v-if="levelDist" class="pii-level-bar-wrap">
        <div class="pii-level-bar-head">
          <span class="pii-level-bar-title">{{ t("piiDrawerLevelDist") }}</span>
          <span class="pii-level-bar-legend tabular">
            <span class="pii-lvl-tag is-l1">L1 {{ levelDist.l1 }}</span>
            <span class="pii-lvl-tag is-l2">L2 {{ levelDist.l2 }}</span>
            <span class="pii-lvl-tag is-l3">L3 {{ levelDist.l3 }}</span>
            <span class="pii-lvl-tag is-l4">L4 {{ levelDist.l4 }}</span>
            <span class="pii-lvl-tag is-u">{{ t("piiDrawerLevelUnclassified") }} {{ levelDist.unclassified }}</span>
          </span>
        </div>
        <div class="pii-level-track">
          <span v-if="levelDist.l1 > 0" class="pii-level-seg is-l1" :style="{ width: levelDist.l1Pct }" />
          <span v-if="levelDist.l2 > 0" class="pii-level-seg is-l2" :style="{ width: levelDist.l2Pct }" />
          <span v-if="levelDist.l3 > 0" class="pii-level-seg is-l3" :style="{ width: levelDist.l3Pct }" />
          <span v-if="levelDist.l4 > 0" class="pii-level-seg is-l4" :style="{ width: levelDist.l4Pct }" />
          <span v-if="levelDist.unclassified > 0" class="pii-level-seg is-u" :style="{ width: levelDist.uPct }" />
        </div>
      </div>

      <div v-if="activeTab === 'pii' || activeTab === 'owners'" class="pii-drawer-filter">
        <input
          v-model="filterQuery"
          type="text"
          class="pii-drawer-input"
          :placeholder="t('piiDrawerSearch')"
        />
        <div v-if="activeTab === 'pii' && categoryPills.length" class="pii-cat-pills">
          <button
            type="button"
            class="pii-cat-pill"
            :class="{ active: categoryFilter === 'all' }"
            @click="categoryFilter = 'all'"
          >
            {{ t("piiDrawerCatAll") }} ({{ audit.unconfirmed_pii.length }})
          </button>
          <button
            v-for="cp in categoryPills"
            :key="cp.key"
            type="button"
            class="pii-cat-pill"
            :class="{ active: categoryFilter === cp.key }"
            @click="categoryFilter = cp.key"
          >
            {{ cp.key }} ({{ cp.count }})
          </button>
        </div>
      </div>

      <section v-if="activeTab === 'pii'" class="pii-drawer-body">
        <div class="pii-drawer-toolbar">
          <div class="pii-drawer-sel-actions">
            <button type="button" class="dc-btn dc-btn--xs dc-btn--ghost" @click="selectAllPii">
              {{ t("piiDrawerSelectAll") }}
            </button>
            <button type="button" class="dc-btn dc-btn--xs dc-btn--ghost" @click="clearPii">
              {{ t("piiDrawerClear") }}
            </button>
            <span class="pii-drawer-sel-count tabular">
              {{ t("piiDrawerSelected", selectedPii.size) }}
            </span>
            <button
              type="button"
              class="dc-btn dc-btn--xs dc-btn--ghost"
              :disabled="filteredPii.length === 0"
              @click="copyPiiDigest()"
            >
              {{ t("piiDrawerCopyDigest") }}
            </button>
          </div>
          <div class="pii-drawer-controls">
            <select v-model="securityLevel" class="pii-drawer-select">
              <option value="L2">L2</option>
              <option value="L3">L3</option>
              <option value="L4">L4</option>
            </select>
            <select v-model="maskPolicy" class="pii-drawer-select">
              <option value="partial">{{ t("maskPartial") }}</option>
              <option value="hash">{{ t("maskHash") }}</option>
              <option value="redact">{{ t("maskRedact") }}</option>
              <option value="none">{{ t("maskNone") }}</option>
            </select>
            <button
              type="button"
              class="dc-btn dc-btn--sm dc-btn--primary"
              :disabled="busy || selectedPii.size === 0"
              @click="runPiiAction('confirm_pii')"
            >
              {{ t("piiDrawerConfirm") }}
            </button>
            <button
              type="button"
              class="dc-btn dc-btn--sm dc-btn--ghost"
              :disabled="busy || selectedPii.size === 0"
              @click="runPiiAction('dismiss_pii')"
            >
              {{ t("piiDrawerDismiss") }}
            </button>
          </div>
        </div>

        <div v-if="filteredPii.length === 0" class="pii-drawer-empty">
          {{ props.audit.unconfirmed_pii.length > 0 ? t("piiDrawerFilteredEmpty") : t("piiDrawerEmptyPii") }}
        </div>
        <ul v-else class="pii-drawer-list">
          <li
            v-for="item in filteredPii"
            :key="piiKey(item.table, item.column)"
            class="pii-drawer-row"
            :class="{ checked: selectedPii.has(piiKey(item.table, item.column)) }"
            @click="togglePii(item.table, item.column)"
          >
            <input
              type="checkbox"
              class="triage-item-check"
              :checked="selectedPii.has(piiKey(item.table, item.column))"
              @click.stop
              @change="togglePii(item.table, item.column)"
            />
            <div class="pii-drawer-row-main">
              <span class="mono">{{ item.table }}.{{ item.column }}</span>
              <span class="pii-drawer-row-meta">
                {{ item.category || "pii" }} · {{ item.mask_policy }}
              </span>
            </div>
            <button
              type="button"
              class="dc-btn dc-btn--xs dc-btn--ghost"
              :disabled="busy"
              @click.stop="quickIgnoreColumn(item.table, item.column)"
            >
              {{ t("piiDrawerQuickIgnore") }}
            </button>
            <button
              type="button"
              class="dc-btn dc-btn--xs dc-btn--ghost"
              @click.stop="emit('openTable', item.table)"
            >
              {{ t("piiDrawerInspect") }}
            </button>
          </li>
        </ul>
      </section>

      <section v-else-if="activeTab === 'owners'" class="pii-drawer-body">
        <div class="pii-drawer-toolbar">
          <div class="pii-drawer-sel-actions">
            <button type="button" class="dc-btn dc-btn--xs dc-btn--ghost" @click="selectAllTables">
              {{ t("piiDrawerSelectAll") }}
            </button>
            <button type="button" class="dc-btn dc-btn--xs dc-btn--ghost" @click="clearTables">
              {{ t("piiDrawerClear") }}
            </button>
            <span class="pii-drawer-sel-count tabular">
              {{ t("piiDrawerSelected", selectedTables.size) }}
            </span>
          </div>
          <div class="pii-drawer-owner-form">
            <input
              v-model="ownerInput"
              type="text"
              class="pii-drawer-input"
              :placeholder="t('piiDrawerOwnerPlaceholder')"
            />
            <input
              v-model="domainInput"
              type="text"
              class="pii-drawer-input"
              :placeholder="t('piiDrawerDomainPlaceholder')"
            />
            <select v-model="ownerLevel" class="pii-drawer-select">
              <option value="">{{ t("piiDrawerKeepLevel") }}</option>
              <option value="L2">L2</option>
              <option value="L3">L3</option>
              <option value="L4">L4</option>
            </select>
            <button
              type="button"
              class="dc-btn dc-btn--sm dc-btn--primary"
              :disabled="busy || selectedTables.size === 0"
              @click="runAssignOwner"
            >
              {{ t("piiDrawerAssign") }}
            </button>
          </div>
        </div>

        <div v-if="filteredUnowned.length === 0" class="pii-drawer-empty">
          {{ props.audit.unowned_sensitive_tables.length > 0 ? t("piiDrawerFilteredEmpty") : t("piiDrawerEmptyOwners") }}
        </div>
        <ul v-else class="pii-drawer-list">
          <li
            v-for="tbl in filteredUnowned"
            :key="tbl"
            class="pii-drawer-row"
            :class="{ checked: selectedTables.has(tbl) }"
            @click="toggleTable(tbl)"
          >
            <input
              type="checkbox"
              class="triage-item-check"
              :checked="selectedTables.has(tbl)"
              @click.stop
              @change="toggleTable(tbl)"
            />
            <div class="pii-drawer-row-main">
              <span class="mono">{{ tbl }}</span>
            </div>
            <button
              type="button"
              class="dc-btn dc-btn--xs dc-btn--ghost"
              @click.stop="emit('openTable', tbl)"
            >
              {{ t("piiDrawerInspect") }}
            </button>
          </li>
        </ul>
      </section>

      <section v-else-if="activeTab === 'stale'" class="pii-drawer-body">
        <div class="pii-drawer-toolbar">
          <span class="pii-drawer-sel-count tabular">
            {{ t("ovGovDriftAlert", staleTotal) }}
          </span>
          <button
            type="button"
            class="dc-btn dc-btn--sm dc-btn--primary"
            :disabled="busy || staleTotal === 0"
            @click="runPruneStale"
          >
            {{ t("ovGovPruneAction") }}
          </button>
        </div>

        <div v-if="staleTotal === 0" class="pii-drawer-empty">
          {{ t("piiDrawerEmptyStale") }}
        </div>
        <ul v-else class="pii-drawer-list">
          <li v-for="tbl in audit.stale_tables" :key="'t:' + tbl" class="pii-drawer-row">
            <span class="mono">{{ tbl }}</span>
            <span class="pii-drawer-row-meta">{{ t("piiDrawerStaleTable") }}</span>
          </li>
          <li
            v-for="col in audit.stale_columns"
            :key="'c:' + col.table + '.' + col.column"
            class="pii-drawer-row"
          >
            <span class="mono">{{ col.table }}.{{ col.column }}</span>
            <span class="pii-drawer-row-meta">{{ t("piiDrawerStaleColumn") }}</span>
          </li>
        </ul>
      </section>

      <section v-else-if="activeTab === 'conflicts'" class="pii-drawer-body">
        <div v-if="conflicts.length === 0" class="pii-drawer-empty">
          {{ t("piiDrawerEmptyConflicts") }}
        </div>
        <ul v-else class="pii-drawer-list">
          <li
            v-for="(cf, idx) in conflicts"
            :key="cf.rule + ':' + cf.target + ':' + idx"
            class="pii-drawer-row pii-drawer-conflict-row"
          >
            <div class="pii-drawer-conflict-head">
              <span
                class="badge lineage-chip"
                :class="cf.severity === 'high' ? 'lineage-chip-warn' : ''"
              >
                {{ cf.severity }}
              </span>
              <span class="mono">{{ cf.rule }}</span>
              <button
                type="button"
                class="dc-btn dc-btn--xs dc-btn--ghost mono"
                @click="emit('openTable', cf.target.split('.')[0])"
              >
                {{ cf.target }}
              </button>
            </div>
            <div class="pii-drawer-conflict-foot">
              <span class="pii-drawer-row-meta">{{ cf.detail }}</span>
              <button
                v-if="cf.rule === 'pii_unmasked' && cf.target.includes('.')"
                type="button"
                class="dc-btn dc-btn--xs dc-btn--primary"
                :disabled="busy"
                @click="quickMaskConflict(cf.target)"
              >
                {{ t("piiDrawerQuickMask") }}
              </button>
            </div>
          </li>
        </ul>
      </section>

      <section v-else-if="activeTab === 'audit'" class="pii-drawer-body">
        <div class="pii-drawer-toolbar">
          <input
            v-model="ignorePatternInput"
            type="text"
            class="pii-drawer-input"
            :placeholder="t('piiDrawerIgnorePlaceholder')"
            @keydown.enter="addIgnorePattern"
          />
          <button
            type="button"
            class="dc-btn dc-btn--sm dc-btn--primary"
            :disabled="busy || !ignorePatternInput.trim()"
            @click="addIgnorePattern"
          >
            {{ t("piiDrawerIgnoreAdd") }}
          </button>
        </div>

        <div class="section-note">{{ t("piiDrawerIgnoreTitle") }}</div>
        <div v-if="auditLogView.pii_ignore.length === 0" class="pii-drawer-empty">
          {{ t("piiDrawerIgnoreEmpty") }}
        </div>
        <div v-else class="pii-drawer-ignore-chips">
          <span
            v-for="pat in auditLogView.pii_ignore"
            :key="pat"
            class="semantic-table-chip mono"
          >
            <span>{{ pat }}</span>
            <button
              type="button"
              class="dc-btn dc-btn--xs dc-btn--ghost"
              :disabled="busy"
              @click="removeIgnorePattern(pat)"
            >
              ×
            </button>
          </span>
        </div>

        <div class="section-note pii-drawer-audit-heading">{{ t("piiDrawerAuditTitle") }}</div>
        <div v-if="auditLogView.audit_log.length === 0" class="pii-drawer-empty">
          {{ t("piiDrawerAuditEmpty") }}
        </div>
        <ul v-else class="pii-drawer-list">
          <li
            v-for="(entry, idx) in auditLogView.audit_log"
            :key="entry.action + ':' + idx"
            class="pii-drawer-row pii-drawer-conflict-row"
          >
            <div class="pii-drawer-conflict-head">
              <span class="badge lineage-chip mono">{{ entry.action }}</span>
              <span class="pii-drawer-row-meta tabular">{{ entry.timestamp || '-' }}</span>
              <span class="pii-drawer-row-meta tabular">{{ entry.affected_count }}</span>
            </div>
            <div class="pii-drawer-row-meta">{{ entry.summary }}</div>
          </li>
        </ul>
      </section>
    </aside>
    <div v-if="discardPending" class="backdrop" @click.self="discardPending = false">
      <div ref="discardSheetEl" class="modal-sheet setting-confirm-sheet" role="alertdialog" aria-modal="true" :aria-label="t('settingDiscardTitle')">
        <div class="modal-head">
          <div class="modal-title">{{ t("settingDiscardTitle") }}</div>
        </div>
        <div class="modal-body">
          <p>{{ t("settingDiscardBody") }}</p>
        </div>
        <div class="modal-foot">
          <button type="button" class="btn" @click="discardPending = false">{{ t("settingDiscardStay") }}</button>
          <button type="button" class="btn btn-danger" @click="confirmDiscardDrawer()">{{ t("settingDiscardLeave") }}</button>
        </div>
      </div>
    </div>
  </div>
</template>
