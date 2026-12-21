<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import { useModal } from "./useModal";
import { aiLineageAnalyze, type AiLineageView } from "./api";
import { aiConfig, lineageEnabled, state, t, toast } from "./state";

interface InputFile {
  id: number;
  name: string;
  content: string;
}

const MAX_FILES = 12;
const MAX_FILE_BYTES = 1024 * 1024;

const files = ref<InputFile[]>([]);
const busy = ref(false);
const error = ref("");
const result = ref<AiLineageView | null>(null);
let nextId = 1;
let runToken = 0;

const picker = ref<HTMLInputElement | null>(null);
const clearEl = ref<HTMLElement | null>(null);
const clearOpen = ref(false);
const pasteName = ref("");
const pasteContent = ref("");

const clearModal = useModal({
  open: clearOpen,
  container: clearEl,
  onClose: () => {
    clearOpen.value = false;
  },
});

const providerReady = computed(() => Boolean(aiConfig.value && aiConfig.value.kind !== "disabled"));

const providerText = computed(() => t(`aiKind_${aiConfig.value?.kind ?? "disabled"}`));

const totalKb = computed(() => {
  const chars = files.value.reduce((sum, file) => sum + file.content.length, 0);
  return (chars / 1024).toFixed(1);
});

const runHint = computed(() => {
  if (!files.value.length) return "";
  return t("lineageRunBarHint", files.value.length, totalKb.value, providerText.value);
});

function openSettings(): void {
  state.settingsOpen = true;
}

function clearResult(): void {
  result.value = null;
}

function skippedItem(name: string, reasonKey: string, ...args: unknown[]): string {
  return t("lineageSkippedItem", name, t(reasonKey, ...args));
}

function readFileText(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(typeof reader.result === "string" ? reader.result : "");
    reader.onerror = () => reject(reader.error ?? new Error("read failed"));
    reader.readAsText(file);
  });
}

async function onPick(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement;
  const picked = [...(input.files ?? [])];
  input.value = "";
  error.value = "";
  const skipped: string[] = [];
  for (const [index, file] of picked.entries()) {
    if (files.value.length >= MAX_FILES) {
      for (const rest of picked.slice(index)) {
        skipped.push(skippedItem(rest.name, "lineageSkipReasonTooMany", MAX_FILES));
      }
      break;
    }
    if (file.size > MAX_FILE_BYTES) {
      skipped.push(skippedItem(file.name, "lineageSkipReasonTooLarge"));
      continue;
    }
    let content = "";
    try {
      content = await readFileText(file);
    } catch {
      skipped.push(skippedItem(file.name, "lineageSkipReasonReadFailed"));
      continue;
    }
    if (!content.trim()) {
      skipped.push(skippedItem(file.name, "lineageSkipReasonEmpty"));
      continue;
    }
    files.value.push({ id: nextId++, name: file.name, content });
  }
  if (skipped.length) {
    error.value = t("lineageSkippedSummary", skipped.length, skipped.join(t("lineageSkippedJoin")));
  }
  clearResult();
}

function addPasted(): void {
  const content = pasteContent.value.trim();
  if (!content) {
    error.value = t("lineagePasteEmpty");
    return;
  }
  if (files.value.length >= MAX_FILES) {
    error.value = t("lineageTooManyFiles", MAX_FILES);
    return;
  }
  error.value = "";
  const name = pasteName.value.trim() || t("lineagePasteDefaultName");
  files.value.push({ id: nextId++, name, content });
  pasteName.value = "";
  pasteContent.value = "";
  clearResult();
}

function removeFile(id: number): void {
  files.value = files.value.filter((file) => file.id !== id);
  clearResult();
}

function requestClearFiles(): void {
  if (!files.value.length) return;
  clearOpen.value = true;
}

function confirmClearFiles(): void {
  clearOpen.value = false;
  files.value = [];
  clearResult();
}

async function analyze(): Promise<void> {
  if (busy.value) return;
  error.value = "";
  if (!files.value.length) return;
  if (!providerReady.value) {
    error.value = t("lineageNoProvider");
    return;
  }
  runToken += 1;
  const token = runToken;
  busy.value = true;
  state.busy = "lineage";
  result.value = null;
  try {
    const view = await aiLineageAnalyze({
      files: files.value.map((file) => ({ name: file.name, content: file.content })),
    });
    if (token !== runToken) return;
    result.value = view;
    toast(t("lineageDone", view.edges.length));
  } catch (reason) {
    if (token !== runToken) return;
    error.value = String(reason);
  } finally {
    if (token === runToken) {
      busy.value = false;
      if (state.busy === "lineage") state.busy = "";
    }
  }
}

function cancelAnalyze(): void {
  if (!busy.value) return;
  runToken += 1;
  busy.value = false;
  if (state.busy === "lineage") state.busy = "";
}

function providerLabel(code: string): string {
  return t(`aiKind_${code}`);
}

function relationLabel(value: string): string {
  const raw = value.trim();
  if (!raw) return "—";
  const key = `lineageRelation_${raw.toLowerCase()}`;
  const text = t(key);
  return text === key ? raw : text;
}

function roleLabel(value: string): string {
  const raw = value.trim();
  if (!raw) return "—";
  const key = `lineageRole_${raw.toLowerCase()}`;
  const text = t(key);
  return text === key ? raw : text;
}

function confidenceText(value: number | null): string {
  if (value === null || Number.isNaN(value)) return "—";
  return `${Math.round(value * 100)}%`;
}

function mdCell(text: string): string {
  return text.replace(/\|/g, "\\|").replace(/\r?\n/g, "<br>");
}

async function copyMarkdown(): Promise<void> {
  const data = result.value;
  if (!data) return;
  const rows = data.edges.map((edge) =>
    [edge.source, edge.relation, edge.target, edge.evidence, confidenceText(edge.confidence)]
      .map((cell) => mdCell(cell))
      .join(" | "),
  );
  const header = [
    t("lineageColSource"),
    t("lineageColRelation"),
    t("lineageColTarget"),
    t("lineageColEvidence"),
    t("lineageColConfidence"),
  ];
  const lines = [
    `# ${t("lineageTitle")}`,
    "",
    data.summary,
    "",
    `## ${t("lineageEdgesTitle", data.edges.length)}`,
    "",
    `| ${header.join(" | ")} |`,
    `| ${header.map(() => "---").join(" | ")} |`,
    ...rows.map((row) => `| ${row} |`),
  ];
  if (data.warnings.length) {
    lines.push("", `## ${t("lineageWarningsTitle")}`, ...data.warnings.map((item) => `- ${item}`));
  }
  await copyText(lines.join("\n"));
  toast(t("toastCopied"));
}
</script>

<template>
  <div class="canvas-container fluid-wide lineage-page">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("lineageTitle") }}</h1>
        <p class="page-subtitle">{{ t("lineageDesc") }}</p>
      </div>
    </div>

    <section v-if="!lineageEnabled" class="lineage-notice">
      <div>
        <strong>{{ t("lineageDisabledTitle") }}</strong>
        <p class="section-note">{{ t("lineageDisabledDesc") }}</p>
      </div>
      <button class="btn btn-sm btn-teal" type="button" @click="openSettings">
        {{ t("lineageOpenSettings") }}
      </button>
    </section>

    <section v-else-if="!providerReady" class="lineage-notice">
      <div>
        <strong>{{ t("lineageProviderMissingTitle") }}</strong>
        <p class="section-note">{{ t("lineageProviderMissing") }}</p>
      </div>
      <button class="btn btn-sm btn-teal" type="button" @click="openSettings">
        {{ t("lineageOpenSettings") }}
      </button>
    </section>

    <div v-else class="lineage-grid">
      <section class="lineage-card">
        <div class="lineage-card-head">
          <div>
            <h2 class="section-title">{{ t("lineageFilesTitle") }}</h2>
            <p class="section-note">{{ t("lineageFilesHint") }}</p>
          </div>
          <div class="lineage-file-actions">
            <input
              ref="picker"
              class="lineage-file-input"
              type="file"
              multiple
              accept=".sql,.txt,.md,.csv,.json,.xml,.yaml,.yml,.prc,.fnc,.trg,.ddl"
              @change="onPick"
            />
            <button class="btn btn-sm" type="button" :disabled="busy" @click="picker?.click()">
              <Icon name="file" :size="13" />
              <span>{{ t("lineagePickFiles") }}</span>
            </button>
            <button
              v-if="files.length"
              class="btn btn-sm btn-quiet"
              type="button"
              :disabled="busy"
              @click="requestClearFiles"
            >
              {{ t("lineageClearFiles") }}
            </button>
          </div>
        </div>
        <p v-if="aiConfig" class="section-note lineage-provider-line">
          {{ t("lineageProviderCurrent", t(`aiKind_${aiConfig.kind}`), aiConfig.model ?? "—") }}
        </p>
        <div v-if="files.length" class="lineage-file-list">
          <div v-for="file in files" :key="file.id" class="lineage-file-chip">
            <span class="mono lineage-file-name">{{ file.name }}</span>
            <span class="section-note">{{ t("lineageFileChars", file.content.length) }}</span>
            <button
              type="button"
              class="btn btn-sm btn-quiet"
              :disabled="busy"
              :aria-label="`${t('lineageRemoveFile')} ${file.name}`"
              @click="removeFile(file.id)"
            >
              <Icon name="close" :size="12" />
            </button>
          </div>
        </div>
        <p v-else class="section-note lineage-file-empty">{{ t("lineageNeedFiles") }}</p>
        <div class="lineage-paste">
          <input
            v-model="pasteName"
            class="input"
            type="text"
            :placeholder="t('lineagePasteName')"
            :aria-label="t('lineagePasteName')"
            :disabled="busy"
          />
          <textarea
            v-model="pasteContent"
            class="input lineage-paste-area"
            rows="5"
            :placeholder="t('lineagePastePlaceholder')"
            :aria-label="t('lineagePastePlaceholder')"
            :disabled="busy"
          ></textarea>
          <div class="lineage-paste-foot">
            <button
              class="btn btn-sm"
              type="button"
              :disabled="busy || !pasteContent.trim()"
              @click="addPasted"
            >
              {{ t("lineageAddPaste") }}
            </button>
          </div>
        </div>
        <p v-if="error" class="section-note lineage-error" role="alert">
          <Icon name="alert" :size="13" />
          <span>{{ error }}</span>
        </p>
        <div class="lineage-run-bar">
          <p v-if="runHint" class="lineage-run-hint" role="status">{{ runHint }}</p>
          <span v-else class="lineage-run-hint"></span>
          <button
            class="btn btn-teal"
            type="button"
            :disabled="busy || !files.length"
            @click="analyze"
          >
            <Icon :name="busy ? 'scan' : 'play'" :size="13" />
            <span>{{ busy ? t("lineageAnalyzing") : t("lineageAnalyze") }}</span>
          </button>
        </div>
      </section>

      <section class="lineage-card lineage-result-card">
        <div v-if="busy" class="lineage-loading" role="status">
          <Icon name="scan" :size="22" />
          <strong>{{ t("lineageAnalyzing") }}</strong>
          <p class="lineage-loading-desc">{{ t("lineageLoadingDesc") }}</p>
          <button class="btn btn-sm" type="button" @click="cancelAnalyze">
            <Icon name="close" :size="12" />
            <span>{{ t("lineageCancel") }}</span>
          </button>
        </div>
        <div v-else-if="!result" class="lineage-empty">
          <Icon name="link" :size="22" />
          <strong>{{ t("lineageEmptyTitle") }}</strong>
          <p class="section-note">{{ t("lineageEmptyDesc") }}</p>
        </div>
        <template v-else>
          <div class="lineage-result-head">
            <div>
              <h2 class="section-title">{{ t("lineageSummaryTitle") }}</h2>
              <p class="lineage-summary">{{ result.summary }}</p>
            </div>
            <button class="btn btn-sm" type="button" @click="copyMarkdown">
              <Icon name="copy" :size="12" />
              <span>{{ t("lineageCopyMarkdown") }}</span>
            </button>
          </div>
          <div class="lineage-result-meta">
            <span class="badge">{{ t("lineageFilesAnalyzed", result.files.length) }}</span>
            <span class="badge">{{ t("lineageResultBy", providerLabel(result.provider), result.model) }}</span>
            <span v-if="result.truncated" class="badge issue">{{ t("lineageTruncated") }}</span>
          </div>
          <section class="lineage-block">
            <h3 class="lineage-block-title">{{ t("lineageEdgesTitle", result.edges.length) }}</h3>
            <p v-if="!result.edges.length" class="section-note">{{ t("lineageEmptyEdges") }}</p>
            <div v-else class="table-wrap lineage-table-wrap">
              <table class="precision-table lineage-table">
                <thead>
                  <tr>
                    <th>{{ t("lineageColSource") }}</th>
                    <th>{{ t("lineageColRelation") }}</th>
                    <th>{{ t("lineageColTarget") }}</th>
                    <th>{{ t("lineageColEvidence") }}</th>
                    <th>{{ t("lineageColConfidence") }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="(edge, index) in result.edges" :key="index" class="lineage-edge-row">
                    <td class="mono">
                      {{ edge.source || "—" }}
                      <span v-if="edge.note" class="section-note lineage-note">{{ edge.note }}</span>
                    </td>
                    <td><span class="badge lineage-relation">{{ relationLabel(edge.relation) }}</span></td>
                    <td class="mono">{{ edge.target || "—" }}</td>
                    <td class="lineage-evidence">{{ edge.evidence || "—" }}</td>
                    <td class="tabular">{{ confidenceText(edge.confidence) }}</td>
                  </tr>
                </tbody>
              </table>
            </div>
          </section>
          <section v-if="result.nodes.length" class="lineage-block">
            <h3 class="lineage-block-title">{{ t("lineageNodesTitle", result.nodes.length) }}</h3>
            <div class="lineage-node-list">
              <div v-for="node in result.nodes" :key="node.name" class="lineage-node">
                <span class="mono">{{ node.name }}</span>
                <span class="badge">{{ roleLabel(node.role) }}</span>
                <span v-if="node.note" class="section-note">{{ node.note }}</span>
              </div>
            </div>
          </section>
          <section v-if="result.warnings.length" class="lineage-block">
            <h3 class="lineage-block-title">{{ t("lineageWarningsTitle") }}</h3>
            <ul class="lineage-warnings">
              <li v-for="(item, index) in result.warnings" :key="index">{{ item }}</li>
            </ul>
          </section>
          <p class="section-note lineage-files-meta">
            {{ result.files.map((file) => `${file.name}${file.truncated ? " *" : ""}`).join(" · ") }}
          </p>
        </template>
      </section>
    </div>

    <div v-if="clearOpen" class="backdrop" @click.self="clearModal.closeFromOverlay()">
      <div
        ref="clearEl"
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        aria-describedby="lineage-clear-body"
        :aria-label="t('lineageClearConfirmTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("lineageClearConfirmTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="clearModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p id="lineage-clear-body">{{ t("lineageClearConfirmBody", files.length) }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" @click="clearModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-danger" @click="confirmClearFiles">{{ t("lineageClearConfirm") }}</button>
        </div>
      </div>
    </div>
  </div>
</template>
