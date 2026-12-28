<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Icon from "../Icon.vue";
import type { LineageEdge, LineageVerificationStatus } from "../api";
import type { SwimlaneEdge, SwimlaneLayout } from "../lineageViewer";
import { t } from "../state";
import { hasOpenModal } from "../useModal";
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
const minimapOpen = ref(true);
const MINIMAP_MAX_W = 180;
const MINIMAP_MAX_H = 116;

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
  pathNodeIds?: Set<string> | null;
  pathEdgeKeys?: Set<string> | null;
  focusBannerLabel?: string;
  hopLimit?: number | null;
  focusedNodeActive?: boolean;
  lang?: "zh" | "en";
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
  exitFocus: [];
  setHopLimit: [hops: number | null];
}>();

const HOP_OPTIONS: Array<number | null> = [1, 2, 3, null];

function hopOptionLabel(opt: number | null): string {
  if (opt === null) return props.lang === "zh" ? "全部" : "All";
  return `${opt}H`;
}

const swimlaneWrap = ref<HTMLElement | null>(null);
const viewerHost = ref<HTMLElement | null>(null);
const svgEl = ref<SVGSVGElement | null>(null);
const minimapSvgEl = ref<SVGSVGElement | null>(null);
const isPanning = ref(false);
const spacePressed = ref(false);
const isMinimapDragging = ref(false);
const viewportBox = ref({ x: 0, y: 0, w: 0, h: 0 });
let panMoved = false;
let panStartX = 0;
let panStartY = 0;
let panScrollLeft = 0;
let panScrollTop = 0;

defineExpose({ swimlaneWrap, viewerHost, svgEl });

const showMinimap = computed(() =>
  Boolean((props.canvasMode === "flow" || props.canvasMode === "swimlane") && props.swimlane && props.swimlane.nodes.length >= 6),
);

const minimapMetrics = computed(() => {
  const lay = props.swimlane;
  if (!lay || lay.width <= 0 || lay.height <= 0) return null;
  const scale = Math.min(MINIMAP_MAX_W / lay.width, MINIMAP_MAX_H / lay.height);
  return {
    scale,
    w: Math.max(80, Math.round(lay.width * scale)),
    h: Math.max(52, Math.round(lay.height * scale)),
    worldW: lay.width,
    worldH: lay.height,
  };
});

function updateViewportBox(): void {
  const wrap = swimlaneWrap.value;
  const lay = props.swimlane;
  const z = props.zoomLevel || 1;
  if (!wrap || !lay) {
    viewportBox.value = { x: 0, y: 0, w: 0, h: 0 };
    return;
  }
  const vx = Math.max(0, wrap.scrollLeft / z);
  const vy = Math.max(0, wrap.scrollTop / z);
  const vw = Math.min(lay.width, wrap.clientWidth / z);
  const vh = Math.min(lay.height, wrap.clientHeight / z);
  viewportBox.value = { x: vx, y: vy, w: vw, h: vh };
}

function panFromMinimapEvent(event: PointerEvent): void {
  const wrap = swimlaneWrap.value;
  const mini = minimapSvgEl.value;
  const metrics = minimapMetrics.value;
  if (!wrap || !mini || !metrics) return;
  const rect = mini.getBoundingClientRect();
  const mx = Math.max(0, Math.min(rect.width, event.clientX - rect.left));
  const my = Math.max(0, Math.min(rect.height, event.clientY - rect.top));
  const worldX = (mx / rect.width) * metrics.worldW;
  const worldY = (my / rect.height) * metrics.worldH;
  const z = props.zoomLevel || 1;
  wrap.scrollLeft = Math.max(0, worldX * z - wrap.clientWidth / 2);
  wrap.scrollTop = Math.max(0, worldY * z - wrap.clientHeight / 2);
  updateViewportBox();
}

function onMinimapPointerMove(event: PointerEvent): void {
  if (!isMinimapDragging.value) return;
  panFromMinimapEvent(event);
}

function detachMinimapListeners(): void {
  window.removeEventListener("pointermove", onMinimapPointerMove);
  window.removeEventListener("pointerup", onMinimapPointerEnd);
  window.removeEventListener("pointercancel", onMinimapPointerEnd);
}

function onMinimapPointerEnd(): void {
  isMinimapDragging.value = false;
  detachMinimapListeners();
}

function onMinimapPointerDown(event: PointerEvent): void {
  if (event.button !== 0) return;
  isMinimapDragging.value = true;
  panFromMinimapEvent(event);
  window.addEventListener("pointermove", onMinimapPointerMove);
  window.addEventListener("pointerup", onMinimapPointerEnd);
  window.addEventListener("pointercancel", onMinimapPointerEnd);
}

function minimapNodeClass(node: { id: string; hasPii: boolean }): string {
  if (node.id === props.selectedNodeId) return "mm-node-selected";
  if (hasPathHighlight.value && isNodeInPath(node.id)) return "mm-node-path";
  if (node.hasPii) return "mm-node-pii";
  if (isGhostNode(node.id)) return "mm-node-ghost";
  return "mm-node-normal";
}

const nodeNameById = computed(() => {
  const map = new Map<string, string>();
  for (const node of props.swimlane?.nodes ?? []) {
    map.set(node.id, node.name);
  }
  return map;
});

function charDisplayWidth(ch: string): number {
  const cp = ch.codePointAt(0) ?? 0;
  return (cp >= 0x1100 && cp <= 0x115f) ||
    (cp >= 0x2e80 && cp <= 0xa4cf) ||
    (cp >= 0xac00 && cp <= 0xd7a3) ||
    (cp >= 0xf900 && cp <= 0xfaff) ||
    (cp >= 0xfe10 && cp <= 0xfe6f) ||
    (cp >= 0xff00 && cp <= 0xff60) ||
    (cp >= 0xffe0 && cp <= 0xffe6)
    ? 2
    : 1;
}

function formatNodeLabel(name: string): string {
  const chars = Array.from(name);
  let total = 0;
  for (const ch of chars) total += charDisplayWidth(ch);
  if (total <= 24) return name;
  let head = "";
  let headW = 0;
  for (const ch of chars) {
    const w = charDisplayWidth(ch);
    if (headW + w > 14) break;
    head += ch;
    headW += w;
  }
  let tail = "";
  let tailW = 0;
  for (let i = chars.length - 1; i >= 0; i -= 1) {
    const w = charDisplayWidth(chars[i]);
    if (tailW + w > 9) break;
    tail = chars[i] + tail;
    tailW += w;
  }
  return `${head}…${tail}`;
}

function isTypingElement(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el) return false;
  const tag = el.tagName?.toLowerCase() ?? "";
  return (
    tag === "input" ||
    tag === "textarea" ||
    tag === "select" ||
    tag === "button" ||
    tag === "a" ||
    tag === "summary" ||
    el.isContentEditable
  );
}

function onSpaceKeyDown(event: KeyboardEvent): void {
  if (event.code !== "Space" && event.key !== " ") return;
  if (event.repeat) return;
  if (props.canvasMode !== "flow" && props.canvasMode !== "swimlane") return;
  if (!props.swimlane || hasOpenModal() || isTypingElement(event.target)) return;
  event.preventDefault();
  if (!spacePressed.value) {
    spacePressed.value = true;
  }
}

function onSpaceKeyUp(event: KeyboardEvent): void {
  if (event.code !== "Space" && event.key !== " ") return;
  spacePressed.value = false;
}

function onWindowBlur(): void {
  spacePressed.value = false;
  if (isPanning.value) onPanEnd();
}

function onPanMove(event: PointerEvent) {
  const wrap = swimlaneWrap.value;
  if (!wrap || !isPanning.value) return;
  const dx = event.clientX - panStartX;
  const dy = event.clientY - panStartY;
  if (!panMoved && (spacePressed.value || Math.hypot(dx, dy) > 4)) {
    panMoved = true;
  }
  if (panMoved) {
    wrap.scrollLeft = panScrollLeft - dx;
    wrap.scrollTop = panScrollTop - dy;
    updateViewportBox();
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
  const isMiddle = event.button === 1;
  if ((event.button !== 0 && !isMiddle) || !swimlaneWrap.value) return;
  if (spacePressed.value || isMiddle) {
    event.preventDefault();
  }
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
  if (!isPinchOrCtrl) return;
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
    updateViewportBox();
  });
}

function onCanvasClick() {
  if (spacePressed.value || panMoved) {
    panMoved = false;
    return;
  }
  emit("clearSelection");
}

function onNodeClick(nodeId: string) {
  if (spacePressed.value || panMoved) {
    panMoved = false;
    return;
  }
  emit("selectNode", nodeId);
}

function onNodeDblClick(nodeId: string) {
  if (spacePressed.value || panMoved) {
    panMoved = false;
    return;
  }
  emit("focusNode", nodeId);
}

function onEdgeClick(edgeId: string) {
  if (spacePressed.value || panMoved) {
    panMoved = false;
    return;
  }
  emit("selectEdge", edgeId);
}

onMounted(() => {
  void nextTick(() => updateViewportBox());
  window.addEventListener("resize", updateViewportBox);
  window.addEventListener("keydown", onSpaceKeyDown);
  window.addEventListener("keyup", onSpaceKeyUp);
  window.addEventListener("blur", onWindowBlur);
});

watch(
  [() => props.zoomLevel, () => props.swimlane?.width, () => props.swimlane?.height, () => props.canvasMode],
  () => {
    void nextTick(() => updateViewportBox());
  },
);

onBeforeUnmount(() => {
  detachPanListeners();
  detachMinimapListeners();
  window.removeEventListener("resize", updateViewportBox);
  window.removeEventListener("keydown", onSpaceKeyDown);
  window.removeEventListener("keyup", onSpaceKeyUp);
  window.removeEventListener("blur", onWindowBlur);
});

function matchesRiskFilter(node: { hasPii: boolean; riskTier?: string; isFocus: boolean }): boolean {
  if (props.nodeRiskFilter === "pii") return node.hasPii || node.isFocus;
  if (props.nodeRiskFilter === "risk") return node.hasPii || Boolean(node.riskTier) || node.isFocus;
  return true;
}

const hasPathHighlight = computed(() => Boolean(props.pathNodeIds && props.pathNodeIds.size > 0));

function isNodeInPath(nodeId: string): boolean {
  return Boolean(props.pathNodeIds && props.pathNodeIds.has(nodeId));
}

function isEdgeInPath(edge: SwimlaneEdge): boolean {
  if (!props.pathEdgeKeys || props.pathEdgeKeys.size === 0) return false;
  return props.pathEdgeKeys.has(`${edge.sourceId}->${edge.targetId}`);
}

function isNodeDimmed(node: { id: string; hasPii: boolean; riskTier?: string; isFocus: boolean }): boolean {
  if (hasPathHighlight.value) return !isNodeInPath(node.id);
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
    <button
      v-if="focusBannerLabel"
      type="button"
      class="lineage-canvas-back-pill"
      @click="emit('exitFocus')"
    >
      <Icon name="arrowLeft" :size="12" />
      <span>{{ t("lineageBackToFullGraph") }}</span>
      <span class="lineage-canvas-back-sep">·</span>
      <span class="mono">{{ focusBannerLabel }}</span>
      <kbd>Esc</kbd>
    </button>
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
      :class="{ 'is-panning': isPanning, 'is-space-pan': spacePressed }"
      @pointerdown="onPanStart"
      @wheel="onSwimlaneWheel"
      @scroll="updateViewportBox"
      @click="onCanvasClick"
    >
      <svg
        ref="svgEl"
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
          <marker id="sl-arrow-path" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto" markerUnits="strokeWidth">
            <path d="M 0 1 L 7 4 L 0 7 z" class="sl-arrow-fill-path" />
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
              :marker-end="isEdgeInPath(edge) ? 'url(#sl-arrow-path)' : (edge.isReverse ? 'url(#sl-arrow-reverse)' : (edge.id === selectedEdgeId || (activeChain && activeChain.edges.has(edge.id)) ? 'url(#sl-arrow-hot)' : 'url(#sl-arrow-default)'))"
              :class="{
                'sl-edge-reverse': edge.isReverse,
                'sl-edge-inferred': edge.status === 'inferred',
                'sl-edge-dim': hasPathHighlight ? !isEdgeInPath(edge) : (activeChain && !activeChain.edges.has(edge.id) && edge.id !== selectedEdgeId),
                'sl-edge-hot': !hasPathHighlight && activeChain && activeChain.edges.has(edge.id),
                'sl-edge-path': isEdgeInPath(edge),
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
            'sl-node-hot': !hasPathHighlight && activeChain && activeChain.nodes.has(node.id),
            'sl-node-path': isNodeInPath(node.id),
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
      <template v-if="focusedNodeActive || selectedNodeId">
        <span class="lineage-hud-sep"></span>
        <div class="lineage-hud-seg" role="group" :aria-label="lang === 'zh' ? 'N 跳局部聚焦' : 'N-hop focus'">
          <button
            v-for="opt in HOP_OPTIONS"
            :key="opt === null ? 'all' : `h${opt}`"
            type="button"
            class="lineage-hud-btn tabular"
            :class="{ active: (hopLimit ?? null) === opt && focusedNodeActive }"
            :title="lang === 'zh' ? (opt === null ? '显示全部跳数' : `聚焦上下游 ${opt} 跳`) : (opt === null ? 'Show all hops' : `Focus ${opt}-hop neighborhood`)"
            @click="emit('setHopLimit', opt)"
          >
            {{ hopOptionLabel(opt) }}
          </button>
        </div>
      </template>
      <span class="lineage-hud-sep"></span>
      <button type="button" class="lineage-hud-btn" @click="emit('zoomOut')">−</button>
      <button type="button" class="lineage-hud-btn tabular" :title="t('lineageZoomReset')" @click="emit('update:zoomLevel', 1)">{{ Math.round(zoomLevel * 100) }}%</button>
      <button type="button" class="lineage-hud-btn" @click="emit('zoomIn')">+</button>
      <button type="button" class="lineage-hud-btn" @click="emit('zoomFit')">{{ t("lineageZoomFit") }}</button>
    </div>

    <div
      v-if="showMinimap && minimapMetrics"
      class="lineage-minimap"
      :class="{ 'is-collapsed': !minimapOpen }"
      @click.stop
      @pointerdown.stop
    >
      <button
        v-if="!minimapOpen"
        type="button"
        class="lineage-minimap-toggle"
        :title="t('lineageMinimapToggle')"
        :aria-label="t('lineageMinimapToggle')"
        aria-expanded="false"
        @click="minimapOpen = true"
      >
        <Icon name="grid" :size="11" />
        <span>{{ t("lineageMinimapTitle") }}</span>
      </button>
      <template v-else>
        <div class="lineage-minimap-head">
          <span class="lineage-minimap-label">{{ t("lineageMinimapTitle") }}</span>
          <button
            type="button"
            class="lineage-minimap-close"
            :title="t('lineageMinimapClose')"
            :aria-label="t('lineageMinimapClose')"
            aria-expanded="true"
            @click="minimapOpen = false"
          >
            <Icon name="close" :size="10" />
          </button>
        </div>
        <svg
          ref="minimapSvgEl"
          class="lineage-minimap-svg"
          :width="minimapMetrics.w"
          :height="minimapMetrics.h"
          :viewBox="`0 0 ${minimapMetrics.worldW} ${minimapMetrics.worldH}`"
          @pointerdown="onMinimapPointerDown"
        >
          <rect
            v-for="node in swimlane.nodes"
            :key="`mm-${node.id}`"
            :x="node.x"
            :y="node.y"
            :width="Math.max(node.w, 30)"
            :height="Math.max(node.h, 18)"
            rx="4"
            class="mm-node"
            :class="minimapNodeClass(node)"
          />
          <rect
            v-if="viewportBox.w > 0 && viewportBox.h > 0"
            :x="viewportBox.x"
            :y="viewportBox.y"
            :width="viewportBox.w"
            :height="viewportBox.h"
            rx="4"
            class="mm-viewport"
          />
        </svg>
      </template>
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
