<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { registrySimilarClusters, type RegistrySimilarCluster } from "../../data/registry";
import { t } from "../state";

const props = defineProps<{
  projectRoot: string;
  ignoreBusy: boolean;
  refreshKey: number;
}>();

const emit = defineEmits<{
  ignore: [cluster: RegistrySimilarCluster];
  openGroup: [name: string];
}>();

const clusters = ref<RegistrySimilarCluster[]>([]);
const clustersLoading = ref(false);
const clustersError = ref("");

async function loadClusters(): Promise<void> {
  const root = props.projectRoot;
  if (!root || clustersLoading.value) return;
  clustersLoading.value = true;
  clustersError.value = "";
  try {
    clusters.value = await registrySimilarClusters(root, "none");
  } catch (reason) {
    clustersError.value = String(reason);
  } finally {
    clustersLoading.value = false;
  }
}

onMounted(() => {
  void loadClusters();
});

watch(
  () => [props.projectRoot, props.refreshKey],
  () => {
    void loadClusters();
  },
);
</script>

<template>
  <div class="cluster-panel">
    <div class="cluster-panel-head">
      <div>
        <strong>{{ t("clusterTitle") }}</strong>
        <p class="section-note">{{ t("clusterHint") }}</p>
      </div>
      <button class="btn btn-sm" :disabled="clustersLoading" @click="loadClusters()">
        {{ t("remedRefresh") }}
      </button>
    </div>
    <p v-if="clustersLoading" class="section-note">{{ t("loading") }}</p>
    <p v-else-if="clustersError" class="section-note issue-error-text">{{ clustersError }}</p>
    <p v-else-if="!clusters.length" class="section-note">{{ t("clusterEmpty") }}</p>
    <div v-else class="cluster-list scroll-list">
      <div v-for="cluster in clusters" :key="cluster.key" class="well cluster-card">
        <div class="cluster-card-head">
          <div class="cluster-card-title">
            <span class="mono cluster-key">{{ cluster.key }}</span>
            <span class="section-note">{{ t("clusterMeta", cluster.groups.length, cluster.fields) }}</span>
          </div>
          <button
            type="button"
            class="btn btn-sm"
            :disabled="ignoreBusy"
            @click="emit('ignore', cluster)"
          >
            {{ t("clusterIgnore") }}
          </button>
        </div>
        <div class="cluster-members">
          <button
            v-for="member in cluster.groups"
            :key="member.name"
            type="button"
            class="table-chip mono cluster-member"
            :title="t('clusterOpenGroup', member.name)"
            @click="emit('openGroup', member.name)"
          >
            <span>{{ member.name }}</span>
            <span class="cluster-member-count">{{ member.field_count }}</span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
