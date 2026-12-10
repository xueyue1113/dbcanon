<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import type { ConnectionForm, ConnectionTestResult, ConnectionTypeDescriptor } from "../../ipc";
import {
  defaultConnectionForm,
  defaultProfileName,
  driverLabel,
  endpointLabel,
  parseConnectionUrl,
  sanitizeProfileDraft,
  type ConnectionProfile,
} from "../../lib/connections";
import type { ConnectionSaveOutcome } from "../../stores/workbench";

const props = defineProps<{
  open: boolean;
  profiles: ConnectionProfile[];
  activeProfileId: string | null;
  editingId: string | null;
  busy: boolean;
  catalog: ConnectionTypeDescriptor[];
  onSave: (payload: { id: string | null; name: string; form: ConnectionForm; password: string | null }) => Promise<ConnectionSaveOutcome>;
  onTest: (profileId: string) => Promise<ConnectionTestResult>;
}>();

const emit = defineEmits<{
  close: [];
  activate: [profileId: string];
  duplicate: [profileId: string];
  remove: [profileId: string];
}>();

type TestState = { status: "idle" | "running" | "ok" | "fail"; message: string };

const draft = reactive<ConnectionForm>({ ...defaultConnectionForm });
const profileName = ref("");
const password = ref("");
const editing = ref<string | null>(null);
const testing = ref(false);
const saving = ref(false);
const testState = ref<TestState>({ status: "idle", message: "" });
const confirmRemoveId = ref<string | null>(null);
const errors = reactive<Record<string, string>>({});
const quickUrl = ref("");
const urlNotice = ref("");

function applyQuickUrl(): void {
  const parsed = parseConnectionUrl(quickUrl.value);
  if (!parsed) {
    urlNotice.value = "Unsupported URL format. Expected postgres://, mysql://, doris://, or sqlite://.";
    return;
  }
  draft.driver = parsed.driver;
  draft.host = parsed.host;
  if (parsed.port !== null) draft.port = parsed.port;
  draft.database = parsed.database;
  draft.username = parsed.username;
  draft.sqlite_path = parsed.sqlite_path;
  if (parsed.password) password.value = parsed.password;
  if (!profileName.value.trim()) {
    profileName.value = defaultProfileName(draft);
  }
  urlNotice.value = "Filled from connection URL.";
  quickUrl.value = "";
}

const selected = computed<ConnectionTypeDescriptor | undefined>(() =>
  props.catalog.find((item) => item.key === draft.driver.trim().toLowerCase()) ?? props.catalog[0],
);
const isFile = computed(() => selected.value?.form_kind === "file" || draft.driver.trim().toLowerCase() === "sqlite");
const needsPassword = computed(() => selected.value?.fields.some((field) => field.kind === "password") ?? !isFile.value);
const requiredFields = computed(() => selected.value?.required_fields ?? []);

function clearErrors(): void {
  for (const key of Object.keys(errors)) delete errors[key];
}

function resetNew(): void {
  const first = props.catalog.find((item) => item.enabled) ?? props.catalog[0];
  Object.assign(draft, { ...defaultConnectionForm, driver: first?.key ?? "sqlite" });
  profileName.value = "";
  password.value = "";
  editing.value = null;
  confirmRemoveId.value = null;
  testing.value = false;
  saving.value = false;
  testState.value = { status: "idle", message: "" };
  clearErrors();
}

function loadProfile(profile: ConnectionProfile): void {
  Object.assign(draft, { ...profile.form });
  profileName.value = profile.name;
  password.value = "";
  editing.value = profile.id;
  confirmRemoveId.value = null;
  testing.value = false;
  saving.value = false;
  testState.value = { status: "idle", message: "" };
  clearErrors();
}

watch(
  () => [props.open, props.editingId] as const,
  ([open, editingId]) => {
    if (!open) return;
    const target = editingId ? props.profiles.find((item) => item.id === editingId) : undefined;
    if (target) loadProfile(target);
    else resetNew();
  },
  { immediate: true },
);

function portValue(): number | null {
  const raw = draft.port;
  const parsed = typeof raw === "number" ? raw : Number(String(raw).trim());
  if (!Number.isInteger(parsed) || parsed <= 0 || parsed > 65535) return null;
  return parsed;
}

function validate(): boolean {
  clearErrors();
  if (!draft.project_root.trim()) errors.project_root = "填写项目目录后才能保存。";
  if (selected.value && !selected.value.enabled) {
    errors.driver = "该类型驱动尚未启用，可保存配置，但暂不能读取或测试。";
  }
  if (selected.value && !isFile.value) {
    if (requiredFields.value.includes("host") && !draft.host.trim()) errors.host = "填写主机地址。";
    if (requiredFields.value.includes("port") && portValue() === null) errors.port = "端口需为 1-65535 的整数。";
    if (requiredFields.value.includes("username") && !draft.username.trim()) errors.username = "填写只读用户名。";
  }
  const name = profileName.value.trim();
  if (name) {
    const clash = props.profiles.find((item) => item.name === name && item.id !== editing.value);
    if (clash) errors.name = "连接名称已存在。";
  }
  return Object.keys(errors).length === 0;
}

function choose(profile: ConnectionProfile): void {
  loadProfile(profile);
}

function requestRemove(profile: ConnectionProfile): void {
  confirmRemoveId.value = profile.id;
}

function confirmRemove(profile: ConnectionProfile): void {
  confirmRemoveId.value = null;
  if (editing.value === profile.id) resetNew();
  emit("remove", profile.id);
}

function payload() {
  return {
    id: editing.value,
    name: profileName.value.trim() || defaultProfileName(draft),
    form: sanitizeProfileDraft(draft),
    password: password.value.trim() ? password.value : null,
  };
}

async function runTest(): Promise<void> {
  if (testing.value) return;
  testState.value = { status: "idle", message: "" };
  if (!validate()) {
    testState.value = { status: "fail", message: Object.values(errors)[0] ?? "表单还有未修正的项。" };
    return;
  }
  if (selected.value && !selected.value.enabled) {
    testState.value = { status: "fail", message: "该类型驱动尚未启用，暂不能测试连接。" };
    return;
  }
  testing.value = true;
  testState.value = { status: "running", message: "正在保存并按已存凭据测试连接…" };
  const saved = await props.onSave(payload());
  if (!saved.ok || !saved.id) {
    testing.value = false;
    testState.value = { status: "fail", message: saved.error ?? "保存连接失败。" };
    return;
  }
  editing.value = saved.id;
  const result = await props.onTest(saved.id);
  testing.value = false;
  testState.value = result.ok
    ? { status: "ok", message: result.message }
    : { status: "fail", message: result.message };
}

async function save(): Promise<void> {
  if (saving.value) return;
  if (!validate()) return;
  saving.value = true;
  const result = await props.onSave(payload());
  saving.value = false;
  if (result.ok) {
    password.value = "";
    emit("close");
  } else {
    testState.value = { status: "fail", message: result.error ?? "保存连接失败。" };
  }
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === "Escape" && props.open) emit("close");
}

onMounted(() => window.addEventListener("keydown", onKeydown));
onUnmounted(() => window.removeEventListener("keydown", onKeydown));
</script>

<template>
  <div v-if="open" class="drawer-backdrop" @click.self="emit('close')"></div>
  <section
    v-if="open"
    class="connection-drawer"
    role="dialog"
    aria-modal="true"
    aria-labelledby="connection-drawer-title"
  >
    <div class="drawer-list">
      <div class="drawer-list-head">
        <strong>连接</strong>
        <button type="button" class="btn link" @click="resetNew">新建</button>
      </div>
      <div v-if="profiles.length" class="drawer-items">
        <div v-for="profile in profiles" :key="profile.id">
          <button
            type="button"
            class="drawer-item"
            :aria-current="editing === profile.id"
            @click="choose(profile)"
          >
            <span class="drawer-item-name">{{ profile.name }}</span>
            <span class="drawer-item-meta">{{ driverLabel(profile.form.driver) }} · {{ endpointLabel(profile.form) }}</span>
            <span class="drawer-item-meta">{{ profile.lastStatus }}<template v-if="profile.id === activeProfileId"> · 当前</template></span>
          </button>
          <div class="conn-actions">
            <button type="button" class="btn link" @click="emit('activate', profile.id)">设为当前</button>
            <button type="button" class="btn link" @click="emit('duplicate', profile.id)">复制</button>
            <template v-if="confirmRemoveId === profile.id">
              <button type="button" class="btn link danger" @click="confirmRemove(profile)">确认删除</button>
              <button type="button" class="btn link" @click="confirmRemoveId = null">取消</button>
            </template>
            <button v-else type="button" class="btn link danger" @click="requestRemove(profile)">删除</button>
          </div>
        </div>
      </div>
      <div v-else class="drawer-empty">
        <strong>还没有连接</strong>
        <span>在右侧填写并保存第一个连接。</span>
      </div>
    </div>

    <form class="drawer-form" @submit.prevent="save">
      <div class="drawer-form-head">
        <h2 id="connection-drawer-title">{{ editing ? "编辑连接" : "新建连接" }}</h2>
        <button type="button" class="btn link" @click="emit('close')">关闭</button>
      </div>
      <div class="drawer-form-body">
        <div class="url-paste-box">
          <label for="quick-url">Quick paste connection URL</label>
          <div class="url-paste-row">
            <input
              id="quick-url"
              v-model="quickUrl"
              class="input mono"
              type="text"
              placeholder="postgres://readonly:pass@host:5432/mydb or mysql://..."
              @keydown.enter.prevent="applyQuickUrl"
            />
            <button type="button" class="btn" @click="applyQuickUrl">Parse URL</button>
          </div>
          <span v-if="urlNotice" class="field-hint">{{ urlNotice }}</span>
        </div>
        <div class="form-grid">
          <div class="field full">
            <label for="profile-name">连接名称</label>
            <input id="profile-name" v-model="profileName" class="input" type="text" placeholder="例如：生产只读 / 本地 SQLite" />
            <span class="field-hint">留空时按数据库或文件自动命名。</span>
            <span v-if="errors.name" class="field-error">{{ errors.name }}</span>
          </div>
          <div class="field full">
            <label for="project-root">项目目录</label>
            <input id="project-root" v-model="draft.project_root" class="input" type="text" placeholder="本地工作区路径" />
            <span class="field-hint">语义资产与导出结果写到这个目录。</span>
            <span v-if="errors.project_root" class="field-error">{{ errors.project_root }}</span>
          </div>
          <div class="field full">
            <label for="driver">连接类型</label>
            <select id="driver" v-model="draft.driver" class="input">
              <option v-for="type in catalog" :key="type.key" :value="type.key">
                {{ type.label }}{{ type.enabled ? "" : "（驱动未启用）" }}
              </option>
            </select>
            <span v-if="errors.driver" class="field-error">{{ errors.driver }}</span>
          </div>
          <template v-if="!isFile">
            <div class="field">
              <label for="host">主机</label>
              <input id="host" v-model="draft.host" class="input" type="text" placeholder="例如：10.0.3.21" />
              <span v-if="errors.host" class="field-error">{{ errors.host }}</span>
            </div>
            <div class="field">
              <label for="port">端口</label>
              <input id="port" v-model.number="draft.port" class="input" type="number" min="1" max="65535" />
              <span v-if="errors.port" class="field-error">{{ errors.port }}</span>
            </div>
            <div class="field">
              <label for="database">数据库</label>
              <input id="database" v-model="draft.database" class="input" type="text" placeholder="例如：sales" />
            </div>
            <div class="field">
              <label for="username">用户名</label>
              <input id="username" v-model="draft.username" class="input" type="text" placeholder="只读账号" />
              <span v-if="errors.username" class="field-error">{{ errors.username }}</span>
            </div>
            <div v-if="needsPassword" class="field full">
              <label for="password">密码</label>
              <input id="password" v-model="password" class="input" type="password" autocomplete="new-password" placeholder="保存在系统凭据库，可留空沿用已存密码" />
              <span class="field-hint">密码用系统凭据库保管，不写入项目目录或本地缓存。</span>
            </div>
          </template>
          <template v-else>
            <div class="field full">
              <label for="sqlite-path">SQLite 文件</label>
              <input id="sqlite-path" v-model="draft.sqlite_path" class="input" type="text" placeholder="本地只读 .db 文件" />
              <span class="field-hint">可留空，稍后再补。</span>
            </div>
          </template>
          <div class="field full">
            <label for="sql-directory">SQL 来源目录（可选）</label>
            <input id="sql-directory" v-model="draft.sql_directory" class="input" type="text" placeholder="留空使用项目目录下的 queries" />
          </div>
          <div class="field full">
            <div class="checkbox-line">
              <input id="profile-columns" v-model="draft.with_profile" type="checkbox" />
              <label for="profile-columns">汇总列级数据特征（默认关闭，仅采集只读元数据）</label>
            </div>
          </div>
        </div>

        <div v-if="testState.status !== 'idle'" class="test-box" :class="testState.status" role="status">
          {{ testState.message }}
        </div>
      </div>
      <div class="drawer-foot">
        <span class="field-hint">只读连接，不会修改数据库。</span>
        <div class="drawer-actions">
          <button type="button" class="btn" :disabled="testing" @click="runTest">
            {{ testing ? "测试中…" : "测试连接" }}
          </button>
          <button type="button" class="btn" @click="emit('close')">取消</button>
          <button type="button" class="btn primary" :disabled="busy || saving" @click="save">保存连接</button>
        </div>
      </div>
    </form>
  </section>
</template>
