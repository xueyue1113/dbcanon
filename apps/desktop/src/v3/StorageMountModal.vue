<script setup lang="ts">
import { reactive, ref } from "vue";
import {
  KB_SOURCE_KINDS,
  STORAGE_MOUNT_KINDS,
  loadStorageSettings,
  saveStorageSettings,
  type KbSourceKind,
  type StorageMountHealth,
  type StorageMountKind,
  type StorageWorkspaceSettings,
} from "./api/studio";
import { showToast, t } from "./state";

const settings = ref<StorageWorkspaceSettings>(loadStorageSettings());

const newMount = reactive<{ name: string; kind: StorageMountKind; endpoint: string }>({
  name: "",
  kind: "S3Compat",
  endpoint: "",
});

const newKb = reactive<{ name: string; kind: KbSourceKind; location: string }>({
  name: "",
  kind: "Obsidian",
  location: "",
});

function persist(): void {
  saveStorageSettings(settings.value);
  showToast(t("studioSavedLocal"), { tone: "success" });
}

function addMount(): void {
  if (!newMount.name.trim() || !newMount.endpoint.trim()) return;
  settings.value.mounts.push({
    id: `mnt-${Date.now().toString(36)}`,
    name: newMount.name.trim(),
    kind: newMount.kind,
    endpoint: newMount.endpoint.trim(),
    prefix: "",
    readonly: true,
    health: "unchecked",
    lastCheckedAt: new Date().toISOString(),
  });
  newMount.name = "";
  newMount.endpoint = "";
  persist();
}

function removeMount(id: string): void {
  settings.value.mounts = settings.value.mounts.filter((m) => m.id !== id);
  persist();
}

function addKb(): void {
  if (!newKb.name.trim() || !newKb.location.trim()) return;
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
  persist();
}

function removeKb(id: string): void {
  settings.value.kbSources = settings.value.kbSources.filter((s) => s.id !== id);
  persist();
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
    <div class="storage-toggle-card">
      <div>
        <div class="storage-toggle-title">{{ t("studioAirGappedLabel") }}</div>
        <div class="storage-toggle-desc">{{ t("studioAirGappedDesc") }}</div>
      </div>
      <input v-model="settings.airGappedMode" type="checkbox" @change="persist" />
    </div>

    <div class="storage-toggle-card">
      <div>
        <div class="storage-toggle-title">{{ t("studioE2eeLabel") }}</div>
        <div class="storage-toggle-desc">{{ t("studioE2eeDesc") }}</div>
      </div>
      <input v-model="settings.clientE2eeEnabled" type="checkbox" @change="persist" />
    </div>

    <div class="studio-section-block">
      <div class="studio-section-label">{{ t("studioMountsTitle") }}</div>
      <div v-if="!settings.mounts.length" class="studio-popup-detail">{{ t("studioMountEmpty") }}</div>
      <div class="storage-list">
        <div v-for="mnt in settings.mounts" :key="mnt.id" class="storage-row">
          <div class="storage-row-meta">
            <span class="storage-row-name">{{ mnt.name }} · {{ mnt.kind }}</span>
            <span class="storage-row-sub">{{ mnt.endpoint }}</span>
          </div>
          <div class="studio-badges">
            <span v-if="mnt.readonly" class="studio-badge">{{ t("studioMountReadonly") }}</span>
            <span class="studio-badge" :class="healthClass(mnt.health)">{{ healthLabel(mnt.health) }}</span>
            <button type="button" class="btn btn-sm" @click="removeMount(mnt.id)">
              {{ t("studioMountRemove") }}
            </button>
          </div>
        </div>
      </div>
      <div class="storage-form-grid">
        <input v-model="newMount.name" type="text" class="storage-input" :placeholder="t('studioMountName')" />
        <select v-model="newMount.kind" class="storage-input" :aria-label="t('studioMountKind')">
          <option v-for="kind in STORAGE_MOUNT_KINDS" :key="kind" :value="kind">{{ kind }}</option>
        </select>
        <input v-model="newMount.endpoint" type="text" class="storage-input" :placeholder="t('studioMountEndpoint')" />
        <button type="button" class="btn btn-sm btn-teal" @click="addMount">{{ t("studioMountAdd") }}</button>
      </div>
    </div>

    <div class="studio-section-block">
      <div class="studio-section-label">{{ t("studioKbTitle") }}</div>
      <div v-if="!settings.kbSources.length" class="studio-popup-detail">{{ t("studioKbEmpty") }}</div>
      <div class="storage-list">
        <div v-for="kb in settings.kbSources" :key="kb.id" class="storage-row">
          <div class="storage-row-meta">
            <span class="storage-row-name">{{ kb.name }} · {{ kb.kind }}</span>
            <span class="storage-row-sub">{{ kb.location }}</span>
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
          <option v-for="kind in KB_SOURCE_KINDS" :key="kind" :value="kind">{{ kind }}</option>
        </select>
        <input v-model="newKb.location" type="text" class="storage-input" :placeholder="t('studioKbLocation')" />
        <button type="button" class="btn btn-sm btn-teal" @click="addKb">{{ t("studioKbAdd") }}</button>
      </div>
    </div>
  </div>
</template>
