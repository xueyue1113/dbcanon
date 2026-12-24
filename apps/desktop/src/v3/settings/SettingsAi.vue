<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref, watch, type Ref } from "vue";
import GovSwitch from "../GovSwitch.vue";
import Icon from "../Icon.vue";
import { hasKey } from "../i18n";
import { useModal } from "../useModal";
import {
  aiConfigGet,
  aiConfigSave,
  aiModelsDraft,
  aiProbeDraft,
  parseAiError,
  type AiConfigView,
  type AiModelsView,
  type AiProbeView,
} from "../api";
import { aiConfig, go, overview, state, t, toast } from "../state";

const props = defineProps<{
  initialView?: AiConfigView | null;
}>();

const emit = defineEmits<{
  meta: [payload: { hasKey: boolean; featureEnabled: boolean }];
  saved: [view: AiConfigView];
}>();

const AI_PRESETS = [
  { id: "openai", label: "OpenAI", kind: "openai_compatible", base_url: "https://api.openai.com/v1", model: "gpt-4o-mini" },
  { id: "deepseek", label: "DeepSeek", kind: "openai_compatible", base_url: "https://api.deepseek.com/v1", model: "deepseek-chat" },
  { id: "anthropic", label: "Claude", kind: "anthropic", base_url: "https://api.anthropic.com", model: "claude-sonnet-4-5" },
  { id: "gemini", label: "Gemini", kind: "openai_compatible", base_url: "https://generativelanguage.googleapis.com/v1beta/openai", model: "gemini-2.5-flash" },
  { id: "qwen", label: "Qwen / 通义", kind: "openai_compatible", base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1", model: "qwen-plus" },
  { id: "openrouter", label: "OpenRouter", kind: "openai_compatible", base_url: "https://openrouter.ai/api/v1", model: "openai/gpt-4o-mini" },
  { id: "ollama", label: "Ollama", kind: "ollama", base_url: "http://127.0.0.1:11434", model: "qwen2.5" },
  { id: "disabled", label: "Off / 关闭", kind: "disabled", base_url: "", model: "" },
];

const AI_FORMATS = ["disabled", "openai_compatible", "anthropic", "ollama"];

const AI_BASE_DEFAULTS: Record<string, string> = {
  anthropic: "https://api.anthropic.com",
  ollama: "http://127.0.0.1:11434",
};

const AI_MODEL_PLACEHOLDERS: Record<string, string> = {
  anthropic: "claude-sonnet-4-5",
  openai_compatible: "gpt-4o-mini / deepseek-chat",
  ollama: "qwen2.5",
};

const aiKeyVisible = ref(false);
const aiForm = reactive({
  kind: "disabled",
  base_url: "",
  model: "",
  api_key: "",
  lineage_enabled: false,
});

const aiBasePlaceholder = computed(
  () => AI_BASE_DEFAULTS[aiForm.kind] ?? "https://api.example.com/v1",
);
const aiModelPlaceholder = computed(() => AI_MODEL_PLACEHOLDERS[aiForm.kind] ?? "model");
const aiView = ref<AiConfigView | null>(null);
const aiModelOptions = ref<string[]>([]);
const aiModelFilter = ref("");
const filteredAiModelOptions = computed(() => {
  const q = aiModelFilter.value.trim().toLowerCase();
  if (!q) return aiModelOptions.value;
  return aiModelOptions.value.filter((model) => model.toLowerCase().includes(q));
});
const aiModelsView = ref<AiModelsView | null>(null);
const aiModelsError = ref("");
const aiModelsBusy = ref(false);
const aiProbeResult = ref<AiProbeView | null>(null);
const aiBusy = ref(false);
const aiError = ref("");
const aiKeyClearPending = ref(false);
const aiKeyClearEl = ref<HTMLElement | null>(null);
const aiKeyClearCancel = ref<HTMLButtonElement | null>(null);
const aiKeyClearButton = ref<HTMLButtonElement | null>(null);
const aiKeyOrphanPrompt = ref(false);
const aiKeyOrphanKeep = ref<HTMLButtonElement | null>(null);

watch(
  aiView,
  (view) => {
    emit("meta", {
      hasKey: Boolean(view?.has_key),
      featureEnabled: Boolean(view?.feature_enabled),
    });
  },
  { immediate: true },
);

function normalizeAiKind(kind: string): string {
  if (AI_FORMATS.includes(kind)) return kind;
  if (kind === "openai" || kind === "deepseek") return "openai_compatible";
  return "disabled";
}

function applyAiPreset(preset: (typeof AI_PRESETS)[number]): void {
  aiForm.kind = preset.kind;
  aiForm.base_url = preset.base_url;
  aiForm.model = preset.model;
  aiError.value = "";
  aiProbeResult.value = null;
}

function isAiPresetActive(preset: (typeof AI_PRESETS)[number]): boolean {
  if (preset.kind === "disabled") return aiForm.kind === "disabled";
  if (aiForm.kind !== preset.kind) return false;
  if (!preset.base_url) return false;
  return aiForm.base_url.trim().toLowerCase().startsWith(preset.base_url.toLowerCase());
}

function aiInsecureHttp(url: string): boolean {
  const match = /^http:\/\/([^/?#]+)/i.exec(url.trim());
  if (!match) return false;
  const host = match[1]
    .replace(/^[^@]*@/, "")
    .replace(/:\d+$/, "")
    .replace(/^\[|\]$/g, "")
    .toLowerCase();
  return !(host === "localhost" || host.endsWith(".localhost") || host === "127.0.0.1" || host === "::1");
}

const aiBaseUrlInsecure = computed(() => {
  const draft = aiForm.base_url.trim();
  const url = draft || aiView.value?.base_url || AI_BASE_DEFAULTS[aiForm.kind] || "";
  return aiInsecureHttp(url);
});

const aiTableCount = computed(() => overview.value?.counts?.tables ?? 0);
const aiEstimatedTokensText = computed(() => {
  const tables = aiTableCount.value;
  const est = tables > 0 ? Math.round(tables * 180 + 450) : 0;
  return est >= 1000 ? `${(est / 1000).toFixed(1)}k` : String(est);
});
const aiProviderSummary = computed(() => {
  if (aiForm.kind === "disabled") return t("aiBudgetNoProvider");
  const model = aiForm.model.trim() || aiModelPlaceholder.value;
  return `${aiFormatLabel(aiForm.kind)} · ${model}`;
});

function aiFailureText(reason: unknown): string {
  const payload = parseAiError(reason);
  if (payload) {
    const message = payload.message.trim();
    const hint = payload.hint_key && hasKey(payload.hint_key) ? t(payload.hint_key) : "";
    if (message && hint) return `${message} · ${hint}`;
    return message || hint || t("settingAiFailed");
  }
  const text = reason === null || reason === undefined ? "" : String(reason).trim();
  return text || t("settingAiFailed");
}

function aiFormatLabel(kind: string): string {
  return t(`aiFormat_${kind}`);
}

function focusAfterClear(button: Ref<HTMLButtonElement | null>): void {
  void nextTick(() => {
    void nextTick(() => {
      const trigger = button.value;
      if (trigger && !trigger.disabled) trigger.focus();
    });
  });
}

function applyAiView(view: AiConfigView): void {
  aiView.value = view;
  aiConfig.value = view;
  aiForm.kind = normalizeAiKind(view.kind);
  aiForm.base_url = view.base_url ?? "";
  aiForm.model = view.model ?? "";
  aiForm.api_key = "";
  aiForm.lineage_enabled = view.lineage_enabled === true;
  aiError.value = "";
  aiModelsError.value = "";
  aiProbeResult.value = null;
  aiKeyOrphanPrompt.value = false;
}

async function loadAi(): Promise<void> {
  try {
    applyAiView(await aiConfigGet());
  } catch (reason) {
    aiError.value = aiFailureText(reason);
  }
}

async function saveAi(clearKey = false): Promise<void> {
  if (aiBusy.value) return;
  aiError.value = "";
  if (aiForm.lineage_enabled && aiForm.kind === "disabled") {
    aiError.value = t("settingLineageNeedsAi");
    return;
  }
  if (!clearKey && aiForm.kind === "disabled" && aiView.value?.has_key && !aiKeyOrphanPrompt.value) {
    aiKeyOrphanPrompt.value = true;
    await nextTick();
    aiKeyOrphanKeep.value?.focus();
    return;
  }
  aiBusy.value = true;
  try {
    const view = await aiConfigSave({
      kind: aiForm.kind,
      base_url: aiForm.base_url.trim() || null,
      model: aiForm.model.trim() || null,
      api_key: clearKey ? "" : aiForm.api_key.trim() ? aiForm.api_key : null,
      lineage_enabled: aiForm.lineage_enabled,
    });
    aiView.value = view;
    aiConfig.value = view;
    emit("saved", view);
    aiForm.api_key = "";
    aiKeyOrphanPrompt.value = false;
    aiProbeResult.value = null;
    toast(t(clearKey ? "settingAiKeyCleared" : "settingAiSaved"));
  } catch (reason) {
    aiError.value = aiFailureText(reason);
  } finally {
    aiBusy.value = false;
  }
}

async function fetchAiModels(): Promise<void> {
  if (aiBusy.value || aiModelsBusy.value) return;
  aiModelsBusy.value = true;
  aiModelsError.value = "";
  try {
    const models = await aiModelsDraft({
      kind: aiForm.kind,
      base_url: aiForm.base_url.trim() || null,
      model: null,
      api_key: aiForm.api_key.trim() || null,
    });
    aiModelsView.value = models;
    aiModelFilter.value = "";
    aiModelOptions.value = models.models;
    if (!aiForm.model.trim() && aiModelOptions.value.length) {
      aiForm.model = aiModelOptions.value[0];
    }
  } catch (reason) {
    aiModelsView.value = null;
    aiModelOptions.value = [];
    aiModelsError.value = aiFailureText(reason);
  } finally {
    aiModelsBusy.value = false;
  }
}

async function probeAi(): Promise<void> {
  if (aiBusy.value) return;
  aiBusy.value = true;
  aiError.value = "";
  aiModelsError.value = "";
  aiProbeResult.value = null;
  try {
    try {
      const models = await aiModelsDraft({
        kind: aiForm.kind,
        base_url: aiForm.base_url.trim() || null,
        model: null,
        api_key: aiForm.api_key.trim() || null,
      });
      aiModelsView.value = models;
      aiModelFilter.value = "";
      aiModelOptions.value = models.models;
      if (!aiForm.model.trim() && aiModelOptions.value.length) {
        aiForm.model = aiModelOptions.value[0];
      }
    } catch (reason) {
      aiModelsView.value = null;
      aiModelOptions.value = [];
      aiModelsError.value = aiFailureText(reason);
    }
    if (!aiForm.model.trim()) {
      aiError.value = t("settingAiNeedModel");
      return;
    }
    aiProbeResult.value = await aiProbeDraft({
      kind: aiForm.kind,
      base_url: aiForm.base_url.trim() || null,
      model: aiForm.model.trim(),
      api_key: aiForm.api_key.trim() || null,
    });
  } catch (reason) {
    aiError.value = aiFailureText(reason);
  } finally {
    aiBusy.value = false;
  }
}

function dismissAiKeyClear(): void {
  aiKeyClearPending.value = false;
  focusAfterClear(aiKeyClearButton);
}

async function requestAiKeyClear(): Promise<void> {
  if (!aiView.value?.has_key || aiBusy.value) return;
  aiError.value = "";
  aiKeyClearPending.value = true;
  await nextTick();
  aiKeyClearCancel.value?.focus();
}

async function confirmAiKeyClear(): Promise<void> {
  const saved = aiView.value;
  if (!saved || aiBusy.value) return;
  aiKeyClearPending.value = false;
  aiBusy.value = true;
  aiError.value = "";
  aiModelsError.value = "";
  aiProbeResult.value = null;
  try {
    const view = await aiConfigSave({
      kind: saved.kind,
      base_url: saved.base_url ?? null,
      model: saved.model ?? null,
      api_key: "",
      lineage_enabled: saved.lineage_enabled === true,
    });
    aiView.value = view;
    aiConfig.value = view;
    emit("saved", view);
    aiForm.api_key = "";
    aiModelsView.value = null;
    aiModelOptions.value = [];
    toast(t("settingAiKeyCleared"));
  } catch (reason) {
    aiError.value = aiFailureText(reason);
  } finally {
    aiBusy.value = false;
    focusAfterClear(aiKeyClearButton);
  }
}

const aiKeyClearModal = useModal({
  open: aiKeyClearPending,
  container: aiKeyClearEl,
  busy: aiBusy,
  onClose: () => dismissAiKeyClear(),
});

const dirty = computed(() => {
  const view = aiView.value;
  if (!view) return false;
  return (
    aiForm.kind !== normalizeAiKind(view.kind) ||
    aiForm.base_url !== (view.base_url ?? "") ||
    aiForm.model !== (view.model ?? "") ||
    aiForm.api_key.trim() !== "" ||
    aiForm.lineage_enabled !== (view.lineage_enabled === true)
  );
});

watch(
  () => props.initialView,
  (view) => {
    if (view && !aiView.value) applyAiView(view);
  },
);

onMounted(() => {
  if (props.initialView) {
    applyAiView(props.initialView);
    return;
  }
  void loadAi();
});

defineExpose({
  dirty,
  busy: aiBusy,
  save: () => saveAi(),
});
</script>

<template>
  <div v-if="aiView && !aiView.feature_enabled" class="gov-banner">
    {{ t("settingAiFeatureOff") }}
  </div>
  <div class="settings-group">
    <div class="settings-group-head">
      <h3 class="settings-group-title">{{ t("settingGroupAiProvider") }}</h3>
      <span class="ai-state-pill" :class="{ on: aiForm.kind !== 'disabled' }">
        {{ aiForm.kind !== "disabled" ? t("settingAiStateOn") : t("settingAiStateOff") }}
      </span>
    </div>
    <div class="setting-row setting-row-stack">
      <div>
        <div class="setting-label">{{ t("settingAiPresets") }}</div>
        <div class="setting-help">{{ t("settingAiPresetsHint") }}</div>
      </div>
      <div class="ai-preset-grid">
        <button
          v-for="preset in AI_PRESETS"
          :key="preset.id"
          type="button"
          class="ai-preset-pill"
          :class="{ active: isAiPresetActive(preset) }"
          @click="applyAiPreset(preset)"
        >
          {{ preset.label }}
        </button>
      </div>
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingAiFormat") }}</span>
      <div class="setting-model-control ai-wide-control">
        <select v-model="aiForm.kind" class="select" :aria-label="t('settingAiFormat')">
          <option v-for="kind in AI_FORMATS" :key="kind" :value="kind">{{ aiFormatLabel(kind) }}</option>
        </select>
        <span class="section-note">{{ t("settingAiFormatHint") }}</span>
      </div>
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingAiBaseUrl") }}</span>
      <input v-model="aiForm.base_url" class="input mono ai-wide-input" type="text" autocomplete="off" :placeholder="aiBasePlaceholder" />
    </div>
    <p v-if="aiBaseUrlInsecure" class="ai-status ai-status-warn" role="status">
      <Icon name="alert" :size="13" />
      <span>{{ t("settingAiInsecureHttp") }}</span>
    </p>
    <div class="setting-row">
      <span class="setting-label">{{ aiForm.kind === "anthropic" ? t("settingAiKeyRequired") : t("settingAiKey") }}</span>
      <div class="ai-key-field">
        <div class="ai-key-input">
          <input
            v-model="aiForm.api_key"
            class="input"
            :type="aiKeyVisible ? 'text' : 'password'"
            autocomplete="off"
            :placeholder="t('settingAiKeyPlaceholder')"
          />
          <button
            type="button"
            class="btn btn-sm"
            @click="aiKeyVisible = !aiKeyVisible"
          >
            {{ aiKeyVisible ? t("settingAiKeyHide") : t("settingAiKeyShow") }}
          </button>
          <button
            v-if="aiView?.has_key"
            ref="aiKeyClearButton"
            class="btn btn-sm btn-danger"
            :disabled="aiBusy"
            @click="requestAiKeyClear()"
          >
            {{ t("settingAiKeyClear") }}
          </button>
        </div>
        <span v-if="aiView?.key_hint" class="section-note">{{ t("settingAiKeyHint", aiView.key_hint) }}</span>
        <span v-else class="section-note">{{ t("settingAiKeyAbsent") }}</span>
      </div>
    </div>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingAiModel") }}</span>
      <div class="setting-model-control ai-wide-control">
        <div class="ai-model-row">
          <input
            v-model="aiForm.model"
            class="input mono"
            type="text"
            list="ai-model-options"
            autocomplete="off"
            :placeholder="aiModelPlaceholder"
          />
          <button
            type="button"
            class="btn btn-sm"
            :disabled="aiBusy || aiModelsBusy || aiForm.kind === 'disabled'"
            @click="fetchAiModels()"
          >
            {{ aiModelsBusy ? t("settingAiFetchingModels") : t("settingAiFetchModels") }}
          </button>
        </div>
        <datalist id="ai-model-options">
          <option v-for="model in aiModelOptions" :key="model" :value="model"></option>
        </datalist>
        <input
          v-if="aiModelOptions.length > 8"
          v-model="aiModelFilter"
          class="input input-sm"
          type="text"
          :placeholder="t('settingAiModelSearchPlaceholder')"
        />
        <select
          v-if="aiModelOptions.length"
          v-model="aiForm.model"
          class="select mono ai-model-select"
          :aria-label="t('settingAiModelSelectPlaceholder')"
        >
          <option value="" disabled>{{ t("settingAiModelSelectPlaceholder") }}</option>
          <option v-for="model in filteredAiModelOptions" :key="model" :value="model">{{ model }}</option>
        </select>
        <span v-if="aiModelsView" class="section-note">
          {{ aiModelOptions.length ? t("settingAiModelsReady", aiModelOptions.length) : t("settingAiModelsManual") }}
        </span>
      </div>
    </div>
    <p v-if="aiModelsError" class="ai-status ai-status-warn" role="status">
      <Icon name="alert" :size="13" />
      <span>{{ t("settingAiModelsFailed", aiModelsError) }}</span>
    </p>
    <div class="setting-row">
      <div>
        <div class="setting-label">{{ t("settingAiTest") }}</div>
        <div class="setting-help">{{ t("settingAiTestHint") }}</div>
      </div>
      <button class="btn btn-sm btn-teal" :disabled="aiBusy" @click="probeAi()">{{ t("settingAiTest") }}</button>
    </div>
    <p class="section-note">{{ t("settingAiPrivacy") }}</p>
    <div class="ai-budget-card" role="region" :aria-label="t('aiBudgetTitle')">
      <div class="ai-budget-head">
        <span class="ai-budget-title">
          <Icon name="sparkles" :size="13" />
          <span>{{ t("aiBudgetTitle") }}</span>
        </span>
        <span class="ai-budget-pills mono tabular">
          <span class="ai-budget-pill">{{ t("aiBudgetTables", aiTableCount) }}</span>
          <span class="ai-budget-pill accent">{{ t("aiBudgetEstTokens", aiEstimatedTokensText) }}</span>
        </span>
      </div>
      <div class="ai-budget-model mono">{{ aiProviderSummary }}</div>
      <div class="ai-budget-guard">
        <Icon name="shield" :size="12" />
        <span>{{ t("aiBudgetGuardrails") }}</span>
      </div>
    </div>
    <div
      v-if="aiKeyOrphanPrompt"
      class="ai-orphan"
      role="alertdialog"
      :aria-label="t('settingAiKeyOrphanBody')"
    >
      <span class="ai-orphan-text">
        <Icon name="alert" :size="14" />
        <span>{{ t("settingAiKeyOrphanBody") }}</span>
      </span>
      <span class="ai-orphan-actions">
        <button ref="aiKeyOrphanKeep" class="btn btn-sm" :disabled="aiBusy" @click="saveAi()">
          {{ t("settingAiKeyOrphanKeep") }}
        </button>
        <button class="btn btn-sm btn-danger" :disabled="aiBusy" @click="saveAi(true)">
          {{ t("settingAiKeyOrphanClear") }}
        </button>
      </span>
    </div>
    <p v-if="aiProbeResult" class="ai-status ai-status-ok" role="status">
      <Icon name="check" :size="13" />
      <span>{{ t("aiProbeOk", aiProbeResult.latency_ms, aiProbeResult.model) }}</span>
      <button
        v-if="aiForm.kind !== 'disabled' && aiForm.lineage_enabled"
        type="button"
        class="btn btn-sm btn-quiet"
        @click="state.settingsOpen = false; go('lineage')"
      >
        {{ t("settingAiOpenLineage") }}
      </button>
    </p>
    <p v-if="aiProbeResult && aiForm.kind !== 'disabled' && !aiForm.lineage_enabled" class="ai-status ai-status-warn" role="status">
      <Icon name="alert" :size="13" />
      <span>{{ t("settingAiLineageOffHint") }}</span>
    </p>
    <p v-if="aiError" class="ai-status ai-status-issue" role="alert">
      <Icon name="alert" :size="13" />
      <span>{{ aiError }}</span>
    </p>
  </div>
  <div class="settings-group">
    <h3 class="settings-group-title">{{ t("settingGroupLineage") }}</h3>
    <div class="setting-row">
      <span class="setting-label">{{ t("settingLineageToggle") }}</span>
      <GovSwitch
        :model-value="aiForm.lineage_enabled"
        label=""
        :aria-label="t('settingLineageToggle')"
        :disabled="aiBusy"
        @update:model-value="aiForm.lineage_enabled = !aiForm.lineage_enabled"
      />
    </div>
    <p class="section-note">{{ t("settingLineageToggleHint") }}</p>
  </div>

  <div v-if="aiKeyClearPending" class="backdrop setting-confirm-backdrop" @click.self="aiKeyClearModal.closeFromOverlay()">
    <div
      ref="aiKeyClearEl"
      class="modal-sheet setting-confirm-sheet"
      role="alertdialog"
      aria-modal="true"
      aria-describedby="ai-key-clear-body"
      :aria-label="t('settingAiKeyClearTitle')"
    >
      <div class="modal-head">
        <div class="modal-title">{{ t("settingAiKeyClearTitle") }}</div>
        <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="aiKeyClearModal.close()">
          <Icon name="close" :size="15" />
        </button>
      </div>
      <div class="modal-body">
        <p id="ai-key-clear-body">{{ t("settingAiKeyClearBody") }}</p>
      </div>
      <div class="modal-foot">
        <button ref="aiKeyClearCancel" class="btn" @click="aiKeyClearModal.close()">{{ t("cancel") }}</button>
        <button class="btn btn-danger" :disabled="aiBusy" @click="confirmAiKeyClear()">
          {{ t("settingAiKeyClearConfirm") }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ai-key-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  flex: 1;
  min-width: 0;
}
.ai-key-input {
  display: flex;
  align-items: center;
  gap: 8px;
}
.ai-key-input .input {
  flex: 1;
  min-width: 0;
}
.ai-status {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 4px 0;
  font-size: var(--dc-fs-xs);
}
.ai-status-ok {
  color: var(--dc-brand);
}
.ai-status-warn {
  color: var(--dc-warn);
}
.ai-status-issue {
  color: var(--dc-danger);
}
.ai-orphan {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin: 4px 0 10px;
  padding: 10px 12px;
  border: 1px solid var(--dc-warn-line);
  border-radius: var(--dc-r-sm);
  background: var(--dc-warn-soft);
  font-size: var(--dc-fs-xs);
  color: var(--dc-text);
}
.ai-orphan-text {
  display: flex;
  align-items: center;
  gap: 6px;
}
.ai-orphan-actions {
  display: flex;
  gap: 8px;
}
</style>
