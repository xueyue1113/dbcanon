<script setup lang="ts">
import { t } from "../state";

export interface SemanticDriftDistribution {
  total: number;
  ok: number;
  partial: number;
  mismatch: number;
  err: number;
  other: number;
  okPct: string;
  partialPct: string;
  mismatchPct: string;
  errPct: string;
}

defineProps<{
  section: "drift" | "export";
  driftDistribution?: SemanticDriftDistribution | null;
}>();

const emit = defineEmits<{
  copyList: [];
  copyReport: [];
  copyCsv: [];
  copyPrompt: [];
  openFolder: [];
}>();
</script>

<template>
  <div v-if="section === 'drift' && driftDistribution" class="semantic-drift-bar-wrap" :aria-label="t('semanticDistLabel')">
    <div class="semantic-drift-track">
      <span
        v-if="driftDistribution.ok > 0"
        class="semantic-drift-seg is-ok"
        :style="{ width: driftDistribution.okPct }"
        :title="`${t('semanticDistOk')}: ${driftDistribution.ok} (${driftDistribution.okPct})`"
      />
      <span
        v-if="driftDistribution.partial > 0"
        class="semantic-drift-seg is-partial"
        :style="{ width: driftDistribution.partialPct }"
        :title="`${t('semanticDistPartial')}: ${driftDistribution.partial} (${driftDistribution.partialPct})`"
      />
      <span
        v-if="driftDistribution.mismatch > 0"
        class="semantic-drift-seg is-mismatch"
        :style="{ width: driftDistribution.mismatchPct }"
        :title="`${t('semanticDistMismatch')}: ${driftDistribution.mismatch} (${driftDistribution.mismatchPct})`"
      />
      <span
        v-if="driftDistribution.err > 0"
        class="semantic-drift-seg is-error"
        :style="{ width: driftDistribution.errPct }"
        :title="`${t('semanticDistError')}: ${driftDistribution.err} (${driftDistribution.errPct})`"
      />
    </div>
    <div class="semantic-drift-legend tabular">
      <span class="semantic-drift-legend-item is-ok">{{ t("semanticDistOk") }} {{ driftDistribution.ok }}</span>
      <span class="semantic-drift-legend-item is-partial">{{ t("semanticDistPartial") }} {{ driftDistribution.partial }}</span>
      <span class="semantic-drift-legend-item is-mismatch">{{ t("semanticDistMismatch") }} {{ driftDistribution.mismatch }}</span>
      <span class="semantic-drift-legend-item is-error">{{ t("semanticDistError") }} {{ driftDistribution.err }}</span>
    </div>
  </div>

  <div v-else-if="section === 'export'" class="semantic-export-bar">
    <div class="semantic-export-copy">
      <strong>{{ t("semanticExportTitle") }} · {{ t("semanticAiTitle") }}</strong>
      <span class="section-note">{{ t("semanticExportHint") }}</span>
      <span class="section-note semantic-export-ai">{{ t("semanticAiHint") }}</span>
    </div>
    <div class="semantic-export-actions">
      <button class="btn btn-sm btn-primary" @click="emit('copyList')">{{ t("copyMarkdown") }}</button>
      <button class="btn btn-sm" @click="emit('copyReport')">{{ t("semanticCopyReport") }}</button>
      <button class="btn btn-sm" @click="emit('copyCsv')">{{ t("semanticCopyCsv") }}</button>
      <button class="btn btn-sm" @click="emit('copyPrompt')">{{ t("semanticCopyAi") }}</button>
      <button class="btn btn-sm" @click="emit('openFolder')">{{ t("semanticOpenFolder") }}</button>
    </div>
  </div>
</template>
