<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref, watch, type Ref } from "vue";
import Icon from "../Icon.vue";
import { tryCopyText } from "../clipboard";
import { useModal } from "../useModal";
import {
  notifyConfigGet,
  notifyConfigSave,
  notifySendTest,
  type ChannelView,
  type NotifyView,
} from "../api";
import { showToast, state, t, toast } from "../state";

const props = defineProps<{
  initialView?: NotifyView | null;
}>();

const emit = defineEmits<{
  meta: [payload: { secretCount: number }];
  saved: [view: NotifyView];
  goPatrol: [];
  dirtyChange: [value: boolean];
  busyChange: [value: boolean];
}>();

let webhookUid = 0;

type WebhookRow = {
  uid: number;
  id: string | null;
  kind: string;
  savedKind: string;
  name: string;
  savedName: string;
  url: string;
  masked: string;
  remove: boolean;
};

const notify = ref<NotifyView | null>(null);
const notifyBusy = ref(false);
const notifyError = ref("");
const notifyResults = ref<ChannelView[]>([]);
const smtpForm = reactive({
  host: "",
  port: "",
  security: "starttls",
  username: "",
  from: "",
  to: "",
  password: "",
});
const smtpError = ref("");
const smtpHostInput = ref<HTMLInputElement | null>(null);
const smtpClearPending = ref(false);
const smtpClearEl = ref<HTMLElement | null>(null);
const smtpClearCancel = ref<HTMLButtonElement | null>(null);
const smtpClearButton = ref<HTMLButtonElement | null>(null);
const webhookForm = ref<WebhookRow[]>([]);
const visibleWebhooks = computed(() => webhookForm.value.filter((item) => !item.remove));
const WEBHOOK_KINDS = ["feishu", "dingtalk", "wecom", "slack", "generic"];
const previewChannel = ref("");

const activePreviewChannel = computed(() => previewChannel.value || visibleWebhooks.value[0]?.kind || "feishu");

const samplePayloadJson = computed(() => {
  const ch = activePreviewChannel.value;
  const title = t("notifyCardAlertTitle");
  const body = t("notifyCardAlertBody");
  if (ch === "feishu") {
    return JSON.stringify(
      {
        msg_type: "interactive",
        card: {
          header: { title: { tag: "plain_text", content: title }, template: "orange" },
          elements: [{ tag: "markdown", content: body }],
        },
      },
      null,
      2,
    );
  }
  if (ch === "dingtalk") {
    return JSON.stringify({ msgtype: "markdown", markdown: { title, text: `### ${title}\n\n${body}` } }, null, 2);
  }
  if (ch === "wecom") {
    return JSON.stringify({ msgtype: "markdown", markdown: { content: `### ${title}\n> ${body}` } }, null, 2);
  }
  if (ch === "slack") {
    return JSON.stringify(
      {
        text: title,
        blocks: [
          { type: "header", text: { type: "plain_text", text: title } },
          { type: "section", text: { type: "mrkdwn", text: body } },
        ],
      },
      null,
      2,
    );
  }
  return JSON.stringify(
    {
      event: "dbcanon.patrol.alert",
      severity: "warn",
      readonly: true,
      title,
      summary: body,
      changes: 3,
      timestamp: new Date().toISOString(),
    },
    null,
    2,
  );
});

async function copySamplePayload(): Promise<void> {
  if (await tryCopyText(samplePayloadJson.value)) toast(t("notifyCardPayloadCopied"));
  else showToast(t("copyFailed"), { tone: "error" });
}

watch(
  notify,
  (view) => {
    let count = 0;
    if (view?.smtp?.has_password) count += 1;
    count += (view?.webhooks ?? []).filter((item) => item.url_masked).length;
    emit("meta", { secretCount: count });
  },
  { immediate: true },
);

function applySmtpForm(view: NotifyView): void {
  smtpForm.host = view.smtp?.host ?? "";
  smtpForm.port = view.smtp?.port ? String(view.smtp.port) : "";
  smtpForm.security = view.smtp?.security ?? "starttls";
  smtpForm.username = view.smtp?.username ?? "";
  smtpForm.from = view.smtp?.from ?? "";
  smtpForm.to = (view.smtp?.to ?? []).join(", ");
  smtpForm.password = "";
}

function applyNotify(view: NotifyView): void {
  notify.value = view;
  applySmtpForm(view);
  smtpError.value = "";
  webhookForm.value = view.webhooks.map((item) => ({
    uid: ++webhookUid,
    id: item.id ?? null,
    kind: item.kind,
    savedKind: item.kind,
    name: item.name ?? "",
    savedName: item.name ?? "",
    url: "",
    masked: item.url_masked,
    remove: false,
  }));
}

watch(
  () => [smtpForm.host, smtpForm.port, smtpForm.username, smtpForm.from, smtpForm.to, smtpForm.password],
  () => {
    if (smtpForm.host.trim() !== "" || !smtpPartialFilled()) smtpError.value = "";
  },
);

async function loadNotify(): Promise<void> {
  try {
    applyNotify(await notifyConfigGet());
  } catch (reason) {
    notifyError.value = String(reason);
  }
}

function smtpPayload() {
  const host = smtpForm.host.trim();
  if (!host) return null;
  return {
    host,
    port: smtpForm.port.trim() ? Number(smtpForm.port) : null,
    security: smtpForm.security,
    username: smtpForm.username.trim() || null,
    from: smtpForm.from.trim(),
    to: smtpForm.to.split(",").map((item) => item.trim()).filter(Boolean),
    password: smtpForm.password.trim() || null,
    clear: false,
  };
}

function smtpPartialFilled(): boolean {
  return [smtpForm.port, smtpForm.username, smtpForm.from, smtpForm.to, smtpForm.password].some(
    (value) => value.trim() !== "",
  );
}

function validateSmtpForm(): boolean {
  smtpError.value = "";
  if (smtpForm.host.trim() || !smtpPartialFilled()) return true;
  smtpError.value = t("settingSmtpHostRequired");
  smtpHostInput.value?.focus();
  return false;
}

function webhookPayload() {
  return webhookForm.value
    .filter((item) => !item.remove || item.id !== null)
    .map((item) => ({
      id: item.id,
      kind: item.kind,
      name: item.name.trim() || null,
      url: item.remove ? null : item.url.trim() || null,
      remove: item.remove,
    }));
}

async function saveNotify(): Promise<void> {
  if (!validateSmtpForm() || notifyBusy.value) return;
  notifyBusy.value = true;
  notifyError.value = "";
  notifyResults.value = [];
  try {
    const view = await notifyConfigSave({
      smtp: smtpPayload(),
      webhooks: webhookPayload(),
      policy: notify.value?.policy ?? null,
    });
    applyNotify(view);
    emit("saved", view);
    toast(t("settingNotifySaved"));
  } catch (reason) {
    notifyError.value = String(reason);
  } finally {
    notifyBusy.value = false;
  }
}

async function sendNotifyTest(): Promise<void> {
  if (notifyBusy.value) return;
  if (dirty.value) {
    toast(t("settingUnsavedMark"));
    return;
  }
  notifyBusy.value = true;
  notifyError.value = "";
  notifyResults.value = [];
  try {
    const report = await notifySendTest(state.lang);
    notifyResults.value = report.results;
    toast(report.all_ok ? t("settingNotifyTestDone") : t("connTestFail"));
  } catch (reason) {
    notifyError.value = String(reason);
  } finally {
    notifyBusy.value = false;
  }
}

function addWebhook(): void {
  webhookForm.value.push({ uid: ++webhookUid, id: null, kind: "feishu", savedKind: "feishu", name: "", savedName: "", url: "", masked: "", remove: false });
}

function removeWebhook(hook: WebhookRow): void {
  hook.remove = true;
}

function focusAfterClear(button: Ref<HTMLButtonElement | null>): void {
  void nextTick(() => {
    void nextTick(() => {
      const trigger = button.value;
      if (trigger && !trigger.disabled) trigger.focus();
    });
  });
}

function dismissSmtpClear(): void {
  smtpClearPending.value = false;
  focusAfterClear(smtpClearButton);
}

async function requestSmtpClear(): Promise<void> {
  if (!notify.value?.smtp || notifyBusy.value) return;
  smtpError.value = "";
  notifyError.value = "";
  smtpClearPending.value = true;
  await nextTick();
  smtpClearCancel.value?.focus();
}

async function confirmSmtpClear(): Promise<void> {
  if (notifyBusy.value) return;
  smtpClearPending.value = false;
  notifyBusy.value = true;
  notifyError.value = "";
  notifyResults.value = [];
  try {
    const view = await notifyConfigSave({
      smtp: { host: "", port: null, security: "starttls", username: null, from: "", to: [], password: null, clear: true },
      webhooks: (notify.value?.webhooks ?? []).map((item) => ({
        id: item.id,
        kind: item.kind,
        name: item.name,
        url: null,
        remove: false,
      })),
      policy: notify.value?.policy ?? null,
    });
    notify.value = view;
    emit("saved", view);
    applySmtpForm(view);
    toast(t("settingSmtpCleared"));
  } catch (reason) {
    notifyError.value = String(reason);
  } finally {
    notifyBusy.value = false;
    focusAfterClear(smtpClearButton);
  }
}

const smtpClearModal = useModal({
  open: smtpClearPending,
  container: smtpClearEl,
  busy: notifyBusy,
  onClose: () => dismissSmtpClear(),
});

const dirty = computed(() => {
  const view = notify.value;
  if (!view) return false;
  const smtp = view.smtp;
  const savedTo = (smtp?.to ?? []).join(", ");
  const smtpDirty =
    smtpForm.host !== (smtp?.host ?? "") ||
    smtpForm.port.trim() !== (smtp?.port ? String(smtp.port) : "") ||
    smtpForm.security !== (smtp?.security ?? "starttls") ||
    smtpForm.username !== (smtp?.username ?? "") ||
    smtpForm.from !== (smtp?.from ?? "") ||
    smtpForm.to !== savedTo ||
    smtpForm.password.trim() !== "";
  const webhookDirty = webhookForm.value.some(
    (item) => item.id === null || item.remove || item.url.trim() !== "" || item.name !== item.savedName || item.kind !== item.savedKind,
  );
  return smtpDirty || webhookDirty;
});

watch(dirty, (val) => emit("dirtyChange", val), { immediate: true });
watch(notifyBusy, (val) => emit("busyChange", val), { immediate: true });

watch(
  () => props.initialView,
  (view) => {
    if (view && !notify.value) applyNotify(view);
  },
);

onMounted(() => {
  if (props.initialView) {
    applyNotify(props.initialView);
    return;
  }
  void loadNotify();
});

defineExpose({
  dirty,
  busy: notifyBusy,
  save: () => saveNotify(),
});
</script>

<template>
  <div class="settings-group">
    <h3 class="settings-group-title">{{ t("settingSmtpHost") }}</h3>
    <div class="setting-row">
      <label class="setting-label" for="smtp-host">{{ t("settingSmtpHost") }}</label>
      <input
        id="smtp-host"
        ref="smtpHostInput"
        v-model="smtpForm.host"
        class="input mono"
        type="text"
        autocomplete="off"
        placeholder="smtp.example.com"
        :aria-invalid="smtpError ? 'true' : undefined"
        :aria-describedby="smtpError ? 'smtp-host-error' : undefined"
      />
    </div>
    <p v-if="smtpError" id="smtp-host-error" class="setting-inline-error" role="alert">
      <Icon name="alert" :size="12" />
      <span>{{ smtpError }}</span>
    </p>
    <div class="setting-row">
      <label class="setting-label" for="smtp-port">{{ t("settingSmtpSecurity") }}</label>
      <div class="setting-field-row">
        <input
          id="smtp-port"
          v-model="smtpForm.port"
          class="input mono setting-port-input"
          type="text"
          inputmode="numeric"
          autocomplete="off"
          placeholder="587"
          :aria-label="t('settingSmtpPort')"
        />
        <select v-model="smtpForm.security" class="select setting-security-select" :aria-label="t('settingSmtpSecurity')">
          <option value="starttls">STARTTLS</option>
          <option value="tls">TLS</option>
          <option value="plain">PLAIN</option>
        </select>
      </div>
    </div>
    <p v-if="smtpForm.security === 'plain'" class="cw-warn" role="status">
      <Icon name="alert" :size="12" />
      <span>{{ t("settingSmtpPlainWarn") }}</span>
    </p>
    <div class="setting-row">
      <label class="setting-label" for="smtp-user">{{ t("settingSmtpUser") }}</label>
      <input id="smtp-user" v-model="smtpForm.username" class="input mono" type="text" autocomplete="off" />
    </div>
    <div class="setting-row">
      <label class="setting-label" for="smtp-password">{{ t("settingSmtpPassword") }}</label>
      <input
        id="smtp-password"
        v-model="smtpForm.password"
        class="input"
        type="password"
        autocomplete="off"
        :placeholder="notify?.smtp?.has_password ? t('settingSecretSaved') : t('settingSecretAbsent')"
      />
    </div>
    <div class="setting-row">
      <label class="setting-label" for="smtp-from">{{ t("settingSender") }}</label>
      <input id="smtp-from" v-model="smtpForm.from" class="input mono" type="text" autocomplete="off" placeholder="dbcanon@example.com" />
    </div>
    <div class="setting-row">
      <label class="setting-label" for="smtp-to">{{ t("settingMailTo") }}</label>
      <input id="smtp-to" v-model="smtpForm.to" class="input mono" type="text" autocomplete="off" placeholder="dba@example.com, owner@example.com" />
    </div>
    <div class="setting-row">
      <div>
        <div class="setting-label">{{ t("settingSmtpStoredLabel") }}</div>
        <div class="setting-help">{{ t("settingSmtpClearHint") }}</div>
      </div>
      <button
        ref="smtpClearButton"
        class="btn btn-sm btn-danger"
        :disabled="notifyBusy || !notify?.smtp"
        @click="requestSmtpClear()"
      >
        {{ t("settingSmtpClear") }}
      </button>
    </div>
  </div>

  <div class="settings-group">
    <h3 class="settings-group-title">{{ t("settingWebhook") }}</h3>
    <div class="setting-row">
      <div>
        <div class="setting-label">{{ t("settingWebhook") }}</div>
        <div class="setting-help">{{ t("settingNotifySecretHint") }}</div>
      </div>
      <button class="btn btn-sm" @click="addWebhook()">{{ t("settingWebhookAdd") }}</button>
    </div>
    <div v-for="(hook, index) in visibleWebhooks" :key="hook.id ?? `new-${hook.uid}`" class="setting-row">
      <span class="setting-label">{{ t("settingWebhookKind") }}</span>
      <div class="setting-webhook-row">
        <select v-model="hook.kind" class="select setting-webhook-kind" :aria-label="t('settingWebhookKind')">
          <option v-for="kind in WEBHOOK_KINDS" :key="kind" :value="kind">{{ kind }}</option>
        </select>
        <input v-model="hook.name" class="input setting-webhook-name" type="text" autocomplete="off" :placeholder="t('settingWebhookName')" />
        <input
          v-model="hook.url"
          class="input mono setting-webhook-url"
          type="text"
          autocomplete="off"
          :placeholder="hook.masked || t('settingWebhookUrl')"
        />
        <button class="btn btn-sm" @click="removeWebhook(hook)">{{ t("settingWebhookRemove") }}</button>
      </div>
    </div>
    <p v-if="!visibleWebhooks.length" class="section-note">{{ t("settingNotifyEmpty") }}</p>
    <div class="notify-card-preview">
      <div class="notify-card-preview-head">
        <span class="notify-card-preview-label">{{ t("notifyCardPreviewTitle") }}</span>
        <div class="notify-card-preview-actions">
          <div class="notify-channel-pills" role="group">
            <button
              v-for="kind in WEBHOOK_KINDS"
              :key="kind"
              type="button"
              class="notify-channel-pill mono"
              :class="{ active: activePreviewChannel === kind }"
              @click="previewChannel = kind"
            >
              {{ kind }}
            </button>
          </div>
          <button type="button" class="btn btn-sm" @click="copySamplePayload()">
            <Icon name="copy" :size="12" />
            <span>{{ t("notifyCardCopyPayload") }}</span>
          </button>
        </div>
      </div>
      <div class="notify-alert-card" :class="`ch-${activePreviewChannel}`">
        <div class="notify-alert-title">{{ t("notifyCardAlertTitle") }}</div>
        <div class="notify-alert-body">{{ t("notifyCardAlertBody") }}</div>
        <div class="notify-alert-meta mono">{{ t("notifyCardAlertMeta", activePreviewChannel) }}</div>
      </div>
    </div>
  </div>

  <div class="settings-group">
    <h3 class="settings-group-title">{{ t("settingNotifyPolicy") }}</h3>
    <div class="setting-row">
      <div>
        <div class="setting-label">{{ t("settingNotifyPolicy") }}</div>
        <div class="setting-help">
          {{ notify?.policy.send_on_new_issues ? t("patrolPolicyNew") : "—" }} ·
          {{ notify?.policy.send_on_structural_changes ? t("patrolPolicyStructural") : "—" }}
        </div>
      </div>
      <button class="btn btn-sm" @click="emit('goPatrol')">{{ t("settingNotifyPolicyGo") }}</button>
    </div>
  </div>

  <div class="settings-group">
    <h3 class="settings-group-title">{{ t("settingTestMail") }}</h3>
    <div class="setting-row">
      <div>
        <div class="setting-label">{{ t("settingTestMail") }}</div>
        <div class="setting-help">{{ t("settingTestMailHint") }}</div>
      </div>
      <button class="btn btn-sm btn-teal" :disabled="notifyBusy" @click="sendNotifyTest()">
        {{ t("settingTestMail") }}
      </button>
    </div>
    <div v-for="result in notifyResults" :key="result.channel" class="setting-status" :class="result.ok ? 'ok' : 'issue'" role="status">
      <Icon :name="result.ok ? 'check' : 'alert'" :size="12" />
      <span>{{ result.message }}</span>
    </div>
    <p v-if="notifyError" class="setting-inline-error" role="alert">
      <Icon name="alert" :size="12" />
      <span>{{ notifyError }}</span>
    </p>
  </div>

  <div v-if="smtpClearPending" class="backdrop setting-confirm-backdrop" @click.self="smtpClearModal.closeFromOverlay()">
    <div
      ref="smtpClearEl"
      class="modal-sheet setting-confirm-sheet"
      role="alertdialog"
      aria-modal="true"
      aria-describedby="smtp-clear-body"
      :aria-label="t('settingSmtpClearTitle')"
    >
      <div class="modal-head">
        <div class="modal-title">{{ t("settingSmtpClearTitle") }}</div>
        <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="smtpClearModal.close()">
          <Icon name="close" :size="15" />
        </button>
      </div>
      <div class="modal-body">
        <p id="smtp-clear-body">{{ t("settingSmtpClearBody") }}</p>
      </div>
      <div class="modal-foot">
        <button ref="smtpClearCancel" class="btn" @click="smtpClearModal.close()">{{ t("cancel") }}</button>
        <button class="btn btn-danger" :disabled="notifyBusy" @click="confirmSmtpClear()">
          {{ t("settingSmtpClearConfirm") }}
        </button>
      </div>
    </div>
  </div>
</template>
