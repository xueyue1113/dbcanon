<script setup lang="ts">
import Icon from "../Icon.vue";
import { t } from "../state";

defineProps<{
  fullTableName: string;
  lineageEnabled: boolean;
  egoLineageLoading: boolean;
  egoLineageError: string;
  upstreamTables: string[];
  downstreamTables: string[];
  downstreamViews: string[];
  downstreamSql: Array<{ path: string; line: number; snippet: string }>;
}>();

const emit = defineEmits<{
  "open-lineage": [table: string];
  "open-table": [table: string];
}>();
</script>

<template>
  <div class="well downstream-well">
    <div class="downstream-row">
      <strong>{{ t("tableLineageCardTitle") }}</strong>
      <button
        v-if="lineageEnabled"
        type="button"
        class="dc-btn dc-btn--sm"
        :disabled="!fullTableName"
        @click="emit('open-lineage', fullTableName)"
      >
        {{ t("tableLineageOpenFull") }}
      </button>
    </div>
    <div v-if="egoLineageLoading" class="section-note">{{ t("tableLineageLoading") }}</div>
    <div v-else-if="egoLineageError" class="section-note">{{ t("tableLineageLoadError") }}</div>
    <template v-else-if="upstreamTables.length || downstreamTables.length">
      <div class="downstream-row downstream-row-start">
        <span class="downstream-label">{{ t("tableLineageUpstream") }}:</span>
        <div v-if="upstreamTables.length" class="gov-meta-chips">
          <button
            v-for="name in upstreamTables"
            :key="`up:${name}`"
            type="button"
            class="dc-btn dc-btn--sm mono"
            @click="emit('open-table', name)"
          >{{ name }}</button>
        </div>
        <span v-else class="section-note">-</span>
      </div>
      <div class="downstream-row downstream-row-start">
        <span class="downstream-label">{{ t("tableLineageDownstream") }}:</span>
        <div v-if="downstreamTables.length" class="gov-meta-chips">
          <button
            v-for="name in downstreamTables"
            :key="`down:${name}`"
            type="button"
            class="dc-btn dc-btn--sm mono"
            @click="emit('open-table', name)"
          >{{ name }}</button>
        </div>
        <span v-else class="section-note">-</span>
      </div>
    </template>
    <div v-else class="section-note">{{ t("tableLineageEmpty") }}</div>
  </div>

  <div class="well downstream-well">
    <div class="downstream-row">
      <strong>{{ t("downstreamTitle") }}</strong>
      <span class="downstream-boundary">{{ t("downstreamBoundary") }}</span>
    </div>
    <div class="downstream-row downstream-row-start">
      <span class="downstream-label">{{ t("downstreamViews") }}:</span>
      <div v-if="downstreamViews.length" class="gov-meta-chips">
        <button
          v-for="name in downstreamViews"
          :key="`view:${name}`"
          type="button"
          class="dc-btn dc-btn--sm mono"
          @click="emit('open-table', name)"
        >{{ name }}</button>
      </div>
      <span v-else class="section-note">{{ t("downstreamViewsEmpty") }}</span>
    </div>
    <div v-if="downstreamSql.length" class="downstream-sql-list">
      <div
        v-for="(item, index) in downstreamSql"
        :key="`${item.path}:${item.line}:${index}`"
        class="downstream-row downstream-row-start"
      >
        <button
          type="button"
          class="dc-btn dc-btn--sm downstream-sql-ref"
          @click="emit('open-lineage', fullTableName)"
        >
          <Icon name="file" :size="13" />
          <span class="mono downstream-value">{{ item.path }}:{{ item.line }}</span>
        </button>
        <span class="downstream-sql-snippet">{{ item.snippet }}</span>
      </div>
    </div>
    <div v-else class="section-note">{{ t("downstreamEmpty") }}</div>
  </div>
</template>
