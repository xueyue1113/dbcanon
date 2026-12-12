<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import Icon from "./Icon.vue";
import { appVersion, checkUpdate as runUpdateCheck } from "../lib/update";
import { copyText } from "./clipboard";
import {
  aiConfigGet,
  aiConfigSave,
  aiProbe,
  type AiConfigView,
  type AiProbeView,
} from "./api";
import {
  prefs,
  projectRoot,
  resolvedTheme,
  savePrefs,
  setLang,
  setTheme,
  state,
  t,
  toast,
} from "./state";

type Section =
  | "language"
  | "appearance"
  | "editor"
  | "navigation"
  | "data"
  | "notifications"
  | "ai"
  | "agents"
  | "updates"
  | "about";

const SECTIONS: { key: Section; label: string }[] = [
  { key: "language", label: "settingsLanguage" },
  { key: "appearance", label: "settingsAppearance" },
  { key: "editor", label: "settingsEditor" },
  { key: "navigation", label: "settingsNavigation" },
  { key: "data", label: "settingsData" },
  { key: "notifications", label: "settingsNotifications" },
  { key: "ai", label: "settingsAi" },
  { key: "agents", label: "settingsAgents" },
  { key: "updates", label: "settingsUpdates" },
  { key: "about", label: "settingsAbout" },
];

const active = ref<Section>("language");
const search = ref("");
const version = ref("");
const updateState = ref<"idle" | "latest" | "checking">("idle");

const visibleSections = computed(() => {
  const needle = search.value.trim().toLowerCase();
  return SECTIONS.filter((section) => !needle || t(section.label).toLowerCase().includes(needle));
});

const notWired = computed(() => active.value === "notifications" || active.value === "agents");

const AI_KINDS = ["disabled", "ollama", "openai_compatible", "deepseek", "anthropic"];

const aiForm = reactive({
  kind: "disabled",
  base_url: "",
  model: "",
  api_key: "",
});
const aiView = ref<AiConfigView | null>(null);
const aiProbeResult = ref<AiProbeView | null>(null);
const aiBusy = ref(false);
const aiError = ref("");

function aiKindLabel(kind: string): string {
  return t(`aiKind_${kind}`);
}

async function loadAi(): Promise<void> {
  try {
    const view = await aiConfigGet();
    aiView.value = view;
    aiForm.kind = view.kind;
    aiForm.base_url = view.base_url ?? "";
    aiForm.model = view.model ?? "";
    aiForm.api_key = "";
  } catch (reason) {
    aiError.value = String(reason);
  }
}

async function saveAi(): Promise<void> {
  aiBusy.value = true;
  aiError.value = "";
  try {
    const view = await aiConfigSave({
      kind: aiForm.kind,
      base_url: aiForm.base_url.trim() || null,
      model: aiForm.model.trim() || null,
      api_key: aiForm.api_key.trim() ? aiForm.api_key : null,
    });
    aiView.value = view;
    aiForm.api_key = "";
    toast(t("settingAiSaved"));
  } catch (reason) {
    aiError.value = String(reason);
  } finally {
    aiBusy.value = false;
  }
}

async function probeAi(): Promise<void> {
  aiBusy.value = true;
  aiError.value = "";
  aiProbeResult.value = null;
  try {
    aiProbeResult.value = await aiProbe();
  } catch (reason) {
    aiError.value = String(reason);
  } finally {
    aiBusy.value = false;
  }
}

function pick(section: Section): void {
  active.value = section;
}

async function onCheckUpdate(): Promise<void> {
  if (updateState.value === "checking") return;
  updateState.value = "checking";
  try {
    const result = await runUpdateCheck();
    if (result.available) {
      updateState.value = "idle";
      toast(t("settingUpdateFound", result.latest ?? "—"));
      return;
    }
    updateState.value = "latest";
    toast(t("settingUpdateLatest"));
  } catch (reason) {
    updateState.value = "idle";
    toast(`${t("settingUpdateFailed")}: ${String(reason)}`);
  }
}

function clearCache(): void {
  localStorage.removeItem("dbcanon.v3.cache");
  toast(t("settingCacheDone"));
}

async function copyDiagnostics(): Promise<void> {
  await copyText(`dbcanon ${version.value} · ${resolvedTheme.value} · ${state.lang}`);
  toast(t("toastCopied"));
}

onMounted(async () => {
  void loadAi();
  try {
    version.value = (await appVersion()).version;
  } catch {
    version.value = "—";
  }
});
</script>

<template>
  <div class="backdrop" @click.self="state.settingsOpen = false">
    <div class="modal-sheet settings-sheet">
      <div class="modal-head">
        <div class="modal-title">{{ t("settingsTitle") }}</div>
        <button class="btn btn-sm" @click="state.settingsOpen = false"><Icon name="close" :size="15" /></button>
      </div>
      <div class="modal-body" style="padding: 0">
        <div class="settings-layout">
          <div class="settings-rail">
            <div class="tree-search-wrap" style="margin-bottom: 8px">
              <span class="tree-search-icon"><Icon name="search" :size="12" /></span>
              <input v-model="search" class="tree-search-input" type="text" :placeholder="t('settingsSearch')" />
            </div>
            <button
              v-for="section in visibleSections"
              :key="section.key"
              class="settings-nav-btn"
              :class="{ active: active === section.key }"
              @click="pick(section.key)"
            >
              {{ t(section.label) }}
            </button>
          </div>

          <div class="settings-pane">
            <div v-if="notWired" class="gov-banner" style="margin-bottom: 14px">{{ t("settingNotWired") }}</div>

            <template v-if="active === 'language'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingLangUi") }}</span>
                <select class="select" :value="state.lang" @change="setLang(($event.target as HTMLSelectElement).value as 'zh' | 'en')">
                  <option value="zh">{{ t("settingLangZh") }}</option>
                  <option value="en">{{ t("settingLangEn") }}</option>
                </select>
              </div>
            </template>

            <template v-else-if="active === 'appearance'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingTheme") }}</span>
                <div class="seg-tabs" style="padding: 2px">
                  <button class="seg-tab" :class="{ active: state.theme === 'light' }" style="padding: 4px 9px; font-size: 11.5px" @click="setTheme('light')">{{ t("settingThemeLight") }}</button>
                  <button class="seg-tab" :class="{ active: state.theme === 'dark' }" style="padding: 4px 9px; font-size: 11.5px" @click="setTheme('dark')">{{ t("settingThemeDark") }}</button>
                  <button class="seg-tab" :class="{ active: state.theme === 'system' }" style="padding: 4px 9px; font-size: 11.5px" @click="setTheme('system')">{{ t("settingThemeSystem") }}</button>
                </div>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingDensity") }}</span>
                <div class="seg-tabs" style="padding: 2px">
                  <button class="seg-tab" :class="{ active: state.density === 'comfort' }" style="padding: 4px 9px; font-size: 11.5px" @click="state.density = 'comfort'">{{ t("settingDensityComfort") }}</button>
                  <button class="seg-tab" :class="{ active: state.density === 'compact' }" style="padding: 4px 9px; font-size: 11.5px" @click="state.density = 'compact'">{{ t("settingDensityCompact") }}</button>
                </div>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingNullBars") }}</span>
                <button class="gov-switch" :class="{ active: prefs.nullBars }" @click="savePrefs({ nullBars: !prefs.nullBars })">
                  <span class="switch-track" :class="{ on: prefs.nullBars }"><span class="switch-thumb"></span></span>
                </button>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingConfidence") }}</span>
                <button class="gov-switch" :class="{ active: prefs.confidence }" @click="savePrefs({ confidence: !prefs.confidence })">
                  <span class="switch-track" :class="{ on: prefs.confidence }"><span class="switch-thumb"></span></span>
                </button>
              </div>
            </template>

            <template v-else-if="active === 'editor'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingEditorSize") }}</span>
                <input class="input" type="number" step="0.5" :value="prefs.editorSize" @change="savePrefs({ editorSize: Number(($event.target as HTMLInputElement).value) || 12.5 })" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingEditorLimit") }}</span>
                <input class="input" type="number" :value="prefs.defaultLimit" @change="savePrefs({ defaultLimit: Number(($event.target as HTMLInputElement).value) || 200 })" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingEditorTimeout") }}</span>
                <input class="input" type="number" :value="prefs.defaultTimeout" @change="savePrefs({ defaultTimeout: Number(($event.target as HTMLInputElement).value) || 30 })" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingEditorValidate") }}</span>
                <button class="gov-switch" :class="{ active: prefs.validate }" @click="savePrefs({ validate: !prefs.validate })">
                  <span class="switch-track" :class="{ on: prefs.validate }"><span class="switch-thumb"></span></span>
                </button>
              </div>
            </template>

            <template v-else-if="active === 'navigation'">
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
                <button class="gov-switch" :class="{ active: prefs.showTemp }" @click="savePrefs({ showTemp: !prefs.showTemp })">
                  <span class="switch-track" :class="{ on: prefs.showTemp }"><span class="switch-thumb"></span></span>
                </button>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingNavKeys") }}</span>
                <span class="mono section-note">Ctrl+K · Alt+← · Alt+→ · j / k / Enter</span>
              </div>
            </template>

            <template v-else-if="active === 'data'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingDataDir") }}</span>
                <span class="mono section-note">{{ projectRoot || "—" }}</span>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingSecret") }}</span>
                <span class="section-note">{{ t("settingSecretOn") }}</span>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingCache") }}</span>
                <button class="btn btn-sm" @click="clearCache()">{{ t("settingCache") }}</button>
              </div>
            </template>

            <template v-else-if="active === 'notifications'">
              <div class="setting-row"><span class="setting-label">{{ t("settingSmtpHost") }}</span><input class="input" disabled /></div>
              <div class="setting-row"><span class="setting-label">{{ t("settingSmtpPort") }}</span><input class="input" disabled /></div>
              <div class="setting-row"><span class="setting-label">{{ t("settingSender") }}</span><input class="input" disabled /></div>
              <div class="setting-row"><span class="setting-label">{{ t("settingTestMail") }}</span><button class="btn btn-sm" disabled>{{ t("settingTestMail") }}</button></div>
              <div class="setting-row"><span class="setting-label">{{ t("settingWebhook") }}</span><input class="input" disabled /></div>
              <div class="setting-row"><span class="setting-label">{{ t("settingTestPush") }}</span><button class="btn btn-sm" disabled>{{ t("settingTestPush") }}</button></div>
            </template>

            <template v-else-if="active === 'ai'">
              <div v-if="aiView && !aiView.feature_enabled" class="gov-banner" style="margin-bottom: 12px">
                {{ t("settingAiFeatureOff") }}
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAiProvider") }}</span>
                <select v-model="aiForm.kind" class="select">
                  <option v-for="kind in AI_KINDS" :key="kind" :value="kind">{{ aiKindLabel(kind) }}</option>
                </select>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAiBaseUrl") }}</span>
                <input v-model="aiForm.base_url" class="input mono" type="text" placeholder="http://127.0.0.1:11434" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAiModel") }}</span>
                <input v-model="aiForm.model" class="input mono" type="text" placeholder="qwen2.5" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAiKey") }}</span>
                <div style="display: flex; flex-direction: column; gap: 4px; flex: 1">
                  <input v-model="aiForm.api_key" class="input" type="password" autocomplete="off" :placeholder="aiView?.has_key ? t('settingAiKeySaved') : t('settingAiKeyAbsent')" />
                </div>
              </div>
              <p class="section-note" style="margin: 4px 0 10px">{{ t("settingAiPrivacy") }}</p>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAiTest") }}</span>
                <div style="display: flex; gap: 8px">
                  <button class="btn btn-sm" :disabled="aiBusy" @click="saveAi()">{{ t("settingAiSave") }}</button>
                  <button class="btn btn-sm btn-teal" :disabled="aiBusy" @click="probeAi()">{{ t("settingAiTest") }}</button>
                </div>
              </div>
              <p v-if="aiProbeResult" class="section-note" style="color: var(--teal)">
                {{ t("aiProbeOk", aiProbeResult.latency_ms, aiProbeResult.model) }}
              </p>
              <p v-if="aiError" class="section-note" style="color: var(--issue)">{{ aiError }}</p>
            </template>

            <template v-else-if="active === 'agents'">
              <div class="setting-row"><span class="setting-label">{{ t("settingAgentClient") }}</span><select class="select" disabled><option>{{ t("settingNotWired") }}</option></select></div>
              <div class="setting-row"><span class="setting-label">{{ t("settingAgentMcp") }}</span><input class="input mono" disabled /></div>
              <div class="setting-row"><span class="setting-label">{{ t("settingAgentTools") }}</span><span class="section-note">{{ t("settingNotWired") }}</span></div>
            </template>

            <template v-else-if="active === 'updates'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingVersion") }}</span>
                <span class="mono">{{ version }}</span>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingCheckUpdate") }}</span>
                <button class="btn btn-sm" :disabled="updateState === 'checking'" @click="onCheckUpdate()">
                  {{ updateState === "latest" ? t("settingUpdateLatest") : t("settingCheckUpdate") }}
                </button>
              </div>
            </template>

            <template v-else>
              <div class="page-title-row" style="margin-bottom: 8px">
                <div>
                  <h2 class="section-title">{{ t("aboutTitle") }}</h2>
                  <p class="section-note">{{ t("aboutPosition") }}</p>
                </div>
              </div>
              <p class="section-note">{{ t("aboutPromise") }}</p>
              <p class="mono section-note">{{ t("aboutStack") }} · {{ t("aboutLicense") }}</p>
              <button class="btn btn-sm" style="margin-top: 8px" @click="copyDiagnostics()">
                {{ t("aboutCopyDiagnostics") }}
              </button>
            </template>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
