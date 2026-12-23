<script setup lang="ts">
import Icon from "../Icon.vue";
import type {
  EvidenceRef,
  LineageAiRepairCandidate,
  LineageEdge,
  LineageField,
  LineageNode,
  LineageReviewAction,
  LineageVerificationStatus,
} from "../api";
import type { Lang } from "../i18n";
import { t } from "../state";
import { formatStamp } from "../time";
import type { CatalogMatchStatus, ColumnFormulaStep } from "./useLineageGraph";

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
  repairCandidates?: LineageAiRepairCandidate[];
  repairQuarantined?: number;
  repairCompleted?: boolean;
}>();

const emit = defineEmits<{
  "update:actor": [value: string];
  "update:selectedFieldId": [value: string];
  requestReview: [edge: LineageEdge, action: LineageReviewAction];
  openEgo: [tableName: string];
  openTable: [tableName: string];
  requestRepair: [edge: LineageEdge];
  acceptRepair: [candidate: LineageAiRepairCandidate];
  rejectRepair: [candidate: LineageAiRepairCandidate];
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
        <p v-if="!canReview" class="section-note lineage-hint">{{ t("lineageReviewNeedSave") }}</p>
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
      </div>

      <section v-if="selectedField" class="lineage-detail-block">
        <h3 class="lineage-block-title">{{ t("lineageFieldTitle") }}</h3>
        <div class="lineage-detail-pair">
          <strong class="mono">{{ selectedField.name }}</strong>
          <span v-if="selectedField.data_type" class="mono section-note">{{ selectedField.data_type }}</span>
        </div>
        <p v-if="selectedField.description" class="section-note">{{ selectedField.description }}</p>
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
