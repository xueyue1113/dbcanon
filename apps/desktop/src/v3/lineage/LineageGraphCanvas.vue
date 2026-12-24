<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref } from "vue";
import Icon from "../Icon.vue";
import type { LineageEdge, LineageVerificationStatus } from "../api";
import type { SwimlaneEdge, SwimlaneLayout } from "../lineageViewer";
import { t } from "../state";
import type { CatalogMatchStatus } from "./useLineageGraph";

const HINT_STORAGE_KEY = "dbcanon.v3.lineage.hintOpen";

function readHintOpen(): boolean {
  try {
    return localStorage.getItem(HINT_STORAGE_KEY) !== "0";
  } catch {
    return true;
  }
}

const hintOpen = ref<boolean>(readHintOpen());

function toggleHintOpen(): void {
  hintOpen.value = !hintOpen.value;
  try {
    localStorage.setItem(HINT_STORAGE_KEY, hintOpen.value ? "1" : "0");
  } catch {
    undefined;
  }
}

const props = defineProps<{
  canvasMode: "table" | "viewer" | "flow" | "swimlane";
  swimlane: SwimlaneLayout | null;
  zoomLevel: number;
  legendOpen: boolean;
  nodeRiskFilter: "all" | "pii" | "risk";
  hoveredNodeId: string | null;
  selectedNodeId: string;
  activeChain: { nodes: Set<string>; edges: Set<string> } | null;
  hasCatalog: boolean;
  matchByNodeId: Map<string, CatalogMatchStatus>;
  viewerFailed: boolean;
  fallbackEdges: LineageEdge[];
  selectedEdgeId: string;
  edgeEndLabel: (edge: LineageEdge, side: "source" | "target") => string;
  statusIcon: (status: LineageVerificationStatus) => string;
  statusLabel: (status: LineageVerificationStatus) => string;
}>();

const emit = defineEmits<{
  "update:canvasMode": [value: "table" | "viewer" | "flow" | "swimlane"];
  "update:legendOpen": [value: boolean];
  "update:zoomLevel": [value: number];
  "update:hoveredNodeId": [value: string | null];
  zoomOut: [];
  zoomIn: [];
  zoomFit: [];
  selectNode: [nodeId: string];
  focusNode: [nodeId: string];
  selectEdge: [edgeId: string];
  clearSelection: [];
}>();

const swimlaneWrap = ref<HTMLElement | null>(null);
const viewerHost = ref<HTMLElement | null>(null);
const isPanning = ref(false);
let panMoved = false;
let panStartX = 0;
let panStartY = 0;
let panScrollLeft = 0;
let panScrollTop = 0;

defineExpose({ swimlaneWrap, viewerHost });

const nodeNameById = computed(() => {
  const map = new Map<string, string>();
  for (const node of props.swimlane?.nodes ?? []) {
    map.set(node.id, node.name);
  }
  return map;
});

function formatNodeLabel(name: string): string {
  if (name.length <= 26) return name;
  return `${name.slice(0, 14)}…${name.slice(-11)}`;
}

function onPanMove(event: PointerEvent) {
  const wrap = swimlaneWrap.value;
  if (!wrap || !isPanning.value) return;
  const dx = event.clientX - panStartX;
  const dy = event.clientY - panStartY;
  if (!panMoved && Math.hypot(dx, dy) > 4) {
    panMoved = true;
  }
  if (panMoved) {
    wrap.scrollLeft = panScrollLeft - dx;
    wrap.scrollTop = panScrollTop - dy;
  }
}

function detachPanListeners() {
  window.removeEventListener("pointermove", onPanMove);
  window.removeEventListener("pointerup", onPanEnd);
  window.removeEventListener("pointercancel", onPanEnd);
}

function onPanEnd() {
  isPanning.value = false;
  detachPanListeners();
}

function onPanStart(event: PointerEvent) {
  if (event.button !== 0 || !swimlaneWrap.value) return;
  panMoved = false;
  panStartX = event.clientX;
  panStartY = event.clientY;
  panScrollLeft = swimlaneWrap.value.scrollLeft;
  panScrollTop = swimlaneWrap.value.scrollTop;
  isPanning.value = true;
  window.addEventListener("pointermove", onPanMove);
  window.addEventListener("pointerup", onPanEnd);
  window.addEventListener("pointercancel", onPanEnd);
}

function onSwimlaneWheel(event: WheelEvent) {
  const wrap = swimlaneWrap.value;
  if (!wrap) return;
  const isPinchOrCtrl = event.ctrlKey || event.metaKey;
  const isMouseWheel = Math.abs(event.deltaX) === 0 && Math.abs(event.deltaY) >= 40 && Number.isInteger(event.deltaY);
  if (!isPinchOrCtrl && !isMouseWheel) return;
  event.preventDefault();
  const prevZoom = props.zoomLevel;
  const factor = event.deltaY < 0 ? 1.1 : 0.91;
  const next = Math.min(2.2, Math.max(0.35, Math.round(prevZoom * factor * 100) / 100));
  if (next === prevZoom) return;
  const rect = wrap.getBoundingClientRect();
  const cursorX = event.clientX - rect.left;
  const cursorY = event.clientY - rect.top;
  const contentX = (wrap.scrollLeft + cursorX) / prevZoom;
  const contentY = (wrap.scrollTop + cursorY) / prevZoom;
  emit("update:zoomLevel", next);
  void nextTick(() => {
    wrap.scrollLeft = Math.max(0, contentX * next - cursorX);
    wrap.scrollTop = Math.max(0, contentY * next - cursorY);
  });
}

function onCanvasClick() {
  if (panMoved) {
    panMoved = false;
    return;
  }
  emit("clearSelection");
}

function onNodeClick(nodeId: string) {
  if (panMoved) {
    panMoved = false;
    return;
  }
  emit("selectNode", nodeId);
}

function onNodeDblClick(nodeId: string) {
  emit("focusNode", nodeId);
}

function onEdgeClick(edgeId: string) {
  if (panMoved) {
    panMoved = false;
    return;
  }
  emit("selectEdge", edgeId);
}

onBeforeUnmount(() => {
  detachPanListeners();
});

function matchesRiskFilter(node: { hasPii: boolean; riskTier?: string; isFocus: boolean }): boolean {
  if (props.nodeRiskFilter === "pii") return node.hasPii || node.isFocus;
  if (props.nodeRiskFilter === "risk") return node.hasPii || Boolean(node.riskTier) || node.isFocus;
  return true;
}

function isNodeDimmed(node: { id: string; hasPii: boolean; riskTier?: string; isFocus: boolean }): boolean {
  if (props.activeChain && !props.activeChain.nodes.has(node.id)) return true;
  return !matchesRiskFilter(node);
}

function matchOf(nodeId: string): CatalogMatchStatus | null {
  if (!props.hasCatalog) return null;
  return props.matchByNodeId.get(nodeId) ?? null;
}

function isGhostNode(nodeId: string): boolean {
  const st = matchOf(nodeId);
  return st !== null && !st.matched;
}

function nodeRole(node: { upstreamCount: number; downstreamCount: number }): string | null {
  if (node.downstreamCount >= 3) return t("lineageNodeRoleHub");
  if (node.downstreamCount === 0 && node.upstreamCount > 0) return t("lineageNodeRoleSink");
  return null;
}

function edgeTitle(edge: SwimlaneEdge): string {
  const source = nodeNameById.value.get(edge.sourceId) ?? edge.sourceId;
  const target = nodeNameById.value.get(edge.targetId) ?? edge.targetId;
  const parts = [`${source} → ${target}`, props.statusLabel(edge.status)];
  if (edge.isReverse) parts.push(t("lineageEdgeReverseTag"));
  return parts.join(" · ");
}

function nodeTitle(node: { id: string; name: string; layer: string; fieldCount: number; upstreamCount: number; downstreamCount: number }): string {
  const st = matchOf(node.id);
  const role = nodeRole(node);
  const base = `${node.name} (${node.layer} · ${node.fieldCount} cols)${role ? ` · ${role}` : ""}`;
  if (!st) return base;
  return `${base} · ${st.matched ? t("lineageCatalogMatched") : t("lineageCatalogGhost")}`;
}
</script>

<template>
  <div v-if="(canvasMode === 'flow' || canvasMode === 'swimlane') && swimlane" class="lineage-canvas-stage">
    <div v-if="legendOpen" class="lineage-legend-bar lineage-legend-floating">
      <span class="lineage-legend-item"><i class="sl-dot sl-layer-ods"></i>ODS</span>
      <span class="lineage-legend-item"><i class="sl-dot sl-layer-dwd"></i>DWD</span>
      <span class="lineage-legend-item"><i class="sl-dot sl-layer-dws"></i>DWS</span>
      <span class="lineage-legend-item"><i class="sl-dot sl-layer-ads"></i>ADS</span>
      <span class="lineage-legend-item"><i class="sl-dot sl-layer-dim"></i>DIM</span>
      <span class="lineage-legend-item"><i class="sl-dot sl-layer-other"></i>OTHER</span>
      <span class="lineage-legend-item"><i class="sl-dot sl-dot-mask"></i>{{ t("lineageLegendMasking") }}</span>
      <span class="lineage-legend-item"><i class="sl-dot sl-dot-matched"></i>{{ t("lineageLegendMatched") }}</span>
      <span class="lineage-legend-item"><i class="sl-line-sample is-ghost"></i>{{ t("lineageLegendGhost") }}</span>
      <span class="lineage-legend-item"><i class="sl-line-sample is-inferred"></i>{{ t("lineageLegendInferred") }}</span>
      <span class="lineage-legend-item"><i class="sl-line-sample is-reverse"></i>{{ t("lineageLegendReverse") }}</span>
    </div>

    <div
      ref="swimlaneWrap"
      class="lineage-swimlane-wrap"
      :class="{ 'is-panning': isPanning }"
      @pointerdown="onPanStart"
      @wheel="onSwimlaneWheel"
      @click="onCanvasClick"
    >
      <svg
        class="lineage-swimlane-svg"
        :viewBox="`0 0 ${swimlane.width} ${swimlane.height}`"
        :width="Math.round(swimlane.width * zoomLevel)"
        :height="Math.round(swimlane.height * zoomLevel)"
        @mouseleave="emit('update:hoveredNodeId', null)"
      >
        <defs>
          <marker id="sl-arrow-default" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto" markerUnits="strokeWidth">
            <path d="M 0 1 L 7 4 L 0 7 z" class="sl-arrow-fill-default" />
          </marker>
          <marker id="sl-arrow-hot" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto" markerUnits="strokeWidth">
            <path d="M 0 1 L 7 4 L 0 7 z" class="sl-arrow-fill-hot" />
          </marker>
          <marker id="sl-arrow-reverse" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto" markerUnits="strokeWidth">
            <path d="M 0 1 L 7 4 L 0 7 z" class="sl-arrow-fill-reverse" />
          </marker>
        </defs>
        <g v-for="col in swimlane.columns" :key="col.key">
          <rect
            :x="col.x"
            y="36"
            :width="col.w"
            :height="swimlane.height - 56"
            rx="12"
            class="sl-col-bg"
          />
          <rect
            :x="col.x"
            y="36"
            :width="col.w"
            height="3"
            rx="1.5"
            :class="`sl-col-bar sl-layer-${col.layer.toLowerCase()}`"
          />
          <text :x="col.x + 14" y="60" class="sl-col-title mono">
            {{ col.label }} ({{ col.count }})
          </text>
        </g>

        <g>
          <g v-for="edge in swimlane.edges" :key="edge.id">
            <path
              :d="edge.path"
              class="sl-edge"
              :marker-end="edge.isReverse ? 'url(#sl-arrow-reverse)' : (edge.id === selectedEdgeId || (activeChain && activeChain.edges.has(edge.id)) ? 'url(#sl-arrow-hot)' : 'url(#sl-arrow-default)')"
              :class="{
                'sl-edge-reverse': edge.isReverse,
                'sl-edge-inferred': edge.status === 'inferred',
                'sl-edge-dim': activeChain && !activeChain.edges.has(edge.id) && edge.id !== selectedEdgeId,
                'sl-edge-hot': activeChain && activeChain.edges.has(edge.id),
                'sl-edge-selected': edge.id === selectedEdgeId,
              }"
            />
            <path
              class="sl-edge-hit"
              :d="edge.path"
              @click.stop="onEdgeClick(edge.id)"
            >
              <title>{{ edgeTitle(edge) }}</title>
            </path>
          </g>
        </g>

        <g
          v-for="node in swimlane.nodes"
          :key="node.id"
          class="sl-node"
          :class="{
            'sl-node-focus': node.isFocus,
            'sl-node-selected': node.id === selectedNodeId,
            'sl-node-pii': node.hasPii,
            'sl-node-ghost': isGhostNode(node.id),
            'sl-node-dim': isNodeDimmed(node),
            'sl-node-hot': activeChain && activeChain.nodes.has(node.id),
          }"
          @mouseenter="emit('update:hoveredNodeId', node.id)"
          @click.stop="onNodeClick(node.id)"
          @dblclick.stop="onNodeDblClick(node.id)"
        >
          <rect :x="node.x" :y="node.y" :width="node.w" :height="node.h" rx="9" class="sl-node-rect" />
          <rect :x="node.x" :y="node.y + 8" width="4" :height="node.h - 16" rx="2" :class="`sl-layer-${node.layer.toLowerCase()}`" />
          <circle v-if="node.hasPii" :cx="node.x + node.w - 13" :cy="node.y + 14" r="4.2" class="sl-pii-dot" />
          <circle
            v-else-if="matchOf(node.id)?.matched"
            :cx="node.x + node.w - 13"
            :cy="node.y + 14"
            r="4"
            class="sl-match-dot"
          />
          <circle
            v-else-if="isGhostNode(node.id)"
            :cx="node.x + node.w - 13"
            :cy="node.y + 14"
            r="4"
            class="sl-ghost-dot"
          />
          <title>{{ nodeTitle(node) }}</title>
          <text :x="node.x + 14" :y="node.y + 26" class="sl-node-title mono">
            {{ formatNodeLabel(node.name) }}
          </text>
          <text :x="node.x + 14" :y="node.y + 46" class="sl-node-meta tabular">
            {{ node.layer }} · {{ node.fieldCount }} cols · ↑{{ node.upstreamCount }} ↓{{ node.downstreamCount }}{{ nodeRole(node) ? " · " + nodeRole(node) : "" }}
          </text>
          <g
            class="sl-node-focus-btn"
            @click.stop="onNodeDblClick(node.id)"
          >
            <rect :x="node.x + node.w - 42" :y="node.y + node.h - 22" width="34" height="16" rx="4" class="sl-node-focus-bg" />
            <text :x="node.x + node.w - 25" :y="node.y + node.h - 11" text-anchor="middle" class="sl-node-focus-txt">
              {{ t("lineageFocusNodeBtn") }}
            </text>
          </g>
        </g>
      </svg>
    </div>

    <div
      class="lineage-canvas-hint"
      :class="{ 'is-collapsed': !hintOpen }"
      @click.stop
      @pointerdown.stop
    >
      <button
        v-if="!hintOpen"
        type="button"
        class="lineage-hint-toggle"
        :title="t('lineageHintExpand')"
        :aria-label="t('lineageHintExpand')"
        aria-expanded="false"
        @click="toggleHintOpen()"
      >
        <Icon name="info" :size="12" />
        <span>{{ t("lineageHintBarCompact") }}</span>
      </button>
      <template v-else>
        <span class="lineage-hint-text">{{ t("lineageClickHint") }}</span>
        <button
          type="button"
          class="lineage-hint-close"
          :title="t('lineageHintCollapse')"
          :aria-label="t('lineageHintCollapse')"
          aria-expanded="true"
          @click="toggleHintOpen()"
        >
          <Icon name="close" :size="11" />
        </button>
      </template>
    </div>

    <div class="lineage-canvas-hud">
      <div class="lineage-hud-seg">
        <button
          type="button"
          class="lineage-hud-btn"
          :class="{ active: canvasMode === 'flow' }"
          @click="emit('update:canvasMode', 'flow')"
        >
          {{ t("lineageModeFlow") }}
        </button>
        <button
          type="button"
          class="lineage-hud-btn"
          :class="{ active: canvasMode === 'swimlane' }"
          @click="emit('update:canvasMode', 'swimlane')"
        >
          {{ t("lineageModeSwimlane") }}
        </button>
      </div>
      <span class="lineage-hud-sep"></span>
      <button type="button" class="lineage-hud-btn" :class="{ active: legendOpen }" @click="emit('update:legendOpen', !legendOpen)">
        {{ t("lineageLegendToggle") }}
      </button>
      <span class="lineage-hud-sep"></span>
      <button type="button" class="lineage-hud-btn" @click="emit('zoomOut')">−</button>
      <button type="button" class="lineage-hud-btn tabular" title="Reset 100%" @click="emit('update:zoomLevel', 1)">{{ Math.round(zoomLevel * 100) }}%</button>
      <button type="button" class="lineage-hud-btn" @click="emit('zoomIn')">+</button>
      <button type="button" class="lineage-hud-btn" @click="emit('zoomFit')">{{ t("lineageZoomFit") }}</button>
    </div>
  </div>

  <div v-show="canvasMode === 'viewer'" ref="viewerHost" class="lineage-viewer-host"></div>
  <template v-if="viewerFailed">
    <p class="section-note lineage-viewer-fallback" role="status">
      <Icon name="alert" :size="12" />
      <span>{{ t("lineageViewerFallback") }}</span>
    </p>
    <div class="lineage-edge-fallback">
      <button
        v-for="edge in fallbackEdges"
        :key="edge.id"
        type="button"
        class="lineage-edge-row"
        :class="{ active: edge.id === selectedEdgeId }"
        @click="emit('selectEdge', edge.id)"
      >
        <span class="mono">{{ edgeEndLabel(edge, "source") }}</span>
        <Icon name="arrowRight" :size="12" />
        <span class="mono">{{ edgeEndLabel(edge, "target") }}</span>
        <span class="badge lineage-chip" :class="`lineage-chip-${edge.verification_status}`">
          <Icon :name="statusIcon(edge.verification_status)" :size="12" />
          <span>{{ statusLabel(edge.verification_status) }}</span>
        </span>
      </button>
    </div>
  </template>
</template>
