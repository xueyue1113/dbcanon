<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  autoUpdateIntervalMs,
  checkUpdate,
  installUpdate,
  restartApp,
  type UpdateCheck,
} from "../lib/update";
import { prefs, savePrefs, state, t } from "./state";
import { formatDate } from "./time";

const visible = ref(false);
const installing = ref(false);
const installed = ref(false);
const info = ref<UpdateCheck | null>(null);
const error = ref("");
const dismissed = ref<string | null>(null);
let disposed = false;
let timer: number | null = null;

function clearTimer(): void {
  if (timer !== null) {
    window.clearTimeout(timer);
    timer = null;
  }
}

function schedule(): void {
  clearTimer();
  if (disposed || !prefs.autoUpdateCheck) return;
  timer = window.setTimeout(() => {
    timer = null;
    void autoCheck().finally(() => schedule());
  }, autoUpdateIntervalMs(prefs.autoUpdateInterval));
}

async function autoCheck(): Promise<void> {
  if (!prefs.autoUpdateCheck) return;
  try {
    const result = await checkUpdate();
    if (disposed || !prefs.autoUpdateCheck || !result?.available || !result.latest) return;
    if (dismissed.value === result.latest || prefs.dismissedUpdate === result.latest) return;
    info.value = result;
    error.value = "";
    visible.value = true;
  } catch {
    return;
  }
}

function later(): void {
  if (installing.value) return;
  const version = info.value?.latest;
  if (version) savePrefs({ dismissedUpdate: version });
  dismissed.value = version ?? null;
  visible.value = false;
  error.value = "";
}

async function install(): Promise<void> {
  if (installing.value) return;
  installing.value = true;
  error.value = "";
  try {
    await installUpdate();
    installed.value = true;
  } catch (reason) {
    installing.value = false;
    error.value = `${t("updatePromptFailPrefix")}: ${String(reason)}`;
  }
}

onMounted(() => {
  if (prefs.autoUpdateCheck) {
    void autoCheck().finally(() => schedule());
  }
});

watch(
  () => prefs.autoUpdateCheck,
  (enabled) => {
    clearTimer();
    if (enabled && !disposed) {
      void autoCheck().finally(() => schedule());
    }
  },
);

watch(
  () => prefs.autoUpdateInterval,
  () => {
    if (prefs.autoUpdateCheck) schedule();
  },
);

onBeforeUnmount(() => {
  disposed = true;
  clearTimer();
});
</script>

<template>
  <div v-if="visible && info" class="backdrop update-backdrop">
    <div class="modal-sheet update-notice" role="dialog" aria-modal="true" aria-labelledby="update-notice-title">
      <div class="modal-head update-head">
        <img class="update-logo" src="/logo.png" alt="" />
        <div style="min-width: 0">
          <div id="update-notice-title" class="modal-title">
            {{ t("updatePromptTitle", info.latest) }}
          </div>
          <div class="section-note">
            {{ t("updatePromptVersion", info.current, info.latest) }}
          </div>
        </div>
      </div>
      <div class="modal-body update-body">
        <p v-if="info.published" class="mono section-note" style="margin: 0 0 10px">
          {{ t("settingUpdatePublished", formatDate(info.published, state.lang)) }}
        </p>
        <div v-if="info.notes" class="update-notes">{{ info.notes }}</div>
        <p v-if="installed" class="section-note update-hint">{{ t("updateInstalledHint") }}</p>
        <p v-else class="section-note update-hint">{{ t("updatePromptHint") }}</p>
        <p v-if="error" class="section-note update-error">{{ error }}</p>
        <div v-if="installed" class="update-actions">
          <button class="btn" @click="later()">{{ t("updateRestartLater") }}</button>
          <button class="btn btn-teal" @click="restartApp()">{{ t("updateRestartNow") }}</button>
        </div>
        <div v-else class="update-actions">
          <button class="btn" :disabled="installing" @click="later()">{{ t("updatePromptLater") }}</button>
          <button class="btn btn-teal" :disabled="installing" @click="install()">
            {{ installing ? t("updatePromptInstallingNow") : t("settingUpdateInstall") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
