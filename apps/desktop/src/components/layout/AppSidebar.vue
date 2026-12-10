<script setup lang="ts">
import { computed, ref } from "vue";
import { driverLabel, endpointLabel, type ConnectionProfile } from "../../lib/connections";
import { translate, type UiLang } from "../../lib/i18n";

const props = defineProps<{
  profiles: ConnectionProfile[];
  activeProfileId: string | null;
  projectLabel: string;
  lang?: UiLang;
  activeTab?: string;
  pendingCount?: number;
  version?: string;
}>();

const emit = defineEmits<{
  "new-connection": [];
  "edit-connection": [profileId: string];
  "activate-connection": [profileId: string];
  "duplicate-connection": [profileId: string];
  "remove-connection": [profileId: string];
  "open-connection-settings": [];
  "run-demo": [];
  navigate: [tab: string];
  "scan-history": [];
}>();

const confirmRemoveId = ref<string | null>(null);
const currentLang = computed<UiLang>(() => props.lang ?? "en");
const t = (key: string) => translate(currentLang.value, key);

const todayActive = computed(() => props.activeTab === "overview");
const governanceActive = computed(() =>
  ["triage", "concepts", "mappings", "metrics", "issues"].includes(props.activeTab ?? ""),
);
const assetsActive = computed(() => ["assets", "export"].includes(props.activeTab ?? ""));
const dictionaryActive = computed(() => ["dictionary", "ask"].includes(props.activeTab ?? ""));
const settingsActive = computed(() => ["settings", "drivers"].includes(props.activeTab ?? ""));

const activeProfile = computed(() => props.profiles.find((item) => item.id === props.activeProfileId) ?? null);

const lastScanShort = computed(() => {
  const stamp = activeProfile.value?.updatedAt ?? "";
  const found = /T(\d{2}:\d{2})/.exec(stamp);
  return found ? found[1] : t("nav.synced");
});

function statusClass(profile: ConnectionProfile): string {
  if (profile.lastStatus === "已加载") return profile.id === props.activeProfileId ? "live" : "";
  if (profile.lastStatus === "读取失败" || profile.lastStatus === "打开失败") return "failed";
  return "";
}

function requestRemove(profileId: string): void {
  confirmRemoveId.value = profileId;
}

function confirmRemove(profileId: string): void {
  confirmRemoveId.value = null;
  emit("remove-connection", profileId);
}
</script>

<template>
  <aside class="sidebar-pane wbnav">
    <div class="wbnav-brand">
      <div class="wbnav-logo">db</div>
      <b>dbcanon</b>
      <em v-if="version">{{ version }}</em>
    </div>

    <div class="wbnav-scroll">
      <div class="wbnav-items">
        <button type="button" class="wbnav-item" :class="{ on: dictionaryActive }" @click="emit('navigate', 'dictionary')">
          <span class="lb">数据字典/口径</span>
        </button>
        <button type="button" class="wbnav-item" :class="{ on: props.activeTab === 'ask' }" @click="emit('navigate', 'ask')">
          <span class="lb">提问</span>
        </button>
        <button type="button" class="wbnav-item" :class="{ on: todayActive }" @click="emit('navigate', 'overview')">
          <span class="lb">{{ t("nav.today") }}</span>
        </button>
        <button type="button" class="wbnav-item" :class="{ on: governanceActive }" @click="emit('navigate', 'triage')">
          <span class="lb">{{ t("nav.governance") }}</span>
          <span v-if="pendingCount" class="n" aria-hidden="true">{{ pendingCount }}</span>
        </button>
        <button type="button" class="wbnav-item" :class="{ on: assetsActive }" @click="emit('navigate', 'assets')">
          <span class="lb">{{ t("nav.assets") }}</span>
        </button>
      </div>

      <div class="wbnav-label">
        <span>{{ t("nav.sources") }}</span>
        <button type="button" class="a" @click="emit('new-connection')">{{ t("sidebar.new") }}</button>
      </div>

      <div v-if="profiles.length" class="wbnav-conns">
        <div v-for="profile in profiles" :key="profile.id" class="wbnav-connrow">
          <button
            type="button"
            class="wbnav-conn"
            :class="{ on: profile.id === activeProfileId }"
            :aria-current="profile.id === activeProfileId ? 'page' : undefined"
            @click="emit('activate-connection', profile.id)"
          >
            <span class="dot" :class="statusClass(profile)"></span>
            <span class="tx">
              <b>{{ profile.name }}</b>
              <span>{{ driverLabel(profile.form.driver) }} · {{ endpointLabel(profile.form) }}</span>
            </span>
            <span v-if="profile.id === activeProfileId" class="flag">{{ t("sidebar.current") }}</span>
          </button>
          <div class="wbnav-connactions">
            <button type="button" class="a" @click.stop="emit('edit-connection', profile.id)">{{ t("sidebar.edit") }}</button>
            <button type="button" class="a" @click.stop="emit('duplicate-connection', profile.id)">{{ t("sidebar.duplicate") }}</button>
            <template v-if="confirmRemoveId === profile.id">
              <button type="button" class="a danger" @click.stop="confirmRemove(profile.id)">{{ t("sidebar.confirmDelete") }}</button>
              <button type="button" class="a" @click.stop="confirmRemoveId = null">{{ t("sidebar.cancel") }}</button>
            </template>
            <button v-else type="button" class="a danger" @click.stop="requestRemove(profile.id)">{{ t("sidebar.delete") }}</button>
          </div>
        </div>
      </div>
      <div v-else class="wbnav-empty">
        <div>{{ t("sidebar.emptyTitle") }}</div>
        <button type="button" @click="emit('new-connection')">{{ t("sidebar.newBtn") }}</button>
        <button type="button" @click="emit('run-demo')">{{ t("toolbar.demo") }}</button>
      </div>

      <div class="wbnav-label">{{ t("nav.records") }}</div>
      <div class="wbnav-items">
        <button type="button" class="wbnav-item" @click="emit('scan-history')">
          <span class="lb">{{ t("nav.scanHistory") }}</span>
        </button>
      </div>

      <div class="wbnav-actions" style="padding-top: 6px">
        <button type="button" class="wb-linkbtn" style="padding: 0 9px" @click="emit('open-connection-settings')">
          {{ t("sidebar.settingsBtn") }}
        </button>
      </div>
    </div>

    <div class="wbnav-foot" :title="projectLabel">
      <div>{{ t("nav.readonly") }}</div>
      <div>{{ t("nav.lastScan") }} {{ lastScanShort }}</div>
    </div>

    <div class="wbnav-actions">
      <button type="button" class="wbnav-settings" :class="{ on: settingsActive }" @click="emit('navigate', 'settings')">
        <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round">
          <path d="M2.2 4.6h5.1M11.4 4.6h2.4" /><circle cx="9.3" cy="4.6" r="1.4" />
          <path d="M2.2 11.4h2.6M8.9 11.4h4.9" /><circle cx="6.8" cy="11.4" r="1.4" />
        </svg>
        {{ t("mode.settings") }}
      </button>
    </div>
  </aside>
</template>