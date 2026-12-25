<script setup lang="ts">
import { computed, ref } from "vue";
import GovSwitch from "../GovSwitch.vue";
import Icon from "../Icon.vue";
import SegmentedTabs from "../SegmentedTabs.vue";
import { downloadBlob } from "../clipboard";
import {
  applyDocumentAttrs,
  persistPreferences,
  prefs,
  resolvedTheme,
  savePrefs,
  setLang,
  setTheme,
  state,
  t,
  toast,
  type AccentPreset,
  type Prefs,
  type ThemeChoice,
} from "../state";

type TabItem = { value: string; label: string; disabled?: boolean };

const LAYOUT_DEFAULTS = { railWidth: 236, triageLeft: 520, drawerWidth: 540, semanticLeft: 440 };
const importInput = ref<HTMLInputElement | null>(null);
const backupError = ref("");

const ACCENT_THEME_SWATCHES: { id: AccentPreset; hex: string; labelKey: string }[] = [
  { id: "emerald", hex: "#10b981", labelKey: "settingAccentEmerald" },
  { id: "sapphire", hex: "#3b82f6", labelKey: "settingAccentSapphire" },
  { id: "graphite", hex: "#64748b", labelKey: "settingAccentGraphite" },
  { id: "amber", hex: "#d97706", labelKey: "settingAccentAmber" },
];

const ACCENT_PRESETS = [
  { id: "default", hex: "", label: "Default" },
  { id: "blue", hex: "#007aff", label: "Apple Blue" },
  { id: "indigo", hex: "#5e6ad2", label: "Linear Indigo" },
  { id: "teal", hex: "#0d9488", label: "Teal" },
  { id: "emerald", hex: "#10b981", label: "Emerald" },
  { id: "amber", hex: "#d97706", label: "Amber" },
  { id: "rose", hex: "#e11d48", label: "Rose" },
  { id: "graphite", hex: "#64748b", label: "Graphite" },
];

const THEME_ITEMS = computed<TabItem[]>(() => [
  { value: "light", label: t("settingThemeLight") },
  { value: "dark", label: t("settingThemeDark") },
  { value: "system", label: t("settingThemeSystem") },
]);

const DENSITY_ITEMS = computed<TabItem[]>(() => [
  { value: "comfortable", label: t("settingDensityComfort") },
  { value: "compact", label: t("settingDensityCompact") },
]);

const ROLE_PROFILE_STORAGE_KEY = "dbcanon.v3.roleProfile";
type RoleProfileId = "dba" | "dw_engineer" | "security_officer" | "analyst";

function readInitialRoleProfile(): RoleProfileId {
  try {
    const raw = localStorage.getItem(ROLE_PROFILE_STORAGE_KEY);
    if (raw === "dba" || raw === "dw_engineer" || raw === "security_officer" || raw === "analyst") {
      return raw;
    }
  } catch {
    return "dba";
  }
  return "dba";
}

const roleProfile = ref<RoleProfileId>(readInitialRoleProfile());
const ROLE_PROFILE_ITEMS = computed<TabItem[]>(() => [
  { value: "dba", label: t("settingRoleProfileDba") },
  { value: "dw_engineer", label: t("settingRoleProfileDw") },
  { value: "security_officer", label: t("settingRoleProfileSec") },
  { value: "analyst", label: t("settingRoleProfileAnalyst") },
]);

function applyRoleProfile(value: string): void {
  const next: RoleProfileId =
    value === "dw_engineer" || value === "security_officer" || value === "analyst" ? value : "dba";
  roleProfile.value = next;
  try {
    localStorage.setItem(ROLE_PROFILE_STORAGE_KEY, next);
  } catch {
    void 0;
  }
  const label = ROLE_PROFILE_ITEMS.value.find((item) => item.value === next)?.label ?? next;
  toast(t("settingRoleProfileSaved", label));
}

const densityValue = computed(() => (state.density === "compact" ? "compact" : "comfortable"));

function applyAccentPreset(preset: AccentPreset): void {
  savePrefs({ accent: preset, accentColor: "" });
  applyDocumentAttrs();
}

function applyAccentColor(hex: string): void {
  savePrefs({ accentColor: hex });
}

function applyThemeChoice(value: string): void {
  setTheme(value as ThemeChoice);
}

function applyDensity(value: string): void {
  state.density = value === "compact" ? "compact" : "comfort";
  persistPreferences();
  applyDocumentAttrs();
}

function resetLayout(): void {
  savePrefs({ ...LAYOUT_DEFAULTS });
  toast(t("settingLayoutResetDone"));
}

function readJsonStorage<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

function collectLineageBookmarks(): Record<string, unknown[]> {
  const result: Record<string, unknown[]> = {};
  try {
    for (let i = 0; i < localStorage.length; i += 1) {
      const key = localStorage.key(i);
      if (!key || !key.startsWith("dbcanon.v3.lineage.bookmarks.")) continue;
      const parsed = readJsonStorage<unknown>(key, []);
      if (Array.isArray(parsed)) result[key] = parsed;
    }
  } catch {
    return result;
  }
  return result;
}

function exportWorkspaceBackup(): void {
  backupError.value = "";
  const payload = {
    version: "0.1.16",
    exportedAt: new Date().toISOString(),
    preferences: {
      lang: state.lang,
      theme: state.theme,
      density: state.density,
      prefs: { ...prefs },
    },
    pinnedTables: readJsonStorage<Record<string, string[]>>("dbcanon.v3.pinnedTables", {}),
    querySnippets: readJsonStorage<unknown[]>("dbcanon.v3.querySnippets", []),
    lineageBookmarks: collectLineageBookmarks(),
  };
  const stamp = new Date().toISOString().slice(0, 10);
  downloadBlob(
    new Blob([JSON.stringify(payload, null, 2)], { type: "application/json;charset=utf-8" }),
    `dbcanon-workspace-backup-${stamp}.json`,
  );
  toast(t("settingBackupExported"));
}

function triggerImportBackup(): void {
  backupError.value = "";
  importInput.value?.click();
}

async function onImportBackupFile(event: Event): Promise<void> {
  const target = event.target as HTMLInputElement | null;
  const file = target?.files?.[0];
  if (target) target.value = "";
  if (!file) return;
  backupError.value = "";
  try {
    const text = await file.text();
    const parsed = JSON.parse(text) as Record<string, unknown>;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      throw new Error("invalid");
    }
    const prefBlock = parsed.preferences;
    if (prefBlock && typeof prefBlock === "object" && !Array.isArray(prefBlock)) {
      const p = prefBlock as Record<string, unknown>;
      if (p.lang === "zh" || p.lang === "en") setLang(p.lang);
      if (p.theme === "light" || p.theme === "dark" || p.theme === "system") setTheme(p.theme);
      if (p.density === "comfort" || p.density === "compact") {
        state.density = p.density;
        persistPreferences();
        applyDocumentAttrs();
      }
      if (p.prefs && typeof p.prefs === "object" && !Array.isArray(p.prefs)) {
        savePrefs(p.prefs as Partial<Prefs>);
      }
    }
    if (parsed.pinnedTables && typeof parsed.pinnedTables === "object" && !Array.isArray(parsed.pinnedTables)) {
      try { localStorage.setItem("dbcanon.v3.pinnedTables", JSON.stringify(parsed.pinnedTables)); } catch { undefined; }
      window.dispatchEvent(new CustomEvent("dbcanon:pinned-changed"));
    }
    if (Array.isArray(parsed.querySnippets)) {
      try { localStorage.setItem("dbcanon.v3.querySnippets", JSON.stringify(parsed.querySnippets)); } catch { undefined; }
      window.dispatchEvent(new CustomEvent("dbcanon:snippets-changed"));
    }
    if (parsed.lineageBookmarks && typeof parsed.lineageBookmarks === "object" && !Array.isArray(parsed.lineageBookmarks)) {
      for (const [key, val] of Object.entries(parsed.lineageBookmarks as Record<string, unknown>)) {
        if (key.startsWith("dbcanon.v3.lineage.bookmarks.") && Array.isArray(val)) {
          try { localStorage.setItem(key, JSON.stringify(val)); } catch { undefined; }
        }
      }
      window.dispatchEvent(new CustomEvent("dbcanon:bookmarks-changed"));
    }
    toast(t("settingBackupImported"));
  } catch {
    backupError.value = t("settingBackupInvalid");
  }
}
</script>

<template>
  <div class="settings-group">
    <h3 class="settings-group-title">{{ t("settingsLanguage") }}</h3>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingLangUi") }}</span>
      <select class="select" :value="state.lang" @change="setLang(($event.target as HTMLSelectElement).value as 'zh' | 'en')">
        <option value="zh">{{ t("settingLangZh") }}</option>
        <option value="en">{{ t("settingLangEn") }}</option>
      </select>
    </div>
  </div>
  <div class="settings-group">
    <h3 class="settings-group-title">{{ t("settingsAppearance") }}</h3>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingTheme") }}</span>
      <SegmentedTabs
        :model-value="state.theme"
        :items="THEME_ITEMS"
        size="sm"
        :aria-label="t('settingTheme')"
        @update:model-value="applyThemeChoice"
      />
    </div>
    <div class="setting-row">
      <div>
        <div class="setting-label">{{ t("settingAccentPreset") }}</div>
        <div class="setting-help">{{ t("settingAccentPresetHint") }}</div>
      </div>
      <div class="accent-picker accent-preset-row" role="group" :aria-label="t('settingAccentPreset')">
        <button
          v-for="swatch in ACCENT_THEME_SWATCHES"
          :key="swatch.id"
          type="button"
          class="accent-dot accent-preset-dot"
          :class="{ active: prefs.accent === swatch.id && !prefs.accentColor }"
          :data-accent-choice="swatch.id"
          :style="{ '--swatch': swatch.hex }"
          :title="t(swatch.labelKey)"
          :aria-label="t(swatch.labelKey)"
          :aria-pressed="prefs.accent === swatch.id && !prefs.accentColor"
          @click="applyAccentPreset(swatch.id)"
        ></button>
      </div>
    </div>
    <div class="setting-row">
      <div>
        <div class="setting-label">{{ t("settingAccentColor") }}</div>
        <div class="setting-help">{{ t("settingAccentColorHint") }}</div>
      </div>
      <div class="accent-picker">
        <button
          v-for="swatch in ACCENT_PRESETS"
          :key="swatch.id"
          type="button"
          class="accent-dot"
          :class="{ active: (prefs.accentColor || '').toLowerCase() === swatch.hex, default: !swatch.hex }"
          :style="swatch.hex ? { '--swatch': swatch.hex } : undefined"
          :title="swatch.hex ? swatch.label : t('settingAccentDefault')"
          :aria-label="swatch.hex ? swatch.label : t('settingAccentDefault')"
          @click="applyAccentColor(swatch.hex)"
        ></button>
        <label class="accent-custom" :title="t('settingAccentCustom')">
          <input
            type="color"
            :value="prefs.accentColor || (resolvedTheme === 'dark' ? '#5e6ad2' : '#007aff')"
            :aria-label="t('settingAccentCustom')"
            @input="applyAccentColor(($event.target as HTMLInputElement).value)"
          />
          <span class="mono">{{ prefs.accentColor || t("settingAccentDefault") }}</span>
        </label>
      </div>
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingDensity") }}</span>
      <SegmentedTabs
        :model-value="densityValue"
        :items="DENSITY_ITEMS"
        size="sm"
        :aria-label="t('settingDensity')"
        @update:model-value="applyDensity"
      />
    </div>
    <div class="setting-row">
      <div>
        <div class="setting-label">{{ t("settingRoleProfile") }}</div>
        <div class="setting-help">{{ t("settingRoleProfileHint") }}</div>
      </div>
      <SegmentedTabs
        :model-value="roleProfile"
        :items="ROLE_PROFILE_ITEMS"
        size="sm"
        :aria-label="t('settingRoleProfile')"
        @update:model-value="applyRoleProfile"
      />
    </div>
    <div class="appearance-preview-strip">
      <span class="appearance-preview-label">{{ t("settingPreviewLabel") }}</span>
      <span class="appearance-preview-pill">{{ t("settingPreviewSampleRow") }}</span>
      <span class="appearance-preview-btn">{{ t("settingPreviewSampleBtn") }}</span>
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingNullBars") }}</span>
      <GovSwitch
        :model-value="prefs.nullBars"
        label=""
        :aria-label="t('settingNullBars')"
        @update:model-value="savePrefs({ nullBars: !prefs.nullBars })"
      />
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingConfidence") }}</span>
      <GovSwitch
        :model-value="prefs.confidence"
        label=""
        :aria-label="t('settingConfidence')"
        @update:model-value="savePrefs({ confidence: !prefs.confidence })"
      />
    </div>
    <div class="setting-row">
      <div>
        <div class="setting-label">{{ t("settingLayoutAdjust") }}</div>
        <div class="setting-help">{{ t("settingLayoutAdjustHint") }}</div>
      </div>
      <button class="btn btn-sm" @click="resetLayout()">{{ t("settingLayoutReset") }}</button>
    </div>
  </div>
  <div class="settings-group">
    <h3 class="settings-group-title">{{ t("settingsEditor") }}</h3>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingEditorSize") }}</span>
      <input
        class="input"
        type="number"
        step="0.5"
        :value="prefs.editorSize"
        @change="savePrefs({ editorSize: Math.min(20, Math.max(10, Number(($event.target as HTMLInputElement).value) || 12.5)) })"
      />
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingEditorLimit") }}</span>
      <input
        class="input"
        type="number"
        :value="prefs.defaultLimit"
        @change="savePrefs({ defaultLimit: Math.min(10000, Math.max(1, Math.round(Number(($event.target as HTMLInputElement).value) || 200))) })"
      />
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingEditorTimeout") }}</span>
      <input
        class="input"
        type="number"
        :value="prefs.defaultTimeout"
        @change="savePrefs({ defaultTimeout: Math.min(600, Math.max(1, Math.round(Number(($event.target as HTMLInputElement).value) || 30))) })"
      />
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingEditorValidate") }}</span>
      <GovSwitch
        :model-value="prefs.validate"
        label=""
        :aria-label="t('settingEditorValidate')"
        @update:model-value="savePrefs({ validate: !prefs.validate })"
      />
    </div>
  </div>
  <div class="settings-group">
    <h3 class="settings-group-title">{{ t("settingsNavigation") }}</h3>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingNavGroup") }}</span>
      <select class="select" :value="prefs.navGroup" @change="savePrefs({ navGroup: ($event.target as HTMLSelectElement).value as 'prefix' | 'kind' | 'schema' })">
        <option value="prefix">{{ t("treePrefix") }}</option>
        <option value="kind">{{ t("treeKind") }}</option>
        <option value="schema">{{ t("treeSchema") }}</option>
      </select>
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingNavTemp") }}</span>
      <GovSwitch
        :model-value="prefs.showTemp"
        label=""
        :aria-label="t('settingNavTemp')"
        @update:model-value="savePrefs({ showTemp: !prefs.showTemp })"
      />
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingNavKeys") }}</span>
      <span class="mono setting-shortcut-value">{{ t("settingNavKeysValue") }}</span>
    </div>
  </div>
  <div class="settings-group">
    <h3 class="settings-group-title">{{ t("settingBackupTitle") }}</h3>
    <div class="setting-row">
      <div>
        <div class="setting-label">{{ t("settingBackupTitle") }}</div>
        <div class="setting-help">{{ t("settingBackupHint") }}</div>
      </div>
      <div class="backup-actions">
        <button type="button" class="btn btn-sm" @click="exportWorkspaceBackup()">
          <Icon name="download" :size="12" />
          <span>{{ t("settingBackupExport") }}</span>
        </button>
        <button type="button" class="btn btn-sm btn-teal" @click="triggerImportBackup()">
          <Icon name="publish" :size="12" />
          <span>{{ t("settingBackupImport") }}</span>
        </button>
        <input
          ref="importInput"
          type="file"
          accept=".json,application/json"
          class="backup-file-input"
          @change="onImportBackupFile"
        />
      </div>
    </div>
    <p v-if="backupError" class="setting-inline-error" role="alert">
      <Icon name="alert" :size="12" />
      <span>{{ backupError }}</span>
    </p>
  </div>
</template>

<style scoped>
.accent-preset-dot {
  background: var(--swatch);
}
</style>
