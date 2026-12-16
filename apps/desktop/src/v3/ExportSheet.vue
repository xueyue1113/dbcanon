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

const track = ref<"human" | "ai">("human");
const selectedKey = ref("");
const busy = ref(false);
const error = ref("");
const result = ref<ExportBundleResult | null>(null);
const groups = ref<ExportPrefixGroup[]>([]);
const selectedPrefixes = ref<string[]>([]);
const groupsLoaded = ref(false);
const groupQuery = ref("");

const files = computed(() => (result.value?.files ?? []).filter((file) => file.group === track.value));

const current = computed(() => files.value.find((file) => file.key === selectedKey.value) ?? files.value[0] ?? null);

const labelOf = (key: string): string => t(`artifact_${key}`);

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

const noneSelected = computed(() => groups.value.length > 0 && selectedGroupCount.value === 0);

function exportPrefixes(): string[] | null {
  if (!groups.value.length || allGroupsSelected.value) return null;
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
    if (!groupsLoaded.value) {
      selectedPrefixes.value = loaded.map((group) => group.prefix);
      groupsLoaded.value = true;
    } else {
      const available = new Set(loaded.map((group) => group.prefix));
      selectedPrefixes.value = selectedPrefixes.value.filter((prefix) => available.has(prefix));
    }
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
    toast(t("exportOneDone", labelOf(info.key)));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function openDirectory(): Promise<void> {
  if (!current.value) return;
  const separator = current.value.path.includes("\\") ? "\\" : "/";
  const directory = current.value.path.split(separator).slice(0, -1).join(separator);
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
        <div class="export-prefix-panel">
          <div class="export-prefix-head">
            <span class="export-prefix-title">{{ t("exportPrefixTitle") }}</span>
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

        <div class="seg-tabs" style="max-width: 460px; margin-bottom: 12px">
          <button class="seg-tab" :class="{ active: track === 'human' }" @click="track = 'human'">{{ t("exportHuman") }}</button>
          <button class="seg-tab" :class="{ active: track === 'ai' }" @click="track = 'ai'">{{ t("exportAi") }}</button>
        </div>

        <div class="export-split" style="grid-template-columns: 320px 1fr">
          <div class="export-sidebar">
            <div style="font-size: 12px; font-weight: 600; margin: 2px 0 6px">
              {{ track === "human" ? t("exportHumanDesc") : t("exportAiDesc") }}
            </div>
            <div style="font-size: 12px; font-weight: 600; margin: 8px 0 4px" class="mono">
              {{ track === "human" ? "report/" : "knowledge/" }}
            </div>
            <button
              v-for="file in files"
              :key="file.key"
              class="export-file-btn"
              :class="{ active: current?.key === file.key }"
              @click="selectedKey = file.key"
            >
              <span style="display: flex; align-items: center; justify-content: space-between; gap: 8px">
                <span>{{ labelOf(file.key) }}</span>
                <span class="mono tabular" style="font-size: 10.5px; color: var(--ink-3)">
                  {{ file.exists ? `${(file.bytes / 1024).toFixed(1)} KB` : t("exportMissing") }}
                </span>
              </span>
            </button>
            <div v-if="!files.length" class="section-note" style="padding: 8px 2px">{{ t("exportEmpty") }}</div>
          </div>

          <div class="code-well" style="display: flex; flex-direction: column; min-height: 340px">
            <div class="code-well-head">
              <span class="mono" style="font-weight: 600">{{ current?.relative ?? t("exportSelect") }}</span>
              <div style="display: flex; gap: 6px">
                <button class="btn btn-sm" :disabled="!current || noneSelected" @click="current && exportOne(current)">{{ t("exportOne") }}</button>
                <button class="btn btn-sm" :disabled="!current" @click="openDirectory()">{{ t("exportOpenDir") }}</button>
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
          <span class="mono section-note">{{ result?.directory ?? projectRoot }}</span>
          <div style="display: flex; gap: 8px">
            <button class="btn" :disabled="busy" @click="refresh()">{{ t("exportRefresh") }}</button>
            <button class="btn btn-primary" :disabled="busy || noneSelected" @click="exportAll()">{{ t("exportAll") }}</button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
