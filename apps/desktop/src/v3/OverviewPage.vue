<script setup lang="ts">
import { computed, onActivated, onBeforeUnmount, ref, watch } from "vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import VimViewer from "./VimViewer.vue";
import SegmentedTabs, { type SegmentedTabItem } from "./SegmentedTabs.vue";
import { useModal } from "./useModal";
import { downloadBlob, tryCopyText } from "./clipboard";
import {
  activeConnection,
  fieldPage,
  gateReport,
  go,
  ledger,
  loadOverview,
  openTable,
  overview,
  overviewError,
  overviewLoading,
  workload,
  projectRoot,
  runDemo,
  runDemoWorkspace,
  runScan,
  state,
  t,
  toast,
  showToast,
} from "./state";
import {
  aiDraftAcceptBatch,
  aiDraftComments,
  exportBundle,
  exportStatus,
  enterpriseAiReadiness,
  enterpriseComplianceCheck,
  enterpriseFinopsAttribution,
  getGovernanceScorecard,
  getWarehouseAudit,
  governanceAudit,
  governancePruneStale,
  tableDetail,
  type AiReadinessScoreView,
  type ArtifactInfo,
  type CatalogColumn,
  type ComplianceReportView,
  type FinopsReportView,
  type GovernanceAuditReport,
  type GovernanceScorecardView,
  type WarehouseAuditReportView,
} from "./api";
import { pivotBusMatrix, scorecardDimI18nKey, scoreToneOf } from "./standardsHelpers";
import { openPath } from "../api";

const GATE_LABELS: Record<string, string> = {
  column_comment_coverage: "gateCheckCoverage",
  missing_columns: "gateCheckMissingColumns",
  missing_tables: "gateCheckMissingTables",
  conflicts: "gateCheckConflicts",
  open_issues: "gateCheckOpenIssues",
  semantic_mismatch: "gateCheckSemanticMismatch",
  snapshot_freshness: "gateCheckFreshness",
  unconfirmed_pii: "gateCheckUnconfirmedPii",
  unowned_sensitive_tables: "gateCheckUnownedSensitive",
};

const ledgerPoints = computed(() => ledger.value.slice(-12));
const ledgerLatest = computed(() =>
  ledger.value.length ? ledger.value[ledger.value.length - 1] : null,
);
const ledgerDelta = computed(() => {
  const points = ledger.value;
  if (points.length < 2) return null;
  const delta =
    points[points.length - 1].comment_coverage_pct - points[points.length - 2].comment_coverage_pct;
  return Math.round(delta * 10) / 10;
});
const ledgerSpark = computed(() => {
  const points = ledgerPoints.value;
  if (points.length < 2) return "";
  const width = 132;
  const height = 30;
  const pad = 3;
  return points
    .map((point, index) => {
      const x = pad + (index * (width - pad * 2)) / (points.length - 1);
      const y = pad + ((100 - Math.max(0, Math.min(100, point.comment_coverage_pct))) / 100) * (height - pad * 2);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
});

const gateChecks = computed(() => gateReport.value?.checks ?? []);
const failedChecks = computed(() => gateChecks.value.filter((check) => !check.passed));

function gateCheckName(check: { id: string }): string {
  return t(GATE_LABELS[check.id] ?? check.id);
}

function routeGateCheck(checkId: string): void {
  if (checkId === "semantic_mismatch") go("semantic");
  else if (checkId === "unconfirmed_pii") state.piiTriageOpen = true;
  else if (checkId === "snapshot_freshness") go("patrol");
  else go("issues");
}

function routeScorecardDim(dimKey: string): void {
  if (dimKey === "security") state.piiTriageOpen = true;
  else if (dimKey === "lineage") go("lineage");
  else go("issues");
}

function gateCheckLabel(check: { id: string; actual: string; required: string }): string {
  return t("gateCheckLine", gateCheckName(check), check.actual, check.required);
}

function gateCheckValue(check: { id: string; passed: boolean; actual: string; required: string }): string {
  if (check.passed) return check.actual;
  const name = gateCheckName(check);
  const line = gateCheckLabel(check);
  return line.startsWith(name) ? line.slice(name.length).trim() : check.actual;
}

const tab = ref<string>("overview");
const tabItems = computed<SegmentedTabItem[]>(() => [
  { value: "overview", label: t("tabOverview") },
  { value: "dictionary", label: t("tabDictionary") },
  { value: "exports", label: t("tabExports") },
]);

const acceptingDrafts = ref(false);
const draftingProject = ref(false);
const draftConfirmOpen = ref(false);
const draftConfirmEl = ref<HTMLElement | null>(null);

const draftModal = useModal({
  open: draftConfirmOpen,
  container: draftConfirmEl,
  busy: acceptingDrafts,
  onClose: () => {
    draftConfirmOpen.value = false;
  },
});

const draftsPending = computed(() => overview.value?.counts?.drafts_pending ?? 0);

function openDraftConfirm(): void {
  if (draftsPending.value <= 0) return;
  draftConfirmOpen.value = true;
}

async function draftForProject(): Promise<void> {
  const root = projectRoot.value;
  if (!root || draftingProject.value) return;
  draftingProject.value = true;
  let total = 0;
  try {
    for (let round = 0; round < 5; round += 1) {
      const result = await aiDraftComments({ project_root: root, limit: 20 });
      total += result.drafts.length;
      if (result.drafts.length < 20) break;
    }
    await loadOverview();
    toast(total > 0 ? t("aiDraftProjectDone", total) : t("aiDraftProjectEmpty"));
  } catch (reason) {
    toast(String(reason));
  } finally {
    draftingProject.value = false;
  }
}

async function acceptAllProjectDrafts(): Promise<void> {
  const root = projectRoot.value;
  if (!root || acceptingDrafts.value) return;
  acceptingDrafts.value = true;
  try {
    const result = await aiDraftAcceptBatch({ project_root: root });
    draftConfirmOpen.value = false;
    await loadOverview();
    toast(t("aiDraftAcceptedAll", result.accepted));
  } catch (reason) {
    toast(String(reason));
  } finally {
    acceptingDrafts.value = false;
  }
}

const prefixFilter = ref("all");
const healthFilter = ref<"all" | "pinned" | "missing" | "issues" | "masking" | "unowned">("all");
const tableQuery = ref("");
const tableSearchInput = ref("");
let tableSearchTimer: ReturnType<typeof setTimeout> | null = null;
watch(tableSearchInput, (val) => {
  if (tableSearchTimer !== null) {
    clearTimeout(tableSearchTimer);
    tableSearchTimer = null;
  }
  if (!val.trim()) {
    tableQuery.value = "";
    return;
  }
  tableSearchTimer = setTimeout(() => {
    tableQuery.value = val;
    tableSearchTimer = null;
  }, 150);
});
watch(tableQuery, (val) => {
  if (val !== tableSearchInput.value) {
    if (tableSearchTimer !== null) {
      clearTimeout(tableSearchTimer);
      tableSearchTimer = null;
    }
    tableSearchInput.value = val;
  }
});
onBeforeUnmount(() => {
  if (tableSearchTimer !== null) {
    clearTimeout(tableSearchTimer);
    tableSearchTimer = null;
  }
});

const PINNED_STORAGE_KEY = "dbcanon.v3.pinnedTables";

function readPinnedMap(): Record<string, string[]> {
  try {
    const raw = localStorage.getItem(PINNED_STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? (parsed as Record<string, string[]>) : {};
  } catch {
    return {};
  }
}

const pinnedMap = ref<Record<string, string[]>>(readPinnedMap());
const pinnedScopeKey = computed(() => activeConnection.value?.id || "default");
const pinnedSet = computed(() => new Set(pinnedMap.value[pinnedScopeKey.value] ?? []));
const pinnedCount = computed(() => tables.value.filter((table) => pinnedSet.value.has(table.name)).length);

function isPinned(name: string): boolean {
  return pinnedSet.value.has(name);
}

function togglePin(name: string): void {
  const scope = pinnedScopeKey.value;
  const list = pinnedMap.value[scope] ?? [];
  const next = list.includes(name) ? list.filter((item) => item !== name) : [name, ...list];
  pinnedMap.value = { ...pinnedMap.value, [scope]: next };
  try {
    localStorage.setItem(PINNED_STORAGE_KEY, JSON.stringify(pinnedMap.value));
  } catch {
    undefined;
  }
  window.dispatchEvent(new CustomEvent("dbcanon:pinned-changed", { detail: { scope } }));
}
const expanded = ref<Record<string, boolean>>({});
const dictRows = ref<CatalogColumn[]>([]);
const dictTotal = ref(0);
const dictMatched = ref(0);
const dictPage = ref(0);
const dictQuery = ref("");
const dictStatus = ref("all");
const dictBusy = ref(false);
const dictError = ref("");
let dictSeq = 0;
const artifactKey = ref("");
const artifacts = ref<ArtifactInfo[]>([]);
const artifactDir = ref("");
const artifactBusy = ref(false);

const PAGE = 80;
const ROW = 34;
const viewport = ref<HTMLDivElement | null>(null);

function useVirtualWindow<T>(
  items: { readonly value: readonly T[] },
  options: { itemHeight: number; overscan?: number; minVirtualizeCount?: number },
) {
  const containerRef = ref<HTMLElement | null>(null);
  const scrollTop = ref(0);
  const viewportHeight = ref(0);
  const overscan = options.overscan ?? 12;
  const minCount = options.minVirtualizeCount ?? 60;
  const h = Math.max(1, options.itemHeight);
  let observer: ResizeObserver | null = null;
  const measure = (): void => {
    viewportHeight.value = containerRef.value?.clientHeight ?? 0;
  };
  watch(
    containerRef,
    (el) => {
      observer?.disconnect();
      observer = null;
      if (!el) {
        viewportHeight.value = 0;
        return;
      }
      measure();
      if (typeof ResizeObserver !== "undefined") {
        observer = new ResizeObserver(measure);
        observer.observe(el);
      }
    },
    { immediate: true },
  );
  onBeforeUnmount(() => {
    observer?.disconnect();
    observer = null;
  });
  const range = computed(() => {
    const total = items.value.length;
    if (viewportHeight.value <= 0 || total < minCount) {
      return { start: 0, end: total, topPad: 0, bottomPad: 0 };
    }
    const clamped = Math.max(0, Math.min(scrollTop.value, Math.max(0, total * h - viewportHeight.value)));
    const start = Math.max(0, Math.floor(clamped / h) - overscan);
    const end = Math.min(total, start + Math.ceil(viewportHeight.value / h) + overscan * 2);
    return { start, end, topPad: start * h, bottomPad: Math.max(0, (total - end) * h) };
  });
  const visibleItems = computed(() => {
    const list = items.value;
    const { start, end } = range.value;
    const out: { item: T; index: number }[] = new Array(Math.max(0, end - start));
    for (let i = start; i < end; i += 1) out[i - start] = { item: list[i], index: i };
    return out;
  });
  const topPad = computed(() => range.value.topPad);
  const bottomPad = computed(() => range.value.bottomPad);
  const onScroll = (event?: Event): void => {
    const el = (event?.currentTarget as HTMLElement | null) ?? containerRef.value;
    if (el) scrollTop.value = el.scrollTop;
  };
  const resetScroll = (): void => {
    scrollTop.value = 0;
    if (containerRef.value) containerRef.value.scrollTop = 0;
  };
  return { containerRef, visibleItems, topPad, bottomPad, onScroll, resetScroll };
}

const counts = computed(() => overview.value?.counts ?? null);
const tables = computed(() => overview.value?.tables ?? []);

const objectTotal = computed(() => (counts.value?.tables ?? 0) + (counts.value?.views ?? 0));

const coveragePct = computed(() => counts.value?.coverage_pct ?? 0);
const rawCommentFields = computed(() => counts.value?.raw_comment_fields ?? null);
const rawCommentPct = computed(() => counts.value?.raw_comment_coverage_pct ?? null);
const coverageDeltaPct = computed(() => {
  if (rawCommentPct.value === null) return 0;
  return Math.round((coveragePct.value - rawCommentPct.value) * 10) / 10;
});

const statusDist = computed(() => {
  let confirmed = 0;
  let commented = 0;
  let missing = 0;
  for (const table of tables.value) {
    const total = table.column_count;
    const ok = Math.max(0, Math.min(table.confirmed_count, total));
    const gap = Math.max(0, Math.min(table.missing_count, total - ok));
    confirmed += ok;
    missing += gap;
    commented += total - ok - gap;
  }
  return { confirmed, commented, missing, total: confirmed + commented + missing };
});

function distShare(value: number): number {
  const total = statusDist.value.total;
  if (!total) return 0;
  return Math.round((value / total) * 1000) / 10;
}

function jumpDictionary(statusFilter: string): void {
  dictStatus.value = statusFilter;
  tab.value = "dictionary";
}

const pendingGroups = computed(() => workload.value?.decide ?? 0);

const ownerFilter = ref("all");
const coverageTier = ref<"all" | "low" | "mid" | "high">("all");
const prSummaryCopied = ref(false);

const tierCounts = computed(() => {
  let low = 0;
  let mid = 0;
  let high = 0;
  for (const table of tables.value) {
    const pct = tableCoverage(table);
    if (pct < 50) low += 1;
    else if (pct < 90) mid += 1;
    else high += 1;
  }
  return { low, mid, high };
});

function csvEscape(value: string): string {
  return `"${value.replace(/"/g, '""')}"`;
}

function exportInventoryCsv(): void {
  const list = filteredTables.value;
  const header = [
    "name",
    "schema",
    "kind",
    "column_count",
    "missing_count",
    "coverage_pct",
    "issue_count",
    "security_level",
    "owner",
    "domain",
    "comment",
  ];
  const lines = [header.join(",")];
  for (const tbl of list) {
    lines.push(
      [
        tbl.name,
        tbl.schema,
        tbl.kind,
        String(tbl.column_count),
        String(tbl.missing_count),
        tableCoverage(tbl).toFixed(1),
        String(tbl.issue_count),
        tbl.security_level ?? "",
        tbl.owner ?? "",
        tbl.domain ?? "",
        tbl.comment ?? "",
      ]
        .map(csvEscape)
        .join(","),
    );
  }
  const stamp = new Date().toISOString().slice(0, 10);
  downloadBlob(
    new Blob([`\ufeff${lines.join("\n")}`], { type: "text/csv;charset=utf-8" }),
    `dbcanon-table-inventory-${stamp}.csv`,
  );
  toast(t("ovExportCsvDone", list.length));
}

const prefixes = computed(() => {
  const set = new Set<string>();
  for (const table of tables.value) if (table.prefix) set.add(table.prefix);
  return [...set].sort();
});

const owners = computed(() => {
  const set = new Set<string>();
  for (const table of tables.value) {
    if (table.owner && table.owner.trim()) set.add(table.owner.trim());
  }
  return [...set].sort((a, b) => a.localeCompare(b));
});

async function copyPrSummary(): Promise<void> {
  const c = counts.value;
  const stamp = new Date().toISOString().slice(0, 10);
  const lines = [
    `## dbcanon Governance Snapshot (${stamp})`,
    `- Objects: ${objectTotal.value} (${c?.tables ?? 0} tables, ${c?.views ?? 0} views)`,
    `- Effective meaning coverage: ${coveragePct.value.toFixed(1)}% (${c?.covered_fields ?? 0} / ${c?.fields ?? 0})`,
  ];
  if (rawCommentPct.value !== null && rawCommentFields.value !== null) {
    lines.push(`- Source DB comment coverage: ${rawCommentPct.value.toFixed(1)}% (${rawCommentFields.value})`);
    if (coverageDeltaPct.value > 0) {
      lines.push(`- Drafts/manual delta: +${coverageDeltaPct.value.toFixed(1)}%`);
    }
  }
  lines.push(`- Pending issues: ${c?.issues ?? 0}`);
  lines.push(`- Missing docs tables: ${healthCounts.value.missing}`);
  lines.push(`- Masking tables: ${healthCounts.value.masking}`);
  lines.push(`- Unowned tables: ${healthCounts.value.unowned}`);
  const payload = lines.join("\n");
  try {
    if (!(await tryCopyText(payload))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    prSummaryCopied.value = true;
    window.setTimeout(() => { prSummaryCopied.value = false; }, 1800);
  } catch {
    const el = document.createElement("textarea");
    el.value = payload;
    el.setAttribute("readonly", "");
    el.style.position = "fixed";
    el.style.opacity = "0";
    document.body.appendChild(el);
    el.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(el);
    prSummaryCopied.value = ok;
    if (ok) window.setTimeout(() => { prSummaryCopied.value = false; }, 1800);
  }
}

const healthCounts = computed(() => {
  let missing = 0;
  let issues = 0;
  let masking = 0;
  let unowned = 0;
  for (const table of tables.value) {
    if (table.missing_count > 0) missing += 1;
    if (table.issue_count > 0) issues += 1;
    if ((table.pii_suspected_count ?? 0) > 0 || (table.pii_confirmed_count ?? 0) > 0) masking += 1;
    if (!table.owner) unowned += 1;
  }
  return { missing, issues, masking, unowned };
});

type LayerKey = "ODS" | "DWD" | "DWS" | "ADS" | "OTHER";
const LAYER_ORDER: LayerKey[] = ["ODS", "DWD", "DWS", "ADS", "OTHER"];
const layerFilter = ref<"all" | LayerKey>("all");

function layerKeyOf(name: string): LayerKey {
  const short = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : name;
  const match = /^(ods|dwd|dws|ads)_/i.exec(short);
  if (match) return match[1].toUpperCase() as LayerKey;
  return "OTHER";
}

function layerDisplayLabel(key: LayerKey): string {
  return key === "OTHER" ? t("ovLayerOther") : key;
}

const layerStats = computed(() => {
  const buckets = new Map<LayerKey, { count: number; covSum: number }>();
  for (const key of LAYER_ORDER) buckets.set(key, { count: 0, covSum: 0 });
  for (const tbl of tables.value) {
    const key = layerKeyOf(tbl.name);
    const entry = buckets.get(key);
    if (!entry) continue;
    entry.count += 1;
    entry.covSum += tableCoverage(tbl);
  }
  return LAYER_ORDER.map((key) => {
    const entry = buckets.get(key) ?? { count: 0, covSum: 0 };
    const avgCov = entry.count > 0 ? Math.round((entry.covSum / entry.count) * 10) / 10 : 0;
    return {
      key,
      label: layerDisplayLabel(key),
      count: entry.count,
      avgCov,
    };
  });
});

function toggleLayerFilter(key: LayerKey): void {
  layerFilter.value = layerFilter.value === key ? "all" : key;
}

interface ParsedTableSearch {
  layers: string[];
  schemas: string[];
  covFilters: { op: "<" | "<=" | ">" | ">=" | "="; value: number }[];
  pinned: boolean | null;
  textTokens: string[];
}

const parsedTableSearch = computed<ParsedTableSearch>(() => {
  const raw = tableQuery.value.trim();
  const result: ParsedTableSearch = {
    layers: [],
    schemas: [],
    covFilters: [],
    pinned: null,
    textTokens: [],
  };
  if (!raw) return result;
  for (const part of raw.split(/\s+/)) {
    const lower = part.toLowerCase();
    const layerMatch = /^layer:([a-z0-9_]+)$/.exec(lower);
    if (layerMatch) {
      result.layers.push(layerMatch[1]);
      continue;
    }
    const schemaMatch = /^schema:([a-z0-9_.-]+)$/.exec(lower);
    if (schemaMatch) {
      result.schemas.push(schemaMatch[1]);
      continue;
    }
    const covMatch = /^cov(<=|>=|<|>|=)(\d+(?:\.\d+)?)$/.exec(lower);
    if (covMatch) {
      result.covFilters.push({
        op: covMatch[1] as "<" | "<=" | ">" | ">=" | "=",
        value: Number(covMatch[2]),
      });
      continue;
    }
    const pinnedMatch = /^pinned:(true|false|1|0)$/.exec(lower);
    if (pinnedMatch) {
      result.pinned = pinnedMatch[1] === "true" || pinnedMatch[1] === "1";
      continue;
    }
    result.textTokens.push(lower);
  }
  return result;
});

const SEARCH_SYNTAX_CHIPS = [
  "layer:ads",
  "schema:public",
  "cov<50",
  "cov>=90",
  "pinned:true",
];

function applySyntaxChip(token: string): void {
  const current = tableQuery.value.trim();
  if (!current) {
    tableQuery.value = token;
    return;
  }
  const parts = current.split(/\s+/);
  if (parts.some((p) => p.toLowerCase() === token.toLowerCase())) return;
  tableQuery.value = `${current} ${token}`;
}

const filteredTables = computed(() => {
  const parsed = parsedTableSearch.value;
  const pinned = pinnedSet.value;
  const matched = tables.value.filter((table) => {
    const tableLayerKey = layerKeyOf(table.name);
    if (layerFilter.value !== "all" && tableLayerKey !== layerFilter.value) return false;
    if (prefixFilter.value !== "all" && table.prefix !== prefixFilter.value) return false;
    if (healthFilter.value === "pinned" && !pinned.has(table.name)) return false;
    if (healthFilter.value === "missing" && table.missing_count === 0) return false;
    if (healthFilter.value === "issues" && table.issue_count === 0) return false;
    if (
      healthFilter.value === "masking" &&
      (table.pii_suspected_count ?? 0) === 0 &&
      (table.pii_confirmed_count ?? 0) === 0
    ) {
      return false;
    }
    if (healthFilter.value === "unowned" && Boolean(table.owner)) return false;
    if (ownerFilter.value === "unowned" && Boolean(table.owner)) return false;
    if (ownerFilter.value !== "all" && ownerFilter.value !== "unowned" && (table.owner ?? "").trim() !== ownerFilter.value) return false;
    const pct = tableCoverage(table);
    if (coverageTier.value !== "all") {
      if (coverageTier.value === "low" && pct >= 50) return false;
      if (coverageTier.value === "mid" && (pct < 50 || pct >= 90)) return false;
      if (coverageTier.value === "high" && pct < 90) return false;
    }
    if (parsed.layers.length > 0) {
      const layerLower = tableLayerKey.toLowerCase();
      if (!parsed.layers.includes(layerLower)) return false;
    }
    if (parsed.schemas.length > 0) {
      const schemaLower = (table.schema || "").toLowerCase();
      if (!parsed.schemas.some((s) => schemaLower.includes(s))) return false;
    }
    for (const cf of parsed.covFilters) {
      if (cf.op === "<" && !(pct < cf.value)) return false;
      if (cf.op === "<=" && !(pct <= cf.value)) return false;
      if (cf.op === ">" && !(pct > cf.value)) return false;
      if (cf.op === ">=" && !(pct >= cf.value)) return false;
      if (cf.op === "=" && Math.round(pct) !== Math.round(cf.value)) return false;
    }
    if (parsed.pinned !== null && pinned.has(table.name) !== parsed.pinned) return false;
    if (parsed.textTokens.length > 0) {
      const hay = `${table.name} ${table.schema} ${table.comment ?? ""}`.toLowerCase();
      if (!parsed.textTokens.every((tok) => hay.includes(tok))) return false;
    }
    return true;
  });
  return [...matched].sort((left, right) => {
    const lp = pinned.has(left.name) ? 0 : 1;
    const rp = pinned.has(right.name) ? 0 : 1;
    return lp - rp;
  });
});

watch([tableQuery, prefixFilter, healthFilter, ownerFilter, coverageTier, layerFilter], () => {
  resetOvTableScroll();
});

const issueGroups = computed(() =>
  tables.value
    .filter((table) => table.issue_count > 0)
    .sort((left, right) => right.issue_count - left.issue_count)
    .slice(0, 6),
);

const nextTask = computed(() => {
  const metrics = counts.value;
  const issues = metrics?.issues ?? 0;
  const drafts = metrics?.drafts_pending ?? 0;
  const coverage = metrics?.coverage_pct ?? 0;
  if (issues > 0) {
    return {
      key: "workIssues",
      hint: "workIssuesHint",
      value: String(issues),
      action: () => go("issues"),
    };
  }
  if (drafts > 0) {
    return {
      key: "workDrafts",
      hint: "workDraftsHint",
      value: String(drafts),
      action: () => openDraftConfirm(),
    };
  }
  if (coverage < 100) {
    return {
      key: "workSemantic",
      hint: "workSemanticHint",
      value: "",
      action: () => go("semantic"),
    };
  }
  return {
    key: "workExport",
    hint: "workExportHint",
    value: "",
    action: () => {
      state.exportOpen = true;
    },
  };
});

const dictPages = computed(() => Math.max(1, Math.ceil(dictMatched.value / PAGE)));

const folderOf = (file: ArtifactInfo): string => {
  const zh = state.lang === "zh";
  if (file.group === "knowledge") return zh ? "知识库/" : "knowledge/";
  return zh ? "报告/" : "report/";
};

type OverviewExportBucket = "prompt_core" | "ide_integration" | "machine_reference" | "human_report";
const OVERVIEW_EXPORT_BUCKETS: { id: OverviewExportBucket; titleKey: string; badgeKey: string }[] = [
  { id: "prompt_core", titleKey: "exportGroupPromptTitle", badgeKey: "exportBadgePrompt" },
  { id: "ide_integration", titleKey: "exportGroupIdeTitle", badgeKey: "exportBadgeIde" },
  { id: "machine_reference", titleKey: "exportGroupRefTitle", badgeKey: "exportBadgeRef" },
  { id: "human_report", titleKey: "exportGroupHumanTitle", badgeKey: "exportBadgeHuman" },
];

function bucketOfArtifact(file: ArtifactInfo): OverviewExportBucket {
  if (["llms", "ddl", "joins", "recipes", "traps"].includes(file.key)) return "prompt_core";
  if (["claude", "cursor", "agents", "mcp"].includes(file.key)) return "ide_integration";
  if (["manifest", "schema", "concepts"].includes(file.key)) return "machine_reference";
  return "human_report";
}

const groupedArtifacts = computed(() =>
  OVERVIEW_EXPORT_BUCKETS.map((bucket) => ({
    ...bucket,
    items: artifacts.value.filter((file) => bucketOfArtifact(file) === bucket.id),
  })).filter((bucket) => bucket.items.length > 0),
);

const selectedArtifact = computed(
  () => artifacts.value.find((file) => file.key === artifactKey.value) ?? artifacts.value[0] ?? null,
);

function artifactLabel(key: string): string {
  return t(`artifact_${key}`);
}

let artifactsSeq = 0;
async function loadArtifacts(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const seq = ++artifactsSeq;
  try {
    const bundle = await exportStatus({ project_root: root, lang: state.lang });
    if (seq !== artifactsSeq) return;
    artifacts.value = bundle.files;
    artifactDir.value = bundle.directory;
    if (!artifacts.value.some((file) => file.key === artifactKey.value)) {
      artifactKey.value = artifacts.value[0]?.key ?? "";
    }
  } catch (reason) {
    if (seq !== artifactsSeq) return;
    toast(String(reason));
  }
}

async function exportAll(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  artifactBusy.value = true;
  try {
    const bundle = await exportBundle({ project_root: root, lang: state.lang });
    artifacts.value = bundle.files;
    artifactDir.value = bundle.directory;
    toast(t("exportDone", bundle.files.length));
  } catch (reason) {
    toast(String(reason));
  } finally {
    artifactBusy.value = false;
  }
}

async function openArtifactDir(): Promise<void> {
  const target = selectedArtifact.value;
  if (!target || !artifactDir.value) return;
  const separator = target.path.includes("\\") ? "\\" : "/";
  const directory = target.path.split(separator).slice(0, -1).join(separator);
  try {
    await openPath(directory);
  } catch (reason) {
    toast(String(reason));
  }
}

async function loadDict(page = dictPage.value): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const seq = (dictSeq += 1);
  dictBusy.value = true;
  dictError.value = "";
  try {
    if (dictStatus.value === "prefill") {
      const kept: CatalogColumn[] = [];
      let offset = 0;
      let total = 0;
      const batch = 500;
      const end = (page + 1) * PAGE;
      for (let i = 0; i < 10; i += 1) {
        const r = await fieldPage({ project_root: root, q: dictQuery.value.trim(), status: null, offset, limit: batch });
        if (seq !== dictSeq) return;
        total = r.total;
        for (const row of r.rows) if (!row.missing && row.status !== "confirmed") kept.push(row);
        offset += r.rows.length;
        if (r.rows.length < batch || offset >= r.matched) break;
      }
      dictPage.value = page;
      dictRows.value = kept.slice(page * PAGE, end);
      dictTotal.value = total;
      dictMatched.value = kept.length;
    } else {
      const result = await fieldPage({
        project_root: root,
        q: dictQuery.value.trim(),
        status: dictStatus.value === "all" ? null : dictStatus.value,
        offset: page * PAGE,
        limit: PAGE,
      });
      if (seq !== dictSeq) return;
      dictPage.value = page;
      dictRows.value = result.rows;
      dictTotal.value = result.total;
      dictMatched.value = result.matched;
    }
  } catch (reason) {
    if (seq === dictSeq) dictError.value = String(reason);
  } finally {
    if (seq === dictSeq) dictBusy.value = false;
  }
}

let dictTimer: number | undefined;

watch([dictQuery, dictStatus], () => {
  if (dictTimer !== undefined) window.clearTimeout(dictTimer);
  dictTimer = window.setTimeout(() => {
    if (viewport.value) viewport.value.scrollTop = 0;
    void loadDict(0);
  }, 220);
});

watch(projectRoot, () => {
  dictSeq += 1;
  dictRows.value = [];
  dictTotal.value = 0;
  dictMatched.value = 0;
  dictPage.value = 0;
  dictError.value = "";
  dictBusy.value = false;
  artifacts.value = [];
  artifactDir.value = "";
  artifactKey.value = "";
  selectedTableNames.value = new Set();
  expanded.value = {};
  tableQuery.value = "";
  prefixFilter.value = "all";
  healthFilter.value = "all";
  layerFilter.value = "all";
  ownerFilter.value = "all";
  coverageTier.value = "all";
  resetOvTableScroll();
  if (tab.value === "dictionary") void loadDict(0);
  if (tab.value === "exports") void loadArtifacts();
});

watch(tab, (value) => {
  if (value === "dictionary") void loadDict(0);
  if (value === "exports" && artifacts.value.length === 0) void loadArtifacts();
});

function statusLabel(value: string): string {
  if (value === "confirmed") return t("statusConfirmed");
  if (value === "conflict") return t("statusConflict");
  if (value === "inferred") return t("statusInferred");
  return t("statusPending");
}

function statusClass(value: string): string {
  if (value === "confirmed") return "confirmed";
  if (value === "conflict") return "issue";
  if (value === "inferred") return "pending";
  return "missing";
}

function meaningLabel(row: CatalogColumn): string {
  if (row.meaning) return row.meaning;
  if (row.draft_state === "translation_pending" && row.source_comment) return row.source_comment;
  return t("statusMissing");
}


const postureAudit = ref<GovernanceAuditReport | null>(null);
const posturePruning = ref(false);
const scorecard = ref<GovernanceScorecardView | null>(null);
const warehouseAudit = ref<WarehouseAuditReportView | null>(null);
const aiReadiness = ref<AiReadinessScoreView | null>(null);
const finopsReport = ref<FinopsReportView | null>(null);
const complianceReports = ref<ComplianceReportView[]>([]);
const complianceBusy = ref(false);
const complianceOpen = ref(false);
const complianceError = ref("");
const warehouseOpen = ref(false);
const insightsOpen = ref(false);
const warehouseTab = ref<"layers" | "matrix">("layers");
const warehouseTabItems = computed<SegmentedTabItem[]>(() => [
  { value: "layers", label: t("whTabLayers"), count: warehouseAudit.value?.layer_health.length || undefined },
  { value: "matrix", label: t("whTabMatrix"), count: busMatrixPivot.value.rows.length || undefined },
]);
const busMatrixPivot = computed(() => pivotBusMatrix(warehouseAudit.value?.bus_matrix ?? []));
const hasWarehouseData = computed(() => {
  const wh = warehouseAudit.value;
  if (!wh) return false;
  return wh.layer_health.length > 0 || wh.bus_matrix.length > 0 || wh.layer_violations.length > 0;
});
let governancePanelSeq = 0;

async function loadGovernancePanels(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    scorecard.value = null;
    warehouseAudit.value = null;
    aiReadiness.value = null;
    finopsReport.value = null;
    complianceReports.value = [];
    return;
  }
  const seq = ++governancePanelSeq;
  const [scRes, whRes, aiRes, foRes] = await Promise.allSettled([
    getGovernanceScorecard(root),
    getWarehouseAudit(root),
    enterpriseAiReadiness(root),
    enterpriseFinopsAttribution(root),
  ]);
  if (seq !== governancePanelSeq || projectRoot.value !== root) return;
  scorecard.value = scRes.status === "fulfilled" ? scRes.value : null;
  warehouseAudit.value = whRes.status === "fulfilled" ? whRes.value : null;
  aiReadiness.value = aiRes.status === "fulfilled" ? aiRes.value : null;
  finopsReport.value = foRes.status === "fulfilled" ? foRes.value : null;
}

async function runComplianceCheck(): Promise<void> {
  const root = projectRoot.value;
  if (!root || complianceBusy.value) return;
  if (complianceOpen.value && complianceReports.value.length) {
    complianceOpen.value = false;
    return;
  }
  complianceBusy.value = true;
  complianceError.value = "";
  complianceOpen.value = true;
  try {
    complianceReports.value = await enterpriseComplianceCheck(root, null);
  } catch (err) {
    complianceError.value = err instanceof Error ? err.message : t("entComplianceFailed");
  } finally {
    complianceBusy.value = false;
  }
}

watch(
  () => state.piiTriageOpen,
  (open) => {
    if (!open && projectRoot.value && overview.value?.ready) void loadPostureAudit();
  },
);

const staleCount = computed(
  () => (postureAudit.value?.stale_tables.length ?? 0) + (postureAudit.value?.stale_columns.length ?? 0),
);

let postureSeq = 0;
async function loadPostureAudit(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    postureAudit.value = null;
    return;
  }
  const seq = ++postureSeq;
  try {
    const view = await governanceAudit(root);
    if (seq !== postureSeq) return;
    postureAudit.value = view;
  } catch {
    if (seq !== postureSeq) return;
    postureAudit.value = null;
  }
}

async function pruneStaleRules(): Promise<void> {
  const root = projectRoot.value;
  if (!root || posturePruning.value) return;
  posturePruning.value = true;
  try {
    const res = await governancePruneStale(root);
    const total = res.removed_tables.length + res.removed_columns.length;
    toast(t("ovGovPrunedToast", total));
    await loadPostureAudit();
  } catch (reason) {
    toast(String(reason));
  } finally {
    posturePruning.value = false;
  }
}

watch(
  [projectRoot, () => overview.value?.ready, () => state.surface],
  ([root, ready, page]) => {
    if (root && ready && page === "overview") {
      void loadPostureAudit();
      void loadGovernancePanels();
    } else if (!root || !ready) {
      postureAudit.value = null;
      scorecard.value = null;
      warehouseAudit.value = null;
      aiReadiness.value = null;
      finopsReport.value = null;
      complianceReports.value = [];
    }
  },
  { immediate: true },
);

onActivated(() => {
  if (!projectRoot.value || !overview.value?.ready) return;
  void loadPostureAudit();
  void loadGovernancePanels();
  if (tab.value === "dictionary") void loadDict(dictPage.value);
  else if (tab.value === "exports") void loadArtifacts();
});

function tableCoverage(table: { column_count: number; missing_count: number }): number {
  if (!table.column_count) return 0;
  return Math.round(((table.column_count - table.missing_count) / table.column_count) * 1000) / 10;
}

type GroupMode = "flat" | "schema" | "layer" | "coverage";
const groupMode = ref<GroupMode>("flat");
const collapsedGroups = ref<Record<string, boolean>>({});
const selectedTableNames = ref<Set<string>>(new Set());
const tableBatchMode = ref(false);

function toggleTableBatchMode(): void {
  tableBatchMode.value = !tableBatchMode.value;
  if (!tableBatchMode.value) {
    clearSelection();
  }
}

function inferTableLayer(name: string): string {
  const short = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : name;
  const match = /^(ods|dwd|dws|ads)_/i.exec(short);
  if (match) return match[1].toUpperCase();
  return t("ovLayerOther");
}

function groupKeyOf(table: { name: string; schema: string; column_count: number; missing_count: number }): string {
  if (groupMode.value === "schema") return table.schema || "default";
  if (groupMode.value === "layer") return inferTableLayer(table.name);
  if (groupMode.value === "coverage") {
    const pct = tableCoverage(table);
    if (pct >= 90) return t("ovTierHigh");
    if (pct >= 50) return t("ovTierMid");
    return t("ovTierLow");
  }
  return "";
}

const {
  containerRef: ovTableScrollRef,
  visibleItems: flatVirtualTables,
  topPad: ovTableTopPad,
  bottomPad: ovTableBottomPad,
  onScroll: onOvTableScroll,
  resetScroll: resetOvTableScroll,
} = useVirtualWindow(filteredTables, { itemHeight: 40, overscan: 12, minVirtualizeCount: 60 });

const groupedTableList = computed(() => {
  const source = filteredTables.value;
  if (groupMode.value === "flat") {
    return [{ key: "__flat__", label: "", items: source }];
  }
  const map = new Map<string, typeof source>();
  for (const tbl of source) {
    const key = groupKeyOf(tbl);
    const list = map.get(key) ?? [];
    list.push(tbl);
    map.set(key, list);
  }
  return Array.from(map.entries())
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([key, items]) => ({ key, label: key, items }));
});

function toggleGroupCollapse(key: string): void {
  collapsedGroups.value = {
    ...collapsedGroups.value,
    [key]: !collapsedGroups.value[key],
  };
}

function isTableSelected(name: string): boolean {
  return selectedTableNames.value.has(name);
}

function toggleTableSelect(name: string): void {
  const next = new Set(selectedTableNames.value);
  if (next.has(name)) next.delete(name);
  else next.add(name);
  selectedTableNames.value = next;
}

const allVisibleSelected = computed(() => {
  const list = filteredTables.value;
  if (!list.length) return false;
  return list.every((tbl) => selectedTableNames.value.has(tbl.name));
});

function toggleSelectAllVisible(): void {
  const list = filteredTables.value;
  const next = new Set(selectedTableNames.value);
  if (allVisibleSelected.value) {
    for (const tbl of list) next.delete(tbl.name);
  } else {
    for (const tbl of list) next.add(tbl.name);
  }
  selectedTableNames.value = next;
}

function clearSelection(): void {
  selectedTableNames.value = new Set();
}

function batchPin(pin: boolean): void {
  const names = Array.from(selectedTableNames.value);
  if (!names.length) return;
  const scope = pinnedScopeKey.value;
  const current = new Set(pinnedMap.value[scope] ?? []);
  for (const name of names) {
    if (pin) current.add(name);
    else current.delete(name);
  }
  pinnedMap.value = { ...pinnedMap.value, [scope]: Array.from(current) };
  try {
    localStorage.setItem(PINNED_STORAGE_KEY, JSON.stringify(pinnedMap.value));
  } catch {
    undefined;
  }
  window.dispatchEvent(new CustomEvent("dbcanon:pinned-changed", { detail: { scope } }));
  toast(pin ? t("ovBatchPinnedDone", names.length) : t("ovBatchUnpinnedDone", names.length));
}

async function copySelectedTablesAiContext(): Promise<void> {
  const names = selectedTableNames.value;
  const picked = tables.value.filter((tbl) => names.has(tbl.name));
  if (!picked.length) return;
  const lines = [
    `# Selected Tables Context (${picked.length})`,
    "",
    "| Table | Schema | Kind | Columns | Missing | Coverage | Security | Owner | Comment |",
    "| --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    ...picked.map(
      (tbl) =>
        `| \`${tbl.name}\` | ${tbl.schema} | ${tbl.kind} | ${tbl.column_count} | ${tbl.missing_count} | ${tableCoverage(tbl).toFixed(1)}% | ${tbl.security_level ?? "—"} | ${tbl.owner ?? "—"} | ${(tbl.comment ?? "—").replace(/\|/g, "\\|")} |`,
    ),
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("ovBatchAiCopied", picked.length));
}

const maturityHighCovPct = computed(() => {
  const total = tables.value.length;
  if (!total) return 0;
  return Math.round((tierCounts.value.high / total) * 1000) / 10;
});

const maturityGovernedPct = computed(() => {
  const total = tables.value.length;
  if (!total) return 0;
  const governed = tables.value.filter(
    (tbl) => Boolean(tbl.security_level || tbl.owner || (tbl.comment && tbl.comment.trim())),
  ).length;
  return Math.round((governed / total) * 1000) / 10;
});

const COL_FINDER_BATCH = 6;
const COL_FINDER_CAP = 120;

interface IndexedColumnEntry {
  table: string;
  schema: string;
  name: string;
  nameLower: string;
  dataType: string;
  normType: string;
  comment: string;
  meaning: string;
  primaryKey: boolean;
  unique: boolean;
}

interface TypeConflictGroup {
  name: string;
  totalTables: number;
  distinctTypes: number;
  variants: { dataType: string; normType: string; tables: string[] }[];
}

const colFinderOpen = ref(false);
const colFinderEl = ref<HTMLElement | null>(null);
const colFinderTab = ref<string>("search");
const colFinderQuery = ref("");
const colFinderIndexing = ref(false);
const colFinderIndexedCount = ref(0);
const colFinderTargetCount = ref(0);
const colFinderCache = ref<Record<string, CatalogColumn[]>>({});
let colFinderRunId = 0;

const colFinderTabItems = computed<SegmentedTabItem[]>(() => [
  { value: "search", label: t("ovColFinderTabSearch") },
  {
    value: "conflicts",
    label:
      typeConflictGroups.value.length > 0
        ? `${t("ovColFinderTabConflicts")} (${typeConflictGroups.value.length})`
        : t("ovColFinderTabConflicts"),
  },
]);

const colFinderModal = useModal({
  open: colFinderOpen,
  container: colFinderEl,
  onClose: () => {
    cancelColFinderScan();
    colFinderOpen.value = false;
  },
});

const indexedColumns = computed<IndexedColumnEntry[]>(() => {
  const cache = colFinderCache.value;
  const rows: IndexedColumnEntry[] = [];
  for (const [tableName, cols] of Object.entries(cache)) {
    for (const col of cols) {
      const dataType = (col.data_type || "").trim();
      const normType = dataType.toLowerCase().replace(/\s+/g, " ");
      const comment = (col.source_comment ?? "").trim();
      const meaning = (col.meaning || "").trim();
      rows.push({
        table: col.table || tableName,
        schema: col.schema || "",
        name: col.name,
        nameLower: col.name.toLowerCase(),
        dataType,
        normType,
        comment,
        meaning,
        primaryKey: Boolean(col.primary_key),
        unique: Boolean(col.unique),
      });
    }
  }
  return rows;
});

const colFinderMatches = computed(() => {
  const needle = colFinderQuery.value.trim().toLowerCase();
  if (!needle) return indexedColumns.value;
  return indexedColumns.value.filter(
    (entry) =>
      entry.nameLower.includes(needle) ||
      entry.normType.includes(needle) ||
      entry.comment.toLowerCase().includes(needle) ||
      entry.meaning.toLowerCase().includes(needle) ||
      entry.table.toLowerCase().includes(needle),
  );
});

const {
  containerRef: colFinderScrollRef,
  visibleItems: colFinderVirtualRows,
  topPad: colFinderTopPad,
  bottomPad: colFinderBottomPad,
  onScroll: onColFinderScroll,
  resetScroll: resetColFinderScroll,
} = useVirtualWindow(colFinderMatches, { itemHeight: 38, overscan: 12, minVirtualizeCount: 60 });

watch(colFinderQuery, () => {
  resetColFinderScroll();
});

const colFinderCapped = computed(
  () => tables.value.length > COL_FINDER_CAP && colFinderIndexedCount.value < tables.value.length,
);

const colFinderProgressPct = computed(() => {
  if (!colFinderTargetCount.value) return 0;
  return Math.min(100, Math.round((colFinderIndexedCount.value / colFinderTargetCount.value) * 100));
});

const typeConflictGroups = computed<TypeConflictGroup[]>(() => {
  const byName = new Map<string, Map<string, { dataType: string; tables: Set<string> }>>();
  for (const col of indexedColumns.value) {
    if (!col.normType) continue;
    let typeMap = byName.get(col.nameLower);
    if (!typeMap) {
      typeMap = new Map();
      byName.set(col.nameLower, typeMap);
    }
    let variant = typeMap.get(col.normType);
    if (!variant) {
      variant = { dataType: col.dataType, tables: new Set() };
      typeMap.set(col.normType, variant);
    }
    variant.tables.add(col.table);
  }
  const conflicts: TypeConflictGroup[] = [];
  for (const [name, typeMap] of byName.entries()) {
    if (typeMap.size < 2) continue;
    const allTables = new Set<string>();
    const variants = Array.from(typeMap.entries())
      .map(([normType, entry]) => {
        const sortedTables = Array.from(entry.tables).sort((a, b) => a.localeCompare(b));
        for (const tbl of sortedTables) allTables.add(tbl);
        return { dataType: entry.dataType, normType, tables: sortedTables };
      })
      .sort((a, b) => b.tables.length - a.tables.length || a.dataType.localeCompare(b.dataType));
    if (allTables.size < 2) continue;
    conflicts.push({
      name,
      totalTables: allTables.size,
      distinctTypes: variants.length,
      variants,
    });
  }
  return conflicts.sort(
    (a, b) =>
      b.distinctTypes - a.distinctTypes ||
      b.totalTables - a.totalTables ||
      a.name.localeCompare(b.name),
  );
});

const typeConflictTotalDefs = computed(() =>
  typeConflictGroups.value.reduce((acc, g) => acc + g.variants.reduce((sum, v) => sum + v.tables.length, 0), 0),
);

function cancelColFinderScan(): void {
  colFinderRunId += 1;
  colFinderIndexing.value = false;
}

async function indexColumnsForFinder(scanAll = false, resetCache = false): Promise<void> {
  const root = projectRoot.value;
  if (!root || !tables.value.length) return;
  const runId = (colFinderRunId += 1);
  if (resetCache) {
    colFinderCache.value = {};
  }
  const targetList = scanAll ? tables.value : tables.value.slice(0, COL_FINDER_CAP);
  colFinderTargetCount.value = targetList.length;
  const cacheSnapshot = resetCache ? {} : { ...colFinderCache.value };
  const missing = targetList.filter((tbl) => !(tbl.name in cacheSnapshot));
  colFinderIndexedCount.value = targetList.length - missing.length;
  if (!missing.length) {
    colFinderIndexing.value = false;
    return;
  }
  colFinderIndexing.value = true;
  try {
    for (let i = 0; i < missing.length; i += COL_FINDER_BATCH) {
      if (runId !== colFinderRunId) return;
      const batch = missing.slice(i, i + COL_FINDER_BATCH);
      const settled = await Promise.allSettled(
        batch.map((tbl) => tableDetail(root, tbl.name, false)),
      );
      if (runId !== colFinderRunId) return;
      for (let j = 0; j < batch.length; j += 1) {
        const res = settled[j];
        if (res.status === "fulfilled") {
          cacheSnapshot[batch[j].name] = res.value.columns ?? [];
        } else {
          cacheSnapshot[batch[j].name] = [];
        }
      }
      colFinderCache.value = { ...cacheSnapshot };
      colFinderIndexedCount.value = Math.min(targetList.length, colFinderIndexedCount.value + batch.length);
    }
  } finally {
    if (runId === colFinderRunId) {
      colFinderIndexing.value = false;
    }
  }
}

function openColFinder(): void {
  if (!overview.value?.ready || !tables.value.length) return;
  colFinderOpen.value = true;
  if (Object.keys(colFinderCache.value).length === 0) {
    void indexColumnsForFinder(false, false);
  }
}

function openFieldFromOverview(tableName: string, columnName?: string): void {
  if (columnName) {
    try {
      localStorage.setItem("dbcanon.v3.tableFocus", JSON.stringify({ table: tableName, column: columnName }));
    } catch {
      return;
    }
  }
  void openTable(tableName);
}

function jumpToTableFromFinder(tableName: string, columnName?: string): void {
  cancelColFinderScan();
  colFinderOpen.value = false;
  openFieldFromOverview(tableName, columnName);
}

async function copyTypeConflictReport(): Promise<void> {
  const conflicts = typeConflictGroups.value;
  if (!conflicts.length) return;
  const stamp = new Date().toISOString().slice(0, 10);
  const connLabel = activeConnection.value?.name || "default";
  const lines = [
    `# Cross-Table Type Conflict Audit (${connLabel}, ${stamp})`,
    "",
    `- Indexed tables: ${colFinderIndexedCount.value} / ${tables.value.length}`,
    `- Conflict groups: ${conflicts.length}`,
    "",
    "| Column | Distinct Types | Tables | Breakdown |",
    "| --- | --- | --- | --- |",
    ...conflicts.map((group) => {
      const breakdown = group.variants
        .map((v) => `\`${v.dataType}\` (${v.tables.length}: ${v.tables.slice(0, 5).join(", ")}${v.tables.length > 5 ? ", …" : ""})`)
        .join("; ");
      return `| \`${group.name}\` | ${group.distinctTypes} | ${group.totalTables} | ${breakdown} |`;
    }),
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("ovColFinderConflictReportCopied"));
}

watch(projectRoot, () => {
  cancelColFinderScan();
  colFinderCache.value = {};
  colFinderIndexedCount.value = 0;
  colFinderTargetCount.value = 0;
  colFinderQuery.value = "";
});

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function slugFileToken(raw: string): string {
  return raw
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "") || "db";
}

function exportExecutiveHtmlReport(): void {
  if (!overview.value?.ready) return;
  const zh = state.lang === "zh";
  const stamp = new Date().toISOString().slice(0, 10);
  const connName = activeConnection.value?.name || "dbcanon";
  const dbType = overview.value.db_type || "database";
  const fileName = `dbcanon-governance-report-${slugFileToken(connName)}-${stamp}.html`;
  const allTables = tables.value;
  const totalTables = counts.value?.tables ?? allTables.length;
  const totalViews = counts.value?.views ?? 0;
  const avgCov = coveragePct.value.toFixed(1);
  const highCovCount = tierCounts.value.high;
  const govPct = maturityGovernedPct.value.toFixed(1);
  const openIssues = counts.value?.issues ?? 0;
  const layers = layerStats.value;
  const maxLayerCount = Math.max(1, ...layers.map((item) => item.count));
  const svgBars = layers
    .map((item, index) => {
      const y = 18 + index * 40;
      const barW = Math.round((item.count / maxLayerCount) * 340);
      const fill = item.avgCov >= 80 ? "#10b981" : item.avgCov >= 50 ? "#f59e0b" : "#ef4444";
      return `<g transform="translate(0,${y})">` +
        `<text x="0" y="16" class="svg-lbl">${escapeHtml(item.label)}</text>` +
        `<rect x="86" y="2" width="340" height="20" rx="10" class="svg-track" />` +
        `<rect x="86" y="2" width="${barW}" height="20" rx="10" fill="${fill}" />` +
        `<text x="438" y="16" class="svg-val">${item.count} · ${item.avgCov.toFixed(1)}%</text>` +
        `</g>`;
    })
    .join("");
  const topUnderDoc = [...allTables]
    .filter((tbl) => tbl.missing_count > 0)
    .sort((a, b) => b.missing_count - a.missing_count || tableCoverage(a) - tableCoverage(b))
    .slice(0, 15);
  const underDocRows = topUnderDoc
    .map((tbl) => {
      const cov = tableCoverage(tbl);
      const cls = cov >= 80 ? "ok" : cov >= 50 ? "warn" : "bad";
      return `<tr><td class="mono">${escapeHtml(tbl.name)}</td><td>${escapeHtml(tbl.schema)}</td><td>${tbl.column_count}</td><td class="bad">${tbl.missing_count}</td><td><span class="pill ${cls}">${cov.toFixed(1)}%</span></td><td>${escapeHtml(tbl.owner ?? "—")}</td></tr>`;
    })
    .join("");
  const inventoryRows = allTables
    .map((tbl) => {
      const cov = tableCoverage(tbl);
      const layer = layerKeyOf(tbl.name);
      const cls = cov >= 80 ? "ok" : cov >= 50 ? "warn" : "bad";
      return `<tr data-layer="${layer}" data-search="${escapeHtml(`${tbl.name} ${tbl.schema} ${tbl.owner ?? ""} ${tbl.comment ?? ""}`.toLowerCase())}">` +
        `<td class="mono">${escapeHtml(tbl.name)}</td>` +
        `<td>${escapeHtml(layer === "OTHER" ? (zh ? "其他" : "Other") : layer)}</td>` +
        `<td>${escapeHtml(tbl.schema)}</td>` +
        `<td>${tbl.column_count}</td>` +
        `<td>${tbl.missing_count}</td>` +
        `<td><span class="pill ${cls}">${cov.toFixed(1)}%</span></td>` +
        `<td>${escapeHtml(tbl.security_level ?? "—")}</td>` +
        `<td>${escapeHtml(tbl.owner ?? "—")}</td>` +
        `<td>${escapeHtml(tbl.comment ?? "—")}</td>` +
        `</tr>`;
    })
    .join("");

  const labels = {
    title: zh ? "dbcanon 数据治理执行报告" : "dbcanon Executive Governance Report",
    meta: zh ? `数据源：${connName} (${dbType}) · 生成日期：${stamp}` : `Connection: ${connName} (${dbType}) · Generated: ${stamp}`,
    kpiTables: zh ? "表总数" : "Total Tables",
    kpiViews: zh ? `含 ${totalViews} 个视图` : `${totalViews} views included`,
    kpiCov: zh ? "平均注释覆盖率" : "Avg Comment Coverage",
    kpiHigh: zh ? "高覆盖表 (≥90%)" : "High-Coverage (≥90%)",
    kpiGov: zh ? "已治理表占比" : "Governed Ratio",
    kpiIssues: zh ? `待处理问题 ${openIssues}` : `${openIssues} open issues`,
    layerTitle: zh ? "数仓分层分布 (ODS / DWD / DWS / ADS / 其他)" : "Warehouse Layer Distribution",
    layerSub: zh ? "表数量与平均注释覆盖率（绿色 ≥80%，琥珀 ≥50%，红色 <50%）" : "Table count and avg comment coverage (green ≥80%, amber ≥50%, red <50%)",
    underTitle: zh ? "Top 15 急需补全注释表" : "Top 15 Under-Documented Priority Tables",
    underEmpty: zh ? "所有表字段注释均已完整！" : "All tables are fully documented!",
    invTitle: zh ? "全量数据表清单" : "Full Table Inventory",
    searchPh: zh ? "搜索表名、Schema、负责人或注释…" : "Search table, schema, owner, or comment…",
    allLayers: zh ? "全部" : "All",
    otherLayer: zh ? "其他" : "Other",
    colTable: zh ? "表名" : "Table",
    colLayer: zh ? "层级" : "Layer",
    colSchema: "Schema",
    colCols: zh ? "字段" : "Cols",
    colMiss: zh ? "缺注释" : "Missing",
    colCov: zh ? "覆盖率" : "Coverage",
    colSec: zh ? "密级" : "Level",
    colOwner: zh ? "负责人" : "Owner",
    colComment: zh ? "表说明" : "Comment",
    footer: zh ? "由 dbcanon 离线生成 · 零外部依赖" : "Generated offline by dbcanon · Zero external dependencies",
  };

  const html = `<!DOCTYPE html>
<html lang="${zh ? "zh-CN" : "en"}">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>${escapeHtml(labels.title)} - ${escapeHtml(connName)}</title>
<style>
:root{color-scheme:light dark;--bg:#f5f5f7;--card:rgba(255,255,255,0.82);--text:#1d1d1f;--muted:#6e6e73;--line:rgba(0,0,0,0.08);--accent:#0071e3;--ok:#047857;--ok-bg:#d1fae5;--warn:#b45309;--warn-bg:#fef3c7;--bad:#b91c1c;--bad-bg:#fee2e2;--track:#e5e7eb}
@media(prefers-color-scheme:dark){:root{--bg:#0f1115;--card:rgba(28,31,38,0.86);--text:#f5f5f7;--muted:#a1a1aa;--line:rgba(255,255,255,0.12);--accent:#3b82f6;--ok:#6ee7b7;--ok-bg:rgba(16,185,129,0.18);--warn:#fcd34d;--warn-bg:rgba(245,158,11,0.18);--bad:#fca5a5;--bad-bg:rgba(239,68,68,0.18);--track:#27272a}}
*{box-sizing:border-box}
body{margin:0;padding:28px 20px 48px;font-family:-apple-system,BlinkMacSystemFont,"SF Pro Text","Segoe UI",Roboto,sans-serif;background:var(--bg);color:var(--text);line-height:1.45}
.wrap{max-width:1180px;margin:0 auto;display:flex;flex-direction:column;gap:20px}
.card{background:var(--card);border:1px solid var(--line);border-radius:16px;padding:20px 22px;backdrop-filter:blur(16px)}
h1{margin:0;font-size:24px;letter-spacing:-0.02em}
h2{margin:0 0 12px;font-size:16px;letter-spacing:-0.01em}
.sub{margin:4px 0 0;font-size:13px;color:var(--muted)}
.kpis{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:14px}
.kpi-lbl{font-size:12px;color:var(--muted)}
.kpi-val{font-size:28px;font-weight:700;margin-top:6px;font-variant-numeric:tabular-nums}
.kpi-note{font-size:12px;color:var(--muted);margin-top:4px}
.svg-wrap{width:100%;overflow-x:auto}
.svg-lbl{fill:var(--text);font-size:12px;font-weight:600;font-family:ui-monospace,SFMono-Regular,Menlo,monospace}
.svg-track{fill:var(--track)}
.svg-val{fill:var(--muted);font-size:12px;font-variant-numeric:tabular-nums}
.toolbar{display:flex;flex-wrap:wrap;gap:8px;align-items:center;margin-bottom:12px}
input[type=search]{flex:1 1 240px;padding:8px 12px;border-radius:10px;border:1px solid var(--line);background:transparent;color:var(--text);font-size:13px}
.chip{padding:6px 12px;border-radius:999px;border:1px solid var(--line);background:transparent;color:var(--text);font-size:12px;cursor:pointer}
.chip.active{background:var(--accent);border-color:var(--accent);color:#fff}
.twrap{overflow-x:auto}
table{width:100%;border-collapse:collapse;font-size:13px}
th,td{padding:9px 10px;border-bottom:1px solid var(--line);text-align:left;vertical-align:middle}
th{font-size:12px;color:var(--muted);font-weight:600;white-space:nowrap}
.mono{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:12px}
.pill{display:inline-block;padding:2px 8px;border-radius:999px;font-size:11px;font-weight:600;font-variant-numeric:tabular-nums}
.pill.ok{background:var(--ok-bg);color:var(--ok)}
.pill.warn{background:var(--warn-bg);color:var(--warn)}
.pill.bad{background:var(--bad-bg);color:var(--bad)}
td.bad{color:var(--bad);font-weight:600}
footer{text-align:center;font-size:12px;color:var(--muted);margin-top:8px}
@media(max-width:860px){.kpis{grid-template-columns:repeat(2,minmax(0,1fr))}}
</style>
</head>
<body>
<main class="wrap">
<header class="card">
<h1>${escapeHtml(labels.title)}</h1>
<p class="sub">${escapeHtml(labels.meta)}</p>
</header>
<section class="kpis">
<div class="card"><div class="kpi-lbl">${escapeHtml(labels.kpiTables)}</div><div class="kpi-val">${totalTables}</div><div class="kpi-note">${escapeHtml(labels.kpiViews)}</div></div>
<div class="card"><div class="kpi-lbl">${escapeHtml(labels.kpiCov)}</div><div class="kpi-val">${avgCov}%</div><div class="kpi-note">${escapeHtml(labels.kpiIssues)}</div></div>
<div class="card"><div class="kpi-lbl">${escapeHtml(labels.kpiHigh)}</div><div class="kpi-val">${highCovCount}</div><div class="kpi-note">${allTables.length ? ((highCovCount / allTables.length) * 100).toFixed(1) : "0.0"}%</div></div>
<div class="card"><div class="kpi-lbl">${escapeHtml(labels.kpiGov)}</div><div class="kpi-val">${govPct}%</div><div class="kpi-note">${escapeHtml(connName)}</div></div>
</section>
<section class="card">
<h2>${escapeHtml(labels.layerTitle)}</h2>
<p class="sub" style="margin-bottom:10px">${escapeHtml(labels.layerSub)}</p>
<div class="svg-wrap">
<svg viewBox="0 0 560 ${Math.max(120, layers.length * 40 + 24)}" width="100%" height="${Math.max(120, layers.length * 40 + 24)}" role="img" aria-label="${escapeHtml(labels.layerTitle)}">
${svgBars}
</svg>
</div>
</section>
<section class="card">
<h2>${escapeHtml(labels.underTitle)}</h2>
${topUnderDoc.length ? `<div class="twrap"><table><thead><tr><th>${escapeHtml(labels.colTable)}</th><th>${escapeHtml(labels.colSchema)}</th><th>${escapeHtml(labels.colCols)}</th><th>${escapeHtml(labels.colMiss)}</th><th>${escapeHtml(labels.colCov)}</th><th>${escapeHtml(labels.colOwner)}</th></tr></thead><tbody>${underDocRows}</tbody></table></div>` : `<p class="sub">${escapeHtml(labels.underEmpty)}</p>`}
</section>
<section class="card">
<h2>${escapeHtml(labels.invTitle)} (<span id="inv-count">${allTables.length}</span>)</h2>
<div class="toolbar">
<input id="inv-search" type="search" placeholder="${escapeHtml(labels.searchPh)}" />
<button type="button" class="chip active" data-layer="ALL">${escapeHtml(labels.allLayers)}</button>
<button type="button" class="chip" data-layer="ODS">ODS</button>
<button type="button" class="chip" data-layer="DWD">DWD</button>
<button type="button" class="chip" data-layer="DWS">DWS</button>
<button type="button" class="chip" data-layer="ADS">ADS</button>
<button type="button" class="chip" data-layer="OTHER">${escapeHtml(labels.otherLayer)}</button>
</div>
<div class="twrap">
<table>
<thead><tr><th>${escapeHtml(labels.colTable)}</th><th>${escapeHtml(labels.colLayer)}</th><th>${escapeHtml(labels.colSchema)}</th><th>${escapeHtml(labels.colCols)}</th><th>${escapeHtml(labels.colMiss)}</th><th>${escapeHtml(labels.colCov)}</th><th>${escapeHtml(labels.colSec)}</th><th>${escapeHtml(labels.colOwner)}</th><th>${escapeHtml(labels.colComment)}</th></tr></thead>
<tbody id="inv-body">${inventoryRows}</tbody>
</table>
</div>
</section>
<footer>${escapeHtml(labels.footer)}</footer>
</main>
<${"script"}>
(function(){
var q=document.getElementById("inv-search");
var body=document.getElementById("inv-body");
var count=document.getElementById("inv-count");
var chips=Array.prototype.slice.call(document.querySelectorAll(".chip"));
var activeLayer="ALL";
function apply(){
var needle=(q.value||"").trim().toLowerCase();
var rows=body.querySelectorAll("tr");
var shown=0;
for(var i=0;i<rows.length;i++){
var r=rows[i];
var okL=activeLayer==="ALL"||r.getAttribute("data-layer")===activeLayer;
var okQ=!needle||(r.getAttribute("data-search")||"").indexOf(needle)!==-1;
var show=okL&&okQ;
r.style.display=show?"":"none";
if(show)shown++;
}
count.textContent=String(shown);
}
q.addEventListener("input",apply);
for(var c=0;c<chips.length;c++){
chips[c].addEventListener("click",function(){
activeLayer=this.getAttribute("data-layer")||"ALL";
for(var k=0;k<chips.length;k++)chips[k].classList.remove("active");
this.classList.add("active");
apply();
});
}
})();
<\/script>
</body>
</html>`;

  downloadBlob(new Blob([html], { type: "text/html;charset=utf-8" }), fileName);
  toast(t("ovExportHtmlDone", fileName));
}
</script>

<template>
  <div class="canvas-container fluid-wide ov-page">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("dossierTitle") }}</h1>
        <p class="page-subtitle">{{ t("dossierDesc") }}</p>
      </div>
      <div v-if="overview && overview.ready && tables.length > 0" class="ov-header-actions">
        <button
          type="button"
          class="dc-btn dc-btn--sm dc-btn--ghost"
          :class="{ 'is-active': insightsOpen }"
          :aria-expanded="insightsOpen"
          @click="insightsOpen = !insightsOpen"
        >
          <Icon name="barChart" :size="13" />
          <span>{{ insightsOpen ? t("ovInsightsHide") : t("ovInsightsShow") }}</span>
        </button>
        <button type="button" class="dc-btn dc-btn--sm" @click="openColFinder()">
          <Icon name="search" :size="13" />
          <span>{{ t("ovColFinderBtn") }}</span>
        </button>
        <button type="button" class="dc-btn dc-btn--sm dc-btn--primary" @click="exportExecutiveHtmlReport()">
          <Icon name="export" :size="13" />
          <span>{{ t("ovExportHtmlBtn") }}</span>
        </button>
      </div>
    </div>

    <div v-if="!activeConnection" class="setup-grid overview-page-gap">
      <div class="well overview-well-pad">
        <h2 class="section-title">{{ t("emptyTitle") }}</h2>
        <p class="section-note">{{ t("emptyHint") }}</p>
        <div class="overview-row-actions">
          <button class="dc-btn dc-btn--primary" @click="state.connEditId = ''; state.connOpen = true">{{ t("emptyConnect") }}</button>
          <button class="dc-btn" :disabled="state.busy !== ''" @click="runDemoWorkspace()">{{ state.lang === "en" ? "Try Built-in Warehouse Demo" : "一键体验内置数仓 Demo" }}</button>
          <button class="dc-btn" @click="runDemo()">{{ t("emptyDemo") }}</button>
        </div>
        <div class="onboarding-steps">
          <div><span class="onboarding-step">1</span><span>{{ t("onboardingStep1") }}</span></div>
          <div><span class="onboarding-step">2</span><span>{{ t("onboardingStep2") }}</span></div>
          <div><span class="onboarding-step">3</span><span>{{ t("onboardingStep3") }}</span></div>
        </div>
      </div>
    </div>

    <div v-else-if="overviewLoading" class="section-note overview-loading">{{ t("loading") }}</div>

    <div v-else-if="overviewError" class="well overview-well-pad overview-page-gap">
      <ErrorBanner :summary="overviewError" />
      <div class="overview-row-actions">
        <button class="dc-btn dc-btn--primary" @click="loadOverview()">{{ t("retry") }}</button>
      </div>
    </div>

    <div v-else-if="overview && !overview.ready" class="well overview-well-pad overview-page-gap">
      <h2 class="section-title">{{ t("emptyNotScannedTitle") }}</h2>
      <p class="section-note">{{ overview.message }}</p>
      <div class="overview-row-actions">
        <button class="dc-btn dc-btn--primary" :disabled="state.busy !== ''" @click="runScan()">{{ t("scan") }}</button>
      </div>
    </div>

    <template v-if="overview && overview.ready">
      <section v-if="gateReport" class="gate-strip" :class="gateReport.passed ? 'passed' : 'failed'" :title="t('gateHint')">
        <div class="gate-lead">
          <span class="gate-dot"></span>
          <strong class="gate-title">{{ gateReport.passed ? t("gatePassed") : t("gateFailed") }}</strong>
          <span v-if="!gateReport.passed" class="gate-ratio tabular">{{ failedChecks.length }} / {{ gateChecks.length }}</span>
        </div>
        <ul class="gate-checks">
          <li
            v-for="check in gateChecks"
            :key="check.id"
            class="gate-check"
            :class="check.passed ? 'is-pass' : 'is-fail'"
            :role="!check.passed ? 'button' : undefined"
            :tabindex="!check.passed ? 0 : undefined"
            @click="!check.passed && routeGateCheck(check.id)"
            @keydown.enter.prevent="!check.passed && routeGateCheck(check.id)"
          >
            <span class="gate-check-label">{{ gateCheckName(check) }}</span> <span class="gate-check-value tabular">{{ gateCheckValue(check) }}</span>
          </li>
        </ul>
      </section>

      <section class="overview-summary">
        <div class="ov-cockpit">
          <div class="ov-maturity-card">
            <div class="ov-maturity-head">
              <div>
                <span class="ov-label">{{ t("ovMaturityTitle") }}</span>
                <div class="ov-maturity-score-row">
                  <span class="ov-big tabular">{{ coveragePct.toFixed(1) }}<span class="ov-pct">%</span></span>
                  <span class="ov-lead-note tabular">{{ counts?.covered_fields ?? 0 }} / {{ counts?.fields ?? 0 }} {{ t("ledgerFields") }}</span>
                </div>
                <div v-if="rawCommentPct !== null && rawCommentFields !== null" class="ov-maturity-explain tabular">
                  <span>{{ t("ovMaturityRawNote", rawCommentPct, rawCommentFields) }}</span>
                  <span v-if="coverageDeltaPct > 0" class="ov-maturity-delta">{{ t("ovMaturityDelta", coverageDeltaPct) }}</span>
                </div>
              </div>
            </div>

            <div v-if="statusDist.total > 0" class="ov-maturity-bar" role="img" :aria-label="t('ovMaturityTitle')">
              <span class="ov-dist-seg is-confirmed" :style="{ width: `${distShare(statusDist.confirmed)}%` }"></span>
              <span class="ov-dist-seg is-commented" :style="{ width: `${distShare(statusDist.commented)}%` }"></span>
              <span class="ov-dist-seg is-missing" :style="{ width: `${distShare(statusDist.missing)}%` }"></span>
            </div>

            <div v-if="statusDist.total > 0" class="ov-maturity-pills">
              <button type="button" class="ov-maturity-pill" @click="jumpDictionary('confirmed')">
                <span class="ov-dot is-confirmed"></span>
                <span class="ov-mp-label">{{ t("ovMaturityConfirmed") }}</span>
                <strong class="ov-mp-val tabular">{{ statusDist.confirmed }}</strong>
                <span class="ov-mp-pct tabular">{{ distShare(statusDist.confirmed).toFixed(1) }}%</span>
              </button>
              <button type="button" class="ov-maturity-pill" :title="t('ovMaturityPrefillTitle')" @click="jumpDictionary('prefill')">
                <span class="ov-dot is-commented"></span>
                <span class="ov-mp-label">{{ t("ovMaturityPrefill") }}</span>
                <strong class="ov-mp-val tabular">{{ statusDist.commented }}</strong>
                <span class="ov-mp-pct tabular">{{ distShare(statusDist.commented).toFixed(1) }}%</span>
              </button>
              <button type="button" class="ov-maturity-pill" @click="jumpDictionary('missing')">
                <span class="ov-dot is-missing"></span>
                <span class="ov-mp-label">{{ t("ovMaturityMissing") }}</span>
                <strong class="ov-mp-val tabular">{{ statusDist.missing }}</strong>
                <span class="ov-mp-pct tabular">{{ distShare(statusDist.missing).toFixed(1) }}%</span>
              </button>
            </div>
          </div>

          <div class="ov-kpi-stack">
            <div class="ov-kpi-tile">
              <span class="ov-label">{{ t("kpiObjects") }}</span>
              <span class="ov-value tabular">{{ objectTotal }}</span>
              <span class="ov-note">{{ t("kpiTables", counts?.tables ?? 0) }} · {{ t("kpiViews", counts?.views ?? 0) }}</span>
            </div>

            <button type="button" class="ov-kpi-tile ov-kpi-tile--interactive" @click="go('issues')">
              <div class="ov-kpi-tile-head">
                <span class="ov-label">{{ t("overviewLedgerPending") }}</span>
                <Icon name="chevronRight" :size="12" />
              </div>
              <span class="ov-value is-pending tabular">{{ counts?.issues ?? 0 }}</span>
              <span class="ov-note">{{ t("overviewLedgerPendingValue", pendingGroups, counts?.issues ?? 0) }}</span>
            </button>

            <div class="ov-kpi-tile ov-kpi-tile--trend">
              <div class="ov-kpi-tile-head">
                <span class="ov-label">{{ t("ovTrendTitle") }}</span>
                <span
                  v-if="ledgerDelta !== null"
                  class="ov-delta"
                  :class="ledgerDelta >= 0 ? 'is-up' : 'is-down'"
                >{{ t("ledgerDelta", ledgerDelta >= 0 ? `+${ledgerDelta}` : `${ledgerDelta}`) }}</span>
              </div>
              <svg
                v-if="ledgerSpark"
                class="ledger-spark"
                viewBox="0 0 132 30"
                role="img"
                :aria-label="t('ledgerTitle')"
              >
                <polyline :points="ledgerSpark" fill="none" stroke="currentColor" stroke-width="1.8" />
              </svg>
              <div class="ov-trend-foot">
                <span class="ov-note">{{ ledgerLatest ? t("ledgerPoints", ledger.length) : t("ovNoTrend") }}</span>
                <button v-if="ledgerLatest" class="dc-btn dc-btn--sm dc-btn--ghost ov-progress-btn" @click="go('patrol')">
                  {{ t("ledgerGoPatrol") }}
                </button>
              </div>
            </div>
          </div>
        </div>

        <div class="next-action-bar">
          <div class="next-action-main">
            <span class="next-action-title">{{ t("overviewNextAction") }}</span>
            <span id="overview-next-hint" class="next-action-note">{{ t(nextTask.hint) }}</span>
            <span v-if="workload" class="ov-note" :title="t('workloadHint')">
              {{ t("workloadLine", workload.decide + workload.prefill, workload.none) }}
            </span>
          </div>
          <div class="next-action-actions">
            <button
              class="dc-btn dc-btn--primary"
              aria-describedby="overview-next-hint"
              @click="nextTask.action()"
            >
              {{ t(nextTask.key, nextTask.value) }}
            </button>
            <button
              v-if="draftsPending > 0"
              class="dc-btn dc-btn--sm"
              :disabled="acceptingDrafts"
              @click="openDraftConfirm()"
            >
              {{ t("aiDraftAcceptAll", draftsPending) }}
            </button>
            <button
              class="dc-btn dc-btn--sm dc-btn--ghost"
              :disabled="draftingProject"
              :title="t('aiDraftProjectHint')"
              @click="draftForProject()"
            >
              {{ draftingProject ? t("aiDrafting") : t("aiDraftProjectButton") }}
            </button>
          </div>
        </div>

      </section>

      <div v-if="insightsOpen" class="ov-insights-panel">
        <div class="ov-four-axis-strip" role="region" :aria-label="t('ovStripTitle')">
          <div class="ov-axis-item">
            <div class="ov-axis-head">
              <span class="ov-axis-label">{{ t("ovStripCommentCov") }}</span>
              <strong class="ov-axis-val tabular">{{ coveragePct.toFixed(1) }}%</strong>
            </div>
            <span class="dc-bar"><span class="dc-bar__fill dc-bar__fill--ok" :style="{ width: `${Math.min(100, coveragePct)}%` }"></span></span>
          </div>
          <div class="ov-axis-item">
            <div class="ov-axis-head">
              <span class="ov-axis-label">{{ t("ovStripHighCov") }}</span>
              <strong class="ov-axis-val tabular">{{ maturityHighCovPct.toFixed(1) }}%</strong>
            </div>
            <span class="dc-bar"><span class="dc-bar__fill dc-bar__fill--ok" :style="{ width: `${Math.min(100, maturityHighCovPct)}%` }"></span></span>
          </div>
          <div class="ov-axis-item">
            <div class="ov-axis-head">
              <span class="ov-axis-label">{{ t("ovStripGoverned") }}</span>
              <strong class="ov-axis-val tabular">{{ maturityGovernedPct.toFixed(1) }}%</strong>
            </div>
            <span class="dc-bar"><span class="dc-bar__fill dc-bar__fill--warn" :style="{ width: `${Math.min(100, maturityGovernedPct)}%` }"></span></span>
          </div>
          <div class="ov-axis-item">
            <div class="ov-axis-head">
              <span class="ov-axis-label">{{ t("ovStripPinnedCore") }}</span>
              <strong class="ov-axis-val tabular">{{ pinnedCount }} / {{ tables.length }}</strong>
            </div>
            <span class="dc-bar"><span class="dc-bar__fill ov-axis-fill-brand" :style="{ width: `${tables.length ? Math.min(100, (pinnedCount / tables.length) * 100) : 0}%` }"></span></span>
          </div>
        </div>

        <section v-if="scorecard" class="ov-scorecard" :aria-label="t('scTitle')">
          <div class="ov-scorecard-total">
            <span class="ov-label">{{ t("scTitle") }}</span>
            <div class="ov-scorecard-total-row">
              <strong class="ov-scorecard-big tabular" :class="`tone-${scoreToneOf(scorecard.total)}`">{{ Math.round(scorecard.total) }}</strong>
              <span class="ov-scorecard-denom tabular">/ 100</span>
            </div>
            <span class="ov-scorecard-hint">{{ t("scJumpHint") }}</span>
          </div>
          <div class="ov-scorecard-grid">
            <button
              v-for="dim in scorecard.dimensions"
              :key="dim.key"
              type="button"
              class="ov-scorecard-dim"
              :title="dim.detail"
              @click="routeScorecardDim(dim.key)"
            >
              <div class="ov-scorecard-dim-top">
                <span class="ov-scorecard-dim-label">{{ t(scorecardDimI18nKey(dim.key)) }}</span>
                <strong class="ov-scorecard-dim-val tabular" :class="`tone-${scoreToneOf(dim.score)}`">{{ Math.round(dim.score) }}</strong>
              </div>
              <div class="ov-scorecard-bar">
                <span class="ov-scorecard-fill" :class="`tone-${scoreToneOf(dim.score)}`" :style="{ width: `${Math.max(0, Math.min(100, dim.score))}%` }"></span>
              </div>
            </button>
          </div>
        </section>

        <section v-if="aiReadiness || finopsReport" class="ov-ent-row" :aria-label="t('entRowTitle')">
          <div class="ov-ent-summary">
            <span class="ov-label">{{ t("entRowTitle") }}</span>
            <div class="ov-ent-metrics">
              <span v-if="aiReadiness" class="ov-ent-chip tabular" :class="`tone-${scoreToneOf(aiReadiness.score)}`">
                {{ t("entAiScoreLabel") }} <strong>{{ aiReadiness.score }}</strong>/100 ({{ t("entAiGradeLabel", aiReadiness.grade) }})
              </span>
              <span v-if="finopsReport" class="ov-ent-chip tabular">
                {{ t("entFinopsDomainsLabel", finopsReport.by_domain.length) }}
              </span>
            </div>
            <button
              type="button"
              class="dc-btn dc-btn--sm"
              :disabled="complianceBusy"
              @click="runComplianceCheck()"
            >
              {{ complianceBusy ? t("entComplianceChecking") : t("entComplianceCheckBtn") }}
            </button>
          </div>
          <div v-if="complianceOpen" class="ov-ent-packs">
            <span v-if="complianceError" class="ov-ent-error">{{ complianceError }}</span>
            <span v-else-if="!complianceBusy && !complianceReports.length" class="section-note">{{ t("entComplianceEmpty") }}</span>
            <span
              v-for="rep in complianceReports"
              :key="rep.pack_id"
              class="ov-ent-pack-pill tabular"
              :class="rep.fail_count > 0 ? 'is-danger' : rep.partial_count > 0 ? 'is-warn' : 'is-ok'"
              :title="rep.summary"
            >
              <strong>{{ rep.pack_name }}</strong> {{ Math.round(rep.coverage_pct) }}%
            </span>
          </div>
        </section>

        <section v-if="warehouseAudit" class="ov-wh-card" :aria-label="t('whTitle')">
          <div class="ov-wh-head">
            <div class="ov-wh-title-row">
              <span class="ov-label">{{ t("whTitle") }}</span>
              <span
                class="ov-wh-chip tabular"
                :class="warehouseAudit.layer_violations.length ? 'is-danger' : 'is-ok'"
              >
                {{ warehouseAudit.layer_violations.length ? t("whViolationsCount", warehouseAudit.layer_violations.length) : t("whNoViolations") }}
              </span>
              <span v-if="warehouseAudit.cycle_paths.length" class="ov-wh-chip is-danger tabular">
                {{ t("whCyclesCount", warehouseAudit.cycle_paths.length) }}
              </span>
              <span v-if="warehouseAudit.orphan_tables.length" class="ov-wh-chip is-warn tabular">
                {{ t("whOrphansCount", warehouseAudit.orphan_tables.length) }}
              </span>
              <span class="ov-wh-chip tabular" :class="warehouseAudit.hop_depth_risk ? 'is-warn' : ''">
                {{ t("whMaxHopLabel", warehouseAudit.max_hop_depth) }}
              </span>
              <span v-if="warehouseAudit.unlayered_tables.length" class="ov-wh-chip tabular">
                {{ t("whUnlayeredLabel", warehouseAudit.unlayered_tables.length) }}
              </span>
            </div>
            <button type="button" class="dc-btn dc-btn--sm dc-btn--ghost" @click="warehouseOpen = !warehouseOpen">
              <span>{{ warehouseOpen ? t("whToggleCollapse") : t("whToggleExpand") }}</span>
            </button>
          </div>

          <div v-if="warehouseOpen" class="ov-wh-body">
            <div v-if="!hasWarehouseData" class="section-note" style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
              <span>{{ t("whNotConfigured") }}</span>
              <button type="button" class="dc-btn dc-btn--xs" @click="go('issues')">
                {{ state.lang === "en" ? "Configure standards" : "前往配置数仓标准" }}
              </button>
            </div>
            <template v-else>
              <SegmentedTabs v-model="warehouseTab" :items="warehouseTabItems" size="sm" :aria-label="t('whTitle')" />
              <div v-if="warehouseTab === 'layers'" class="table-wrap ov-wh-table-wrap">
                <table class="precision-table ov-wh-table">
                  <thead>
                    <tr>
                      <th>{{ t("whColLayer") }}</th>
                      <th class="is-num">{{ t("whColTables") }}</th>
                      <th class="is-num">{{ t("whColColumns") }}</th>
                      <th class="is-num">{{ t("whColCommentRate") }}</th>
                      <th class="is-num">{{ t("whColViolations") }}</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="row in warehouseAudit.layer_health" :key="row.layer">
                      <td class="mono">{{ row.layer }}</td>
                      <td class="is-num tabular">{{ row.table_count }}</td>
                      <td class="is-num tabular">{{ row.column_count }}</td>
                      <td class="is-num tabular">{{ row.comment_rate_pct.toFixed(1) }}%</td>
                      <td class="is-num tabular" :class="row.violation_count > 0 ? 'ov-wh-bad' : ''">{{ row.violation_count }}</td>
                    </tr>
                  </tbody>
                </table>
              </div>
              <div v-else>
                <div v-if="!busMatrixPivot.rows.length" class="section-note">{{ t("whMatrixEmpty") }}</div>
                <div v-else class="table-wrap ov-wh-table-wrap">
                  <table class="precision-table ov-wh-table">
                    <thead>
                      <tr>
                        <th>{{ t("whMatrixProcess") }}</th>
                        <th v-for="dim in busMatrixPivot.dimensions" :key="dim" class="mono ov-wh-dim-col">{{ dim }}</th>
                      </tr>
                    </thead>
                    <tbody>
                      <tr v-for="row in busMatrixPivot.rows" :key="row.process">
                        <td class="mono">{{ row.process }}</td>
                        <td v-for="cell in row.cells" :key="cell.dimension" class="ov-wh-cell">
                          <span
                            class="ov-wh-dot"
                            :class="cell.linked ? 'is-linked' : 'is-empty'"
                            :title="cell.linked ? `${t('whMatrixLinked')}${cell.via_column ? ` (${cell.via_column})` : ''}` : t('whMatrixUnlinked')"
                          >
                            {{ cell.linked ? "●" : "·" }}
                          </span>
                        </td>
                      </tr>
                    </tbody>
                  </table>
                </div>
              </div>
            </template>
          </div>
        </section>
      </div>

      <section v-if="postureAudit" class="ov-posture-card">
        <div class="ov-posture-head">
          <div>
            <span class="ov-label">{{ t("ovGovTitle") }}</span>
          </div>
          <div class="ov-posture-pii-stats tabular">
            <span class="ov-pii-stat is-confirmed">{{ t("ovGovPiiConfirmed") }} <strong>{{ postureAudit.confirmed_pii_columns }}</strong></span>
            <span class="ov-pii-stat is-suspected">{{ t("ovGovPiiSuspected") }} <strong>{{ postureAudit.suspected_pii_columns }}</strong></span>
            <span class="ov-pii-stat is-dismissed">{{ t("ovGovPiiDismissed") }} <strong>{{ postureAudit.dismissed_pii_columns }}</strong></span>
            <button
              type="button"
              class="dc-btn dc-btn--xs dc-btn--primary"
              @click="state.piiTriageOpen = true"
            >
              {{ t("piiDrawerOpenBtn") }}
            </button>
          </div>
        </div>

        <div class="ov-posture-levels tabular">
          <span class="ov-sec-pill is-l1">L1 <strong>{{ postureAudit.security_levels.l1 }}</strong></span>
          <span class="ov-sec-pill is-l2">L2 <strong>{{ postureAudit.security_levels.l2 }}</strong></span>
          <span class="ov-sec-pill is-l3">L3 <strong>{{ postureAudit.security_levels.l3 }}</strong></span>
          <span class="ov-sec-pill is-l4">L4 <strong>{{ postureAudit.security_levels.l4 }}</strong></span>
          <span class="ov-sec-pill is-none">{{ t("ovGovUnclassified") }} <strong>{{ postureAudit.security_levels.unclassified }}</strong></span>
        </div>

        <div v-if="postureAudit.unconfirmed_pii.length > 0" class="ov-posture-queue">
          <span class="ov-posture-queue-label">{{ t("ovGovSuspectedTitle") }}</span>
          <div class="ov-posture-chips">
            <button
              v-for="item in postureAudit.unconfirmed_pii.slice(0, 6)"
              :key="item.table + '.' + item.column"
              type="button"
              class="ov-posture-chip is-pii"
              @click="openFieldFromOverview(item.table, item.column)"
            >
              <span class="mono">{{ item.table }}.{{ item.column }}</span>
            </button>
          </div>
        </div>

        <div v-if="postureAudit.unowned_sensitive_tables.length > 0" class="ov-posture-queue">
          <span class="ov-posture-queue-label">{{ t("ovGovUnownedTitle") }}</span>
          <div class="ov-posture-chips">
            <button
              v-for="tbl in postureAudit.unowned_sensitive_tables.slice(0, 6)"
              :key="tbl"
              type="button"
              class="ov-posture-chip is-owner"
              @click="openTable(tbl)"
            >
              <span class="mono">{{ tbl }}</span>
            </button>
          </div>
        </div>

        <div v-if="staleCount > 0" class="ov-posture-drift">
          <span>{{ t("ovGovDriftAlert", staleCount) }}</span>
          <button
            type="button"
            class="dc-btn dc-btn--sm"
            :disabled="posturePruning"
            @click="pruneStaleRules()"
          >
            {{ t("ovGovPruneAction") }}
          </button>
        </div>
        <div v-else class="ov-posture-clean">{{ t("ovGovClean") }}</div>
      </section>

      <SegmentedTabs v-model="tab" :items="tabItems" :aria-label="t('dossierTitle')" />

      <template v-if="tab === 'overview'">
        <section class="ov-layer-map" :aria-label="t('ovLayerMapTitle')">
          <div class="ov-layer-map-head">
            <span class="ov-label">{{ t("ovLayerMapTitle") }}</span>
            <button
              v-if="layerFilter !== 'all'"
              type="button"
              class="dc-btn dc-btn--sm dc-btn--ghost"
              @click="layerFilter = 'all'"
            >
              {{ t("ovLayerMapReset") }}
            </button>
          </div>
          <div class="ov-layer-map-track" role="group" :aria-label="t('ovLayerMapTitle')">
            <template v-for="(item, idx) in layerStats" :key="item.key">
              <button
                type="button"
                class="ov-layer-card"
                :class="{ active: layerFilter === item.key }"
                :aria-pressed="layerFilter === item.key"
                @click="toggleLayerFilter(item.key)"
              >
                <div class="ov-layer-card-top">
                  <span class="ov-layer-card-name">{{ item.label }}</span>
                  <span class="ov-layer-card-count tabular">{{ t("ovLayerMapTables", item.count) }}</span>
                </div>
                <span class="ov-layer-card-meta tabular">{{ t("ovLayerMapAvgCov", item.avgCov.toFixed(1)) }}</span>
                <span class="dc-bar">
                  <span
                    class="dc-bar__fill"
                    :class="item.avgCov >= 80 ? 'dc-bar__fill--ok' : item.avgCov >= 50 ? 'dc-bar__fill--warn' : 'dc-bar__fill--danger'"
                    :style="{ width: `${Math.min(100, item.avgCov)}%` }"
                  ></span>
                </span>
              </button>
              <span v-if="idx < layerStats.length - 1" class="ov-layer-arrow" aria-hidden="true">→</span>
            </template>
          </div>
        </section>

        <div class="ov-workspace-grid">
        <section class="dc-card ov-issues-card">
          <div class="dc-card__head">
            <span class="dc-card__title">{{ t("issueSection") }}</span>
            <span class="dc-card__hint tabular">{{ issueGroups.length }}</span>
            <div class="dc-card__actions">
              <button class="dc-btn dc-btn--sm dc-btn--ghost" @click="go('issues')">{{ t("navIssues") }}</button>
            </div>
          </div>
          <div class="dc-card__body dc-card__body--flush">
            <div v-if="issueGroups.length" class="ov-issue-list">
              <button
                v-for="table in issueGroups"
                :key="table.name"
                type="button"
                class="issue-list-row"
                @click="openTable(table.name)"
              >
                <div class="issue-list-main">
                  <div class="issue-list-title">
                    <span class="issue-count tabular">{{ t("overviewIssueUnit", table.issue_count) }}</span>
                    <strong class="mono">{{ table.name }}</strong>
                    <span class="kind-text">{{ table.kind }}</span>
                  </div>
                  <div class="issue-list-note">{{ table.comment ?? t("tableMissing") }}</div>
                </div>
                <span class="issue-list-chevron" aria-hidden="true">
                  <Icon name="chevronRight" :size="13" />
                </span>
              </button>
            </div>
            <div v-else class="dc-empty">
              <span class="dc-empty__title">{{ t("issueEmpty") }}</span>
            </div>
          </div>
        </section>

        <section class="dc-card ov-objects-card">
          <div class="dc-card__head">
            <span class="dc-card__title">{{ t("objectSection") }}</span>
            <span class="dc-card__hint tabular">{{ filteredTables.length }} / {{ tables.length }}</span>
            <div class="dc-card__actions">
              <div class="dc-search ov-table-search">
                <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
                <input
                  v-model="tableSearchInput"
                  class="dc-input dc-input--sm"
                  type="text"
                  :placeholder="t('searchTables')"
                  :title="t('ovSearchSyntaxHint')"
                />
              </div>
            </div>
          </div>
          <div class="dc-card__body dc-card__body--flush">
            <div class="ov-syntax-row" role="group" :aria-label="t('ovSearchSyntaxLabel')">
              <span class="ov-syntax-label">{{ t("ovSearchSyntaxLabel") }}</span>
              <button
                v-for="chip in SEARCH_SYNTAX_CHIPS"
                :key="chip"
                type="button"
                class="ov-syntax-chip"
                @click="applySyntaxChip(chip)"
              >
                {{ chip }}
              </button>
            </div>
            <div class="filter-row ov-health-row">
              <button class="filter-pill" :class="{ active: healthFilter === 'all' }" @click="healthFilter = 'all'">
                {{ t("ovFilterAllStatus") }}
              </button>
              <button class="filter-pill" :class="{ active: healthFilter === 'pinned' }" @click="healthFilter = 'pinned'">
                {{ t("ovFilterPinned") }} <span class="tabular">{{ pinnedCount }}</span>
              </button>
              <button class="filter-pill" :class="{ active: healthFilter === 'missing' }" @click="healthFilter = 'missing'">
                {{ t("ovFilterMissing") }} <span class="tabular">{{ healthCounts.missing }}</span>
              </button>
              <button class="filter-pill" :class="{ active: healthFilter === 'issues' }" @click="healthFilter = 'issues'">
                {{ t("ovFilterIssues") }} <span class="tabular">{{ healthCounts.issues }}</span>
              </button>
              <button class="filter-pill" :class="{ active: healthFilter === 'masking' }" @click="healthFilter = 'masking'">
                {{ t("ovFilterMasking") }} <span class="tabular">{{ healthCounts.masking }}</span>
              </button>
              <button class="filter-pill" :class="{ active: healthFilter === 'unowned' }" @click="healthFilter = 'unowned'">
                {{ t("ovFilterUnowned") }} <span class="tabular">{{ healthCounts.unowned }}</span>
              </button>
              <select v-model="ownerFilter" class="dc-select dc-select--sm ov-owner-select" :aria-label="t('ovOwnerLabel')">
                <option value="all">{{ t("ovOwnerFilterAll") }}</option>
                <option value="unowned">{{ t("ovOwnerFilterUnowned") }}</option>
                <option v-for="owner in owners" :key="owner" :value="owner">{{ owner }}</option>
              </select>
              <button
                type="button"
                class="filter-pill ov-tier-low"
                :class="{ active: coverageTier === 'low' }"
                @click="coverageTier = coverageTier === 'low' ? 'all' : 'low'"
              >
                {{ t("ovTierLow") }} <span class="tabular">{{ tierCounts.low }}</span>
              </button>
              <button
                type="button"
                class="filter-pill ov-tier-mid"
                :class="{ active: coverageTier === 'mid' }"
                @click="coverageTier = coverageTier === 'mid' ? 'all' : 'mid'"
              >
                {{ t("ovTierMid") }} <span class="tabular">{{ tierCounts.mid }}</span>
              </button>
              <button
                type="button"
                class="filter-pill ov-tier-high"
                :class="{ active: coverageTier === 'high' }"
                @click="coverageTier = coverageTier === 'high' ? 'all' : 'high'"
              >
                {{ t("ovTierHigh") }} <span class="tabular">{{ tierCounts.high }}</span>
              </button>
              <button
                v-if="healthFilter !== 'all' || ownerFilter !== 'all' || prefixFilter !== 'all' || coverageTier !== 'all' || layerFilter !== 'all' || tableQuery.trim()"
                type="button"
                class="filter-pill"
                @click="healthFilter = 'all'; ownerFilter = 'all'; prefixFilter = 'all'; coverageTier = 'all'; layerFilter = 'all'; tableQuery = ''"
              >
                {{ t("ovResetFilters") }}
              </button>
              <button type="button" class="filter-pill" @click="copyPrSummary">
                {{ prSummaryCopied ? t("ovPrSummaryCopied") : t("ovCopyPrSummary") }}
              </button>
              <button type="button" class="filter-pill ov-export-csv-btn" :disabled="!filteredTables.length" @click="exportInventoryCsv()">
                <Icon name="download" :size="12" />
                <span>{{ t("ovExportCsv") }}</span>
              </button>
            </div>
            <div class="filter-row ov-prefix-row">
              <button class="filter-pill" :class="{ active: prefixFilter === 'all' }" @click="prefixFilter = 'all'">
                {{ t("filterAll") }} <span class="tabular">{{ tables.length }}</span>
              </button>
              <button
                v-for="prefix in prefixes"
                :key="prefix"
                class="filter-pill mono"
                :class="{ active: prefixFilter === prefix }"
                @click="prefixFilter = prefix"
              >
                {{ prefix }}*
              </button>
              <div class="ov-group-toggle" role="group" :aria-label="t('ovGroupLabel')">
                <span class="ov-group-toggle-label">{{ t("ovGroupLabel") }}</span>
                <button type="button" class="filter-pill" :class="{ active: groupMode === 'flat' }" @click="groupMode = 'flat'">{{ t("ovGroupFlat") }}</button>
                <button type="button" class="filter-pill" :class="{ active: groupMode === 'schema' }" @click="groupMode = 'schema'">{{ t("ovGroupSchema") }}</button>
                <button type="button" class="filter-pill" :class="{ active: groupMode === 'layer' }" @click="groupMode = 'layer'">{{ t("ovGroupLayer") }}</button>
                <button type="button" class="filter-pill" :class="{ active: groupMode === 'coverage' }" @click="groupMode = 'coverage'">{{ t("ovGroupCoverage") }}</button>
              </div>
              <button
                type="button"
                class="filter-pill"
                :class="{ active: tableBatchMode }"
                :aria-pressed="tableBatchMode"
                @click="toggleTableBatchMode()"
              >
                {{ t("ovSelectTable") }}
              </button>
            </div>
            <div v-if="tableBatchMode && selectedTableNames.size > 0" class="ov-batch-bar" role="region" :aria-label="t('ovBatchSelected', selectedTableNames.size)">
              <strong class="tabular">{{ t("ovBatchSelected", selectedTableNames.size) }}</strong>
              <button type="button" class="dc-btn dc-btn--sm" @click="batchPin(true)">
                <Icon name="sparkle" :size="12" />
                <span>{{ t("ovBatchPin") }}</span>
              </button>
              <button type="button" class="dc-btn dc-btn--sm" @click="batchPin(false)">
                <Icon name="minus" :size="12" />
                <span>{{ t("ovBatchUnpin") }}</span>
              </button>
              <button type="button" class="dc-btn dc-btn--sm dc-btn--primary" @click="copySelectedTablesAiContext()">
                <Icon name="copy" :size="12" />
                <span>{{ t("ovBatchCopyAi") }}</span>
              </button>
              <button type="button" class="dc-btn dc-btn--sm dc-btn--ghost ov-batch-clear" @click="clearSelection()">
                {{ t("ovBatchClear") }}
              </button>
            </div>
            <div ref="ovTableScrollRef" class="table-wrap ov-table-wrap ov-virt-scroll" @scroll="onOvTableScroll">
              <table class="precision-table">
                <thead>
                  <tr>
                    <th v-if="tableBatchMode" class="ov-check-col">
                      <input
                        type="checkbox"
                        class="triage-item-check"
                        :checked="allVisibleSelected"
                        :aria-label="t('ovSelectAllPage')"
                        @change="toggleSelectAllVisible()"
                      />
                    </th>
                    <th>{{ t("objectCol") }}</th>
                    <th>{{ t("schemaCol") }}</th>
                    <th>{{ t("rowsCol") }}</th>
                    <th>{{ t("coverageCol") }}</th>
                    <th>{{ t("summaryCol") }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-if="filteredTables.length === 0">
                    <td :colspan="tableBatchMode ? 6 : 5" class="section-note">
                      <div class="overview-row-actions">
                        <span>{{ t("ovFilteredEmpty") }}</span>
                        <button
                          type="button"
                          class="dc-btn dc-btn--sm"
                          @click="tableQuery = ''; prefixFilter = 'all'; healthFilter = 'all'; layerFilter = 'all'; ownerFilter = 'all'; coverageTier = 'all'"
                        >{{ t("ovResetFilters") }}</button>
                      </div>
                    </td>
                  </tr>
                  <template v-if="groupMode === 'flat'">
                    <tr v-if="ovTableTopPad > 0" aria-hidden="true">
                      <td :colspan="tableBatchMode ? 6 : 5" :style="{ height: `${ovTableTopPad}px`, padding: 0, border: 0 }"></td>
                    </tr>
                    <template v-for="{ item: table } in flatVirtualTables" :key="table.name">
                      <tr class="clickable-row" :class="{ 'is-selected': isTableSelected(table.name) }" @click="openTable(table.name)">
                        <td v-if="tableBatchMode" class="ov-check-col" @click.stop>
                          <input
                            type="checkbox"
                            class="triage-item-check"
                            :checked="isTableSelected(table.name)"
                            :aria-label="`${t('ovSelectTable')} ${table.name}`"
                            @change="toggleTableSelect(table.name)"
                          />
                        </td>
                        <td>
                          <div class="overview-object-name">
                            <button
                              class="dc-btn dc-btn--sm dc-btn--ghost overview-expand-btn"
                              :aria-expanded="Boolean(expanded[table.name])"
                              :aria-label="table.name"
                              @click.stop="expanded[table.name] = !expanded[table.name]"
                            >
                              {{ expanded[table.name] ? '▾' : '▸' }}
                            </button>
                            <button
                              type="button"
                              class="dc-btn dc-btn--sm dc-btn--ghost ov-pin-btn"
                              :class="{ 'is-pinned': isPinned(table.name) }"
                              :title="isPinned(table.name) ? t('ovUnpinTable') : t('ovPinTable')"
                              :aria-label="isPinned(table.name) ? t('ovUnpinTable') : t('ovPinTable')"
                              :aria-pressed="isPinned(table.name)"
                              @click.stop="togglePin(table.name)"
                            >
                              <Icon :name="isPinned(table.name) ? 'sparkle' : 'dot'" :size="12" />
                            </button>
                            <span class="col-ident">{{ table.name }}</span>
                          </div>
                        </td>
                        <td class="kind-text">
                          <span class="mono">{{ table.schema }}</span>
                          <span class="summary-sep">·</span>
                          <span>{{ table.kind }}</span>
                        </td>
                        <td class="mono tabular overview-cell-muted">{{ table.column_count }}</td>
                        <td>
                          <span class="dc-bar-row ov-table-bar">
                            <span class="dc-bar">
                              <span
                                class="dc-bar__fill"
                                :class="tableCoverage(table) >= 80 ? 'dc-bar__fill--ok' : tableCoverage(table) >= 50 ? 'dc-bar__fill--warn' : 'dc-bar__fill--danger'"
                                :style="{ width: `${tableCoverage(table)}%` }"
                              ></span>
                            </span>
                            <span class="dc-bar-row__value tabular">{{ tableCoverage(table).toFixed(1) }}%</span>
                          </span>
                        </td>
                        <td class="overview-cell-comment">{{ table.comment ?? "—" }}</td>
                      </tr>
                      <tr v-if="expanded[table.name]" class="dossier-expand-row">
                        <td :colspan="tableBatchMode ? 6 : 5" class="overview-expand-cell">
                          <div class="overview-expand-meta">
                            {{ table.column_count }} {{ t("tablePart") }} · {{ table.missing_count }} {{ t("tableMissing") }} ·
                            {{ table.confirmed_count }} {{ t("statusConfirmed") }}
                          </div>
                          <button class="dc-btn dc-btn--sm overview-expand-open" @click.stop="openTable(table.name)">
                            {{ t("openTable") }}
                          </button>
                        </td>
                      </tr>
                    </template>
                    <tr v-if="ovTableBottomPad > 0" aria-hidden="true">
                      <td :colspan="tableBatchMode ? 6 : 5" :style="{ height: `${ovTableBottomPad}px`, padding: 0, border: 0 }"></td>
                    </tr>
                  </template>
                  <template v-else v-for="grp in groupedTableList" :key="grp.key">
                    <tr
                      class="ov-group-header-row"
                      @click="toggleGroupCollapse(grp.key)"
                    >
                      <td :colspan="tableBatchMode ? 6 : 5">
                        <div class="ov-group-header-inner">
                          <Icon :name="collapsedGroups[grp.key] ? 'chevronRight' : 'chevronDown'" :size="12" />
                          <strong class="mono">{{ grp.label }}</strong>
                          <span class="ov-group-count tabular">{{ grp.items.length }}</span>
                        </div>
                      </td>
                    </tr>
                    <template v-if="!collapsedGroups[grp.key]">
                      <template v-for="table in grp.items" :key="table.name">
                        <tr class="clickable-row" :class="{ 'is-selected': isTableSelected(table.name) }" @click="openTable(table.name)">
                          <td v-if="tableBatchMode" class="ov-check-col" @click.stop>
                            <input
                              type="checkbox"
                              class="triage-item-check"
                              :checked="isTableSelected(table.name)"
                              :aria-label="`${t('ovSelectTable')} ${table.name}`"
                              @change="toggleTableSelect(table.name)"
                            />
                          </td>
                          <td>
                            <div class="overview-object-name">
                              <button
                                class="dc-btn dc-btn--sm dc-btn--ghost overview-expand-btn"
                                :aria-expanded="Boolean(expanded[table.name])"
                                :aria-label="table.name"
                                @click.stop="expanded[table.name] = !expanded[table.name]"
                              >
                                {{ expanded[table.name] ? '▾' : '▸' }}
                              </button>
                              <button
                                type="button"
                                class="dc-btn dc-btn--sm dc-btn--ghost ov-pin-btn"
                                :class="{ 'is-pinned': isPinned(table.name) }"
                                :title="isPinned(table.name) ? t('ovUnpinTable') : t('ovPinTable')"
                                :aria-label="isPinned(table.name) ? t('ovUnpinTable') : t('ovPinTable')"
                                :aria-pressed="isPinned(table.name)"
                                @click.stop="togglePin(table.name)"
                              >
                                <Icon :name="isPinned(table.name) ? 'sparkle' : 'dot'" :size="12" />
                              </button>
                              <span class="col-ident">{{ table.name }}</span>
                            </div>
                          </td>
                          <td class="kind-text">
                            <span class="mono">{{ table.schema }}</span>
                            <span class="summary-sep">·</span>
                            <span>{{ table.kind }}</span>
                          </td>
                          <td class="mono tabular overview-cell-muted">{{ table.column_count }}</td>
                          <td>
                            <span class="dc-bar-row ov-table-bar">
                              <span class="dc-bar">
                                <span
                                  class="dc-bar__fill"
                                  :class="tableCoverage(table) >= 80 ? 'dc-bar__fill--ok' : tableCoverage(table) >= 50 ? 'dc-bar__fill--warn' : 'dc-bar__fill--danger'"
                                  :style="{ width: `${tableCoverage(table)}%` }"
                                ></span>
                              </span>
                              <span class="dc-bar-row__value tabular">{{ tableCoverage(table).toFixed(1) }}%</span>
                            </span>
                          </td>
                          <td class="overview-cell-comment">{{ table.comment ?? "—" }}</td>
                        </tr>
                        <tr v-if="expanded[table.name]" class="dossier-expand-row">
                          <td :colspan="tableBatchMode ? 6 : 5" class="overview-expand-cell">
                            <div class="overview-expand-meta">
                              {{ table.column_count }} {{ t("tablePart") }} · {{ table.missing_count }} {{ t("tableMissing") }} ·
                              {{ table.confirmed_count }} {{ t("statusConfirmed") }}
                            </div>
                            <button class="dc-btn dc-btn--sm overview-expand-open" @click.stop="openTable(table.name)">
                              {{ t("openTable") }}
                            </button>
                          </td>
                        </tr>
                      </template>
                    </template>
                  </template>
                </tbody>
              </table>
            </div>
          </div>
        </section>
        </div>
      </template>

      <template v-else-if="tab === 'dictionary'">
        <div class="dict-toolbar">
          <div class="dict-toolbar-left">
            <div class="seg-tabs dict-status-tabs" role="group">
              <button class="seg-tab" :class="{ active: dictStatus === 'all' }" @click="dictStatus = 'all'">{{ t("dictFilterAll") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'missing' }" @click="dictStatus = 'missing'">{{ t("dictFilterMissing") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'prefill' }" @click="dictStatus = 'prefill'">{{ t("dictFilterPrefill") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'issues' }" @click="dictStatus = 'issues'">{{ t("dictFilterIssues") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'confirmed' }" @click="dictStatus = 'confirmed'">{{ t("dictFilterConfirmed") }}</button>
            </div>
            <input v-model="dictQuery" class="dc-input dc-input--sm dict-search" type="text" :placeholder="t('dictSearch')" />
          </div>
          <span class="mono tabular dict-count">{{ dictMatched }} / {{ dictTotal }}</span>
        </div>

        <div class="table-wrap dict-scroll" ref="viewport">
          <table class="precision-table">
            <thead>
              <tr>
                <th>{{ t("colTable") }}</th>
                <th>{{ t("colName") }}</th>
                <th>{{ t("colType") }}</th>
                <th>{{ t("colSourceComment") }}</th>
                <th>{{ t("colMeaning") }}</th>
                <th>{{ t("colStatus") }}</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="entry in dictRows"
                :key="`${entry.table}.${entry.name}`"
                class="clickable-row"
                @click="openFieldFromOverview(entry.table, entry.name)"
              >
                <td class="mono dict-cell-table">{{ entry.table }}</td>
                <td class="mono dict-cell-name">
                  {{ entry.name }}
                  <span v-if="entry.primary_key" class="key-tag pk">PK</span>
                  <span v-else-if="entry.unique" class="key-tag">UK</span>
                </td>
                <td class="mono dict-cell-table">{{ entry.data_type }}</td>
                <td class="dict-cell-muted">{{ entry.source_comment ?? "—" }}</td>
                <td class="dict-cell-meaning">{{ meaningLabel(entry) }}</td>
                <td>
                  <span class="status-mark" :class="statusClass(entry.status)">
                    <Icon v-if="entry.status === 'confirmed'" name="check" :size="11" />
                    <span>{{ statusLabel(entry.status) }}</span>
                  </span>
                </td>
              </tr>
            </tbody>
          </table>
          <ErrorBanner v-if="dictError" :summary="t('dictError', dictError)" />
          <p v-else-if="dictBusy" class="section-note dict-state">{{ t("loading") }}</p>
          <p v-else-if="!dictRows.length" class="section-note dict-state">{{ t("dictEmpty") }}</p>
        </div>
        <div v-if="dictPages > 1" class="pager-row ov-pager">
          <button class="dc-btn dc-btn--sm" :disabled="dictPage === 0" @click="loadDict(dictPage - 1)">
            {{ t("pagePrev") }}
          </button>
          <span class="mono tabular section-note">{{ t("pageOf", dictPage + 1, dictPages, dictRows.length) }}</span>
          <button class="dc-btn dc-btn--sm" :disabled="dictPage + 1 >= dictPages" @click="loadDict(dictPage + 1)">
            {{ t("pageNext") }}
          </button>
        </div>
      </template>

      <template v-else>
        <div class="export-split export-split-tight">
          <div class="export-sidebar">
            <div class="export-side-head">
              {{ t("exportAllFiles", artifacts.length) }}
            </div>
            <div v-for="group in groupedArtifacts" :key="group.id" class="export-tier-group">
              <div class="export-tier-head">
                <span class="export-tier-title">{{ t(group.titleKey) }}</span>
                <span class="export-tier-badge" :class="`tier-${group.id}`">{{ t(group.badgeKey) }}</span>
              </div>
              <button
                v-for="file in group.items"
                :key="file.key"
                class="export-file-btn"
                :class="{ active: selectedArtifact?.key === file.key }"
                @click="artifactKey = file.key"
              >
                <span class="export-file-row">
                  <span class="export-file-main">
                    <span class="mono export-folder-tag" :class="{ knowledge: file.group === 'knowledge' }">{{ folderOf(file) }}</span>
                    <span class="export-file-name">{{ artifactLabel(file.key) }}</span>
                  </span>
                  <span class="mono tabular export-file-size">
                    {{ file.exists ? `${(file.bytes / 1024).toFixed(1)} KB` : t("exportMissing") }}
                  </span>
                </span>
              </button>
            </div>
          </div>
          <div class="code-well export-preview-well">
            <div class="code-well-head export-preview-head">
              <span class="mono export-preview-title">{{ selectedArtifact?.relative ?? t("exportSelect") }}</span>
              <div class="export-preview-actions">
                <button class="dc-btn dc-btn--sm dc-btn--primary" @click="state.exportOpen = true">
                  {{ t("export") }}
                </button>
                <button class="dc-btn dc-btn--sm" :disabled="!selectedArtifact" @click="openArtifactDir()">
                  {{ t("exportOpenDir") }}
                </button>
                <button class="dc-btn dc-btn--sm" :disabled="artifactBusy" @click="exportAll()">
                  {{ t("exportAll") }}
                </button>
              </div>
            </div>
            <VimViewer
              :text="selectedArtifact?.preview"
              :filename="selectedArtifact?.relative"
              :placeholder="t('exportEmpty')"
              max-height="460px"
              class="export-preview-body"
            />
          </div>
        </div>
        <p class="mono section-note export-dir">{{ artifactDir }}</p>
      </template>
    </template>

    <div v-if="draftConfirmOpen" class="backdrop" @click.self="draftModal.closeFromOverlay()">
      <div
        ref="draftConfirmEl"
        class="modal-sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby="draft-confirm-title"
      >
        <div class="modal-head">
          <h2 id="draft-confirm-title" class="modal-title">{{ t("aiDraftConfirmTitle") }}</h2>
          <button
            class="dc-btn dc-btn--sm dc-btn--icon modal-close"
            :disabled="acceptingDrafts"
            :aria-label="t('cancel')"
            @click="draftModal.close()"
          >
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p class="batch-lead">{{ t("aiDraftConfirmBody", draftsPending) }}</p>
          <p class="section-note">{{ t("aiDraftConfirmWhere") }}</p>
          <p class="section-note">{{ t("aiDraftConfirmUndo") }}</p>
        </div>
        <div class="modal-foot">
          <button class="dc-btn" :disabled="acceptingDrafts" @click="draftModal.close()">{{ t("aiDraftConfirmCancel") }}</button>
          <button class="dc-btn dc-btn--primary" :disabled="acceptingDrafts" @click="acceptAllProjectDrafts()">
            {{ t("aiDraftConfirmRun") }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="colFinderOpen" class="backdrop ov-col-finder-backdrop" @click.self="colFinderModal.closeFromOverlay()">
      <div
        ref="colFinderEl"
        class="modal-sheet ov-col-finder-sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby="ov-col-finder-title"
      >
        <div class="modal-head">
          <div class="modal-head-main">
            <h2 id="ov-col-finder-title" class="modal-title">{{ t("ovColFinderTitle") }}</h2>
          </div>
          <button
            type="button"
            class="dc-btn dc-btn--sm dc-btn--icon modal-close"
            :aria-label="t('cancel')"
            @click="colFinderModal.close()"
          >
            <Icon name="close" :size="15" />
          </button>
        </div>

        <div class="ov-col-finder-status">
          <div class="ov-col-finder-progress-info">
            <span class="mono tabular ov-col-finder-progress-label">
              {{ t("ovColFinderProgress", colFinderIndexedCount, colFinderTargetCount || Math.min(tables.length, COL_FINDER_CAP)) }}
            </span>
            <div class="ov-col-finder-progress-track">
              <div class="ov-col-finder-progress-fill" :style="{ width: `${colFinderProgressPct}%` }"></div>
            </div>
            <span v-if="colFinderIndexing" class="section-note">{{ t("ovColFinderIndexing") }}</span>
          </div>
          <div class="ov-col-finder-controls">
            <button
              v-if="colFinderIndexing"
              type="button"
              class="dc-btn dc-btn--sm"
              @click="cancelColFinderScan()"
            >
              <Icon name="close" :size="12" />
              <span>{{ t("ovColFinderCancel") }}</span>
            </button>
            <button
              v-if="!colFinderIndexing && colFinderCapped"
              type="button"
              class="dc-btn dc-btn--sm dc-btn--primary"
              @click="indexColumnsForFinder(true, false)"
            >
              <Icon name="scan" :size="12" />
              <span>{{ t("ovColFinderScanAll") }}</span>
            </button>
            <button
              v-if="!colFinderIndexing"
              type="button"
              class="dc-btn dc-btn--sm dc-btn--ghost"
              @click="indexColumnsForFinder(colFinderTargetCount > COL_FINDER_CAP, true)"
            >
              {{ t("ovColFinderReindex") }}
            </button>
          </div>
        </div>

        <p v-if="!colFinderIndexing && colFinderCapped" class="section-note ov-col-finder-cap-note">
          {{ t("ovColFinderCappedNote", colFinderIndexedCount, tables.length) }}
        </p>

        <div class="ov-col-finder-tabs-row">
          <SegmentedTabs v-model="colFinderTab" :items="colFinderTabItems" :aria-label="t('ovColFinderTitle')" />
          <div v-if="colFinderTab === 'search'" class="dc-search ov-col-finder-search">
            <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
            <input
              v-model="colFinderQuery"
              class="dc-input dc-input--sm"
              type="text"
              :placeholder="t('ovColFinderSearchPlaceholder')"
            />
          </div>
          <button
            v-else-if="typeConflictGroups.length > 0"
            type="button"
            class="dc-btn dc-btn--sm dc-btn--primary"
            @click="copyTypeConflictReport()"
          >
            <Icon name="copy" :size="12" />
            <span>{{ t("ovColFinderCopyConflictReport") }}</span>
          </button>
        </div>

        <div class="modal-body ov-col-finder-body">
          <template v-if="colFinderTab === 'search'">
            <div class="ov-col-finder-meta tabular">
              <span class="section-note">{{ t("ovColFinderMatches", colFinderMatches.length, indexedColumns.length) }}</span>
            </div>
            <div v-if="colFinderMatches.length" ref="colFinderScrollRef" class="table-wrap ov-col-finder-table-wrap ov-col-finder-virt-scroll" @scroll="onColFinderScroll">
              <table class="precision-table">
                <thead>
                  <tr>
                    <th>{{ t("ovColFinderColName") }}</th>
                    <th>{{ t("ovColFinderColType") }}</th>
                    <th>{{ t("ovColFinderColTable") }}</th>
                    <th>{{ t("ovColFinderColComment") }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-if="colFinderTopPad > 0" aria-hidden="true">
                    <td colspan="4" :style="{ height: `${colFinderTopPad}px`, padding: 0, border: 0 }"></td>
                  </tr>
                  <tr
                    v-for="{ item: row } in colFinderVirtualRows"
                    :key="`${row.table}.${row.name}`"
                    class="clickable-row"
                    :title="t('ovColFinderJumpHint')"
                    @click="jumpToTableFromFinder(row.table, row.name)"
                  >
                    <td class="mono">
                      <span>{{ row.name }}</span>
                      <span v-if="row.primaryKey" class="key-tag pk">PK</span>
                      <span v-else-if="row.unique" class="key-tag">UK</span>
                    </td>
                    <td><span class="ov-col-type-pill mono">{{ row.dataType || "—" }}</span></td>
                    <td class="mono ov-col-table-link">{{ row.table }}</td>
                    <td class="overview-cell-comment">{{ row.meaning || row.comment || "—" }}</td>
                  </tr>
                  <tr v-if="colFinderBottomPad > 0" aria-hidden="true">
                    <td colspan="4" :style="{ height: `${colFinderBottomPad}px`, padding: 0, border: 0 }"></td>
                  </tr>
                </tbody>
              </table>
            </div>
            <div v-else class="dc-empty">
              <span class="dc-empty__title">{{ colFinderIndexing ? t("ovColFinderIndexing") : t("ovColFinderEmpty") }}</span>
            </div>
          </template>

          <template v-else>
            <div v-if="typeConflictGroups.length" class="ov-conflict-summary section-note tabular">
              {{ t("ovColFinderConflictsSummary", typeConflictGroups.length, typeConflictTotalDefs) }}
            </div>
            <div v-if="typeConflictGroups.length" class="ov-conflict-list">
              <article v-for="group in typeConflictGroups" :key="group.name" class="ov-conflict-card">
                <div class="ov-conflict-head">
                  <strong class="mono ov-conflict-name">{{ group.name }}</strong>
                  <span class="ov-conflict-badge is-types tabular">{{ t("ovColFinderDistinctTypes", group.distinctTypes) }}</span>
                  <span class="ov-conflict-badge tabular">{{ t("ovColFinderTablesCount", group.totalTables) }}</span>
                </div>
                <div class="ov-conflict-variants">
                  <div v-for="variant in group.variants" :key="variant.normType" class="ov-conflict-variant">
                    <span class="ov-col-type-pill mono">{{ variant.dataType }}</span>
                    <span class="ov-conflict-var-count tabular">{{ variant.tables.length }}</span>
                    <div class="ov-conflict-table-chips">
                      <button
                        v-for="tblName in variant.tables"
                        :key="tblName"
                        type="button"
                        class="ov-conflict-table-chip mono"
                        :title="t('ovColFinderJumpHint')"
                        @click="jumpToTableFromFinder(tblName, group.name)"
                      >
                        {{ tblName }}
                      </button>
                    </div>
                  </div>
                </div>
              </article>
            </div>
            <div v-else class="dc-empty">
              <span class="dc-empty__title">{{ colFinderIndexing ? t("ovColFinderIndexing") : t("ovColFinderNoConflicts") }}</span>
            </div>
          </template>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ov-ent-row {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 14px;
  border: 1px solid var(--dc-line-subtle);
  border-radius: 10px;
  background: var(--dc-surface);
}

.ov-ent-summary {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  justify-content: space-between;
}

.ov-ent-metrics {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  flex: 1;
}

.ov-ent-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 8px;
  border-radius: 999px;
  border: 1px solid var(--dc-line-subtle);
  background: var(--dc-inset);
  color: var(--dc-ink);
  font-size: 12px;
}

.ov-ent-packs {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.ov-ent-pack-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 8px;
  border-radius: 999px;
  border: 1px solid var(--dc-line-subtle);
  background: var(--dc-inset);
  color: var(--dc-ink);
  font-size: 11px;
}

.ov-ent-pack-pill.is-ok {
  border-color: var(--dc-ok);
  color: var(--dc-ok);
}

.ov-ent-pack-pill.is-warn {
  border-color: var(--dc-warn);
  color: var(--dc-warn);
}

.ov-ent-pack-pill.is-danger {
  border-color: var(--dc-danger);
  color: var(--dc-danger);
}

.ov-ent-error {
  color: var(--dc-danger);
  font-size: 12px;
}

.ov-virt-scroll {
  max-height: 560px;
  overflow: auto;
}

.ov-col-finder-virt-scroll {
  max-height: 460px;
  overflow: auto;
}
</style>
