<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import Icon from "./Icon.vue";
import { copyText } from "./clipboard";
import { connectionCatalog, connectionList, connectionSave, connectionTestDraft } from "../api";
import type { ConnectionForm, ConnectionTestResult, ConnectionTypeDescriptor } from "../ipc";
import { connectionMetaSave } from "./api";
import { CONNECTION_COLOR_SWATCH, CONNECTION_COLORS, maskedConnectionUrl, parseConnectionUrl, parseSmartQueryJson } from "./connUrl";
import { connectionMeta, loadConnectionMeta, refreshConnections, selectConnection, state, t, toast } from "./state";

const step = ref<1 | 2>(1);
const search = ref("");
const chosen = ref<ConnectionTypeDescriptor | null>(null);
const error = ref("");
const busy = ref(false);
const probe = ref<ConnectionTestResult | null>(null);
const probeMs = ref(0);
const paste = ref("");
const pasteError = ref("");

const form = reactive<ConnectionForm>({
  project_root: "",
  driver: "sqlite",
  sqlite_path: "",
  host: "",
  port: "",
  database: "",
  username: "",
  sql_directory: "",
  with_profile: false,
});
const name = ref("");
const password = ref("");
const color = ref(CONNECTION_COLORS[0]);
const group = ref("");
const schemas = ref("");
const excluded = ref("");
const editing = ref(false);

const catalog = ref<ConnectionTypeDescriptor[]>([]);

const native = computed(() => ["sqlite", "postgres", "mysql", "doris"]);

const visible = computed(() => {
  const needle = search.value.trim().toLowerCase();
  return catalog.value.filter((item) => !needle || `${item.label} ${item.key}`.toLowerCase().includes(needle));
});

const maskedUrl = computed(() =>
  maskedConnectionUrl({
    driver: form.driver,
    sqlitePath: form.sqlite_path,
    host: form.host,
    port: form.port,
    database: form.database,
    username: form.username,
    hasPassword: Boolean(password.value) || existingHasPassword.value,
  }),
);

const existingHasPassword = computed(() => {
  const record = connectionListValue.value.find((item) => item.id === state.connEditId);
  return Boolean(record?.has_password);
});

const connectionListValue = ref<Awaited<ReturnType<typeof connectionList>>>([]);

function pick(item: ConnectionTypeDescriptor): void {
  if (!item.enabled) return;
  chosen.value = item;
  form.driver = item.key;
  if (item.default_port) form.port = item.default_port;
}

function next(): void {
  if (!chosen.value && !editing.value) return;
  step.value = 2;
  if (!name.value) name.value = chosen.value?.label ?? t("connEditTitle");
}

function applyPaste(): void {
  pasteError.value = "";
  const text = paste.value.trim();
  if (!text) return;
  if (text.startsWith("{")) {
    const parsed = parseSmartQueryJson(text);
    if (!parsed) {
      pasteError.value = t("connPasteFail");
      return;
    }
    if (parsed.driver) form.driver = parsed.driver.toLowerCase();
    if (parsed.host) form.host = parsed.host;
    if (parsed.port) form.port = parsed.port;
    if (parsed.database) form.database = parsed.database;
    if (parsed.username) form.username = parsed.username;
    if (parsed.password) password.value = parsed.password;
    if (parsed.sqlitePath) form.sqlite_path = parsed.sqlitePath;
    if (parsed.name && !name.value) name.value = parsed.name;
    chosen.value = catalog.value.find((item) => item.key === form.driver) ?? chosen.value;
    if (form.driver) step.value = 2;
    return;
  }
  const parsed = parseConnectionUrl(text);
  if (!parsed) {
    pasteError.value = t("connPasteFail");
    return;
  }
  form.driver = parsed.driver;
  form.host = parsed.host;
  form.port = parsed.port ?? "";
  form.database = parsed.database;
  form.username = parsed.username;
  password.value = parsed.password;
  form.sqlite_path = parsed.sqlitePath;
  chosen.value = catalog.value.find((item) => item.key === parsed.driver) ?? chosen.value;
  const descriptor = chosen.value;
  if (descriptor && !form.port && descriptor.default_port) form.port = descriptor.default_port;
  step.value = 2;
}

async function copyMasked(): Promise<void> {
  if (!maskedUrl.value) return;
  await copyText(maskedUrl.value);
  toast(t("toastCopied"));
}

async function test(): Promise<void> {
  error.value = "";
  probe.value = null;
  if (!form.project_root.trim()) {
    error.value = t("connRequired");
    return;
  }
  busy.value = true;
  const started = Date.now();
  try {
    probe.value = await connectionTestDraft(form, name.value, password.value || null);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    probeMs.value = Date.now() - started;
    busy.value = false;
  }
}

async function save(): Promise<void> {
  error.value = "";
  probe.value = null;
  if (!form.project_root.trim() || !name.value.trim()) {
    error.value = t("connRequired");
    return;
  }
  busy.value = true;
  try {
    const saved = await connectionSave(form, name.value, editing.value ? state.connEditId : null, password.value || null);
    await connectionMetaSave({
      connection_id: saved.connection.id,
      color: color.value,
      group: group.value,
      schemas: schemas.value.split(",").map((item) => item.trim()).filter(Boolean),
      excluded_tables: excluded.value.split(",").map((item) => item.trim()).filter(Boolean),
    });
    await loadConnectionMeta();
    await refreshConnections();
    selectConnection(saved.connection.id);
    state.connEditId = "";
    state.connOpen = false;
    toast(t("connScopeSaved"));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

onMounted(async () => {
  try {
    catalog.value = await connectionCatalog();
    connectionListValue.value = await connectionList();
    if (state.connEditId) {
      const record = connectionListValue.value.find((item) => item.id === state.connEditId);
      if (record) {
        editing.value = true;
        step.value = 2;
        name.value = record.name;
        form.project_root = record.project_root;
        form.driver = record.type_key;
        form.sqlite_path = record.sqlite_path ?? "";
        form.host = record.host ?? "";
        form.port = record.port ?? "";
        form.database = record.database ?? "";
        form.username = record.username ?? "";
        form.sql_directory = record.sql_directory ?? "";
        chosen.value = catalog.value.find((item) => item.key === record.type_key) ?? null;
        const meta = connectionMeta.value[record.id];
        if (meta) {
          color.value = meta.color || CONNECTION_COLORS[0];
          group.value = meta.group;
          schemas.value = meta.schemas.join(", ");
          excluded.value = meta.excluded_tables.join(", ");
        }
      }
    }
  } catch (reason) {
    error.value = String(reason);
  }
});
</script>

<template>
  <div class="backdrop" @click.self="state.connOpen = false">
    <div class="modal-sheet conn-wizard-sheet" role="dialog" aria-modal="true" :aria-label="t('connNew')">
      <div class="modal-head">
        <div>
          <div class="modal-title">{{ editing ? t("connEditTitle") : step === 1 ? t("connStep1") : t("connStep2") }}</div>
          <div class="section-note">{{ chosen?.label ?? name ?? t("connNew") }}</div>
        </div>
        <button class="btn btn-sm modal-close" :aria-label="t('connCancel')" @click="state.connOpen = false"><Icon name="close" :size="15" /></button>
      </div>

      <div v-if="step === 1" class="modal-body">
        <div class="cw-toolbar">
          <div class="cw-search-wrap">
            <span class="cw-search-icon"><Icon name="search" :size="13" /></span>
            <input v-model="search" class="cw-search-input" type="text" :placeholder="t('connSearch')" :aria-label="t('connSearch')" />
          </div>
        </div>

        <div class="cw-row" style="align-items: flex-start">
          <span class="cw-row-label">{{ t("connPasteUrl") }}</span>
          <div style="display: flex; flex-direction: column; gap: 4px; flex: 1">
            <div style="display: flex; gap: 6px">
              <input v-model="paste" class="input mono" style="flex: 1" type="text" :placeholder="t('connPasteHint')" />
              <button class="btn btn-sm" @click="applyPaste()">{{ t("connPasteParse") }}</button>
            </div>
            <span v-if="pasteError" class="section-note" style="color: var(--issue)">{{ pasteError }}</span>
          </div>
        </div>

        <div class="cw-grid">
          <button
            v-for="item in visible"
            :key="item.key"
            class="cw-driver-card"
            :class="{ selected: chosen?.key === item.key, planned: !item.enabled }"
            :disabled="!item.enabled"
            @click="pick(item)"
          >
            <span class="cw-driver-name">{{ item.label }}</span>
            <span class="mono section-note">{{ item.key }}</span>
            <span v-if="!item.enabled" class="cw-planned-pill">{{ t("connPlanned") }}</span>
          </button>
        </div>
        <p v-if="!native.length" class="section-note">{{ t("treeNoMatch") }}</p>
        <div class="cw-footer">
          <span class="section-note">{{ chosen ? chosen.label : t("connStep1") }}</span>
          <button class="btn btn-primary" :disabled="!chosen" @click="next()">{{ t("connNext") }}</button>
        </div>
      </div>

      <div v-else class="modal-body">
        <div class="cw-row">
          <span class="cw-row-label">{{ t("connName") }}</span>
          <input v-model="name" class="input" type="text" :aria-label="t('connName')" />
        </div>
        <div class="cw-row">
          <span class="cw-row-label">{{ t("connType") }}</span>
          <span class="mono">{{ chosen?.label ?? form.driver }}</span>
        </div>
        <div class="cw-row">
          <span class="cw-row-label">{{ t("connRoot") }}</span>
          <input v-model="form.project_root" class="input mono" type="text" placeholder="E:/work/project" :aria-label="t('connRoot')" />
        </div>
        <template v-if="form.driver === 'sqlite'">
          <div class="cw-row">
            <span class="cw-row-label">{{ t("connFile") }}</span>
            <input v-model="form.sqlite_path" class="input mono" type="text" placeholder="demo.db" />
          </div>
        </template>
        <template v-else>
          <div class="cw-row">
            <span class="cw-row-label">{{ t("connHost") }}</span>
            <div style="display: flex; gap: 8px; flex: 1">
              <input v-model="form.host" class="input mono" type="text" style="flex: 1" />
              <input v-model="form.port" class="input mono" type="number" style="width: 96px" :placeholder="t('connPort')" />
            </div>
          </div>
          <div class="cw-row">
            <span class="cw-row-label">{{ t("connDatabase") }}</span>
            <input v-model="form.database" class="input mono" type="text" />
          </div>
          <div class="cw-row">
            <span class="cw-row-label">{{ t("connUser") }}</span>
            <input v-model="form.username" class="input mono" type="text" />
          </div>
          <div class="cw-row">
            <span class="cw-row-label">{{ t("connPassword") }}</span>
            <input v-model="password" class="input" type="password" autocomplete="off" :placeholder="existingHasPassword ? t('settingAiKeySaved') : ''" />
          </div>
        </template>
        <div class="cw-row">
          <span class="cw-row-label">{{ t("connSqlDir") }}</span>
          <input v-model="form.sql_directory" class="input mono" type="text" />
        </div>

        <div class="cw-row cw-color-row">
          <span class="cw-row-label">{{ t("connColorHint") }}</span>
          <div class="cw-color-group">
            <div class="color-dots" role="radiogroup" :aria-label="t('connColorHint')">
              <button
                v-for="item in CONNECTION_COLORS"
                :key="item"
                type="button"
                role="radio"
                class="color-dot-btn"
                :class="{ active: item === color }"
                :style="{ background: CONNECTION_COLOR_SWATCH[item] }"
                :title="t('connColor_' + item)"
                :aria-label="t('connColor_' + item)"
                :aria-checked="item === color"
                @click="color = item"
              >
                <Icon v-if="item === color" name="check" :size="11" />
              </button>
            </div>
            <span class="cw-color-name">{{ t('connColor_' + color) }}</span>
          </div>
        </div>
        <div class="cw-row">
          <span class="cw-row-label">{{ t("connGroup") }}</span>
          <input v-model="group" class="input" type="text" :placeholder="t('connGroupHint')" />
        </div>

        <div class="cw-row" style="align-items: flex-start">
          <span class="cw-row-label">{{ t("connScope") }}</span>
          <div style="display: flex; flex-direction: column; gap: 6px; flex: 1">
            <input v-model="schemas" class="input mono" type="text" :placeholder="t('connScopeSchemas')" />
            <input v-model="excluded" class="input mono" type="text" :placeholder="t('connScopeExclude')" />
          </div>
        </div>

        <div class="cw-row">
          <span class="cw-row-label">{{ t("connUrlMasked") }}</span>
          <div style="display: flex; gap: 6px; flex: 1; align-items: center">
            <span class="mono section-note" style="flex: 1; word-break: break-all">{{ maskedUrl || "—" }}</span>
            <button class="btn btn-sm" :disabled="!maskedUrl" @click="copyMasked()">{{ t("connCopyUrl") }}</button>
          </div>
        </div>

        <p class="section-note">{{ t("connAdvancedNote") }}</p>
        <p v-if="error" class="section-note" style="color: var(--issue)">{{ error }}</p>

        <div v-if="probe" class="cw-probe" :class="probe.ok ? 'ok' : 'fail'">
          <span class="cw-probe-dot"></span>
          <span class="cw-probe-text">{{ probe.ok ? t("connTestOk") : t("connTestFail") }}</span>
          <span class="section-note">{{ probe.message }}</span>
          <span v-if="probe.info" class="mono section-note">{{ probe.info.product }} {{ probe.info.version ?? "" }}</span>
          <span class="mono section-note tabular">{{ probeMs }} ms</span>
        </div>

        <div class="cw-footer">
          <button class="btn" @click="step = 1">{{ t("connBack") }}</button>
          <div style="display: flex; gap: 8px">
            <button class="btn" :disabled="busy" @click="test()">{{ busy ? t("connTesting") : t("connTest") }}</button>
            <button class="btn btn-primary" :disabled="busy" @click="save()">{{ t("connSave") }}</button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
