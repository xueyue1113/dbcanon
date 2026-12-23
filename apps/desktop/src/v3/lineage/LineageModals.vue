<script setup lang="ts">
import { ref, toRef } from "vue";
import Icon from "../Icon.vue";
import type { LineageIndexEntry, LineageReviewAction } from "../api";
import { t } from "../state";
import { useModal } from "../useModal";
import { REVIEW_BODY_KEYS, REVIEW_CONFIRM_KEYS, REVIEW_TITLE_KEYS } from "./lineageHelpers";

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
}>();

const emit = defineEmits<{
  "update:clearOpen": [value: boolean];
  "update:saveOpen": [value: boolean];
  "update:saveName": [value: string];
  "update:deleteOpen": [value: boolean];
  "update:reviewOpen": [value: boolean];
  "update:reviewNote": [value: string];
  cancelReview: [];
  confirmClear: [];
  confirmSave: [];
  confirmDelete: [];
  confirmReview: [];
}>();

const clearEl = ref<HTMLElement | null>(null);
const saveEl = ref<HTMLElement | null>(null);
const deleteEl = ref<HTMLElement | null>(null);
const reviewEl = ref<HTMLElement | null>(null);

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
        <p class="section-note mono">{{ t("lineageSavePath", root) }}</p>
        <label class="section-note lineage-actor-label" for="lineage-save-name">{{ t("lineageSaveName") }}</label>
        <input
          id="lineage-save-name"
          class="input"
          type="text"
          :value="saveName"
          @input="emit('update:saveName', ($event.target as HTMLInputElement).value)"
        />
      </div>
      <div class="modal-foot">
        <button class="btn" @click="saveModal.close()">{{ t("cancel") }}</button>
        <button class="btn btn-primary" @click="emit('confirmSave')">{{ t("lineageSaveConfirm") }}</button>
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
        <p id="lineage-delete-body">{{ t("lineageDeleteBody", deleteTarget?.name ?? "") }}</p>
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
</template>
