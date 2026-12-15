<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { checkUpdate, installUpdate, type UpdateCheck } from "../lib/update";
import { t } from "./state";

const visible = ref(false);
const installing = ref(false);
const info = ref<UpdateCheck | null>(null);
const error = ref("");
const dismissed = ref<string | null>(null);
let disposed = false;

async function autoCheck(): Promise<void> {
  try {
    const result = await checkUpdate();
    if (disposed || !result?.available || !result.latest) return;
    if (dismissed.value === result.latest) return;
    info.value = result;
    error.value = "";
    visible.value = true;
  } catch {
    return;
  }
}

function later(): void {
  if (installing.value) return;
  dismissed.value = info.value?.latest ?? null;
  visible.value = false;
  error.value = "";
}

async function install(): Promise<void> {
  if (installing.value) return;
  installing.value = true;
  error.value = "";
  try {
    await installUpdate();
  } catch (reason) {
    installing.value = false;
    error.value = `${t("updatePromptFailPrefix")}: ${String(reason)}`;
  }
}

onMounted(() => {
  void autoCheck();
});

onBeforeUnmount(() => {
  disposed = true;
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
          {{ t("settingUpdatePublished", info.published) }}
        </p>
        <div v-if="info.notes" class="update-notes">{{ info.notes }}</div>
        <p class="section-note update-hint">{{ t("updatePromptHint") }}</p>
        <p v-if="error" class="section-note update-error">{{ error }}</p>
        <div class="update-actions">
          <button class="btn" :disabled="installing" @click="later()">{{ t("updatePromptLater") }}</button>
          <button class="btn btn-teal" :disabled="installing" @click="install()">
            {{ installing ? t("updatePromptInstallingNow") : t("settingUpdateInstall") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
