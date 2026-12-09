<script setup lang="ts">
import { onMounted, ref } from "vue";
import { describeError } from "../../ipc";
import { appVersion, checkUpdate, displayVersion, installUpdate, type AppVersionInfo, type UpdateCheck } from "../../lib/update";

type Phase = "idle" | "checking" | "latest" | "available" | "installing" | "failed";

const version = ref<AppVersionInfo | null>(null);
const phase = ref<Phase>("idle");
const result = ref<UpdateCheck | null>(null);
const message = ref("");

async function loadVersion(): Promise<void> {
  try {
    version.value = await appVersion();
  } catch (error) {
    message.value = describeError(error);
    phase.value = "failed";
  }
}

async function runCheck(): Promise<void> {
  phase.value = "checking";
  message.value = "";
  result.value = null;
  try {
    const outcome = await checkUpdate();
    result.value = outcome;
    phase.value = outcome.available ? "available" : "latest";
  } catch (error) {
    message.value = describeError(error);
    phase.value = "failed";
  }
}

async function runInstall(): Promise<void> {
  phase.value = "installing";
  message.value = "正在下载安装包，完成后应用会自动关闭并重启。";
  try {
    await installUpdate();
    message.value = "安装程序已启动，应用即将重启。";
  } catch (error) {
    message.value = describeError(error);
    phase.value = "failed";
  }
}

onMounted(loadVersion);
</script>

<template>
  <div class="settings-rows">
    <div class="settings-row">
      <span class="settings-label">当前版本</span>
      <div class="settings-note">
        <template v-if="version">{{ displayVersion(version.version) }} · {{ version.identifier }} · {{ version.target }}</template>
        <template v-else-if="phase === 'failed'">{{ message }}</template>
        <template v-else>读取中</template>
      </div>
    </div>
    <div class="settings-row">
      <span class="settings-label">更新</span>
      <div>
        <div class="settings-note">
          <template v-if="phase === 'idle'">从官方发布地址检查新版本，安装包带签名校验。</template>
          <template v-else-if="phase === 'checking'">正在检查更新…</template>
          <template v-else-if="phase === 'latest'">已是最新版本 {{ displayVersion(result?.current ?? null) }}。</template>
          <template v-else-if="phase === 'available'">
            发现新版本 {{ displayVersion(result?.latest ?? null) }}<template v-if="result?.published"> · {{ result.published }}</template>
          </template>
          <template v-else-if="phase === 'installing'">{{ message }}</template>
          <template v-else>{{ message }}</template>
        </div>
        <pre v-if="phase === 'available' && result?.notes" class="settings-update-notes">{{ result.notes }}</pre>
      </div>
    </div>
  </div>
  <div class="actions">
    <button type="button" class="btn" :disabled="phase === 'checking' || phase === 'installing'" @click="runCheck">
      {{ phase === 'checking' ? '检查中…' : '检查更新' }}
    </button>
    <button
      v-if="phase === 'available'"
      type="button"
      class="btn primary"
      @click="runInstall"
    >
      下载并安装
    </button>
    <button
      v-if="phase === 'installing'"
      type="button"
      class="btn"
      disabled
    >
      安装中…
    </button>
  </div>
</template>

<style scoped>
.settings-update-notes {
  margin: 10px 0 0;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--chrome);
  font-size: 12px;
  line-height: 1.6;
  white-space: pre-wrap;
  max-height: 200px;
  overflow: auto;
}

.actions {
  gap: 8px;
}
</style>