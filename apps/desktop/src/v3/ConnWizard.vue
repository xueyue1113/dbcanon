<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref } from "vue";
import Icon from "./Icon.vue";
import { tryCopyText } from "./clipboard";
import { connectionCatalog, connectionList, connectionSave, connectionTestDraft, pathCheck } from "../api";
import { invoke } from "../tauri";
import type { ConnectionForm, ConnectionTestResult, ConnectionTypeDescriptor } from "../ipc";
import { connectionMetaSave } from "./api";
import { CONNECTION_COLOR_SWATCH, CONNECTION_COLORS, maskedConnectionUrl, parseConnectionUrl, parseSmartQueryJson } from "./connUrl";
import { DB_ENGINES, resolveEngineById, type DbEngineProfile, type EngineCategory } from "./dbEngines";
import { useModal } from "./useModal";
import { connectionMeta, loadConnectionMeta, refreshConnections, selectConnection, state, t, toast, showToast } from "./state";

interface EngineView extends DbEngineProfile {
  enabled: boolean;
  descriptor: ConnectionTypeDescriptor | null;
}

const sheetEl = ref<HTMLElement | null>(null);
const step = ref<1 | 2>(1);
const search = ref("");
const activeCategory = ref<EngineCategory>("all");
const chosen = ref<ConnectionTypeDescriptor | null>(null);
const chosenEngine = ref<EngineView | null>(null);
const error = ref("");
const busy = ref(false);
const probe = ref<ConnectionTestResult | null>(null);
const probeMs = ref(0);
const paste = ref("");
const pasteError = ref("");
const parsedPassword = ref("");
const saveWarn = ref(false);
const rootCheck = ref<{ ok: boolean; message: string } | null>(null);
const rootBusy = ref(false);
const autoRootBusy = ref(false);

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
const sslMode = ref("");
const editing = ref(false);
const catalog = ref<ConnectionTypeDescriptor[]>([]);
const connectionListValue = ref<Awaited<ReturnType<typeof connectionList>>>([]);

const fieldErrors = reactive({
  name: "",
  project_root: "",
  host: "",
  port: "",
});

const sheetOpen = computed({
  get: () => state.connOpen,
  set: (open: boolean) => {
    if (!open) state.connOpen = false;
  },
});

const initialSnap = ref("");

function currentSnap(): string {
  return JSON.stringify({
    name: name.value,
    project_root: form.project_root,
    driver: form.driver,
    sqlite_path: form.sqlite_path,
    host: form.host,
    port: String(form.port),
    database: form.database,
    username: form.username,
    sql_directory: form.sql_directory,
    password: password.value,
    parsedPassword: parsedPassword.value,
    color: color.value,
    group: group.value,
    schemas: schemas.value,
    excluded: excluded.value,
  });
}

const dirty = computed(() => Boolean(initialSnap.value) && currentSnap() !== initialSnap.value);

const discardPending = ref(false);
const discardEl = ref<HTMLElement | null>(null);
const saveWarnEl = ref<HTMLElement | null>(null);

const connModal = useModal({
  open: sheetOpen,
  container: sheetEl,
  busy,
  dirty: () => dirty.value,
  confirmDiscard: () => {
    discardPending.value = true;
    return false;
  },
  onClose: () => {
    if (dirty.value && !discardPending.value) {
      discardPending.value = true;
      return;
    }
    discardPending.value = false;
    state.connEditId = "";
    state.connOpen = false;
  },
});

const discardModal = useModal({
  open: discardPending,
  container: discardEl,
  onClose: () => {
    discardPending.value = false;
  },
});

function confirmDiscardWizard(): void {
  discardPending.value = false;
  state.connEditId = "";
  state.connOpen = false;
}

const catalogByKey = computed(() => {
  const map = new Map<string, ConnectionTypeDescriptor>();
  for (const item of catalog.value) map.set(item.key, item);
  return map;
});

const engines = computed<EngineView[]>(() => {
  const byKey = catalogByKey.value;
  return DB_ENGINES.map((engine) => {
    const descriptor = byKey.get(engine.driverKey) ?? null;
    const enabled = engine.mode !== "planned" && Boolean(descriptor?.enabled);
    return {
      ...engine,
      enabled,
      descriptor,
    };
  });
});

const readyEngineCount = computed(() => engines.value.filter((item) => item.enabled).length);

const categories = computed<{ id: EngineCategory; label: string; count: number }[]>(() => {
  const list = engines.value;
  return [
    { id: "all", label: t("connCatAll"), count: list.filter((e) => e.mode !== "planned").length },
    { id: "olap", label: t("connCatOlap"), count: list.filter((e) => e.category === "olap" && e.mode !== "planned").length },
    { id: "oltp", label: t("connCatOltp"), count: list.filter((e) => e.category === "oltp" && e.mode !== "planned").length },
    { id: "distributed", label: t("connCatDist"), count: list.filter((e) => e.category === "distributed" && e.mode !== "planned").length },
    { id: "embedded", label: t("connCatEmbedded"), count: list.filter((e) => e.category === "embedded" && e.mode !== "planned").length },
    { id: "planned", label: t("connCatPlanned"), count: list.filter((e) => e.mode === "planned").length },
  ];
});

const visible = computed<EngineView[]>(() => {
  const needle = search.value.trim().toLowerCase();
  return engines.value.filter((item) => {
    if (needle) {
      const hay = `${item.label} ${item.id} ${item.driverKey} ${item.summaryZh} ${item.summaryEn} ${item.keywords.join(" ")}`.toLowerCase();
      return hay.includes(needle);
    }
    if (activeCategory.value === "all") return item.mode !== "planned";
    if (activeCategory.value === "planned") return item.mode === "planned";
    return item.category === activeCategory.value && item.mode !== "planned";
  });
});

const existingHasPassword = computed(() => {
  const record = connectionListValue.value.find((item) => item.id === state.connEditId);
  return Boolean(record?.has_password);
});

function onRootInput(): void {
  fieldErrors.project_root = "";
  rootCheck.value = null;
}

const maskedUrl = computed(() =>
  maskedConnectionUrl({
    driver: form.driver,
    sqlitePath: form.sqlite_path,
    host: form.host,
    port: form.port,
    database: form.database,
    username: form.username,
    hasPassword: Boolean(password.value) || Boolean(parsedPassword.value) || existingHasPassword.value,
  }),
);

const passwordPlaceholder = computed(() => {
  if (parsedPassword.value) return t("connPasswordParsed");
  return existingHasPassword.value ? t("settingSecretSaved") : "";
});

const headerNote = computed(() => {
  if (chosenEngine.value) {
    const proto = state.lang === "zh" ? chosenEngine.value.protocolZh : chosenEngine.value.protocolEn;
    return `${chosenEngine.value.label} · ${proto}`;
  }
  return chosen.value?.label || name.value.trim() || t("connReadyCount", readyEngineCount.value);
});

function engineProtocol(item: EngineView): string {
  return state.lang === "zh" ? item.protocolZh : item.protocolEn;
}

function engineSummary(item: EngineView): string {
  return state.lang === "zh" ? item.summaryZh : item.summaryEn;
}

function clearFieldError(field: keyof typeof fieldErrors): void {
  fieldErrors[field] = "";
}

function pick(item: EngineView): void {
  if (!item.enabled || !item.descriptor) return;
  chosenEngine.value = item;
  chosen.value = item.descriptor;
  form.driver = item.driverKey;
  if (item.defaultPort) form.port = item.defaultPort;
  else if (item.driverKey === "sqlite") form.port = "";
  saveWarn.value = false;
  probe.value = null;
  error.value = "";
  fieldErrors.name = "";
  fieldErrors.project_root = "";
  fieldErrors.host = "";
  fieldErrors.port = "";
}

function pickAndNext(item: EngineView): void {
  if (!item.enabled || !item.descriptor) return;
  pick(item);
  next();
}

function next(): void {
  if (!chosen.value && !editing.value) return;
  step.value = 2;
  if (!name.value) name.value = chosenEngine.value?.label ?? chosen.value?.label ?? t("connEditTitle");
  void ensureDefaultRoot();
}

function syncEngineFromId(engineId: string | undefined, driverKey: string): void {
  const matched =
    engines.value.find((item) => item.id === engineId) ??
    engines.value.find((item) => item.driverKey === driverKey && item.mode === "native") ??
    null;
  chosenEngine.value = matched;
  chosen.value = catalogByKey.value.get(driverKey) ?? matched?.descriptor ?? chosen.value;
}

const ENV_PRESETS = [
  { id: "prod", labelKey: "connEnvProd", color: "rose" },
  { id: "staging", labelKey: "connEnvStaging", color: "amber" },
  { id: "dev", labelKey: "connEnvDev", color: "teal" },
] as const;

const selectedEnv = ref<"" | "prod" | "staging" | "dev">("");

function applyEnvPreset(preset: (typeof ENV_PRESETS)[number]): void {
  selectedEnv.value = preset.id;
  color.value = preset.color;
  group.value = t(preset.labelKey);
}

const isProdEnv = computed(() => {
  if (selectedEnv.value === "prod") return true;
  const g = group.value.trim().toLowerCase();
  return g === "prod" || g === "production" || g === "生产" || g === "生产环境";
});

function normalizePasteUrl(raw: string): string {
  const trimmed = raw.trim();
  const lower = trimmed.toLowerCase();
  if (lower.startsWith("jdbc:")) {
    const rest = trimmed.slice(5);
    if (/^(mysql|postgresql|postgres|doris|starrocks|clickhouse|sqlserver|mssql|sqlite):/i.test(rest) && rest.includes(":")) {
      return rest;
    }
  }
  return trimmed;
}

function applyPaste(): void {
  pasteError.value = "";
  saveWarn.value = false;
  const text = paste.value.trim();
  if (!text) {
    pasteError.value = t("connPasteFail");
    return;
  }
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
    if (parsed.password) {
      parsedPassword.value = parsed.password;
      password.value = "";
    }
    if (parsed.sqlitePath) form.sqlite_path = parsed.sqlitePath;
    if (parsed.name && !name.value) name.value = parsed.name;
    syncEngineFromId(parsed.engineId, form.driver);
    paste.value = "";
    if (form.driver) {
      step.value = 2;
      void ensureDefaultRoot();
    }
    toast(t("connPasteSuccess", form.driver || "db", form.host || form.sqlite_path || "local"));
    return;
  }
  const parsed = parseConnectionUrl(normalizePasteUrl(text));
  if (!parsed) {
    pasteError.value = t("connPasteFail");
    return;
  }
  form.driver = parsed.driver;
  form.host = parsed.host;
  form.port = parsed.port ?? "";
  form.database = parsed.database;
  form.username = parsed.username;
  parsedPassword.value = parsed.password;
  password.value = "";
  form.sqlite_path = parsed.sqlitePath;
  syncEngineFromId(parsed.engineId, parsed.driver);
  const descriptor = chosen.value;
  if (descriptor && !form.port && descriptor.default_port) form.port = descriptor.default_port;
  paste.value = "";
  step.value = 2;
  void ensureDefaultRoot();
  toast(t("connPasteSuccess", parsed.driver, parsed.host || parsed.sqlitePath || "local"));
}

async function copyMasked(): Promise<void> {
  if (!maskedUrl.value) return;
  if (!(await tryCopyText(maskedUrl.value))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

function validate(): boolean {
  clearFieldError("name");
  clearFieldError("project_root");
  clearFieldError("host");
  clearFieldError("port");
  let ok = true;
  if (!name.value.trim()) {
    fieldErrors.name = t("connFieldRequired", t("connName"));
    ok = false;
  }
  if (!form.project_root.trim()) {
    fieldErrors.project_root = t("connFieldRequired", t("connRoot"));
    ok = false;
  }
  if (form.driver !== "sqlite" && !form.host.trim()) {
    fieldErrors.host = t("connFieldRequired", t("connHost"));
    ok = false;
  }
  const port = String(form.port).trim();
  if (port && (!/^\d+$/.test(port) || Number(port) < 1 || Number(port) > 65535)) {
    fieldErrors.port = t("connPortInvalid");
    ok = false;
  }
  if (!ok) error.value = t("connRequired");
  return ok;
}

async function ensureDefaultRoot(force = false): Promise<void> {
  if (!force && (editing.value || form.project_root.trim())) return;
  if (autoRootBusy.value) return;
  autoRootBusy.value = true;
  try {
    const dir = await invoke<string>("default_project_dir", {
      name: name.value.trim() || form.driver || null,
    });
    if (typeof dir === "string" && dir.trim()) {
      form.project_root = dir.trim();
      clearFieldError("project_root");
      rootCheck.value = null;
    }
  } catch {
    if (force) rootCheck.value = { ok: false, message: t("connRootMissing") };
  } finally {
    autoRootBusy.value = false;
  }
}

async function checkRoot(): Promise<void> {
  const root = form.project_root.trim();
  rootCheck.value = null;
  if (!root) {
    fieldErrors.project_root = t("connFieldRequired", t("connRoot"));
    return;
  }
  rootBusy.value = true;
  try {
    const info = await pathCheck(root);
    if (info.exists && !info.is_dir) {
      rootCheck.value = { ok: false, message: t("settingPathNotDir") };
      return;
    }
    if (info.exists && !info.writable) {
      rootCheck.value = { ok: false, message: t("settingPathNotWritable") };
      return;
    }
    rootCheck.value = info.exists
      ? { ok: true, message: t("connRootOk") }
      : { ok: false, message: t("connRootMissing") };
  } catch (reason) {
    rootCheck.value = { ok: false, message: String(reason) };
  } finally {
    rootBusy.value = false;
  }
}

async function test(): Promise<void> {
  error.value = "";
  probe.value = null;
  saveWarn.value = false;
  if (!validate()) return;
  busy.value = true;
  const started = Date.now();
  try {
    probe.value = await connectionTestDraft(form, name.value, password.value || parsedPassword.value || null);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    probeMs.value = Date.now() - started;
    busy.value = false;
  }
}

async function save(): Promise<void> {
  error.value = "";
  if (!editing.value && !form.project_root.trim()) {
    await ensureDefaultRoot();
  }
  if (!validate()) return;
  if (probe.value && !probe.value.ok && !saveWarn.value) {
    saveWarn.value = true;
    void nextTick(() => saveWarnEl.value?.scrollIntoView({ block: "nearest" }));
    return;
  }
  saveWarn.value = false;
  busy.value = true;
  try {
    const saved = await connectionSave(
      form,
      name.value,
      editing.value ? state.connEditId : null,
      password.value || parsedPassword.value || null,
    );
    state.connEditId = saved.connection.id;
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
        const matchedProfile = resolveEngineById(record.type_key);
        syncEngineFromId(matchedProfile?.id, record.type_key);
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
  } finally {
    initialSnap.value = currentSnap();
  }
});
</script>

<template>
  <div class="backdrop conn-wizard-scope" @click.self="connModal.closeFromOverlay()">
    <div
      ref="sheetEl"
      class="modal-sheet conn-wizard-sheet cw-v2-sheet"
      role="dialog"
      aria-modal="true"
      :aria-label="t('connNew')"
    >
      <div class="modal-head cw-v2-head">
        <div class="cw-v2-head-main">
          <div class="modal-title">{{ editing ? t("connEditTitle") : step === 1 ? t("connStep1") : t("connStep2") }}</div>
          <div class="section-note">{{ headerNote }}</div>
        </div>
        <div v-if="!editing" class="cw-stepper" aria-hidden="true">
          <span class="cw-step-pill" :class="{ active: step === 1, done: step === 2 }">
            <span class="cw-step-num">1</span>
            <span>{{ t("connStepSelect") }}</span>
          </span>
          <span class="cw-step-sep"></span>
          <span class="cw-step-pill" :class="{ active: step === 2 }">
            <span class="cw-step-num">2</span>
            <span>{{ t("connStepConfig") }}</span>
          </span>
        </div>
        <button class="btn btn-sm modal-close" :aria-label="t('connCancel')" @click="connModal.close()">
          <Icon name="close" :size="15" />
        </button>
      </div>

      <div v-if="step === 1" class="modal-body cw-v2-body">
        <div class="cw-v2-controls">
          <div class="cw-search-wrap cw-v2-search">
            <span class="cw-search-icon"><Icon name="search" :size="13" /></span>
            <input v-model="search" class="cw-search-input" type="text" :placeholder="t('connSearch')" :aria-label="t('connSearch')" />
          </div>
        </div>

        <div class="cw-row cw-v2-paste-drawer">
          <label class="cw-row-label" for="cw-paste">{{ t("connPasteUrl") }}</label>
          <div class="cw-paste-field">
            <div class="cw-paste-row">
              <input
                id="cw-paste"
                v-model="paste"
                class="input mono cw-paste-input"
                type="text"
                autocomplete="off"
                :placeholder="t('connPasteHint')"
                :aria-invalid="pasteError ? 'true' : undefined"
                :aria-describedby="pasteError ? 'cw-paste-error' : undefined"
                @keydown.enter.prevent="applyPaste()"
              />
              <button class="btn btn-sm" @click="applyPaste()">{{ t("connPasteParse") }}</button>
            </div>
            <span v-if="pasteError" id="cw-paste-error" class="setting-inline-error" role="alert">
              <Icon name="alert" :size="12" />
              <span>{{ pasteError }}</span>
            </span>
          </div>
        </div>

        <div v-if="!search.trim()" class="cw-cat-pills" role="tablist">
          <button
            v-for="cat in categories"
            :key="cat.id"
            type="button"
            role="tab"
            class="cw-cat-pill"
            :class="{ active: activeCategory === cat.id }"
            :aria-selected="activeCategory === cat.id"
            @click="activeCategory = cat.id"
          >
            <span>{{ cat.label }}</span>
            <span class="cw-cat-count tabular">{{ cat.count }}</span>
          </button>
        </div>

        <div class="cw-grid cw-v2-grid">
          <button
            v-for="item in visible"
            :key="item.id"
            type="button"
            class="cw-driver-card cw-v2-card"
            :class="{
              selected: chosenEngine?.id === item.id,
              planned: !item.enabled,
              compat: item.mode === 'compat',
            }"
            :disabled="!item.enabled"
            @click="pick(item)"
            @dblclick="pickAndNext(item)"
          >
            <div class="cw-v2-card-top">
              <span class="cw-engine-badge mono" :style="{ '--eng-accent': item.accent }">{{ item.monogram }}</span>
              <div class="cw-v2-card-titles">
                <span class="cw-driver-name">{{ item.label }}</span>
                <span class="cw-v2-card-sub">{{ engineSummary(item) }}</span>
              </div>
              <span v-if="chosenEngine?.id === item.id" class="cw-v2-check" aria-hidden="true">
                <Icon name="check" :size="12" />
              </span>
            </div>
            <div class="cw-v2-card-foot">
              <span class="cw-proto-pill" :class="item.mode">{{ engineProtocol(item) }}</span>
              <span class="mono cw-port-tag">{{ item.defaultPort ? `:${item.defaultPort}` : item.driverKey }}</span>
            </div>
          </button>
        </div>
        <p v-if="!visible.length" class="section-note" role="status">{{ t("treeNoMatch") }}</p>

        <div class="cw-footer cw-v2-footer">
          <span class="section-note">
            {{ chosenEngine ? `${chosenEngine.label} · ${engineProtocol(chosenEngine)}` : t("connDblClickHint") }}
          </span>
          <button class="btn btn-primary" :disabled="!chosen" @click="next()">{{ t("connNext") }}</button>
        </div>
      </div>

      <div v-else class="modal-body cw-v2-body cw-v2-form-body">
        <div v-if="chosenEngine" class="cw-selected-banner">
          <span class="cw-engine-badge mono" :style="{ '--eng-accent': chosenEngine.accent }">{{ chosenEngine.monogram }}</span>
          <div class="cw-selected-meta">
            <strong>{{ chosenEngine.label }}</strong>
            <span class="section-note">{{ engineProtocol(chosenEngine) }} · {{ engineSummary(chosenEngine) }}</span>
          </div>
        </div>

        <section class="cw-form-section">
          <div class="cw-form-section-title">{{ t("connSectionBasic") }}</div>
          <div class="cw-row">
            <label class="cw-row-label" for="cw-name">{{ t("connName") }}</label>
            <div class="setting-field-group">
              <input
                id="cw-name"
                v-model="name"
                class="input"
                type="text"
                autocomplete="off"
                :aria-label="t('connName')"
                :aria-invalid="fieldErrors.name ? 'true' : undefined"
                :aria-describedby="fieldErrors.name ? 'cw-name-error' : undefined"
                @input="clearFieldError('name')"
              />
              <span v-if="fieldErrors.name" id="cw-name-error" class="setting-inline-error" role="alert">
                <Icon name="alert" :size="12" />
                <span>{{ fieldErrors.name }}</span>
              </span>
            </div>
          </div>

          <div class="cw-row">
            <label class="cw-row-label" for="cw-root">{{ t("connRoot") }}</label>
            <div class="setting-field-group">
              <div class="cw-root-row">
                <input
                  id="cw-root"
                  v-model="form.project_root"
                  class="input mono cw-root-input"
                  type="text"
                  autocomplete="off"
                  :placeholder="t('connRootPlaceholder')"
                  :aria-label="t('connRoot')"
                  :aria-invalid="fieldErrors.project_root ? 'true' : undefined"
                  :aria-describedby="fieldErrors.project_root ? 'cw-root-error' : undefined"
                  @input="onRootInput()"
                />
                <button type="button" class="btn btn-sm" :disabled="autoRootBusy" @click="ensureDefaultRoot(true)">
                  {{ state.lang === "zh" ? "自动目录" : "Auto Workspace" }}
                </button>
                <button class="btn btn-sm" :disabled="rootBusy || !form.project_root.trim()" @click="checkRoot()">
                  {{ t("connRootCheck") }}
                </button>
              </div>
              <span v-if="fieldErrors.project_root" id="cw-root-error" class="setting-inline-error" role="alert">
                <Icon name="alert" :size="12" />
                <span>{{ fieldErrors.project_root }}</span>
              </span>
              <span v-else-if="rootCheck" class="setting-status" :class="rootCheck.ok ? 'ok' : 'warn'" role="status">
                <Icon :name="rootCheck.ok ? 'check' : 'alert'" :size="12" />
                <span>{{ rootCheck.message }}</span>
              </span>
            </div>
          </div>

          <template v-if="form.driver === 'sqlite'">
            <div class="cw-row">
              <label class="cw-row-label" for="cw-file">{{ t("connFile") }}</label>
              <input id="cw-file" v-model="form.sqlite_path" class="input mono" type="text" placeholder="demo.db" autocomplete="off" />
            </div>
          </template>
          <template v-else>
            <div class="cw-row">
              <label class="cw-row-label" for="cw-host">{{ t("connHost") }}</label>
              <div class="setting-field-group">
                <div class="cw-host-row">
                  <input
                    id="cw-host"
                    v-model="form.host"
                    class="input mono cw-host-input"
                    type="text"
                    autocomplete="off"
                    :aria-invalid="fieldErrors.host ? 'true' : undefined"
                    :aria-describedby="fieldErrors.host ? 'cw-host-error' : undefined"
                    @input="clearFieldError('host')"
                  />
                  <input
                    v-model="form.port"
                    class="input mono cw-port-input"
                    type="text"
                    inputmode="numeric"
                    autocomplete="off"
                    :placeholder="t('connPort')"
                    :aria-label="t('connPort')"
                    :aria-invalid="fieldErrors.port ? 'true' : undefined"
                    :aria-describedby="fieldErrors.port ? 'cw-port-error' : undefined"
                    @input="clearFieldError('port')"
                  />
                </div>
                <span v-if="fieldErrors.host" id="cw-host-error" class="setting-inline-error" role="alert">
                  <Icon name="alert" :size="12" />
                  <span>{{ fieldErrors.host }}</span>
                </span>
                <span v-if="fieldErrors.port" id="cw-port-error" class="setting-inline-error" role="alert">
                  <Icon name="alert" :size="12" />
                  <span>{{ fieldErrors.port }}</span>
                </span>
              </div>
            </div>
            <div class="cw-row">
              <label class="cw-row-label" for="cw-database">{{ t("connDatabase") }}</label>
              <input id="cw-database" v-model="form.database" class="input mono" type="text" autocomplete="off" />
            </div>
            <div class="cw-row">
              <label class="cw-row-label" for="cw-user">{{ t("connUser") }}</label>
              <div class="cw-cred-row">
                <input id="cw-user" v-model="form.username" class="input mono" type="text" autocomplete="off" :placeholder="t('connUser')" />
                <input
                  id="cw-password"
                  v-model="password"
                  class="input"
                  type="password"
                  autocomplete="off"
                  :aria-label="t('connPassword')"
                  :placeholder="passwordPlaceholder || t('connPassword')"
                />
              </div>
            </div>
            <div v-if="form.driver === 'mssql'" class="cw-row">
              <label class="cw-row-label" for="cw-ssl-mode">{{ t("connSslMode") }}</label>
              <select id="cw-ssl-mode" v-model="sslMode" class="input">
                <option value="">{{ t("connSslDefault") }}</option>
                <option value="disable">{{ t("connSslDisable") }}</option>
                <option value="prefer">{{ t("connSslPrefer") }}</option>
                <option value="require">{{ t("connSslRequire") }}</option>
              </select>
            </div>
          </template>
        </section>

        <section class="cw-form-section">
          <div class="cw-form-section-title">{{ t("connSectionGov") }}</div>
          <div class="cw-row">
            <label class="cw-row-label" for="cw-sqldir">{{ t("connSqlDir") }}</label>
            <input id="cw-sqldir" v-model="form.sql_directory" class="input mono" type="text" autocomplete="off" />
          </div>
          <div class="cw-row cw-row-top">
            <span class="cw-row-label">{{ t("connScope") }}</span>
            <div class="cw-scope-field">
              <input v-model="schemas" class="input mono" type="text" :placeholder="form.driver === 'mssql' ? 'dbo' : t('connScopeSchemas')" autocomplete="off" />
              <input v-model="excluded" class="input mono" type="text" :placeholder="t('connScopeExclude')" autocomplete="off" />
            </div>
          </div>
        </section>

        <section class="cw-form-section">
          <div class="cw-form-section-title">{{ t("connSectionDisplay") }}</div>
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
              <span class="cw-color-name">{{ t("connColor_" + color) }}</span>
            </div>
          </div>
          <div class="cw-row">
            <span class="cw-row-label">{{ t("connEnvLabel") }}</span>
            <div class="cw-env-presets" role="group" :aria-label="t('connEnvLabel')">
              <button
                v-for="preset in ENV_PRESETS"
                :key="preset.id"
                type="button"
                class="cw-env-chip"
                :class="[`is-${preset.id}`, { active: selectedEnv === preset.id }]"
                :aria-pressed="selectedEnv === preset.id"
                @click="applyEnvPreset(preset)"
              >
                <span class="cw-env-dot" :style="{ background: CONNECTION_COLOR_SWATCH[preset.color] }"></span>
                <span>{{ t(preset.labelKey) }}</span>
              </button>
            </div>
          </div>
          <div v-if="isProdEnv" class="cw-prod-banner" role="note">
            <Icon name="shield" :size="14" />
            <span>{{ t("connEnvProdWarn") }}</span>
          </div>
          <div class="cw-row">
            <label class="cw-row-label" for="cw-group">{{ t("connGroup") }}</label>
            <input id="cw-group" v-model="group" class="input" type="text" :placeholder="t('connGroupHint')" autocomplete="off" />
          </div>
          <div class="cw-row">
            <span class="cw-row-label">{{ t("connUrlMasked") }}</span>
            <div class="cw-url-row">
              <span class="mono section-note cw-url-value">{{ maskedUrl || "—" }}</span>
              <button class="btn btn-sm" :disabled="!maskedUrl" @click="copyMasked()">{{ t("connCopyUrl") }}</button>
            </div>
          </div>
        </section>

        <p class="section-note">{{ t("connAdvancedNote") }}</p>
        <p v-if="error" class="section-note setting-inline-error" role="alert">
          <Icon name="alert" :size="12" />
          <span>{{ error }}</span>
        </p>

        <div v-if="probe" class="cw-probe" :class="probe.ok ? 'ok' : 'fail'" role="status">
          <span class="cw-probe-dot"></span>
          <span class="cw-probe-text">{{ probe.ok ? t("connTestOk") : t("connTestFail") }}</span>
          <span class="section-note">{{ probe.message }}</span>
          <span v-if="probe.info" class="mono section-note">{{ probe.info.product }} {{ probe.info.version ?? "" }}</span>
          <span class="mono section-note tabular">{{ probeMs }} ms</span>
        </div>
        <p v-if="probe && !probe.ok" class="cw-warn" role="status">
          <Icon name="alert" :size="12" />
          <span>{{ t("connTestFailHint") }}</span>
        </p>
        <p v-if="saveWarn" ref="saveWarnEl" class="cw-warn" role="alert">
          <Icon name="alert" :size="12" />
          <span>{{ t("connSaveAfterFail") }}</span>
        </p>

        <div class="cw-footer cw-v2-footer">
          <button v-if="!editing" class="btn" @click="step = 1">{{ t("connBack") }}</button>
          <div class="cw-footer-actions">
            <button class="btn" :disabled="busy" @click="test()">{{ busy ? t("connTesting") : t("connTest") }}</button>
            <button class="btn btn-primary" :disabled="busy" @click="save()">{{ t("connSave") }}</button>
          </div>
        </div>
      </div>
    </div>
    <div v-if="discardPending" class="backdrop setting-confirm-backdrop" @click.self="discardModal.closeFromOverlay()">
      <div
        ref="discardEl"
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        :aria-label="t('settingDiscardTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("settingDiscardTitle") }}</div>
          <button type="button" class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="discardModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p>{{ t("settingDiscardBody") }}</p>
        </div>
        <div class="modal-foot">
          <button type="button" class="btn" @click="discardModal.close()">{{ t("settingDiscardStay") }}</button>
          <button type="button" class="btn btn-danger" @click="confirmDiscardWizard()">{{ t("settingDiscardLeave") }}</button>
        </div>
      </div>
    </div>
  </div>
</template>
