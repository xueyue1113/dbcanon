<script setup lang="ts">
import { computed, ref } from "vue";
import { driverLabel, endpointLabel, type ConnectionProfile } from "../../lib/connections";
import { translate, type UiLang } from "../../lib/i18n";

const props = defineProps<{
  profiles: ConnectionProfile[];
  activeProfileId: string | null;
  queryActive: boolean;
  projectLabel: string;
  lang?: UiLang;
}>();

const emit = defineEmits<{
  "new-connection": [];
  "edit-connection": [profileId: string];
  "activate-connection": [profileId: string];
  "duplicate-connection": [profileId: string];
  "remove-connection": [profileId: string];
  "open-connection-settings": [];
  "run-demo": [];
  query: [];
}>();

const search = ref("");
const confirmRemoveId = ref<string | null>(null);
const currentLang = computed<UiLang>(() => props.lang ?? "en");
const t = (key: string) => translate(currentLang.value, key);

const filtered = computed(() => {
  const term = search.value.trim().toLowerCase();
  if (!term) return props.profiles;
  return props.profiles.filter((profile) => {
    const haystack = `${profile.name} ${driverLabel(profile.form.driver)} ${endpointLabel(profile.form)}`.toLowerCase();
    return haystack.includes(term);
  });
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
  <aside class="sidebar-pane">
    <div class="sidebar-head">
      <div class="sidebar-brand">
        <div class="brand">
          <span class="brand-mark" aria-hidden="true">
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none">
              <rect x="2" y="2.5" width="12" height="3.2" rx="1" stroke="currentColor" stroke-width="1.5" />
              <rect x="2" y="6.8" width="12" height="3.2" rx="1" stroke="currentColor" stroke-width="1.5" />
              <rect x="2" y="11.1" width="7.5" height="2.4" rx="1" fill="currentColor" />
            </svg>
          </span>
          <span class="brand-name">dbcanon</span>
        </div>
        <span class="readonly-pill">{{ t("toolbar.readonly") }}</span>
      </div>
      <input
        v-model="search"
        class="input sidebar-search"
        type="text"
        :placeholder="t('sidebar.search')"
        :aria-label="t('sidebar.search')"
      />
      <div class="sidebar-section-head">
        <span>{{ t("sidebar.connections") }}</span>
        <button type="button" class="btn link" @click="emit('new-connection')">{{ t("sidebar.new") }}</button>
      </div>
    </div>

    <div v-if="filtered.length" class="conn-list">
      <div v-for="profile in filtered" :key="profile.id" class="conn-row" :class="{ active: profile.id === activeProfileId }">
        <button
          type="button"
          class="conn-main"
          :aria-current="profile.id === activeProfileId ? 'page' : undefined"
          @click="emit('activate-connection', profile.id)"
        >
          <span class="conn-dot" :class="statusClass(profile)"></span>
          <span class="conn-text">
            <span class="conn-name">{{ profile.name }}</span>
            <span class="conn-meta">{{ driverLabel(profile.form.driver) }} · {{ endpointLabel(profile.form) }}</span>
          </span>
          <span v-if="profile.id === activeProfileId" class="conn-flag">{{ t("sidebar.current") }}</span>
        </button>
        <div class="conn-actions">
          <button type="button" class="btn link" @click.stop="emit('edit-connection', profile.id)">{{ t("sidebar.edit") }}</button>
          <button type="button" class="btn link" @click.stop="emit('duplicate-connection', profile.id)">{{ t("sidebar.duplicate") }}</button>
          <button type="button" class="btn link" @click.stop="emit('activate-connection', profile.id)">{{ t("sidebar.activate") }}</button>
          <template v-if="confirmRemoveId === profile.id">
            <button type="button" class="btn link danger" @click.stop="confirmRemove(profile.id)">{{ t("sidebar.confirmDelete") }}</button>
            <button type="button" class="btn link" @click.stop="confirmRemoveId = null">{{ t("sidebar.cancel") }}</button>
          </template>
          <button v-else type="button" class="btn link danger" @click.stop="requestRemove(profile.id)">{{ t("sidebar.delete") }}</button>
        </div>
      </div>
    </div>
    <div v-else class="sidebar-empty">
      <strong>{{ profiles.length ? t("sidebar.emptyMatch") : t("sidebar.emptyTitle") }}</strong>
      <span>{{ profiles.length ? t("sidebar.emptyMatchHint") : t("sidebar.emptyHint") }}</span>
      <div class="sidebar-empty-actions">
        <button type="button" class="btn primary" @click="emit('new-connection')">{{ t("sidebar.newBtn") }}</button>
        <button v-if="!profiles.length" type="button" class="btn" @click="emit('run-demo')">{{ t("toolbar.demo") }}</button>
      </div>
    </div>

    <div class="sidebar-footer-actions">
      <button type="button" class="btn" @click="emit('open-connection-settings')">{{ t("sidebar.settingsBtn") }}</button>
      <button type="button" class="btn query-entry" :class="{ active: queryActive }" @click="emit('query')">{{ t("sidebar.queryBtn") }}</button>
      <span class="conn-meta mono" :title="projectLabel">{{ projectLabel }}</span>
    </div>
  </aside>
</template>
