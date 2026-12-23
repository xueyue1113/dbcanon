<script setup lang="ts">
import { ref } from "vue";
import Icon from "../Icon.vue";
import type { LineageEdge, LineageVerificationStatus } from "../api";
import type { SwimlaneLayout } from "../lineageViewer";
import { t } from "../state";
import type { CatalogMatchStatus } from "./useLineageGraph";

const props = defineProps<{
  canvasMode: "table" | "viewer" | "flow" | "swimlane";
  swimlane: SwimlaneLayout | null;
  zoomLevel: number;
  legendOpen: boolean;
  nodeRiskFilter: "all" | "pii" | "risk";
  riskFilterMatchedCount: number;
  hoveredNodeId: string | null;
  hoverChain: { nodes: Set<string>; edges: Set<string> } | null;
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
  "update:nodeRiskFilter": [value: "all" | "pii" | "risk"];
  "update:legendOpen": [value: boolean];
  "update:zoomLevel": [value: number];
  "update:hoveredNodeId": [value: string | null];
  zoomOut: [];
  zoomIn: [];
  zoomFit: [];
  focusNode: [nodeId: string];
  selectEdge: [edgeId: string];
}>();

const swimlaneWrap = ref<HTMLElement | null>(null);
const viewerHost = ref<HTMLElement | null>(null);

defineExpose({ swimlaneWrap, viewerHost });

function matchesRiskFilter(node: { hasPii: boolean; riskTier?: string; isFocus: boolean }): boolean {
  if (props.nodeRiskFilter === "pii") return node.hasPii || node.isFocus;
  if (props.nodeRiskFilter === "risk") return node.hasPii || Boolean(node.riskTier) || node.isFocus;
  return true;
}

function isNodeDimmed(node: { id: string; hasPii: boolean; riskTier?: string; isFocus: boolean }): boolean {
  if (props.hoverChain && !props.hoverChain.nodes.has(node.id)) return true;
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

function nodeTitle(node: { id: string; name: string; layer: string; fieldCount: number }): string {
  const st = matchOf(node.id);
  const base = `${node.name} (${node.layer} · ${node.fieldCount} cols)`;
  if (!st) return base;
  return `${base} · ${st.matched ? t("lineageCatalogMatched") : t("lineageCatalogGhost")}`;
}
</script>

<template>
  <div v-if="(canvasMode === 'flow' || canvasMode === 'swimlane') && swimlane" class="lineage-risk-filter-bar lineage-toolbar-row">
    <div class="lineage-filter-group">
      <button
        type="button"
        class="lineage-history-chip"
        :class="{ active: nodeRiskFilter === 'all' }"
        @click="emit('update:nodeRiskFilter', 'all')"
      >
        {{ t("lineageFilterAll") }}
      </button>
      <button
        type="button"
        class="lineage-history-chip"
        :class="{ active: nodeRiskFilter === 'pii' }"
        @click="emit('update:nodeRiskFilter', 'pii')"
      >
        {{ t("lineageFilterMasking") }}
      </button>
      <button
        type="button"
        class="lineage-history-chip"
        :class="{ active: nodeRiskFilter === 'risk' }"
        @click="emit('update:nodeRiskFilter', 'risk')"
      >
        {{ t("lineageFilterRisk") }}
      </button>
      <span v-if="nodeRiskFilter !== 'all'" class="section-note tabular">
        {{ t("lineageFilterMatchCount", riskFilterMatchedCount, swimlane.nodes.length) }}
      </span>
    </div>
    <div class="lineage-zoom-group">
      <button type="button" class="lineage-history-chip" :class="{ active: legendOpen }" @click="emit('update:legendOpen', !legendOpen)">
        {{ t("lineageLegendToggle") }}
      </button>
      <button type="button" class="lineage-history-chip" @click="emit('zoomOut')">−</button>
      <button type="button" class="lineage-history-chip lineage-zoom-val tabular" title="Reset 100%" @click="emit('update:zoomLevel', 1)">{{ Math.round(zoomLevel * 100) }}%</button>
      <button type="button" class="lineage-history-chip" @click="emit('zoomIn')">+</button>
      <button type="button" class="lineage-history-chip" @click="emit('zoomFit')">{{ t("lineageZoomFit") }}</button>
    </div>
  </div>
  <div v-if="legendOpen && (canvasMode === 'flow' || canvasMode === 'swimlane')" class="lineage-legend-bar">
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
  <div v-if="(canvasMode === 'flow' || canvasMode === 'swimlane') && swimlane" ref="swimlaneWrap" class="lineage-swimlane-wrap">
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
        <path
          v-for="edge in swimlane.edges"
          :key="edge.id"
          :d="edge.path"
          class="sl-edge"
          :marker-end="edge.isReverse ? 'url(#sl-arrow-reverse)' : (hoverChain && hoverChain.edges.has(edge.id) ? 'url(#sl-arrow-hot)' : 'url(#sl-arrow-default)')"
          :class="{
            'sl-edge-reverse': edge.isReverse,
            'sl-edge-inferred': edge.status === 'inferred',
            'sl-edge-dim': hoverChain && !hoverChain.edges.has(edge.id),
            'sl-edge-hot': hoverChain && hoverChain.edges.has(edge.id),
          }"
        />
      </g>

      <g
        v-for="node in swimlane.nodes"
        :key="node.id"
        class="sl-node"
        :class="{
          'sl-node-focus': node.isFocus,
          'sl-node-pii': node.hasPii,
          'sl-node-ghost': isGhostNode(node.id),
          'sl-node-dim': isNodeDimmed(node),
          'sl-node-hot': hoverChain && hoverChain.nodes.has(node.id),
        }"
        @mouseenter="emit('update:hoveredNodeId', node.id)"
        @click="emit('focusNode', node.id)"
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
          {{ node.name.length > 23 ? node.name.slice(0, 22) + "…" : node.name }}
        </text>
        <text :x="node.x + 14" :y="node.y + 46" class="sl-node-meta tabular">
          {{ node.layer }} · {{ node.fieldCount }} cols · ↑{{ node.upstreamCount }} ↓{{ node.downstreamCount }}{{ node.hasPii ? " · " + t("lineageLegendMasking") : "" }}
        </text>
      </g>
    </svg>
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
