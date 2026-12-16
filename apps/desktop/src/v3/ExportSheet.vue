<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import Icon from "./Icon.vue";
import VimViewer from "./VimViewer.vue";
import { copyText } from "./clipboard";
import { openPath } from "../api";
import {
  exportArtifact,
  exportBundle,
  exportPrefixGroups,
  exportStatus,
  type ArtifactInfo,
  type ExportBundleResult,
  type ExportPrefixGroup,
} from "./api";
import { projectRoot, state, t, toast } from "./state";

const selectedKey = ref("");
const busy = ref(false);
const error = ref("");
const result = ref<ExportBundleResult | null>(null);
const groups = ref<ExportPrefixGroup[]>([]);
const selectedPrefixes = ref<string[]>([]);
const groupsLoaded = ref(false);
const groupQuery = ref("");
const scopeMode = ref<"all" | "prefix">("all");

const files = computed(() => result.value?.files ?? []);

const current = computed(() => files.value.find((file) => file.key === selectedKey.value) ?? files.value[0] ?? null);

const hasResult = computed(() => files.value.some((file) => file.exists));

const labelOf = (key: string): string => t(`artifact_${key}`);

const folderOf = (file: ArtifactInfo): string => (file.group === "knowledge" ? "knowledge/" : "report/");

const directoryOf = (file?: ArtifactInfo | null): string => {
  if (!file) return "";
  const separator = file.path.includes("\\") ? "\\" : "/";
  return file.path.split(separator).slice(0, -1).join(separator);
};

const reportDir = computed(() => directoryOf(files.value.find((file) => file.group === "report")));
const knowledgeDir = computed(() => directoryOf(files.value.find((file) => file.group === "knowledge")));

const groupLabel = (group: ExportPrefixGroup): string => (group.prefix ? group.prefix : t("treeUnprefixed"));

const filteredGroups = computed(() => {
  const needle = groupQuery.value.trim().toLowerCase();
  if (!needle) return groups.value;
  return groups.value.filter((group) => groupLabel(group).toLowerCase().includes(needle));
});

const selectedGroupCount = computed(
  () => groups.value.filter((group) => selectedPrefixes.value.includes(group.prefix)).length,
);

const allGroupsSelected = computed(
  () => groups.value.length > 0 && selectedGroupCount.value === groups.value.length,
);

const noneSelected = computed(() => scopeMode.value === "prefix" && selectedPrefixes.value.length === 0);

const scopeTables = computed(() => {
  if (scopeMode.value === "all") return groups.value.reduce((sum, group) => sum + group.tables, 0);
  return groups.value.filter((group) => selectedPrefixes.value.includes(group.prefix)).reduce((sum, group) => sum + group.tables, 0);
});

const scopeFields = computed(() => {
  if (scopeMode.value === "all") return groups.value.reduce((sum, group) => sum + group.fields, 0);
  return groups.value.filter((group) => selectedPrefixes.value.includes(group.prefix)).reduce((sum, group) => sum + group.fields, 0);
});

const scopeSummary = computed(() =>
  scopeMode.value === "all"
    ? t("exportScopeAllSummary", scopeTables.value, scopeFields.value)
    : t("exportScopePickedSummary", selectedGroupCount.value, scopeTables.value, scopeFields.value),
);

function exportPrefixes(): string[] | null {
  if (scopeMode.value === "all") return null;
  if (!selectedPrefixes.value.length) return null;
  return [...selectedPrefixes.value];
}

function toggleGroup(prefix: string): void {
  if (selectedPrefixes.value.includes(prefix)) {
    selectedPrefixes.value = selectedPrefixes.value.filter((item) => item !== prefix);
  } else {
    selectedPrefixes.value = [...selectedPrefixes.value, prefix];
  }
}

function selectAllGroups(): void {
  selectedPrefixes.value = groups.value.map((group) => group.prefix);
}

function clearGroups(): void {
  selectedPrefixes.value = [];
}

async function refresh(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    result.value = await exportStatus({ project_root: root, lang: state.lang });
    if (!files.value.some((file) => file.key === selectedKey.value)) {
      selectedKey.value = files.value[0]?.key ?? "";
    }
  } catch (reason) {
    error.value = String(reason);
  }
}

async function loadGroups(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    const response = await exportPrefixGroups(root);
    const loaded = Array.isArray(response) ? response : [];
    groups.value = loaded;
    if (groupsLoaded.value) {
      const available = new Set(loaded.map((group) => group.prefix));
      selectedPrefixes.value = selectedPrefixes.value.filter((prefix) => available.has(prefix));
    }
    groupsLoaded.value = true;
  } catch (reason) {
    error.value = String(reason);
  }
}

async function exportAll(): Promise<void> {
  const root = projectRoot.value;
  if (!root || noneSelected.value) return;
  busy.value = true;
  error.value = "";
  try {
    const bundle = await exportBundle({ project_root: root, lang: state.lang, prefixes: exportPrefixes() });
    result.value = bundle;
    const first = files.value[0];
    if (first) selectedKey.value = first.key;
    toast(t("exportDone", bundle.files.length));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function exportOne(file: ArtifactInfo): Promise<void> {
  const root = projectRoot.value;
  if (!root || noneSelected.value) return;
  busy.value = true;
  error.value = "";
  try {
    const info = await exportArtifact({
      project_root: root,
      key: file.key,
      lang: state.lang,
      prefixes: exportPrefixes(),
    });
    if (result.value) {
      result.value = {
        ...result.value,
        files: result.value.files.map((item) => (item.key === info.key ? info : item)),
      };
    }
    selectedKey.value = info.key;
    toast(t("exportOneDone", labelOf(info.key), directoryOf(info)));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function openFolder(directory: string): Promise<void> {
  if (!directory) return;
  try {
    await openPath(directory);
  } catch (reason) {
    error.value = String(reason);
  }
}

async function copyCurrent(): Promise<void> {
  if (!current.value?.preview) return;
  await copyText(current.value.preview);
  toast(t("toastCopied"));
}

onMounted(() => {
  void refresh();
  void loadGroups();
});
</script>

<template>
  <div class="backdrop" @click.self="state.exportOpen = false">
    <div class="modal-sheet" role="dialog" aria-modal="true" :aria-label="t('exportTitle')">
      <div class="modal-head">
        <div>
          <div class="modal-title">{{ t("exportTitle") }}</div>
          <div class="section-note">{{ t("exportDesc") }}</div>
        </div>
        <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="state.exportOpen = false"><Icon name="close" :size="15" /></button>
      </div>
      <div class="modal-body">
        <div class="export-scope">
          <div class="export-scope-head">
            <span class="export-prefix-title">{{ t("exportScopeTitle") }}</span>
            <div class="seg-tabs export-scope-tabs">
              <button type="button" class="seg-tab" :class="{ active: scopeMode === 'all' }" @click="scopeMode = 'all'">{{ t("exportScopeAll") }}</button>
              <button type="button" class="seg-tab" :class="{ active: scopeMode === 'prefix' }" @click="scopeMode = 'prefix'">{{ t("exportScopePrefix") }}</button>
            </div>
            <span class="section-note export-scope-summary">{{ scopeSummary }}</span>
          </div>
          <div v-if="scopeMode === 'prefix'" class="export-prefix-panel">
            <div class="export-prefix-head">
              <span class="section-note">{{ t("exportPrefixSelected", selectedGroupCount, groups.length) }}</span>
              <input
                v-model="groupQuery"
                class="input export-prefix-search"
                type="search"
                :placeholder="t('exportPrefixSearch')"
                :aria-label="t('exportPrefixSearch')"
              />
              <div class="export-prefix-actions">
                <button class="btn btn-sm" :disabled="!groups.length || allGroupsSelected" @click="selectAllGroups()">{{ t("exportPrefixAll") }}</button>
                <button class="btn btn-sm" :disabled="!selectedPrefixes.length" @click="clearGroups()">{{ t("exportPrefixClear") }}</button>
              </div>
            </div>
            <div class="export-prefix-list">
              <button
                v-for="group in filteredGroups"
                :key="group.prefix || '__none__'"
                type="button"
                class="semantic-table-chip"
                :class="{ active: selectedPrefixes.includes(group.prefix) }"
                :aria-pressed="selectedPrefixes.includes(group.prefix)"
                @click="toggleGroup(group.prefix)"
              >
                <span class="semantic-check" aria-hidden="true"></span>
                <span :class="{ mono: Boolean(group.prefix) }">{{ groupLabel(group) }}</span>
                <span class="section-note">{{ t("exportPrefixGroupCount", group.tables, group.fields) }}</span>
              </button>
              <span v-if="!filteredGroups.length" class="section-note">{{ t("exportPrefixNoMatch") }}</span>
            </div>
            <p v-if="noneSelected" class="section-note export-prefix-empty">{{ t("exportPrefixEmpty") }}</p>
          </div>
        </div>

        <div v-if="hasResult" class="export-dest">
          <div class="export-dest-head">{{ t("exportDestTitle") }}</div>
          <div class="export-dest-row">
            <span class="export-dest-label mono">report/</span>
            <span class="mono export-dest-path">{{ reportDir }}</span>
            <button class="btn btn-sm" :disabled="!reportDir" @click="openFolder(reportDir)">{{ t("exportOpenFolder") }}</button>
          </div>
          <div class="section-note export-dest-note">{{ t("exportDestReport") }}</div>
          <div class="export-dest-row">
            <span class="export-dest-label mono">knowledge/</span>
            <span class="mono export-dest-path">{{ knowledgeDir }}</span>
            <button class="btn btn-sm" :disabled="!knowledgeDir" @click="openFolder(knowledgeDir)">{{ t("exportOpenFolder") }}</button>
          </div>
          <div class="section-note export-dest-note">{{ t("exportDestKnowledge") }}</div>
        </div>
        <div v-else class="section-note export-dest-pending">{{ t("exportDestPending") }}</div>

        <div class="export-split" style="grid-template-columns: 320px 1fr">
          <div class="export-sidebar">
            <div style="font-size: 12px; font-weight: 600; margin: 2px 0 4px">
              {{ t("exportFilesTitle") }}
            </div>
            <div class="section-note">{{ t("exportAllFiles", files.length) }}</div>
            <div class="section-note" style="margin-bottom: 8px">{{ t("exportFilesHint") }}</div>
            <div
              v-for="file in files"
              :key="file.key"
              class="export-file-row"
              :class="{ active: current?.key === file.key }"
              @click="selectedKey = file.key"
            >
              <span class="export-file-main">
                <span class="mono export-folder-tag" :class="{ knowledge: file.group === 'knowledge' }">{{ folderOf(file) }}</span>
                <span class="export-file-name">{{ labelOf(file.key) }}</span>
                <span class="mono tabular export-file-size">
                  {{ file.exists ? `${(file.bytes / 1024).toFixed(1)} KB` : t("exportMissing") }}
                </span>
              </span>
              <button
                type="button"
                class="btn btn-sm export-row-btn"
                :disabled="busy || noneSelected"
                @click.stop="exportOne(file)"
              >
                {{ t("exportOne") }}
              </button>
            </div>
            <div v-if="!files.length" class="section-note" style="padding: 8px 2px">{{ t("exportEmpty") }}</div>
          </div>

          <div class="code-well" style="display: flex; flex-direction: column; min-height: 340px">
            <div class="code-well-head">
              <span class="mono" style="font-weight: 600">{{ current?.relative ?? t("exportSelect") }}</span>
              <div style="display: flex; gap: 6px">
                <button class="btn btn-sm" :disabled="!current" @click="openFolder(directoryOf(current))">{{ t("exportOpenDir") }}</button>
                <button class="btn btn-sm" :disabled="!current?.preview" @click="copyCurrent()">{{ t("exportCopy") }}</button>
              </div>
            </div>
            <VimViewer
              :text="current?.preview"
              :filename="current?.relative"
              :placeholder="t('exportEmpty')"
              max-height="430px"
              style="flex: 1"
            />
          </div>
        </div>

        <p v-if="error" class="section-note" style="color: var(--issue); margin-top: 10px">{{ error }}</p>


        <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-top: 14px">
          <span class="mono section-note">{{ projectRoot }}</span>
          <div style="display: flex; gap: 8px">
            <button class="btn" :disabled="busy" @click="refresh()">{{ t("exportRefresh") }}</button>
            <button class="btn btn-primary" :disabled="busy || noneSelected" @click="exportAll()">{{ t("exportAll") }}</button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>


<style scoped>
.export-scope {
  margin-bottom: 12px;
}
.export-scope-head {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.export-scope-tabs {
  margin: 0;
}
.export-scope-summary {
  font-weight: 600;
  color: var(--ink-1);
}
.export-file-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 5px 8px;
  border-radius: var(--r-sm);
  border: 1px solid transparent;
  cursor: pointer;
}
.export-file-row:hover {
  background: var(--bg-hover);
}
.export-file-row.active {
  background: var(--bg-sheet);
  border-color: var(--line-well);
}
.export-file-main {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  flex: 1;
  font-size: 11.5px;
}
.export-file-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.export-file-size {
  flex: none;
  font-size: 10.5px;
  color: var(--ink-3);
}
.export-row-btn {
  flex: none;
  font-size: 11px;
  padding: 3px 8px;
}
.export-dest {
  margin-top: 14px;
  padding: 10px 12px;
  border: 1px solid var(--line-well);
  border-radius: var(--r-md);
  background: var(--bg-well);
}
.export-dest-head {
  font-size: 12.5px;
  font-weight: 600;
  margin-bottom: 4px;
}
.export-dest-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 4px;
}
.export-dest-label {
  flex: none;
  font-weight: 600;
}
.export-dest-path {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.export-dest-note {
  margin: 2px 0 6px;
}
.export-dest-pending {
  margin: 10px 0 2px;
}
</style>