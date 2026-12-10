<script setup lang="ts">
import { computed } from "vue";
import SettingsTab from "../settings/SettingsTab.vue";

const props = defineProps<{ workbench: any }>();

const busy = computed(() => props.workbench.busy.value !== null);
const theme = computed(() => props.workbench.theme.value);

function toggleTheme(): void {
  props.workbench.updateSettings({ theme: theme.value === "dark" ? "light" : "dark" });
}
</script>

<template>
  <div class="canon-page">
    <div class="canon-page-head">
      <h2>设置</h2>
      <p>连接管理、语言、主题、更新检查与作者信息。</p>
      <div class="canon-page-actions">
        <button type="button" class="canon-btn primary" @click="workbench.openConnectionDialog()">连接管理</button>
        <button type="button" class="canon-btn" :disabled="busy || !workbench.form.project_root.trim()" @click="workbench.runLoad()">重新读取</button>
        <button type="button" class="canon-btn" @click="workbench.toggleLang()">语言：{{ workbench.lang.value === "zh" ? "中文" : "English" }}</button>
        <button type="button" class="canon-btn" @click="toggleTheme">主题：{{ theme === "dark" ? "深色" : "浅色" }}</button>
        <span class="canon-version">版本 {{ workbench.versionLabel.value || "—" }}</span>
      </div>
    </div>
    <div class="canon-page-body">
      <SettingsTab
        :settings="workbench.settings.value"
        :profiles="workbench.connectionProfiles.value"
        :active-profile-id="workbench.activeConnectionId.value"
        :project-root="workbench.form.project_root"
        :drivers="workbench.availableDrivers.value"
        :live="workbench.isLive.value"
        @update="workbench.updateSettings($event)"
        @reset="workbench.resetSettings()"
        @open-connections="workbench.openConnectionDialog()"
        @activate-connection="workbench.activateConnection($event)"
      />
    </div>
  </div>
</template>
