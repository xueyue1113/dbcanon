<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import Icon from "./Icon.vue";
import { connectionCatalog, connectionSave, connectionTestDraft } from "../api";
import type { ConnectionForm, ConnectionTestResult, ConnectionTypeDescriptor } from "../ipc";
import { refreshConnections, selectConnection, state, t, toast } from "./state";

const step = ref<1 | 2>(1);
const search = ref("");
const chosen = ref<ConnectionTypeDescriptor | null>(null);
const error = ref("");
const busy = ref(false);
const probe = ref<ConnectionTestResult | null>(null);
const probeMs = ref(0);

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

const catalog = ref<ConnectionTypeDescriptor[]>([]);

const native = computed(() => ["sqlite", "postgres", "mysql", "doris"]);

const visible = computed(() => {
  const needle = search.value.trim().toLowerCase();
  return catalog.value.filter((item) => !needle || `${item.label} ${item.key}`.toLowerCase().includes(needle));
});

function pick(item: ConnectionTypeDescriptor): void {
  if (!item.enabled) return;
  chosen.value = item;
  form.driver = item.key;
  if (item.default_port) form.port = item.default_port;
}

function next(): void {
  if (!chosen.value) return;
  step.value = 2;
  if (!name.value) name.value = chosen.value.label;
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
    const saved = await connectionSave(form, name.value, null, password.value || null);
    await refreshConnections();
    selectConnection(saved.connection.id);
    state.connOpen = false;
    toast(t("connSaved"));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

onMounted(async () => {
  try {
    catalog.value = await connectionCatalog();
  } catch (reason) {
    error.value = String(reason);
  }
});
</script>

<template>
  <div class="backdrop" @click.self="state.connOpen = false">
    <div class="modal-sheet conn-wizard-sheet">
      <div class="modal-head">
        <div>
          <div class="modal-title">{{ step === 1 ? t("connStep1") : t("connStep2") }}</div>
          <div class="section-note">{{ chosen?.label ?? t("connNew") }}</div>
        </div>
        <button class="btn btn-sm" @click="state.connOpen = false"><Icon name="close" :size="15" /></button>
      </div>

      <div v-if="step === 1" class="modal-body">
        <div class="cw-toolbar">
          <div class="cw-search-wrap">
            <span class="cw-search-icon"><Icon name="search" :size="13" /></span>
            <input v-model="search" class="cw-search-input" type="text" :placeholder="t('connSearch')" />
          </div>
          <button class="btn btn-sm" disabled :title="t('emptyPasteNote')">{{ t("connSmart") }}</button>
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
        <div class="seg-tabs" style="max-width: 420px; margin-bottom: 12px">
          <button class="seg-tab active">{{ t("connInfo") }}</button>
          <button class="seg-tab" disabled>{{ t("connTls") }}</button>
          <button class="seg-tab" disabled>{{ t("connTunnel") }}</button>
          <button class="seg-tab" disabled>{{ t("connAdvanced") }}</button>
        </div>

        <div class="cw-row">
          <span class="cw-row-label">{{ t("connName") }}</span>
          <input v-model="name" class="input" type="text" />
        </div>
        <div class="cw-row">
          <span class="cw-row-label">{{ t("connType") }}</span>
          <span class="mono">{{ chosen?.label }}</span>
        </div>
        <div class="cw-row">
          <span class="cw-row-label">{{ t("connRoot") }}</span>
          <input v-model="form.project_root" class="input mono" type="text" placeholder="E:/work/project" />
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
            <input v-model="password" class="input" type="password" autocomplete="off" />
          </div>
        </template>
        <div class="cw-row">
          <span class="cw-row-label">{{ t("connSqlDir") }}</span>
          <input v-model="form.sql_directory" class="input mono" type="text" />
        </div>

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
