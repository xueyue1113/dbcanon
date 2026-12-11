<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import { exportReport, loadRegistry, publishDictionary } from "../api";
import { inventory, loadInventory, projectRoot, state, t, toast } from "./state";

const track = ref<"human" | "ai">("human");
const selected = ref("");
const busy = ref(false);
const error = ref("");

const files = computed(() => (inventory.value?.files ?? []).filter((file) => file.group === (track.value === "human" ? "report" : "knowledge")));

const current = computed(() => files.value.find((file) => file.path === selected.value) ?? files.value[0] ?? null);

const humanStubs = [
  { name: "dictionary.html", note: "exportNotWired" },
  { name: "remediation.md", note: "exportNotWired" },
  { name: "field-inventory.csv", note: "exportNotWired" },
];

async function publish(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  busy.value = true;
  try {
    const result = await publishDictionary(root);
    await loadRegistry(root);
    await loadInventory();
    toast(t("published", result.files.length));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function report(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  busy.value = true;
  try {
    const result = await exportReport(root);
    await loadInventory();
    toast(result.directory);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function copyCurrent(): Promise<void> {
  if (!current.value?.preview) return;
  await copyText(current.value.preview);
  toast(t("toastCopied"));
}

onMounted(() => {
  void loadInventory();
});
</script>

<template>
  <div class="backdrop" @click.self="state.exportOpen = false">
    <div class="modal-sheet">
      <div class="modal-head">
        <div>
          <div class="modal-title">{{ t("exportTitle") }}</div>
          <div class="section-note">{{ t("exportDesc") }}</div>
        </div>
        <button class="btn btn-sm" @click="state.exportOpen = false"><Icon name="close" :size="15" /></button>
      </div>
      <div class="modal-body">
        <div class="seg-tabs" style="max-width: 460px; margin-bottom: 12px">
          <button class="seg-tab" :class="{ active: track === 'human' }" @click="track = 'human'">{{ t("exportHuman") }}</button>
          <button class="seg-tab" :class="{ active: track === 'ai' }" @click="track = 'ai'">{{ t("exportAi") }}</button>
        </div>

        <div class="export-split" style="grid-template-columns: 280px 1fr">
          <div class="export-sidebar">
            <template v-if="track === 'human'">
              <div style="font-size: 12px; font-weight: 600; margin: 2px 0 6px">{{ t("exportHumanDesc") }}</div>
              <div v-for="stub in humanStubs" :key="stub.name" class="export-file-btn" style="opacity: 0.55; cursor: not-allowed">
                {{ stub.name }}
              </div>
              <p class="section-note" style="margin: 8px 2px">{{ t("exportNotWired") }}</p>
            </template>
            <template v-else>
              <div style="font-size: 12px; font-weight: 600; margin: 2px 0 6px">{{ t("exportAiDesc") }}</div>
            </template>
            <div style="font-size: 12px; font-weight: 600; margin: 12px 0 4px">{{ track === "human" ? "report/" : "knowledge/" }}</div>
            <button
              v-for="file in files"
              :key="file.path"
              class="export-file-btn"
              :class="{ active: current?.path === file.path }"
              @click="selected = file.path"
            >
              {{ file.path }}
            </button>
            <div v-if="!files.length" class="section-note" style="padding: 8px 2px">{{ t("exportNoFiles") }}</div>
          </div>

          <div class="code-well" style="display: flex; flex-direction: column; min-height: 320px">
            <div class="code-well-head">
              <span class="mono" style="font-weight: 600">{{ current?.path ?? t("exportSelect") }}</span>
              <div style="display: flex; gap: 6px">
                <span v-if="current" class="mono tabular" style="font-size: 11.5px; color: var(--ink-3)">{{ current.bytes.toLocaleString("en-US") }} B</span>
                <button class="btn btn-sm" :disabled="!current" @click="copyCurrent()">{{ t("exportCopy") }}</button>
              </div>
            </div>
            <pre class="code-pre" style="flex: 1; max-height: 420px">{{ current?.preview ?? t("exportSelect") }}</pre>
          </div>
        </div>

        <p v-if="error" class="section-note" style="color: var(--issue); margin-top: 10px">{{ error }}</p>

        <div style="display: flex; justify-content: flex-end; gap: 8px; margin-top: 14px">
          <button class="btn" :disabled="busy" @click="report()">{{ t("exportReport") }}</button>
          <button class="btn btn-primary" :disabled="busy" @click="publish()">{{ t("exportPublish") }}</button>
        </div>
      </div>
    </div>
  </div>
</template>
