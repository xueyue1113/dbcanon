<script setup lang="ts">
import { computed, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref } from "vue";
import Icon from "../Icon.vue";
import { tryCopyText } from "../clipboard";
import { showToast, state, t, toast } from "../state";
import { registerDismissable, useModal } from "../useModal";

export interface InspectedRowField {
  key: string;
  name: string;
  dataType: string;
  isNull: boolean;
  text: string;
  copyValue: string;
}

export interface CellPopoverState {
  rowIndex: number;
  colIndex: number;
  colName: string;
  dataType: string;
  isNull: boolean;
  raw: string;
  prettyJson: string;
  valueKind: string;
  whereClause: string;
  x: number;
  y: number;
}

const props = defineProps<{
  inspectedRowIndex: number | null;
  inspectedRowCount: number;
  inspectedRowFields: InspectedRowField[];
  inspectorFilter: string;
  cellPopover: CellPopoverState | null;
  privacyDemoMask: boolean;
}>();

const emit = defineEmits<{
  "update:inspectorFilter": [value: string];
  "close-inspector": [];
  "step-inspector": [delta: -1 | 1];
  "copy-row-json": [];
  "close-cell-popover": [];
}>();

function qText(zh: string, en: string): string {
  return state.lang === "zh" ? zh : en;
}

const inspectorEl = ref<HTMLElement | null>(null);
const inspectorOpen = computed(() => props.inspectedRowIndex !== null);
const inspectorModal = useModal({
  open: inspectorOpen,
  container: inspectorEl,
  onClose: () => {
    emit("close-inspector");
  },
});

const cellPopoverRef = ref<HTMLElement | null>(null);

async function copyInspectedField(value: string): Promise<void> {
  if (!(await tryCopyText(value))) {
    showToast(t("copyFailed"), { tone: "error" });
    return;
  }
  toast(t("toastCopied"));
}

async function copyCellPopoverValue(): Promise<void> {
  if (!props.cellPopover) return;
  if (!(await tryCopyText(props.cellPopover.prettyJson || props.cellPopover.raw))) {
    showToast(t("copyFailed"), { tone: "error" });
    return;
  }
  toast(t("toastCopied"));
}

async function copyCellPopoverWhere(): Promise<void> {
  if (!props.cellPopover) return;
  if (props.privacyDemoMask && !props.cellPopover.isNull) {
    showToast(t("queryPrivacyCopyBlocked"), { tone: "warn" });
    return;
  }
  if (!props.cellPopover.whereClause) return;
  if (!(await tryCopyText(props.cellPopover.whereClause))) {
    showToast(t("copyFailed"), { tone: "error" });
    return;
  }
  toast(qText("已复制 WHERE 条件", "Copied WHERE clause"));
}

function onCellPopoverDocClick(event: MouseEvent): void {
  if (!props.cellPopover) return;
  const target = event.target as Node | null;
  if (cellPopoverRef.value && target && !cellPopoverRef.value.contains(target)) {
    emit("close-cell-popover");
  }
}

registerDismissable({
  active: () => props.cellPopover !== null,
  priority: 50,
  onDismiss: () => {
    emit("close-cell-popover");
  },
});

function onInspectorKey(event: KeyboardEvent): void {
  if (props.inspectedRowIndex === null || !inspectorModal.isTop()) return;
  const target = event.target as HTMLElement | null;
  const tag = target?.tagName?.toLowerCase() ?? "";
  if (tag === "input" || tag === "textarea" || tag === "select") return;
  if (event.altKey && event.key === "ArrowUp") {
    event.preventDefault();
    emit("step-inspector", -1);
  } else if (event.altKey && event.key === "ArrowDown") {
    event.preventDefault();
    emit("step-inspector", 1);
  }
}

let inspectorKeyBound = false;

function bindInspectorKey(): void {
  if (inspectorKeyBound) return;
  window.addEventListener("keydown", onInspectorKey);
  inspectorKeyBound = true;
}

function unbindInspectorKey(): void {
  if (!inspectorKeyBound) return;
  window.removeEventListener("keydown", onInspectorKey);
  inspectorKeyBound = false;
}

onActivated(() => {
  bindInspectorKey();
});

onDeactivated(() => {
  unbindInspectorKey();
});

onMounted(() => {
  bindInspectorKey();
  window.addEventListener("click", onCellPopoverDocClick);
});

onBeforeUnmount(() => {
  unbindInspectorKey();
  window.removeEventListener("click", onCellPopoverDocClick);
});
</script>

<template>
  <div v-if="inspectedRowIndex !== null" class="backdrop query-inspector-backdrop" @click.self="inspectorModal.closeFromOverlay()">
    <aside ref="inspectorEl" class="query-inspector-drawer" role="dialog" aria-modal="true" :aria-label="t('queryRowInspectorTitle', inspectedRowIndex + 1, inspectedRowCount)">
      <div class="query-inspector-head">
        <div class="query-inspector-title tabular">
          {{ t("queryRowInspectorTitle", inspectedRowIndex + 1, inspectedRowCount) }}
        </div>
        <div class="query-inspector-actions">
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            :disabled="inspectedRowIndex <= 0"
            :aria-label="t('drawerPrevCol')"
            @click="emit('step-inspector', -1)"
          >
            <Icon name="chevronUp" :size="14" />
          </button>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            :disabled="inspectedRowIndex >= inspectedRowCount - 1"
            :aria-label="t('drawerNextCol')"
            @click="emit('step-inspector', 1)"
          >
            <Icon name="chevronDown" :size="14" />
          </button>
          <button type="button" class="btn btn-sm" @click="emit('copy-row-json')">
            <Icon name="copy" :size="12" />
            <span>{{ t("queryRowInspectorCopyRow") }}</span>
          </button>
          <button type="button" class="btn btn-sm btn-ghost" :aria-label="t('close')" @click="emit('close-inspector')">
            <Icon name="close" :size="14" />
          </button>
        </div>
      </div>
      <div class="query-inspector-filter">
        <input
          :value="inspectorFilter"
          type="text"
          class="input"
          :placeholder="t('queryRowInspectorFilter')"
          :aria-label="t('queryRowInspectorFilter')"
          @input="emit('update:inspectorFilter', ($event.target as HTMLInputElement).value)"
        />
      </div>
      <div class="query-inspector-body">
        <div v-if="!inspectedRowFields.length" class="section-note">{{ t("queryRowInspectorEmpty") }}</div>
        <div v-for="field in inspectedRowFields" :key="field.key" class="query-inspector-field">
          <div class="query-inspector-field-head">
            <span class="mono query-inspector-col">{{ field.name }}</span>
            <span class="section-note mono">{{ field.dataType }}</span>
            <button
              type="button"
              class="btn btn-sm btn-ghost query-inspector-copy"
              :title="t('queryRowInspectorCopyCell')"
              :aria-label="`${t('queryRowInspectorCopyCell')} ${field.name}`"
              @click="copyInspectedField(field.copyValue)"
            >
              <Icon name="copy" :size="12" />
            </button>
          </div>
          <pre class="mono query-inspector-val" :class="{ 'cell-null': field.isNull }">{{ field.text }}</pre>
        </div>
      </div>
    </aside>
  </div>

  <div
    v-if="cellPopover"
    ref="cellPopoverRef"
    class="query-cell-popover"
    role="dialog"
    :aria-label="cellPopover.colName"
    :style="{ left: `${cellPopover.x}px`, top: `${cellPopover.y}px` }"
    @click.stop
  >
    <div class="query-cell-pop-head">
      <div class="query-cell-pop-title">
        <strong class="mono">{{ cellPopover.colName }}</strong>
        <span class="query-cell-pop-badge">{{ cellPopover.valueKind }}</span>
        <span class="section-note tabular">{{ cellPopover.raw.length }} {{ qText("字符", "chars") }}</span>
      </div>
      <button type="button" class="btn btn-sm btn-ghost" :aria-label="t('close')" @click="emit('close-cell-popover')">
        <Icon name="close" :size="12" />
      </button>
    </div>
    <div class="query-cell-pop-body">
      <pre v-if="cellPopover.isNull" class="mono query-cell-pop-pre cell-null">NULL</pre>
      <pre v-else-if="cellPopover.prettyJson" class="mono query-cell-pop-pre">{{ cellPopover.prettyJson }}</pre>
      <pre v-else class="mono query-cell-pop-pre">{{ cellPopover.raw }}</pre>
    </div>
    <div class="query-cell-pop-foot">
      <button type="button" class="btn btn-sm" @click="copyCellPopoverValue()">
        <Icon name="copy" :size="11" />
        <span>{{ qText("复制值", "Copy Value") }}</span>
      </button>
      <button type="button" class="btn btn-sm btn-primary" @click="copyCellPopoverWhere()">
        <Icon name="copy" :size="11" />
        <span>{{ qText("复制 WHERE", "Copy WHERE") }}</span>
      </button>
    </div>
  </div>
</template>
