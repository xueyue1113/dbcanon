<script setup lang="ts">
import { computed, ref, toRef } from "vue";
import Icon from "../Icon.vue";
import { tryCopyText } from "../clipboard";
import type { LineageFeedbackPlan, LineageIndexEntry, LineageReviewAction } from "../api";
import { t, toast, showToast } from "../state";
import { useModal } from "../useModal";
import { REVIEW_BODY_KEYS, REVIEW_CONFIRM_KEYS, REVIEW_TITLE_KEYS } from "./lineageHelpers";

const FEEDBACK_PREVIEW_CAP = 10;

const props = defineProps<{
  clearOpen: boolean;
  filesCount: number;
  saveOpen: boolean;
  saveName: string;
  nodeCount: number;
  edgeCount: number;
  root: string;
  deleteOpen: boolean;
  deleteTarget: LineageIndexEntry | null;
  reviewOpen: boolean;
  reviewAction: LineageReviewAction | "";
  reviewEdgeLabel: string;
  reviewNote: string;
  reviewBusy: boolean;
  feedbackOpen: boolean;
  feedbackPlan: LineageFeedbackPlan | null;
  feedbackLoading: boolean;
  feedbackBusy: boolean;
  feedbackError: string;
  applyComments: boolean;
  applySensitivity: boolean;
}>();

const emit = defineEmits<{
  "update:clearOpen": [value: boolean];
  "update:saveOpen": [value: boolean];
  "update:saveName": [value: string];
  "update:deleteOpen": [value: boolean];
  "update:reviewOpen": [value: boolean];
  "update:reviewNote": [value: string];
  "update:feedbackOpen": [value: boolean];
  "update:applyComments": [value: boolean];
  "update:applySensitivity": [value: boolean];
  cancelReview: [];
  confirmClear: [];
  confirmSave: [];
  confirmDelete: [];
  confirmReview: [];
  confirmFeedback: [];
}>();

const clearEl = ref<HTMLElement | null>(null);
const saveEl = ref<HTMLElement | null>(null);
const deleteEl = ref<HTMLElement | null>(null);
const reviewEl = ref<HTMLElement | null>(null);
const feedbackEl = ref<HTMLElement | null>(null);
const feedbackFilter = ref("");
const copiedKey = ref("");
let copiedTimer: number | null = null;

async function copyIdentifier(value: string, key: string): Promise<void> {
  if (!value) return;
  try {
    if (!(await tryCopyText(value))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    copiedKey.value = key;
    if (copiedTimer !== null) window.clearTimeout(copiedTimer);
    copiedTimer = window.setTimeout(() => { copiedKey.value = ""; }, 1400);
    toast(t("lineageModalCopied"));
  } catch {
    toast(t("lineageTableCopyFailed"));
  }
}

function onFeedbackKeydown(event: KeyboardEvent): void {
  if (event.key === "Escape" && feedbackFilter.value.trim()) {
    event.stopPropagation();
    feedbackFilter.value = "";
  }
}

const clearModal = useModal({
  open: toRef(props, "clearOpen"),
  container: clearEl,
  onClose: () => emit("update:clearOpen", false),
});

const saveModal = useModal({
  open: toRef(props, "saveOpen"),
  container: saveEl,
  onClose: () => emit("update:saveOpen", false),
});

const deleteModal = useModal({
  open: toRef(props, "deleteOpen"),
  container: deleteEl,
  onClose: () => emit("update:deleteOpen", false),
});

const reviewModal = useModal({
  open: toRef(props, "reviewOpen"),
  container: reviewEl,
  busy: toRef(props, "reviewBusy"),
  onClose: () => {
    if (!props.reviewBusy) emit("cancelReview");
  },
});

const feedbackModal = useModal({
  open: toRef(props, "feedbackOpen"),
  container: feedbackEl,
  busy: toRef(props, "feedbackBusy"),
  onClose: () => {
    if (!props.feedbackBusy) {
      feedbackFilter.value = "";
      emit("update:feedbackOpen", false);
    }
  },
});

const filteredComments = computed(() => {
  const list = props.feedbackPlan?.comment_suggestions ?? [];
  const q = feedbackFilter.value.trim().toLowerCase();
  if (!q) return list;
  return list.filter((item) =>
    `${item.target_table}.${item.target_column} ${item.suggested_meaning} ${item.path.join(" ")}`.toLowerCase().includes(q),
  );
});
const filteredSensitivities = computed(() => {
  const list = props.feedbackPlan?.sensitivity_suggestions ?? [];
  const q = feedbackFilter.value.trim().toLowerCase();
  if (!q) return list;
  return list.filter((item) =>
    `${item.target_table}.${item.target_column ?? ""} ${item.current_level} ${item.suggested_level} ${item.path.join(" ")}`.toLowerCase().includes(q),
  );
});
const filteredProfiles = computed(() => {
  const list = props.feedbackPlan?.table_profiles ?? [];
  const q = feedbackFilter.value.trim().toLowerCase();
  if (!q) return list;
  return list.filter((item) => `${item.table} ${item.role} ${item.layer}`.toLowerCase().includes(q));
});

const previewComments = computed(() => filteredComments.value.slice(0, FEEDBACK_PREVIEW_CAP));
const previewSensitivities = computed(() => filteredSensitivities.value.slice(0, FEEDBACK_PREVIEW_CAP));
const previewProfiles = computed(() => filteredProfiles.value.slice(0, FEEDBACK_PREVIEW_CAP));
const extraComments = computed(() => Math.max(0, filteredComments.value.length - FEEDBACK_PREVIEW_CAP));
const extraSensitivities = computed(() => Math.max(0, filteredSensitivities.value.length - FEEDBACK_PREVIEW_CAP));
const extraProfiles = computed(() => Math.max(0, filteredProfiles.value.length - FEEDBACK_PREVIEW_CAP));
const canConfirmFeedback = computed(() =>
  !props.feedbackBusy &&
  !props.feedbackLoading &&
  Boolean(props.feedbackPlan) &&
  (props.applyComments || props.applySensitivity),
);
</script>

<template>
  <div v-if="clearOpen" class="backdrop" @click.self="clearModal.closeFromOverlay()">
    <div
      ref="clearEl"
      class="modal-sheet setting-confirm-sheet"
      role="alertdialog"
      aria-modal="true"
      aria-describedby="lineage-clear-body"
      :aria-label="t('lineageClearConfirmTitle')"
    >
      <div class="modal-head">
        <div class="modal-title">{{ t("lineageClearConfirmTitle") }}</div>
        <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="clearModal.close()">
          <Icon name="close" :size="15" />
        </button>
      </div>
      <div class="modal-body">
        <p id="lineage-clear-body">{{ t("lineageClearConfirmBody", filesCount) }}</p>
      </div>
      <div class="modal-foot">
        <button class="btn" @click="clearModal.close()">{{ t("cancel") }}</button>
        <button class="btn btn-danger" @click="emit('confirmClear')">{{ t("lineageClearConfirm") }}</button>
      </div>
    </div>
  </div>

  <div v-if="saveOpen" class="backdrop" @click.self="saveModal.closeFromOverlay()">
    <div
      ref="saveEl"
      class="modal-sheet setting-confirm-sheet"
      role="dialog"
      aria-modal="true"
      aria-describedby="lineage-save-body"
      :aria-label="t('lineageSaveTitle')"
    >
      <div class="modal-head">
        <div class="modal-title">{{ t("lineageSaveTitle") }}</div>
        <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="saveModal.close()">
          <Icon name="close" :size="15" />
        </button>
      </div>
      <div class="modal-body lineage-modal-body">
        <p id="lineage-save-body">{{ t("lineageSaveBody", nodeCount, edgeCount) }}</p>
        <p class="section-note">{{ t("lineageSaveEvidence") }}</p>
        <div class="lineage-modal-id-row">
          <p class="section-note mono lineage-modal-id-text">{{ t("lineageSavePath", root) }}</p>
          <button
            v-if="root"
            type="button"
            class="btn btn-sm btn-quiet lineage-modal-copy-btn"
            :title="t('lineageModalCopy')"
            @click="copyIdentifier(root, 'save-root')"
          >
            <Icon :name="copiedKey === 'save-root' ? 'check' : 'copy'" :size="12" />
          </button>
        </div>
        <label class="section-note lineage-actor-label" for="lineage-save-name">{{ t("lineageSaveName") }}</label>
        <input
          id="lineage-save-name"
          class="input"
          type="text"
          :value="saveName"
          @input="emit('update:saveName', ($event.target as HTMLInputElement).value)"
          @keydown.enter="emit('confirmSave')"
        />
      </div>
      <div class="modal-foot">
        <button class="btn" @click="saveModal.close()">{{ t("cancel") }}</button>
        <button class="btn btn-primary" :disabled="!saveName.trim()" @click="emit('confirmSave')">{{ t("lineageSaveConfirm") }}</button>
      </div>
    </div>
  </div>

  <div v-if="deleteOpen" class="backdrop" @click.self="deleteModal.closeFromOverlay()">
    <div
      ref="deleteEl"
      class="modal-sheet setting-confirm-sheet"
      role="alertdialog"
      aria-modal="true"
      aria-describedby="lineage-delete-body"
      :aria-label="t('lineageDeleteTitle')"
    >
      <div class="modal-head">
        <div class="modal-title">{{ t("lineageDeleteTitle") }}</div>
        <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="deleteModal.close()">
          <Icon name="close" :size="15" />
        </button>
      </div>
      <div class="modal-body">
        <div class="lineage-modal-id-row">
          <p id="lineage-delete-body" class="lineage-modal-id-text">{{ t("lineageDeleteBody", deleteTarget?.name ?? "") }}</p>
          <button
            v-if="deleteTarget?.name"
            type="button"
            class="btn btn-sm btn-quiet lineage-modal-copy-btn"
            :title="t('lineageModalCopy')"
            @click="copyIdentifier(deleteTarget.name, 'delete-name')"
          >
            <Icon :name="copiedKey === 'delete-name' ? 'check' : 'copy'" :size="12" />
          </button>
        </div>
      </div>
      <div class="modal-foot">
        <button class="btn" @click="deleteModal.close()">{{ t("cancel") }}</button>
        <button class="btn btn-danger" @click="emit('confirmDelete')">{{ t("lineageDeleteConfirm") }}</button>
      </div>
    </div>
  </div>

  <div v-if="reviewOpen" class="backdrop" @click.self="reviewModal.closeFromOverlay()">
    <div
      ref="reviewEl"
      class="modal-sheet setting-confirm-sheet"
      role="dialog"
      aria-modal="true"
      aria-describedby="lineage-review-body"
      :aria-label="reviewAction ? t(REVIEW_TITLE_KEYS[reviewAction]) : t('lineageDetailReview')"
    >
      <div class="modal-head">
        <div class="modal-title">
          {{ reviewAction ? t(REVIEW_TITLE_KEYS[reviewAction]) : t("lineageDetailReview") }}
        </div>
        <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="reviewModal.close()">
          <Icon name="close" :size="15" />
        </button>
      </div>
      <div class="modal-body lineage-modal-body">
        <p id="lineage-review-body">
          {{ reviewAction ? t(REVIEW_BODY_KEYS[reviewAction], reviewEdgeLabel) : "" }}
        </p>
        <label class="section-note lineage-actor-label" for="lineage-review-note">{{ t("lineageReviewNote") }}</label>
        <textarea
          id="lineage-review-note"
          class="input lineage-paste-area"
          rows="3"
          :value="reviewNote"
          :disabled="reviewBusy"
          @input="emit('update:reviewNote', ($event.target as HTMLTextAreaElement).value)"
        ></textarea>
      </div>
      <div class="modal-foot">
        <button class="btn" :disabled="reviewBusy" @click="reviewModal.close()">{{ t("cancel") }}</button>
        <button
          class="btn"
          :class="reviewAction === 'accept' ? 'btn-primary' : 'btn-danger'"
          :disabled="reviewBusy"
          @click="emit('confirmReview')"
        >
          {{ reviewAction ? t(REVIEW_CONFIRM_KEYS[reviewAction]) : t("lineageReviewConfirm") }}
        </button>
      </div>
    </div>
  </div>

  <div v-if="feedbackOpen" class="backdrop" @click.self="feedbackModal.closeFromOverlay()" @keydown="onFeedbackKeydown">
    <div
      ref="feedbackEl"
      class="modal-sheet feedback-sheet"
      role="dialog"
      aria-modal="true"
      aria-describedby="lineage-feedback-desc"
      :aria-label="t('lineageFeedbackTitle')"
    >
      <div class="modal-head">
        <div class="modal-title">{{ t("lineageFeedbackTitle") }}</div>
        <button class="btn btn-sm modal-close" :disabled="feedbackBusy" :aria-label="t('cancel')" @click="feedbackModal.close()">
          <Icon name="close" :size="15" />
        </button>
      </div>
      <div class="modal-body feedback-body">
        <p id="lineage-feedback-desc" class="section-note">{{ t("lineageFeedbackDesc") }}</p>
        <div v-if="feedbackLoading" class="section-note feedback-status">{{ t("lineageFeedbackLoading") }}</div>
        <div v-if="feedbackError" class="feedback-error" role="alert">{{ feedbackError }}</div>
        <template v-if="!feedbackLoading && feedbackPlan">
          <div class="feedback-stats tabular">
            <span class="badge feedback-stat">{{ t("lineageFeedbackCommentsCount", feedbackPlan.comment_suggestions.length) }}</span>
            <span class="badge feedback-stat feedback-stat-warn">{{ t("lineageFeedbackSensitivityCount", feedbackPlan.sensitivity_suggestions.length) }}</span>
            <span class="badge feedback-stat">{{ t("lineageFeedbackProfilesCount", feedbackPlan.table_profiles.length) }}</span>
          </div>
          <p v-if="feedbackPlan.summary" class="feedback-summary">{{ feedbackPlan.summary }}</p>
          <div class="lineage-table-search-wrap">
            <Icon name="search" :size="12" />
            <input
              v-model="feedbackFilter"
              type="search"
              class="input lineage-table-search"
              :placeholder="t('lineageModalFilterPlaceholder')"
            />
          </div>
          <div class="feedback-toggles">
            <label class="feedback-toggle">
              <input
                type="checkbox"
                :checked="applyComments"
                :disabled="feedbackBusy || !feedbackPlan.comment_suggestions.length"
                @change="emit('update:applyComments', ($event.target as HTMLInputElement).checked)"
              />
              <span>{{ t("lineageFeedbackToggleComments") }}</span>
            </label>
            <label class="feedback-toggle">
              <input
                type="checkbox"
                :checked="applySensitivity"
                :disabled="feedbackBusy || !feedbackPlan.sensitivity_suggestions.length"
                @change="emit('update:applySensitivity', ($event.target as HTMLInputElement).checked)"
              />
              <span>{{ t("lineageFeedbackToggleSensitivity") }}</span>
            </label>
          </div>

          <section class="feedback-section">
            <div class="feedback-section-title">{{ t("lineageFeedbackCommentsTitle") }}</div>
            <p v-if="!previewComments.length" class="section-note">{{ feedbackFilter.trim() ? t("lineageModalNoMatch") : t("lineageFeedbackEmptyComments") }}</p>
            <ul v-else class="feedback-list">
              <li v-for="(item, idx) in previewComments" :key="`c:${idx}:${item.target_table}:${item.target_column}`" class="feedback-item">
                <div class="feedback-item-top">
                  <span class="mono feedback-target">{{ item.target_table }}.{{ item.target_column }}</span>
                  <div class="feedback-badges">
                    <span class="badge feedback-chip">{{ item.confidence }}</span>
                    <button
                      type="button"
                      class="btn btn-sm btn-quiet lineage-modal-copy-btn"
                      :title="t('lineageModalCopy')"
                      @click="copyIdentifier(`${item.target_table}.${item.target_column}`, `c:${idx}`)"
                    >
                      <Icon :name="copiedKey === `c:${idx}` ? 'check' : 'copy'" :size="11" />
                    </button>
                  </div>
                </div>
                <div class="feedback-meaning">{{ item.suggested_meaning }}</div>
                <div class="mono feedback-path">
                  {{ item.path.length ? item.path.join(" → ") : `${item.source_table}.${item.source_column} → ${item.target_table}.${item.target_column}` }}
                </div>
              </li>
            </ul>
            <p v-if="extraComments > 0" class="section-note">{{ t("lineageFeedbackMoreItems", extraComments) }}</p>
          </section>

          <section class="feedback-section">
            <div class="feedback-section-title">{{ t("lineageFeedbackSensitivityTitle") }}</div>
            <p v-if="!previewSensitivities.length" class="section-note">{{ feedbackFilter.trim() ? t("lineageModalNoMatch") : t("lineageFeedbackEmptySensitivity") }}</p>
            <ul v-else class="feedback-list">
              <li v-for="(item, idx) in previewSensitivities" :key="`s:${idx}:${item.target_table}:${item.target_column ?? ''}`" class="feedback-item">
                <div class="feedback-item-top">
                  <span class="mono feedback-target">
                    {{ item.target_column ? `${item.target_table}.${item.target_column}` : item.target_table }}
                  </span>
                  <div class="feedback-badges">
                    <span class="badge feedback-stat-warn mono">{{ item.current_level }} → {{ item.suggested_level }}</span>
                    <span v-if="item.propagate_pii" class="badge feedback-stat-danger">{{ t("lineageFeedbackPiiTag") }}</span>
                    <button
                      type="button"
                      class="btn btn-sm btn-quiet lineage-modal-copy-btn"
                      :title="t('lineageModalCopy')"
                      @click="copyIdentifier(item.target_column ? `${item.target_table}.${item.target_column}` : item.target_table, `s:${idx}`)"
                    >
                      <Icon :name="copiedKey === `s:${idx}` ? 'check' : 'copy'" :size="11" />
                    </button>
                  </div>
                </div>
                <div class="mono feedback-path">
                  {{
                    item.path.length
                      ? item.path.join(" → ")
                      : `${item.source_column ? `${item.source_table}.${item.source_column}` : item.source_table} → ${item.target_column ? `${item.target_table}.${item.target_column}` : item.target_table}`
                  }}
                </div>
              </li>
            </ul>
            <p v-if="extraSensitivities > 0" class="section-note">{{ t("lineageFeedbackMoreItems", extraSensitivities) }}</p>
          </section>

          <section class="feedback-section">
            <div class="feedback-section-title">{{ t("lineageFeedbackProfilesTitle") }}</div>
            <p v-if="!previewProfiles.length" class="section-note">{{ feedbackFilter.trim() ? t("lineageModalNoMatch") : t("lineageFeedbackEmptyProfiles") }}</p>
            <ul v-else class="feedback-list">
              <li v-for="(item, idx) in previewProfiles" :key="`p:${idx}:${item.table}`" class="feedback-item feedback-item-inline">
                <span class="mono feedback-target">{{ item.table }}</span>
                <div class="feedback-badges">
                  <span class="badge feedback-chip">{{ item.role }}</span>
                  <span class="section-note tabular">
                    {{ t("lineageFeedbackProfileMeta", item.layer, item.upstream_count, item.downstream_count, item.dws_ads_downstream_count) }}
                  </span>
                  <button
                    type="button"
                    class="btn btn-sm btn-quiet lineage-modal-copy-btn"
                    :title="t('lineageModalCopy')"
                    @click="copyIdentifier(item.table, `p:${idx}`)"
                  >
                    <Icon :name="copiedKey === `p:${idx}` ? 'check' : 'copy'" :size="11" />
                  </button>
                </div>
              </li>
            </ul>
            <p v-if="extraProfiles > 0" class="section-note">{{ t("lineageFeedbackMoreItems", extraProfiles) }}</p>
          </section>
        </template>
      </div>
      <div class="modal-foot">
        <button class="btn" :disabled="feedbackBusy" @click="feedbackModal.close()">{{ t("cancel") }}</button>
        <button
          class="btn btn-primary"
          :disabled="!canConfirmFeedback"
          @click="emit('confirmFeedback')"
        >
          {{ feedbackBusy ? t("lineageFeedbackApplying") : t("lineageFeedbackConfirm") }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.feedback-sheet {
  width: min(720px, calc(100vw - 32px));
  max-height: min(86vh, 760px);
  display: flex;
  flex-direction: column;
}

.feedback-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
  overflow-y: auto;
}

.feedback-status {
  padding: 12px 0;
}

.feedback-error {
  padding: 8px 12px;
  border-radius: 8px;
  border: 1px solid var(--dc-danger-line);
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
  font-size: 12.5px;
}

.feedback-stats {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.feedback-stat {
  border: 1px solid var(--dc-line);
  background: var(--dc-inset);
  color: var(--dc-text);
}

.feedback-stat-warn {
  border: 1px solid var(--dc-warn-line);
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
}

.feedback-stat-danger {
  border: 1px solid var(--dc-danger-line);
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
}

.feedback-summary {
  margin: 0;
  font-size: 12.5px;
  color: var(--dc-text-2);
}

.feedback-toggles {
  display: flex;
  flex-wrap: wrap;
  gap: 16px;
  padding: 8px 12px;
  border-radius: 8px;
  border: 1px solid var(--dc-line);
  background: var(--dc-inset);
}

.feedback-toggle {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  color: var(--dc-text);
  cursor: pointer;
}

.feedback-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.feedback-section-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--dc-text);
}

.feedback-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.feedback-item {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid var(--dc-line);
  background: var(--dc-surface);
}

.feedback-item-inline {
  flex-direction: row;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.feedback-item-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}

.feedback-badges {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}

.feedback-target {
  font-size: 12px;
  font-weight: 600;
  color: var(--dc-text);
}

.feedback-meaning {
  font-size: 12.5px;
  color: var(--dc-text-2);
}

.feedback-path {
  font-size: 11.5px;
  color: var(--dc-text-3);
  word-break: break-all;
}

.feedback-chip {
  border: 1px solid var(--dc-accent-line);
  background: var(--dc-accent-soft);
  color: var(--dc-accent-ink);
}
</style>
