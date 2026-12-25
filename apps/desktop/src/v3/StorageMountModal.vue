<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import GovSwitch from "./GovSwitch.vue";
import {
  KB_SOURCE_KINDS,
  STORAGE_MOUNT_KINDS,
  hasTauriIpc,
  isRemoteKbKind,
  isRemoteMountKind,
  loadStorageSettings,
  mapKbKindToBackend,
  mapMountKindToBackend,
  saveStorageSettings,
  studioKbSourcesSave,
  studioStorageHealth,
  studioStorageSave,
  type KbSourceKind,
  type StorageMountConfig,
  type StorageMountHealth,
  type StorageMountKind,
  type StorageWorkspaceSettings,
  type StudioStorageHealthPayload,
} from "./api/studio";
import { projectRoot, showToast, t } from "./state";

const settings = ref<StorageWorkspaceSettings>(loadStorageSettings());
const healthPayload = ref<StudioStorageHealthPayload | null>(null);
const healthLoading = ref(false);
const healthError = ref("");

const newMount = reactive<{ name: string; kind: StorageMountKind; endpoint: string }>({
  name: "",
  kind: "Local",
  endpoint: "",
});

const newKb = reactive<{ name: string; kind: KbSourceKind; location: string }>({
  name: "",
  kind: "LocalDir",
  location: "",
});

const mountEndpointPlaceholder = computed(() => {
  if (newMount.kind === "Local") return t("studioMountPhLocal");
  if (newMount.kind === "S3Compat") return t("studioMountPhS3");
  if (newMount.kind === "SFTP") return t("studioMountPhSftp");
  if (newMount.kind === "WebDav") return t("studioMountPhWebDav");
  if (newMount.kind === "GitRemote") return t("studioMountPhGit");
  return t("studioMountPhHttp");
});

const kbLocationPlaceholder = computed(() => {
  if (newKb.kind === "LocalDir") return t("studioKbPhLocalDir");
  if (newKb.kind === "Obsidian") return t("studioKbPhObsidian");
  return t("studioKbPhUrl");
});

async function checkHealth(): Promise<void> {
  if (!projectRoot.value || !hasTauriIpc()) return;
  healthLoading.value = true;
  healthError.value = "";
  try {
    healthPayload.value = await studioStorageHealth(projectRoot.value);
  } catch (err) {
    healthError.value = err instanceof Error ? err.message : String(err);
  } finally {
    healthLoading.value = false;
  }
}

async function persistStorage(): Promise<void> {
  saveStorageSettings(settings.value);
  if (!projectRoot.value || !hasTauriIpc()) {
    showToast(t("studioSavedLocal"), { tone: "success" });
    return;
  }
  try {
    const mapped = settings.value.mounts.map((m) => ({
      id: m.id,
      kind: mapMountKindToBackend(m.kind),
      uri: m.endpoint,
      base_path: m.prefix ?? "",
      readonly: m.readonly,
    }));
    healthPayload.value = await studioStorageSave(
      projectRoot.value,
      mapped,
      settings.value.airGappedMode,
    );
    showToast(t("studioSavedDisk"), { tone: "success" });
  } catch {
    showToast(t("studioSavedDiskWarn"), { tone: "warn" });
  }
}

async function persistKb(): Promise<void> {
  saveStorageSettings(settings.value);
  if (!projectRoot.value || !hasTauriIpc()) {
    showToast(t("studioSavedLocal"), { tone: "success" });
    return;
  }
  try {
    const mapped = settings.value.kbSources.map((s) => ({
      id: s.id,
      name: s.name,
      kind: mapKbKindToBackend(s.kind),
      uri: s.location,
      enabled: s.enabled,
    }));
    const count = await studioKbSourcesSave(projectRoot.value, mapped);
    showToast(t("studioKbSavedDisk", count), { tone: "success" });
  } catch {
    showToast(t("studioSavedDiskWarn"), { tone: "warn" });
  }
}

function persistLocalOnly(): void {
  saveStorageSettings(settings.value);
  showToast(t("studioSavedLocal"), { tone: "success" });
}

onMounted(() => {
  void checkHealth();
});

function mountKindLabel(kind: StorageMountKind): string {
  if (kind === "Local") return t("studioMountKindLocal");
  if (kind === "S3Compat") return t("studioMountKindS3");
  if (kind === "SFTP") return t("studioMountKindSftp");
  if (kind === "WebDav") return t("studioMountKindWebDav");
  if (kind === "GitRemote") return t("studioMountKindGit");
  return t("studioMountKindHttp");
}

function kbKindLabel(kind: KbSourceKind): string {
  if (kind === "LocalDir") return t("studioKbKindLocalDir");
  if (kind === "Obsidian") return t("studioKbKindObsidian");
  if (kind === "Confluence") return t("studioKbKindConfluence");
  if (kind === "Feishu") return t("studioKbKindFeishu");
  if (kind === "Yuque") return t("studioKbKindYuque");
  if (kind === "Notion") return t("studioKbKindNotion");
  return t("studioKbKindExternalRag");
}

function isDefaultMount(mnt: StorageMountConfig): boolean {
  return mnt.id === "mnt-local-default";
}

function mountDisplayName(mnt: StorageMountConfig): string {
  if (isDefaultMount(mnt) && mnt.name === "Local Governance Vault") {
    return t("studioMountDefaultName");
  }
  return mnt.name;
}

function addMount(): void {
  if (!newMount.name.trim() || !newMount.endpoint.trim()) {
    showToast(t("studioMountFillRequired"), { tone: "warn" });
    return;
  }
  settings.value.mounts.push({
    id: `mnt-${Date.now().toString(36)}`,
    name: newMount.name.trim(),
    kind: newMount.kind,
    endpoint: newMount.endpoint.trim(),
    prefix: "",
    readonly: newMount.kind !== "Local",
    health: "unchecked",
    lastCheckedAt: new Date().toISOString(),
  });
  newMount.name = "";
  newMount.endpoint = "";
  void persistStorage();
}

function removeMount(id: string): void {
  if (id === "mnt-local-default") return;
  settings.value.mounts = settings.value.mounts.filter((m) => m.id !== id);
  void persistStorage();
}

function addKb(): void {
  if (!newKb.name.trim() || !newKb.location.trim()) {
    showToast(t("studioKbFillRequired"), { tone: "warn" });
    return;
  }
  settings.value.kbSources.push({
    id: `kb-${Date.now().toString(36)}`,
    name: newKb.name.trim(),
    kind: newKb.kind,
    location: newKb.location.trim(),
    enabled: true,
    docCount: 0,
    lastSyncedAt: "",
  });
  newKb.name = "";
  newKb.location = "";
  void persistKb();
}

function removeKb(id: string): void {
  settings.value.kbSources = settings.value.kbSources.filter((s) => s.id !== id);
  void persistKb();
}

function healthLabel(health: StorageMountHealth): string {
  if (health === "healthy") return t("studioMountHealthHealthy");
  if (health === "degraded") return t("studioMountHealthDegraded");
  if (health === "offline") return t("studioMountHealthOffline");
  return t("studioMountHealthUnchecked");
}

function healthClass(health: StorageMountHealth): string {
  if (health === "healthy") return "ok";
  if (health === "degraded") return "warn";
  return "";
}
</script>

<template>
  <div class="storage-panel">
    <div class="storage-section">
      <div class="storage-section-head">
        <div class="storage-section-title">{{ t("studioMountsTitle") }}</div>
        <div class="storage-section-desc">{{ t("studioMountsDesc") }}</div>
      </div>

      <div v-if="projectRoot" class="storage-health-bar">
        <div class="storage-health-meta">
          <span
            class="studio-badge"
            :class="healthPayload?.healthy ? 'ok' : healthPayload?.security_findings.length ? 'warn' : ''"
          >
            {{
              healthPayload?.configured
                ? t("studioStorageHealthConfigured")
                : t("studioStorageHealthNotConfigured")
            }}
          </span>
          <span v-if="healthPayload?.healthy" class="studio-badge ok">
            {{ t("studioStorageHealthHealthy") }}
          </span>
          <span v-if="healthError" class="studio-badge warn">
            {{ t("studioStorageHealthError") }}: {{ healthError }}
          </span>
        </div>
        <button type="button" class="btn btn-sm" :disabled="healthLoading" @click="checkHealth">
          {{ healthLoading ? t("studioStorageChecking") : t("studioStorageCheckHealth") }}
        </button>
      </div>

      <div v-if="healthPayload?.security_findings.length" class="storage-findings">
        <div class="storage-row-name">{{ t("studioStorageHealthFindings") }}</div>
        <div
          v-for="(finding, idx) in healthPayload.security_findings"
          :key="`${finding.code}-${idx}`"
          class="storage-finding-item"
        >
          <span class="studio-badge" :class="finding.severity === 'error' ? 'warn' : ''">
            {{ finding.mount_id }} · {{ finding.code }}
          </span>
          <span>{{ finding.message }}</span>
        </div>
      </div>

      <div v-if="!settings.mounts.length" class="studio-popup-detail">{{ t("studioMountEmpty") }}</div>
      <div class="storage-list">
        <div v-for="mnt in settings.mounts" :key="mnt.id" class="storage-row">
          <div class="storage-row-meta">
            <div class="storage-row-title-line">
              <span class="storage-row-name">{{ mountDisplayName(mnt) }}</span>
              <span class="storage-kind-tag">{{ mountKindLabel(mnt.kind) }}</span>
              <span v-if="isRemoteMountKind(mnt.kind)" class="storage-cli-tag">{{ t("studioYamlCliTag") }}</span>
            </div>
            <span class="storage-row-sub mono">{{ mnt.endpoint }}</span>
          </div>
          <div class="studio-badges">
            <span v-if="isDefaultMount(mnt)" class="studio-badge">{{ t("studioMountDefaultBadge") }}</span>
            <span v-else-if="mnt.readonly" class="studio-badge">{{ t("studioMountReadonly") }}</span>
            <span class="studio-badge" :class="healthClass(mnt.health)">{{ healthLabel(mnt.health) }}</span>
            <button
              v-if="!isDefaultMount(mnt)"
              type="button"
              class="btn btn-sm"
              @click="removeMount(mnt.id)"
            >
              {{ t("studioMountRemove") }}
            </button>
          </div>
        </div>
      </div>

      <div class="storage-form-grid">
        <input v-model="newMount.name" type="text" class="storage-input" :placeholder="t('studioMountName')" />
        <select v-model="newMount.kind" class="storage-input" :aria-label="t('studioMountKind')">
          <option v-for="kind in STORAGE_MOUNT_KINDS" :key="kind" :value="kind">{{ mountKindLabel(kind) }}</option>
        </select>
        <input
          v-model="newMount.endpoint"
          type="text"
          class="storage-input"
          :placeholder="mountEndpointPlaceholder"
        />
        <button type="button" class="btn btn-sm btn-teal" @click="addMount">{{ t("studioMountAdd") }}</button>
      </div>
      <div v-if="isRemoteMountKind(newMount.kind)" class="storage-cli-hint">
        {{ t("studioYamlCliMountHint") }}
      </div>
    </div>

    <div class="storage-section">
      <div class="storage-section-head">
        <div class="storage-section-title">{{ t("studioKbTitle") }}</div>
        <div class="storage-section-desc">{{ t("studioKbDesc") }}</div>
      </div>

      <div v-if="!settings.kbSources.length" class="studio-popup-detail">{{ t("studioKbEmpty") }}</div>
      <div v-else class="storage-list">
        <div v-for="kb in settings.kbSources" :key="kb.id" class="storage-row">
          <div class="storage-row-meta">
            <div class="storage-row-title-line">
              <span class="storage-row-name">{{ kb.name }}</span>
              <span class="storage-kind-tag">{{ kbKindLabel(kb.kind) }}</span>
              <span v-if="isRemoteKbKind(kb.kind)" class="storage-cli-tag">{{ t("studioYamlCliTag") }}</span>
            </div>
            <span class="storage-row-sub mono">{{ kb.location }}</span>
          </div>
          <div class="studio-badges">
            <button type="button" class="btn btn-sm" @click="removeKb(kb.id)">
              {{ t("studioMountRemove") }}
            </button>
          </div>
        </div>
      </div>

      <div class="storage-form-grid">
        <input v-model="newKb.name" type="text" class="storage-input" :placeholder="t('studioKbName')" />
        <select v-model="newKb.kind" class="storage-input" :aria-label="t('studioKbKind')">
          <option v-for="kind in KB_SOURCE_KINDS" :key="kind" :value="kind">{{ kbKindLabel(kind) }}</option>
        </select>
        <input
          v-model="newKb.location"
          type="text"
          class="storage-input"
          :placeholder="kbLocationPlaceholder"
        />
        <button type="button" class="btn btn-sm btn-teal" @click="addKb">{{ t("studioKbAdd") }}</button>
      </div>
      <div v-if="isRemoteKbKind(newKb.kind)" class="storage-cli-hint">
        {{ t("studioYamlCliKbHint") }}
      </div>
    </div>

    <details class="storage-advanced">
      <summary class="storage-advanced-summary">
        <span>{{ t("studioAdvancedSecurityTitle") }}</span>
        <span class="storage-advanced-hint">{{ t("studioAdvancedSecurityHint") }}</span>
      </summary>
      <div class="storage-advanced-body">
        <div class="storage-toggle-card">
          <div>
            <div class="storage-toggle-title">{{ t("studioAirGappedLabel") }}</div>
            <div class="storage-toggle-desc">{{ t("studioAirGappedDesc") }}</div>
          </div>
          <GovSwitch
            :model-value="settings.airGappedMode"
            :label="''"
            :aria-label="t('studioAirGappedLabel')"
            @update:model-value="settings.airGappedMode = $event; persistStorage()"
          />
        </div>

        <div class="storage-toggle-card">
          <div>
            <div class="storage-toggle-title">{{ t("studioE2eeLabel") }}</div>
            <div class="storage-toggle-desc">{{ t("studioE2eeDesc") }}</div>
          </div>
          <GovSwitch
            :model-value="settings.clientE2eeEnabled"
            :label="''"
            :aria-label="t('studioE2eeLabel')"
            @update:model-value="settings.clientE2eeEnabled = $event; persistLocalOnly()"
          />
        </div>
      </div>
    </details>
  </div>
</template>
