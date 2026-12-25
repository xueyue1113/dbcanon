<script setup lang="ts">
import { computed } from "vue";
import SegmentedTabs, { type SegmentedTabItem } from "../SegmentedTabs.vue";
import { t } from "../state";

export interface SemanticTablePreset {
  id: string;
  name: string;
  tables: string[];
  updatedAt: number;
}

const CONCURRENCY_OPTIONS = [1, 2, 4];
const TIMEOUT_OPTIONS = [10, 30, 60, 120];
const BATCH_OPTIONS = [20, 40, 60];
const PAUSE_OPTIONS = [0, 100, 300];

const props = withDefaults(
  defineProps<{
    section: "presets" | "tuning";
    busy: boolean;
    presetName?: string;
    tablePresets?: SemanticTablePreset[];
    selectedCount?: number;
    concurrency?: number;
    timeoutSeconds?: number;
    batchColumns?: number;
    pauseMs?: number;
  }>(),
  {
    presetName: "",
    tablePresets: () => [],
    selectedCount: 0,
    concurrency: 1,
    timeoutSeconds: 30,
    batchColumns: 60,
    pauseMs: 0,
  },
);

const emit = defineEmits<{
  "update:presetName": [value: string];
  "update:concurrency": [value: number];
  "update:timeoutSeconds": [value: number];
  "update:batchColumns": [value: number];
  "update:pauseMs": [value: number];
  savePreset: [];
  applyPreset: [preset: SemanticTablePreset];
  deletePreset: [presetId: string];
}>();

const concurrencyTabs = computed<SegmentedTabItem[]>(() =>
  CONCURRENCY_OPTIONS.map((option) => ({
    value: String(option),
    label:
      option === 1
        ? t("semanticConcurrencySafe")
        : option === 2
          ? t("semanticConcurrencyBalanced")
          : t("semanticConcurrencyFast"),
    disabled: props.busy,
  })),
);

const concurrencyValue = computed({
  get: () => String(props.concurrency),
  set: (value: string) => {
    emit("update:concurrency", Number(value));
  },
});

const timeoutTabs = computed<SegmentedTabItem[]>(() =>
  TIMEOUT_OPTIONS.map((option) => ({
    value: String(option),
    label: t("semanticTimeoutOption", option),
    disabled: props.busy,
  })),
);

const timeoutValue = computed({
  get: () => String(props.timeoutSeconds),
  set: (value: string) => {
    emit("update:timeoutSeconds", Number(value));
  },
});

const batchTabs = computed<SegmentedTabItem[]>(() =>
  BATCH_OPTIONS.map((option) => ({
    value: String(option),
    label: t("semanticBatchOption", option),
    disabled: props.busy,
  })),
);

const batchValue = computed({
  get: () => String(props.batchColumns),
  set: (value: string) => {
    emit("update:batchColumns", Number(value));
  },
});

const pauseTabs = computed<SegmentedTabItem[]>(() =>
  PAUSE_OPTIONS.map((option) => ({
    value: String(option),
    label: option === 0 ? t("semanticPauseNone") : t("semanticPauseOption", option),
    disabled: props.busy,
  })),
);

const pauseValue = computed({
  get: () => String(props.pauseMs),
  set: (value: string) => {
    emit("update:pauseMs", Number(value));
  },
});

const presetNameModel = computed({
  get: () => props.presetName,
  set: (value: string) => {
    emit("update:presetName", value);
  },
});
</script>

<template>
  <div v-if="section === 'presets'" class="semantic-preset-bar">
    <span class="section-note semantic-preset-label">{{ t("semanticPresetTitle") }}</span>
    <input
      v-model="presetNameModel"
      class="input input-sm semantic-preset-input"
      type="text"
      :placeholder="t('semanticPresetNamePh')"
      :aria-label="t('semanticPresetNamePh')"
      @keydown.enter.prevent="emit('savePreset')"
    />
    <button
      type="button"
      class="btn btn-sm"
      :disabled="busy || !presetName.trim() || !selectedCount"
      @click="emit('savePreset')"
    >
      {{ t("semanticPresetSave") }}
    </button>
    <span v-if="!tablePresets.length" class="section-note">{{ t("semanticPresetEmpty") }}</span>
    <div v-else class="semantic-preset-list">
      <span v-for="preset in tablePresets" :key="preset.id" class="semantic-preset-chip">
        <button
          type="button"
          class="btn btn-sm btn-quiet"
          :disabled="busy"
          :title="`${t('semanticPresetLoad')} ${preset.name}`"
          @click="emit('applyPreset', preset)"
        >
          {{ preset.name }} ({{ preset.tables.length }})
        </button>
        <button
          type="button"
          class="btn btn-sm btn-quiet semantic-preset-del"
          :disabled="busy"
          :aria-label="`${t('semanticPresetDelete')} ${preset.name}`"
          @click="emit('deletePreset', preset.id)"
        >
          ×
        </button>
      </span>
    </div>
  </div>

  <details v-else class="semantic-tuning">
    <summary class="semantic-tuning-head">
      <span class="semantic-config-label">{{ t("semanticTuningAdvanced") }}</span>
      <span class="section-note">{{ t("semanticTuningNote") }}</span>
    </summary>
    <div class="semantic-tuning-grid">
      <div class="semantic-tuning-row">
        <span class="semantic-tuning-label">{{ t("semanticConcurrencyLabel") }}</span>
        <SegmentedTabs
          v-model="concurrencyValue"
          class="semantic-tuning-tabs"
          mode="filter"
          size="sm"
          :items="concurrencyTabs"
          :aria-label="t('semanticConcurrencyLabel')"
        />
        <span class="section-note semantic-tuning-impact">
          {{ t("semanticTuningImpactConcurrency") }}
        </span>
      </div>
      <div class="semantic-tuning-row">
        <span class="semantic-tuning-label">{{ t("semanticTimeoutLabel") }}</span>
        <SegmentedTabs
          v-model="timeoutValue"
          class="semantic-tuning-tabs"
          mode="filter"
          size="sm"
          :items="timeoutTabs"
          :aria-label="t('semanticTimeoutLabel')"
        />
        <span class="section-note semantic-tuning-impact">
          {{ t("semanticTuningImpactTimeout") }}
        </span>
      </div>
      <div class="semantic-tuning-row">
        <span class="semantic-tuning-label">{{ t("semanticBatchLabel") }}</span>
        <SegmentedTabs
          v-model="batchValue"
          class="semantic-tuning-tabs"
          mode="filter"
          size="sm"
          :items="batchTabs"
          :aria-label="t('semanticBatchLabel')"
        />
        <span class="section-note semantic-tuning-impact">
          {{ t("semanticTuningImpactBatch") }}
        </span>
      </div>
      <div class="semantic-tuning-row">
        <span class="semantic-tuning-label">{{ t("semanticPauseLabel") }}</span>
        <SegmentedTabs
          v-model="pauseValue"
          class="semantic-tuning-tabs"
          mode="filter"
          size="sm"
          :items="pauseTabs"
          :aria-label="t('semanticPauseLabel')"
        />
        <span class="section-note semantic-tuning-impact">
          {{ t("semanticTuningImpactPause") }}
        </span>
      </div>
    </div>
  </details>
</template>

<style scoped>
.semantic-preset-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin-top: 8px;
}
.semantic-preset-label {
  white-space: nowrap;
}
.semantic-preset-input {
  width: 150px;
  min-width: 120px;
}
.semantic-preset-list {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
}
.semantic-preset-chip {
  display: inline-flex;
  align-items: center;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-sm);
  background: var(--dc-surface);
}
.semantic-preset-del {
  padding-inline: 5px;
}
</style>
