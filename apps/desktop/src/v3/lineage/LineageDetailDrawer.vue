<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "../Icon.vue";
import {
  lineageColumnImpact,
  type ColumnImpactNode,
  type ColumnImpactReport,
  type EvidenceRef,
  type LineageAiRepairCandidate,
  type LineageEdge,
  type LineageField,
  type LineageNode,
  type LineageReviewAction,
  type LineageVerificationStatus,
} from "../api";
import { annotationSave, tableDetail } from "../api/catalog";
import { tryCopyText } from "../clipboard";
import type { Lang } from "../i18n";
import { t, toast, showToast } from "../state";
import { formatStamp } from "../time";
import type { CatalogMatchStatus, ColumnFormulaStep } from "./useLineageGraph";

const MAX_IMPACT_ROWS = 12;

const REVIEWABLE: LineageVerificationStatus[] = ["inferred", "review_required", "accepted"];

const props = defineProps<{
  selectedEdge: LineageEdge | null;
  selectedNode: LineageNode | null;
  selectedField: LineageField | null;
  selectedFieldId: string;
  canReview: boolean;
  reviewBusy: boolean;
  actor: string;
  root: string;
  busy: boolean;
  lang: Lang;
  fieldFlows: { upstream: number; downstream: number };
  hasCatalog: boolean;
  selectedNodeMatch: CatalogMatchStatus | null;
  upstreamFormula: ColumnFormulaStep[];
  downstreamFormula: ColumnFormulaStep[];
  edgeEndLabel: (edge: LineageEdge, side: "source" | "target") => string;
  evidenceRefLabel: (ref: EvidenceRef) => string;
  relationLabel: (value: string) => string;
  transformLabel: (value: string | null) => string;
  evidenceLabel: (value: string) => string;
  confidenceLabel: (value: string) => string;
  statusLabel: (value: LineageVerificationStatus) => string;
  statusIcon: (value: LineageVerificationStatus) => string;
  kindLabel: (value: string) => string;
  originLabel: (value: string) => string;
  repairBusy?: boolean;
  repairError?: string;
  repairNeedSql?: boolean;
  repairDirty?: boolean;
  repairCandidates?: LineageAiRepairCandidate[];
  repairQuarantined?: number;
  repairCompleted?: boolean;
  pathSourceId?: string;
  nodeImpact?: {
    directUp: number;
    transitiveUp: number;
    directDown: number;
    transitiveDown: number;
    maxUpDepth: number;
    maxDownDepth: number;
  } | null;
  nodeImpactDetails?: {
    directUpNames: string[];
    directDownNames: string[];
    downstreamByHop: Array<{ depth: number; tables: Array<{ name: string; layer: string }> }>;
    adsDwsAffected: Array<{ name: string; layer: string; depth: number }>;
  } | null;
}>();

const emit = defineEmits<{
  "update:actor": [value: string];
  "update:selectedFieldId": [value: string];
  requestReview: [edge: LineageEdge, action: LineageReviewAction];
  openEgo: [tableName: string];
  openTable: [tableName: string];
  verifyInQuery: [tableName: string];
  copyNodeContext: [];
  askAiWithNode: [];
  requestRepair: [edge: LineageEdge, overrideSql?: string];
  acceptRepair: [candidate: LineageAiRepairCandidate];
  rejectRepair: [candidate: LineageAiRepairCandidate];
  requestSave: [];
  saveRepaired: [];
  setPathEndpoint: [nodeId: string];
}>();

function isRepairCandidateEdge(edge: LineageEdge): boolean {
  if (edge.verification_status === "review_required" || edge.verification_status === "rejected") {
    return true;
  }
  const expr = `${edge.expression ?? ""} ${edge.source_expression ?? ""} ${edge.inference_reason ?? ""}`;
  if (/select\s+\*/i.test(expr)) return true;
  return edge.evidence_refs.some((item) => /select\s+\*/i.test(item.quote));
}

function isReviewable(edge: LineageEdge): boolean {
  return REVIEWABLE.includes(edge.verification_status);
}

function stepLocation(step: ColumnFormulaStep): string {
  if (!step.fileName) return "";
  return step.line ? `${step.fileName}:${step.line}` : step.fileName;
}

const impactReport = ref<ColumnImpactReport | null>(null);
const impactLoading = ref(false);
const repairSqlDraft = ref("");
const catalogColMeanings = ref<Map<string, Map<string, string>>>(new Map());
const inheritBusy = ref(false);
const inheritDoneKey = ref("");
let impactRequestSeq = 0;
let meaningRequestSeq = 0;

function pickColumnMeaning(col: { confirmed_note: string | null; meaning: string; source_comment: string | null }): string {
  return (col.confirmed_note || col.meaning || col.source_comment || "").trim();
}

async function ensureTableMeanings(root: string, tableName: string): Promise<Map<string, string>> {
  const key = tableName.toLowerCase();
  const cached = catalogColMeanings.value.get(key);
  if (cached) return cached;
  try {
    const detail = await tableDetail(root, tableName);
    const map = new Map<string, string>();
    for (const col of detail.columns ?? []) {
      const m = pickColumnMeaning(col);
      if (m) map.set(col.name.toLowerCase(), m);
    }
    const next = new Map(catalogColMeanings.value);
    next.set(key, map);
    catalogColMeanings.value = next;
    return map;
  } catch {
    return new Map<string, string>();
  }
}

watch(
  () => props.root,
  () => {
    catalogColMeanings.value = new Map();
    inheritDoneKey.value = "";
  },
);

watch(
  () => [props.root, props.selectedNode?.name ?? "", props.selectedField?.name ?? "", props.upstreamFormula.length] as const,
  async ([root, targetTable, targetColumn]) => {
    const reqId = ++meaningRequestSeq;
    inheritDoneKey.value = "";
    if (!root || !targetTable || !targetColumn || !props.upstreamFormula.length) return;
    const canonicalTarget = props.selectedNodeMatch?.canonicalTable || targetTable;
    const upTables = Array.from(new Set(props.upstreamFormula.slice(0, 8).map((s) => s.sourceTable).filter(Boolean)));
    const targets = [canonicalTarget, ...upTables];
    for (const tbl of targets) {
      if (reqId !== meaningRequestSeq) return;
      await ensureTableMeanings(root, tbl);
    }
  },
  { immediate: true },
);

const downstreamCurrentMeaning = computed(() => {
  const node = props.selectedNode;
  const field = props.selectedField;
  if (!node || !field) return "";
  const canonicalTarget = (props.selectedNodeMatch?.canonicalTable || node.name).toLowerCase();
  const fromCatalog = catalogColMeanings.value.get(canonicalTarget)?.get(field.name.toLowerCase()) ?? "";
  return (fromCatalog || field.description || "").trim();
});

const upstreamMeaningCandidate = computed(() => {
  const field = props.selectedField;
  if (!field || !props.upstreamFormula.length) return null;
  const sorted = [...props.upstreamFormula].sort((a, b) => a.depth - b.depth);
  for (const step of sorted) {
    const srcMap = catalogColMeanings.value.get(step.sourceTable.toLowerCase());
    const comment = srcMap?.get(step.sourceColumn.toLowerCase()) ?? "";
    if (!comment) continue;
    const sameAsCurrent = downstreamCurrentMeaning.value === comment;
    return {
      sourceTable: step.sourceTable,
      sourceColumn: step.sourceColumn,
      depth: step.depth,
      comment,
      sameAsCurrent,
    };
  }
  return null;
});

async function inheritUpstreamMeaning(): Promise<void> {
  const candidate = upstreamMeaningCandidate.value;
  const node = props.selectedNode;
  const field = props.selectedField;
  if (!candidate || !node || !field || !props.root || inheritBusy.value) return;
  const canonicalTarget = props.selectedNodeMatch?.canonicalTable || node.name;
  inheritBusy.value = true;
  try {
    await annotationSave({
      project_root: props.root,
      table: canonicalTarget,
      column: field.name,
      note: candidate.comment,
      actor: props.actor.trim() || null,
    });
    const key = canonicalTarget.toLowerCase();
    const next = new Map(catalogColMeanings.value);
    const colMap = new Map(next.get(key) ?? []);
    colMap.set(field.name.toLowerCase(), candidate.comment);
    next.set(key, colMap);
    catalogColMeanings.value = next;
    inheritDoneKey.value = `${key}.${field.name.toLowerCase()}`;
    showToast(
      props.lang === "zh"
        ? `已将 ${candidate.sourceTable}.${candidate.sourceColumn} 口径继承到 ${canonicalTarget}.${field.name}`
        : `Inherited meaning from ${candidate.sourceTable}.${candidate.sourceColumn}`,
      { tone: "success" },
    );
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    showToast(
      props.lang === "zh" ? `继承上游口径失败：${msg}` : `Failed to inherit meaning: ${msg}`,
      { tone: "error" },
    );
  } finally {
    inheritBusy.value = false;
  }
}

const isPathTargetMode = computed(() =>
  Boolean(props.pathSourceId && props.selectedNode && props.pathSourceId !== props.selectedNode.id),
);

watch(
  () => props.selectedEdge?.id ?? "",
  () => {
    repairSqlDraft.value = "";
  },
);

watch(
  () => [props.root, props.selectedNode?.name ?? "", props.selectedField?.name ?? ""] as const,
  async ([root, table, column]) => {
    const reqId = ++impactRequestSeq;
    impactReport.value = null;
    if (!root || !table || !column) {
      impactLoading.value = false;
      return;
    }
    impactLoading.value = true;
    try {
      const result = await lineageColumnImpact({ project_root: root, table, column });
      if (reqId !== impactRequestSeq) return;
      if (result && typeof result === "object" && Array.isArray(result.impacted)) {
        impactReport.value = result;
      }
    } catch {
      if (reqId === impactRequestSeq) impactReport.value = null;
    } finally {
      if (reqId === impactRequestSeq) impactLoading.value = false;
    }
  },
  { immediate: true },
);

const impactTableCount = computed(() => {
  const tables = new Set<string>();
  for (const node of impactReport.value?.impacted ?? []) {
    tables.add(node.table.toLowerCase());
  }
  return tables.size;
});

const impactMaxHop = computed(() => {
  let max = 0;
  for (const node of impactReport.value?.impacted ?? []) {
    if (node.hops > max) max = node.hops;
  }
  return max;
});

const visibleImpactNodes = computed<ColumnImpactNode[]>(() =>
  (impactReport.value?.impacted ?? []).slice(0, MAX_IMPACT_ROWS),
);

const hiddenImpactCount = computed(() =>
  Math.max(0, (impactReport.value?.impacted.length ?? 0) - visibleImpactNodes.value.length),
);

function impactNodeLocation(node: ColumnImpactNode): string {
  if (!node.file_name) return "";
  return node.line ? `${node.file_name}:${node.line}` : node.file_name;
}

function impactLayerLabel(layer: string): string {
  return layer ? layer.toUpperCase() : "";
}

const blastBriefCopied = ref(false);
let blastBriefTimer: number | null = null;

async function copyBlastBrief(): Promise<void> {
  const node = props.selectedNode;
  const imp = props.nodeImpact;
  if (!node || !imp) return;
  const details = props.nodeImpactDetails;
  const targetName = node.schema ? `${node.schema}.${node.name}` : node.name;
  const lines: string[] = [
    `# Change Impact Brief: \`${targetName}\``,
    "",
    `- **Object kind**: ${props.kindLabel(node.kind)}`,
    `- **Direct upstream**: ${imp.directUp}${details?.directUpNames.length ? ` (${details.directUpNames.slice(0, 10).map((n) => `\`${n}\``).join(", ")}${details.directUpNames.length > 10 ? `, +${details.directUpNames.length - 10} more` : ""})` : ""}`,
    `- **Direct downstream**: ${imp.directDown}${details?.directDownNames.length ? ` (${details.directDownNames.slice(0, 10).map((n) => `\`${n}\``).join(", ")}${details.directDownNames.length > 10 ? `, +${details.directDownNames.length - 10} more` : ""})` : ""}`,
    `- **Total upstream blast radius**: ${imp.transitiveUp} tables (max ${imp.maxUpDepth} hops)`,
    `- **Total downstream blast radius**: ${imp.transitiveDown} tables (max ${imp.maxDownDepth} hops)`,
    "",
    "## Affected ADS / DWS Tables (by hop depth)",
  ];
  const adsDws = details?.adsDwsAffected ?? [];
  if (!adsDws.length) {
    lines.push("- None detected in the loaded lineage graph.");
  } else {
    const byHop = new Map<number, Array<{ name: string; layer: string }>>();
    for (const item of adsDws) {
      let arr = byHop.get(item.depth);
      if (!arr) { arr = []; byHop.set(item.depth, arr); }
      arr.push({ name: item.name, layer: item.layer });
    }
    for (const depth of Array.from(byHop.keys()).sort((a, b) => a - b)) {
      const list = byHop.get(depth)!;
      lines.push(`- **Hop ${depth}**: ${list.map((x) => `\`${x.name}\` (${x.layer})`).join(", ")}`);
    }
  }
  const hopGroups = details?.downstreamByHop ?? [];
  if (hopGroups.length) {
    lines.push("", "## Full Downstream Breakdown by Hop");
    for (const group of hopGroups.slice(0, 6)) {
      const sample = group.tables.slice(0, 15).map((x) => `\`${x.name}\``).join(", ");
      const extra = group.tables.length > 15 ? ` (+${group.tables.length - 15} more)` : "";
      lines.push(`- **Hop ${group.depth}** (${group.tables.length}): ${sample}${extra}`);
    }
  }
  lines.push(
    "",
    "## PR / Feishu Review Checklist",
    "- [ ] Verify backward compatibility for changed columns, types, and nullability",
    "- [ ] Confirm downstream ETL/BI jobs handle the schema/logic change cleanly",
    "- [ ] Re-verify sensitive field classification and masking policies on downstream tables",
    "- [ ] Notify owners of affected `DWS` / `ADS` tables before production rollout",
    "- [ ] Confirm backfill scope and rollback plan",
  );
  try {
    if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    blastBriefCopied.value = true;
    if (blastBriefTimer !== null) window.clearTimeout(blastBriefTimer);
    blastBriefTimer = window.setTimeout(() => { blastBriefCopied.value = false; }, 1800);
    toast(t("lineageBlastBriefCopied"));
  } catch {
    toast(t("lineageBlastBriefFailed"));
  }
}
</script>

<template>
  <aside class="lineage-detail">
    <h2 class="section-title lineage-detail-title">{{ t("lineageDetailTitle") }}</h2>

    <template v-if="selectedEdge">
      <div class="lineage-detail-block">
        <div class="lineage-detail-pair">
          <span class="mono">{{ edgeEndLabel(selectedEdge, "source") }}</span>
          <Icon name="arrowRight" :size="13" />
          <span class="mono">{{ edgeEndLabel(selectedEdge, "target") }}</span>
        </div>
        <span class="badge lineage-chip" :class="`lineage-chip-${selectedEdge.verification_status}`">
          <Icon :name="statusIcon(selectedEdge.verification_status)" :size="12" />
          <span>{{ statusLabel(selectedEdge.verification_status) }}</span>
        </span>
      </div>

      <dl class="lineage-facts">
        <div class="lineage-fact">
          <dt>{{ t("lineageDetailRelation") }}</dt>
          <dd>{{ relationLabel(selectedEdge.relation_type) }}</dd>
        </div>
        <div class="lineage-fact">
          <dt>{{ t("lineageDetailTransform") }}</dt>
          <dd>{{ transformLabel(selectedEdge.transform_type) }}</dd>
        </div>
        <div v-if="selectedEdge.expression" class="lineage-fact">
          <dt>{{ t("lineageDetailExpression") }}</dt>
          <dd class="mono">{{ selectedEdge.expression }}</dd>
        </div>
        <div class="lineage-fact">
          <dt>{{ t("lineageDetailEvidenceType") }}</dt>
          <dd>{{ evidenceLabel(selectedEdge.evidence_type) }}</dd>
        </div>
        <div class="lineage-fact">
          <dt>{{ t("lineageDetailConfidence") }}</dt>
          <dd>{{ confidenceLabel(selectedEdge.confidence_level) }}</dd>
        </div>
        <div v-if="selectedEdge.inference_reason" class="lineage-fact">
          <dt>{{ t("lineageDetailReason") }}</dt>
          <dd>{{ selectedEdge.inference_reason }}</dd>
        </div>
        <div v-if="selectedEdge.ai_model" class="lineage-fact">
          <dt>{{ t("lineageDetailModel") }}</dt>
          <dd class="mono">{{ selectedEdge.ai_model }}</dd>
        </div>
        <div v-if="selectedEdge.parser_name" class="lineage-fact">
          <dt>{{ t("lineageDetailParser") }}</dt>
          <dd class="mono">{{ selectedEdge.parser_name }} {{ selectedEdge.parser_version }}</dd>
        </div>
        <div v-if="selectedEdge.source_expression" class="lineage-fact">
          <dt>{{ t("lineageDetailSourceExpression") }}</dt>
          <dd class="mono">{{ selectedEdge.source_expression }}</dd>
        </div>
        <div v-if="selectedEdge.reviewed_by" class="lineage-fact">
          <dt>{{ t("lineageDetailReview") }}</dt>
          <dd>
            {{ t("lineageDetailReviewedBy", selectedEdge.reviewed_by, formatStamp(selectedEdge.reviewed_at, lang)) }}
          </dd>
        </div>
        <div v-if="selectedEdge.review_note" class="lineage-fact">
          <dt>{{ t("lineageDetailNote") }}</dt>
          <dd>{{ selectedEdge.review_note }}</dd>
        </div>
      </dl>

      <section class="lineage-detail-block">
        <h3 class="lineage-block-title">{{ t("lineageDetailEvidenceRefs") }}</h3>
        <p v-if="!selectedEdge.evidence_refs.length" class="section-note">
          {{ t("lineageDetailNoEvidence") }}
        </p>
        <div v-for="(item, index) in selectedEdge.evidence_refs" :key="index" class="lineage-evidence-item">
          <p class="section-note lineage-evidence-where">{{ evidenceRefLabel(item) }}</p>
          <pre class="lineage-quote">{{ item.quote }}</pre>
        </div>
      </section>

      <section v-if="isRepairCandidateEdge(selectedEdge) || (repairCandidates && repairCandidates.length) || repairCompleted" class="lineage-detail-block lineage-repair-block">
        <div class="lineage-repair-head">
          <h3 class="lineage-block-title">{{ t("lineageRepairTitle") }}</h3>
          <button
            class="btn btn-sm"
            type="button"
            :disabled="repairBusy"
            @click="emit('requestRepair', selectedEdge)"
          >
            <Icon name="sparkle" :size="12" />
            <span>{{ repairBusy ? t("lineageRepairBusy") : t("lineageRepairAction") }}</span>
          </button>
        </div>
        <p v-if="repairError" class="section-note setting-inline-error" role="alert">{{ repairError }}</p>
        <div v-if="repairNeedSql" class="lineage-paste" style="margin-top:6px;">
          <textarea
            v-model="repairSqlDraft"
            class="input lineage-paste-area"
            rows="4"
            :placeholder="t('lineageRepairSqlPlaceholder')"
            :aria-label="t('lineageRepairSqlPlaceholder')"
            :disabled="repairBusy"
          ></textarea>
          <div class="lineage-detail-actions">
            <button
              class="btn btn-sm btn-primary"
              type="button"
              :disabled="repairBusy || !repairSqlDraft.trim()"
              @click="emit('requestRepair', selectedEdge, repairSqlDraft)"
            >
              <Icon name="sparkle" :size="12" />
              <span>{{ repairBusy ? t("lineageRepairBusy") : t("lineageRepairRetryWithSql") }}</span>
            </button>
          </div>
        </div>
        <div v-if="repairDirty" class="lineage-detail-actions" style="margin-top:6px;">
          <button
            class="btn btn-sm btn-primary"
            type="button"
            :disabled="busy"
            @click="emit('saveRepaired')"
          >
            <Icon name="archive" :size="12" />
            <span>{{ t("lineageSaveRepaired") }}</span>
          </button>
        </div>
        <p v-if="repairQuarantined && repairQuarantined > 0" class="section-note">
          {{ t("lineageRepairQuarantined", repairQuarantined) }}
        </p>
        <p v-if="repairCompleted && !(repairCandidates && repairCandidates.length)" class="section-note">
          {{ t("lineageRepairEmpty") }}
        </p>
        <div v-if="repairCandidates && repairCandidates.length" class="lineage-repair-list">
          <div
            v-for="candidate in repairCandidates"
            :key="candidate.edge.id"
            class="lineage-repair-item"
            :class="`lineage-repair-${candidate.change_kind}`"
          >
            <div class="lineage-repair-meta">
              <span class="badge mono" :class="`lineage-repair-badge-${candidate.change_kind}`">
                {{ candidate.change_kind === "added" ? t("lineageRepairAdded") : t("lineageRepairModified") }}
              </span>
              <span class="mono">{{ candidate.diff_summary }}</span>
            </div>
            <p v-if="candidate.edge.inference_reason" class="section-note">{{ candidate.edge.inference_reason }}</p>
            <pre v-if="candidate.edge.evidence_refs.length" class="lineage-quote">{{ candidate.edge.evidence_refs[0].quote }}</pre>
            <div class="lineage-detail-actions">
              <button class="btn btn-sm" type="button" @click="emit('acceptRepair', candidate)">
                <Icon name="check" :size="12" />
                <span>{{ t("lineageRepairAccept") }}</span>
              </button>
              <button class="btn btn-sm btn-quiet" type="button" @click="emit('rejectRepair', candidate)">
                <Icon name="close" :size="12" />
                <span>{{ t("lineageRepairReject") }}</span>
              </button>
            </div>
          </div>
        </div>
      </section>

      <section v-if="isReviewable(selectedEdge)" class="lineage-detail-block">
        <label class="section-note lineage-actor-label" for="lineage-actor">{{ t("actorLabel") }}</label>
        <input
          id="lineage-actor"
          class="input"
          type="text"
          :value="actor"
          :placeholder="t('lineageReviewActorDefault')"
          :disabled="reviewBusy"
          @input="emit('update:actor', ($event.target as HTMLInputElement).value)"
        />
        <div v-if="!canReview" class="lineage-detail-actions">
          <p class="section-note lineage-hint">{{ t("lineageReviewNeedSave") }}</p>
          <button class="btn btn-sm btn-primary" type="button" :disabled="busy" @click="emit('requestSave')">
            <Icon name="archive" :size="12" />
            <span>{{ t("lineageSaveResultNow") }}</span>
          </button>
        </div>
        <div class="lineage-detail-actions">
          <button
            v-if="selectedEdge.verification_status !== 'accepted'"
            class="btn btn-sm"
            type="button"
            :disabled="!canReview || reviewBusy"
            @click="emit('requestReview', selectedEdge, 'accept')"
          >
            <Icon name="check" :size="12" />
            <span>{{ t("lineageReviewAccept") }}</span>
          </button>
          <button
            v-if="selectedEdge.verification_status !== 'rejected'"
            class="btn btn-sm btn-quiet"
            type="button"
            :disabled="!canReview || reviewBusy"
            @click="emit('requestReview', selectedEdge, 'reject')"
          >
            <Icon name="close" :size="12" />
            <span>{{ t("lineageReviewReject") }}</span>
          </button>
          <button
            v-if="selectedEdge.verification_status === 'accepted'"
            class="btn btn-sm btn-quiet"
            type="button"
            :disabled="!canReview || reviewBusy"
            @click="emit('requestReview', selectedEdge, 'reopen')"
          >
            <Icon name="arrowLeft" :size="12" />
            <span>{{ t("lineageReviewReopen") }}</span>
          </button>
        </div>
      </section>
    </template>

    <template v-else-if="selectedNode">
      <div class="lineage-detail-block">
        <div class="lineage-detail-pair">
          <strong class="mono">{{ selectedNode.name }}</strong>
          <span class="badge lineage-chip">
            <Icon name="table" :size="12" />
            <span>{{ kindLabel(selectedNode.kind) }}</span>
          </span>
        </div>
        <div v-if="hasCatalog && selectedNodeMatch" class="lineage-node-match-row">
          <span
            v-if="selectedNodeMatch.matched"
            class="lineage-match-badge lineage-match-ok"
          >
            <i class="sl-dot sl-dot-matched"></i>
            <span>{{ t("lineageCatalogMatched") }}</span>
          </span>
          <span v-else class="lineage-match-badge lineage-match-ghost">
            <i class="sl-dot sl-dot-ghost"></i>
            <span>{{ t("lineageCatalogGhost") }}</span>
          </span>
          <button
            v-if="selectedNodeMatch.matched && selectedNodeMatch.canonicalTable"
            type="button"
            class="btn btn-sm"
            @click="emit('openTable', selectedNodeMatch.canonicalTable)"
          >
            <Icon name="arrowRight" :size="12" />
            <span>{{ t("lineageJumpToTable") }}</span>
          </button>
        </div>
        <p v-if="selectedNode.schema" class="section-note">{{ t("lineageNodeSchema", selectedNode.schema) }}</p>
        <p v-if="selectedNode.description" class="section-note">{{ selectedNode.description }}</p>
        <div class="lineage-node-actions">
          <button
            v-if="root"
            type="button"
            class="btn btn-sm"
            :disabled="busy"
            @click="emit('openEgo', selectedNode.name)"
          >
            <Icon name="search" :size="12" />
            <span>{{ t("lineageEgoRecenter") }}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm"
            @click="emit('verifyInQuery', selectedNodeMatch?.canonicalTable || selectedNode.name)"
          >
            <Icon name="query" :size="12" />
            <span>{{ t("lineageVerifyInQuery") }}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm"
            @click="emit('setPathEndpoint', selectedNode.id)"
          >
            <Icon name="link" :size="12" />
            <span>{{ isPathTargetMode ? (lang === "zh" ? "设为终点" : "Path to here") : (lang === "zh" ? "设为起点" : "Path from here") }}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm"
            @click="emit('copyNodeContext')"
          >
            <Icon name="copy" :size="12" />
            <span>{{ t("lineageCopyNodeContext") }}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm btn-primary"
            @click="emit('askAiWithNode')"
          >
            <Icon name="sparkles" :size="12" />
            <span>{{ lang === "zh" ? "在 AI 工作台提问" : "Ask in AI Studio" }}</span>
          </button>
        </div>
      </div>

      <section v-if="selectedNode.fields.length" class="lineage-detail-block">
        <div class="lineage-detail-pair" style="margin-bottom:6px;">
          <h3 class="lineage-block-title">{{ t("lineageFieldTitle") }}</h3>
          <span class="section-note tabular">{{ selectedNode.fields.length }}</span>
        </div>
        <label class="section-note lineage-actor-label" for="lineage-col-select">{{ t("lineageColumnSelectLabel") }}</label>
        <select
          id="lineage-col-select"
          class="input"
          :value="selectedFieldId"
          @change="emit('update:selectedFieldId', ($event.target as HTMLSelectElement).value)"
        >
          <option value="">{{ t("lineageColumnSelectPlaceholder") }}</option>
          <option v-for="field in selectedNode.fields" :key="field.id" :value="field.id">
            {{ field.name }}{{ field.data_type ? ` (${field.data_type})` : "" }}
          </option>
        </select>

        <template v-if="selectedField">
          <div class="lineage-detail-pair" style="margin-top:8px;">
            <strong class="mono">{{ selectedField.name }}</strong>
            <span v-if="selectedField.data_type" class="mono section-note">{{ selectedField.data_type }}</span>
          </div>
          <p v-if="downstreamCurrentMeaning" class="section-note">{{ downstreamCurrentMeaning }}</p>
          <div v-if="root && upstreamMeaningCandidate" class="lineage-inherit-card">
            <div class="lineage-inherit-head">
              <span class="lineage-inherit-src mono">{{ upstreamMeaningCandidate.sourceTable }}.{{ upstreamMeaningCandidate.sourceColumn }}</span>
              <span class="lineage-impact-hop tabular">{{ t("lineageFormulaHop", upstreamMeaningCandidate.depth) }}</span>
            </div>
            <p class="lineage-inherit-text">{{ upstreamMeaningCandidate.comment }}</p>
            <div class="lineage-inherit-actions">
              <span
                v-if="upstreamMeaningCandidate.sameAsCurrent"
                class="badge lineage-chip lineage-chip-parsed"
              >
                <Icon name="check" :size="11" />
                <span>{{ lang === "zh" ? "已与上游口径一致" : "Inherited" }}</span>
              </span>
              <button
                v-else
                type="button"
                class="btn btn-sm btn-primary"
                :disabled="inheritBusy"
                @click="inheritUpstreamMeaning()"
              >
                <Icon name="arrowLeft" :size="12" />
                <span>{{ inheritBusy ? (lang === "zh" ? "保存中…" : "Saving…") : (lang === "zh" ? "继承上游口径" : "Inherit Upstream Meaning") }}</span>
              </button>
            </div>
          </div>
          <div class="lineage-field-flows">
            <span class="badge lineage-chip lineage-chip-parsed">
              <Icon name="arrowLeft" :size="12" />
              <span>{{ t("lineageFieldUpstream", fieldFlows.upstream) }}</span>
            </span>
            <span class="badge lineage-chip lineage-chip-parsed">
              <Icon name="arrowRight" :size="12" />
              <span>{{ t("lineageFieldDownstream", fieldFlows.downstream) }}</span>
            </span>
          </div>

          <div class="lineage-formula-section">
            <h4 class="lineage-block-title">{{ t("lineageFormulaTitle") }}</h4>
            <p v-if="!upstreamFormula.length && !downstreamFormula.length" class="section-note">
              {{ t("lineageFormulaEmpty") }}
            </p>
            <div v-if="upstreamFormula.length" class="lineage-formula-group">
              <div class="lineage-formula-group-title">{{ t("lineageFormulaUpstream") }} ({{ upstreamFormula.length }})</div>
              <ol class="lineage-formula-list">
                <li v-for="(step, idx) in upstreamFormula" :key="`up-${idx}`" class="lineage-formula-step">
                  <span class="lineage-formula-hop tabular">{{ t("lineageFormulaHop", step.depth) }}</span>
                  <span class="lineage-formula-path mono">{{ step.sourceTable }}.{{ step.sourceColumn }} → {{ step.targetTable }}.{{ step.targetColumn }}</span>
                  <code v-if="step.transform" class="lineage-formula-expr mono">{{ step.transform }}</code>
                  <span v-if="stepLocation(step)" class="lineage-formula-meta mono">{{ stepLocation(step) }}</span>
                </li>
              </ol>
            </div>
            <div v-if="downstreamFormula.length" class="lineage-formula-group">
              <div class="lineage-formula-group-title">{{ t("lineageFormulaDownstream") }} ({{ downstreamFormula.length }})</div>
              <ol class="lineage-formula-list">
                <li v-for="(step, idx) in downstreamFormula" :key="`down-${idx}`" class="lineage-formula-step">
                  <span class="lineage-formula-hop tabular">{{ t("lineageFormulaHop", step.depth) }}</span>
                  <span class="lineage-formula-path mono">{{ step.sourceTable }}.{{ step.sourceColumn }} → {{ step.targetTable }}.{{ step.targetColumn }}</span>
                  <code v-if="step.transform" class="lineage-formula-expr mono">{{ step.transform }}</code>
                  <span v-if="stepLocation(step)" class="lineage-formula-meta mono">{{ stepLocation(step) }}</span>
                </li>
              </ol>
            </div>
          </div>

          <div v-if="impactLoading || impactReport" class="lineage-impact-card">
            <div class="lineage-impact-head">
              <h4 class="lineage-block-title">{{ t("lineageImpactTitle") }}</h4>
              <span v-if="impactReport && impactReport.sensitive_count > 0" class="lineage-impact-pii">
                <Icon name="alert" :size="11" />
                <span>{{ t("lineageImpactPiiBadge", impactReport.sensitive_count) }}</span>
              </span>
            </div>
            <p v-if="impactLoading" class="section-note">{{ t("lineageImpactLoading") }}</p>
            <template v-else-if="impactReport">
              <div class="lineage-impact-badges">
                <span class="lineage-impact-stat tabular">
                  {{ t("lineageImpactTables", impactTableCount) }}
                </span>
                <span v-if="impactReport.dws_ads_count > 0" class="lineage-impact-stat lineage-impact-layer tabular">
                  {{ t("lineageImpactDwsAds", impactReport.dws_ads_count) }}
                </span>
                <span v-if="impactMaxHop > 0" class="lineage-impact-stat tabular">
                  {{ t("lineageImpactMaxHop", impactMaxHop) }}
                </span>
              </div>
              <p v-if="!visibleImpactNodes.length" class="section-note">{{ t("lineageImpactEmpty") }}</p>
              <ul v-else class="lineage-impact-list">
                <li
                  v-for="(node, idx) in visibleImpactNodes"
                  :key="`${node.table}-${node.column}-${idx}`"
                  class="lineage-impact-item"
                  :title="node.path.join(' → ')"
                >
                  <div class="lineage-impact-row">
                    <button
                      type="button"
                      class="lineage-impact-target mono"
                      @click="emit('openTable', node.table)"
                    >
                      {{ node.table }}.{{ node.column }}
                    </button>
                    <span v-if="node.layer" class="lineage-impact-tag mono">{{ impactLayerLabel(node.layer) }}</span>
                    <span class="lineage-impact-hop tabular">{{ t("lineageImpactHop", node.hops) }}</span>
                  </div>
                  <div v-if="node.sensitive_propagation || impactNodeLocation(node)" class="lineage-impact-meta">
                    <span v-if="node.sensitive_propagation" class="lineage-impact-node-pii">{{ t("lineageImpactNodePii") }}</span>
                    <span v-if="impactNodeLocation(node)" class="lineage-impact-loc mono">{{ impactNodeLocation(node) }}</span>
                  </div>
                </li>
              </ul>
              <p v-if="hiddenImpactCount > 0" class="section-note">
                {{ t("lineageImpactMore", hiddenImpactCount) }}
              </p>
            </template>
          </div>
        </template>
      </section>

      <section v-if="nodeImpact" class="lineage-detail-block lineage-blast-card">
        <div class="lineage-blast-head">
          <h3 class="lineage-block-title">{{ t("lineageBlastTitle") }}</h3>
          <span v-if="nodeImpact.maxUpDepth > 0 || nodeImpact.maxDownDepth > 0" class="section-note tabular">
            {{ t("lineageBlastMaxHop", Math.max(nodeImpact.maxUpDepth, nodeImpact.maxDownDepth)) }}
          </span>
        </div>
        <div class="lineage-blast-grid">
          <div class="lineage-blast-cell">
            <span class="lineage-blast-label">{{ t("lineageBlastUpDirect") }}</span>
            <strong class="lineage-blast-num tabular">{{ nodeImpact.directUp }}</strong>
          </div>
          <div class="lineage-blast-cell">
            <span class="lineage-blast-label">{{ t("lineageBlastUpTotal") }}</span>
            <strong class="lineage-blast-num tabular">{{ nodeImpact.transitiveUp }}</strong>
          </div>
          <div class="lineage-blast-cell">
            <span class="lineage-blast-label">{{ t("lineageBlastDownDirect") }}</span>
            <strong class="lineage-blast-num is-down tabular">{{ nodeImpact.directDown }}</strong>
          </div>
          <div class="lineage-blast-cell">
            <span class="lineage-blast-label">{{ t("lineageBlastDownTotal") }}</span>
            <strong class="lineage-blast-num is-down tabular">{{ nodeImpact.transitiveDown }}</strong>
          </div>
        </div>
        <button
          type="button"
          class="btn btn-sm lineage-blast-brief-btn"
          @click="copyBlastBrief()"
        >
          <Icon :name="blastBriefCopied ? 'check' : 'copy'" :size="12" />
          <span>{{ blastBriefCopied ? t("lineageBlastBriefCopied") : t("lineageBlastCopyBrief") }}</span>
        </button>
      </section>

      <section class="lineage-detail-block">
        <h3 class="lineage-block-title">{{ t("lineageNodeFields", selectedNode.fields.length) }}</h3>
        <p v-if="!selectedNode.fields.length" class="section-note">{{ t("lineageNodeNoFields") }}</p>
        <div v-else class="lineage-field-table">
          <div class="lineage-field-head">
            <span>{{ t("lineageFieldColName") }}</span>
            <span>{{ t("lineageFieldColType") }}</span>
            <span>{{ t("lineageFieldColOrigin") }}</span>
          </div>
          <button
            v-for="field in selectedNode.fields"
            :key="field.id"
            type="button"
            class="lineage-field-row"
            :class="{ active: field.id === selectedFieldId }"
            @click="emit('update:selectedFieldId', field.id)"
          >
            <span class="mono">{{ field.name }}</span>
            <span class="mono section-note">{{ field.data_type ?? "—" }}</span>
            <span class="section-note">{{ originLabel(field.origin) }}</span>
          </button>
        </div>
      </section>
    </template>

    <p v-else class="section-note lineage-detail-empty">{{ t("lineageDetailEmpty") }}</p>
  </aside>
</template>

<style scoped>
.lineage-impact-card {
  margin-top: var(--dc-s3);
  padding: var(--dc-s3);
  border: 1px solid var(--dc-line-subtle);
  border-radius: var(--dc-r-md);
  background: var(--dc-inset);
  display: flex;
  flex-direction: column;
  gap: var(--dc-s2);
}

.lineage-impact-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--dc-s2);
  flex-wrap: wrap;
}

.lineage-impact-head .lineage-block-title {
  margin: 0;
}

.lineage-impact-pii,
.lineage-impact-node-pii {
  display: inline-flex;
  align-items: center;
  gap: var(--dc-s1);
  padding: 1px var(--dc-s2);
  border-radius: var(--dc-r-pill);
  border: 1px solid var(--dc-warn-line);
  background: var(--dc-warn-soft);
  color: var(--dc-warn-ink);
  font-size: 10px;
  font-weight: var(--dc-fw-medium);
  white-space: nowrap;
}

.lineage-impact-badges {
  display: flex;
  align-items: center;
  gap: var(--dc-s1);
  flex-wrap: wrap;
}

.lineage-impact-stat {
  padding: 1px var(--dc-s2);
  border-radius: var(--dc-r-xs);
  border: 1px solid var(--dc-line);
  background: var(--dc-surface);
  color: var(--dc-text-2);
  font-size: var(--dc-fs-11);
  white-space: nowrap;
}

.lineage-impact-layer {
  border-color: var(--dc-accent-line);
  background: var(--dc-accent-soft);
  color: var(--dc-accent-ink);
  font-weight: var(--dc-fw-medium);
}

.lineage-impact-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: var(--dc-s1);
  max-height: 220px;
  overflow-y: auto;
}

.lineage-impact-item {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: var(--dc-s1) var(--dc-s2);
  border: 1px solid var(--dc-line-subtle);
  border-radius: var(--dc-r-sm);
  background: var(--dc-surface);
}

.lineage-impact-row {
  display: flex;
  align-items: center;
  gap: var(--dc-s1);
  min-width: 0;
}

.lineage-impact-target {
  min-width: 0;
  flex: 1;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--dc-text);
  font-size: var(--dc-fs-11);
  text-align: left;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  cursor: pointer;
}

.lineage-impact-target:hover {
  color: var(--dc-accent-ink);
  text-decoration: underline;
}

.lineage-impact-tag {
  flex-shrink: 0;
  padding: 0 var(--dc-s1);
  border-radius: var(--dc-r-xs);
  border: 1px solid var(--dc-line);
  background: var(--dc-inset);
  color: var(--dc-text-2);
  font-size: 10px;
}

.lineage-impact-hop {
  flex-shrink: 0;
  color: var(--dc-text-3);
  font-size: 10px;
  white-space: nowrap;
}

.lineage-impact-meta {
  display: flex;
  align-items: center;
  gap: var(--dc-s2);
  min-width: 0;
}

.lineage-impact-loc {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--dc-text-3);
  font-size: 10px;
}

.lineage-inherit-card {
  margin-top: var(--dc-s2);
  padding: var(--dc-s2);
  border: 1px solid var(--dc-accent-line);
  border-radius: var(--dc-r-sm);
  background: var(--dc-accent-soft);
  display: flex;
  flex-direction: column;
  gap: var(--dc-s1);
}

.lineage-inherit-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--dc-s2);
  min-width: 0;
}

.lineage-inherit-src {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--dc-fs-11);
  color: var(--dc-accent-ink);
  font-weight: var(--dc-fw-medium);
}

.lineage-inherit-text {
  margin: 0;
  font-size: var(--dc-fs-11);
  color: var(--dc-text);
  line-height: 1.45;
  word-break: break-word;
}

.lineage-inherit-actions {
  display: flex;
  align-items: center;
  gap: var(--dc-s2);
  margin-top: 2px;
}
</style>
