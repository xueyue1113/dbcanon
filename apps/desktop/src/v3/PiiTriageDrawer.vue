<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  governanceBatchTriage,
  type GovernanceAuditReport,
} from "./api";
import { t } from "./state";

const props = defineProps<{
  projectRoot: string;
  audit: GovernanceAuditReport;
}>();

const emit = defineEmits<{
  (event: "close"): void;
  (event: "updated", report: GovernanceAuditReport): void;
  (event: "openTable", table: string): void;
}>();

type DrawerTab = "pii" | "owners" | "stale";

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
const notice = ref("");
const errorText = ref("");

const staleTotal = computed(
  () => props.audit.stale_tables.length + props.audit.stale_columns.length,
);

const filteredPii = computed(() => {
  const q = filterQuery.value.trim().toLowerCase();
  if (!q) return props.audit.unconfirmed_pii;
  return props.audit.unconfirmed_pii.filter((item) => {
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
  <div class="pii-drawer-backdrop" @click.self="emit('close')">
    <aside class="pii-drawer" role="dialog" aria-modal="true">
      <header class="pii-drawer-head">
        <div>
          <h3 class="pii-drawer-title">{{ t("piiDrawerTitle") }}</h3>
          <p class="pii-drawer-sub">{{ t("piiDrawerSubtitle") }}</p>
        </div>
        <button type="button" class="dc-btn dc-btn--sm dc-btn--ghost" @click="emit('close')">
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
      </nav>

      <div v-if="notice" class="pii-drawer-banner is-ok">{{ notice }}</div>
      <div v-if="errorText" class="pii-drawer-banner is-err">{{ errorText }}</div>

      <div v-if="activeTab !== 'stale'" class="pii-drawer-filter">
        <input
          v-model="filterQuery"
          type="text"
          class="pii-drawer-input"
          :placeholder="t('piiDrawerSearch')"
        />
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
          </div>
          <div class="pii-drawer-controls">
            <select v-model="securityLevel" class="pii-drawer-select">
              <option value="L2">L2</option>
              <option value="L3">L3</option>
              <option value="L4">L4</option>
            </select>
            <select v-model="maskPolicy" class="pii-drawer-select">
              <option value="partial">partial</option>
              <option value="hash">hash</option>
              <option value="redact">redact</option>
              <option value="none">none</option>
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
          {{ t("piiDrawerEmptyPii") }}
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
          {{ t("piiDrawerEmptyOwners") }}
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

      <section v-else class="pii-drawer-body">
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
    </aside>
  </div>
</template>
