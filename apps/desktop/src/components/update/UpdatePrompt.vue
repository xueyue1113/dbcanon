<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { describeError } from "../../ipc";
import { checkUpdate, displayVersion, installUpdate, type UpdateCheck } from "../../lib/update";

type Phase = "available" | "installing" | "error";

const STARTUP_DELAY_MS = 3500;
const RECHECK_MS = 4 * 60 * 60 * 1000;

const visible = ref(false);
const update = ref<UpdateCheck | null>(null);
const phase = ref<Phase>("available");
const error = ref("");
const snoozed = ref<string | null>(null);
let startupTimer: ReturnType<typeof setTimeout> | undefined;
let recheckTimer: ReturnType<typeof setInterval> | undefined;

async function runCheck(): Promise<void> {
  try {
    const outcome = await checkUpdate();
    if (outcome.available && outcome.latest && outcome.latest !== snoozed.value) {
      update.value = outcome;
      phase.value = "available";
      error.value = "";
      visible.value = true;
    }
  } catch {
    return;
  }
}

function later(): void {
  snoozed.value = update.value?.latest ?? null;
  visible.value = false;
}

async function install(): Promise<void> {
  phase.value = "installing";
  error.value = "";
  try {
    await installUpdate();
    phase.value = "installing";
  } catch (reason) {
    error.value = describeError(reason);
    phase.value = "error";
  }
}

function publishedDate(): string {
  const raw = update.value?.published;
  if (!raw) return "";
  const date = new Date(raw);
  if (Number.isNaN(date.getTime())) return "";
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${date.getFullYear()}-${month}-${day}`;
}

onMounted(() => {
  startupTimer = setTimeout(runCheck, STARTUP_DELAY_MS);
  recheckTimer = setInterval(runCheck, RECHECK_MS);
});

onUnmounted(() => {
  if (startupTimer) clearTimeout(startupTimer);
  if (recheckTimer) clearInterval(recheckTimer);
});
</script>

<template>
  <div v-if="visible" class="update-backdrop" role="dialog" aria-modal="true" aria-label="软件更新">
    <div class="update-card">
      <template v-if="phase === 'available' && update">
        <div class="update-head">
          <span class="update-title">发现新版本 {{ displayVersion(update.latest) }}</span>
          <span class="update-from">当前 {{ displayVersion(update.current) }}</span>
        </div>
        <p class="update-body">
          下载并安装后应用会自动重启完成升级，已有的连接和已确认口径都会保留。
          <span v-if="publishedDate()" class="update-date">发布于 {{ publishedDate() }}</span>
        </p>
        <pre v-if="update.notes" class="update-notes">{{ update.notes }}</pre>
        <div class="update-actions">
          <button type="button" class="update-btn" @click="later">稍后</button>
          <button type="button" class="update-btn primary" @click="install">立即更新</button>
        </div>
      </template>

      <template v-else-if="phase === 'installing'">
        <div class="update-head">
          <span class="update-title">正在升级到 {{ displayVersion(update?.latest ?? null) }}</span>
        </div>
        <p class="update-body">正在下载安装包并校验签名，完成后应用会自动关闭并重启。</p>
        <div class="update-actions">
          <button type="button" class="update-btn" disabled>安装中…</button>
        </div>
      </template>

      <template v-else>
        <div class="update-head">
          <span class="update-title">更新没能完成</span>
        </div>
        <p class="update-body update-error">{{ error }}</p>
        <div class="update-actions">
          <button type="button" class="update-btn" @click="later">关闭</button>
          <button type="button" class="update-btn primary" @click="install">重试</button>
        </div>
      </template>
    </div>
  </div>
</template>

<style scoped>
.update-backdrop {
  position: fixed;
  inset: 0;
  z-index: 2000;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--overlay);
}
.update-card {
  width: 440px;
  max-width: calc(100vw - 48px);
  padding: 22px 24px;
  background: var(--card);
  color: var(--foreground);
  border: 1px solid var(--border);
  border-radius: var(--radius, 10px);
  box-shadow: 0 18px 48px rgb(15 23 42 / 0.28);
}
.update-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
  margin-bottom: 12px;
}
.update-title {
  font-size: 15px;
  font-weight: 600;
}
.update-from {
  color: var(--muted);
  font-size: 12px;
}
.update-body {
  margin: 0;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.65;
}
.update-date {
  display: block;
  margin-top: 4px;
  font-size: 12px;
}
.update-error {
  color: var(--danger);
}
.update-notes {
  margin: 12px 0 0;
  padding: 10px 12px;
  max-height: 200px;
  overflow: auto;
  background: var(--code-bg, var(--chrome));
  border: 1px solid var(--border);
  border-radius: 6px;
  font-size: 12px;
  line-height: 1.6;
  white-space: pre-wrap;
  word-break: break-word;
}
.update-actions {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  margin-top: 18px;
}
.update-btn {
  height: 32px;
  padding: 0 16px;
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  background: var(--card);
  color: var(--foreground);
  font-size: 13px;
  cursor: pointer;
}
.update-btn:disabled {
  color: var(--disabled-fg);
  background: var(--disabled-bg);
  cursor: default;
}
.update-btn.primary {
  border-color: var(--primary);
  background: var(--primary);
  color: var(--primary-foreground);
}
.update-btn.primary:hover:not(:disabled) {
  background: var(--primary-hover);
}
</style>
