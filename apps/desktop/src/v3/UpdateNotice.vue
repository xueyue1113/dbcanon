<script lang="ts">
import { ref } from "vue";
import type { UpdateCheck } from "../lib/update";

export const updateFlow = {
  installing: ref(false),
  installed: ref(false),
  notice: ref<UpdateCheck | null>(null),
  postponed: ref<string | null>(null),
};
</script>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch } from "vue";
import Icon from "./Icon.vue";
import { useModal } from "./useModal";
import {
  autoUpdateIntervalMs,
  checkUpdate,
  installUpdate,
  restartApp,
} from "../lib/update";
import { prefs, savePrefs, state, t } from "./state";
import { formatDate } from "./time";

const noticeEl = ref<HTMLElement | null>(null);
const error = ref("");
const restarting = ref(false);
let disposed = false;
let timer: number | null = null;

const notice = computed(() => updateFlow.notice.value);
const installing = computed(() => updateFlow.installing.value);
const installed = computed(() => updateFlow.installed.value);
const visible = computed(() => notice.value !== null);

const noticeModal = useModal({
  open: visible,
  container: noticeEl,
  busy: installing,
  onClose: () => postpone(),
});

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
    if (updateFlow.postponed.value === result.latest || prefs.dismissedUpdate === result.latest) return;
    updateFlow.notice.value = result;
    error.value = "";
  } catch {
    return;
  }
}

function postpone(): void {
  if (installing.value) return;
  const version = notice.value?.latest;
  if (version) updateFlow.postponed.value = version;
  updateFlow.notice.value = null;
  error.value = "";
}

function ignore(): void {
  if (installing.value) return;
  const version = notice.value?.latest;
  if (version) savePrefs({ dismissedUpdate: version });
  updateFlow.notice.value = null;
  error.value = "";
}

async function install(): Promise<void> {
  if (installing.value) return;
  updateFlow.installing.value = true;
  error.value = "";
  try {
    await installUpdate();
    updateFlow.installed.value = true;
  } catch (reason) {
    error.value = `${t("updatePromptFailPrefix")}: ${String(reason)}`;
  } finally {
    updateFlow.installing.value = false;
  }
}

async function handleRestart(): Promise<void> {
  if (restarting.value) return;
  restarting.value = true;
  error.value = "";
  try {
    await restartApp();
  } catch (reason) {
    error.value = String(reason);
    restarting.value = false;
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
  <div v-if="visible" class="backdrop update-backdrop" @click.self="noticeModal.closeFromOverlay()">
    <div
      ref="noticeEl"
      class="modal-sheet update-notice"
      role="dialog"
      aria-modal="true"
      aria-labelledby="update-notice-title"
    >
      <div class="modal-head update-head">
        <img class="update-logo" src="/logo.png" alt="" />
        <div class="update-head-main">
          <div id="update-notice-title" class="modal-title">
            {{ t("updatePromptTitle", notice?.latest) }}
          </div>
          <div class="section-note">
            {{ t("updatePromptVersion", notice?.current, notice?.latest) }}
          </div>
        </div>
      </div>
      <div class="modal-body update-body">
        <p v-if="notice?.published" class="mono section-note update-published">
          {{ t("settingUpdatePublished", formatDate(notice?.published ?? "", state.lang)) }}
        </p>
        <div v-if="notice?.notes" class="update-notes">{{ notice?.notes }}</div>
        <p v-if="installed" class="section-note update-hint" role="status">
          <Icon name="check" :size="13" />
          <span>{{ t("updateInstalledHint") }}</span>
        </p>
        <p v-else class="section-note update-hint">{{ t("updatePromptHint") }}</p>
        <p v-if="error" class="section-note update-error" role="alert">
          <Icon name="alert" :size="13" />
          <span>{{ error }}</span>
        </p>
        <div v-if="installed" class="update-actions">
          <button class="btn" :disabled="installing" @click="postpone()">
            {{ t("updateRestartLater") }}
          </button>
          <button class="btn btn-teal" :disabled="restarting" @click="handleRestart()">{{ t("updateRestartNow") }}</button>
        </div>
        <div v-else class="update-actions">
          <button class="btn" :disabled="installing" @click="ignore()">
            {{ t("updatePromptIgnore") }}
          </button>
          <button class="btn" :disabled="installing" @click="postpone()">
            {{ t("updatePromptLaterSession") }}
          </button>
          <button class="btn btn-teal" :disabled="installing" @click="install()">
            {{ installing ? t("updatePromptInstallingNow") : t("settingUpdateInstall") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
