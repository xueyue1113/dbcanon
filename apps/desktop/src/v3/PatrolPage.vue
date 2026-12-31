<script setup lang="ts">
import { computed, onActivated, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import VimViewer from "./VimViewer.vue";
import GovSwitch from "./GovSwitch.vue";
import { downloadBlob, tryCopyText } from "./clipboard";
import { useModal } from "./useModal";
import {
  notifyPreviewDigest,
  patrolConfigGet,
  patrolConfigSave,
  patrolDiffEntries,
  patrolEntryDetail,
  patrolHistoryList,
  patrolPinEntry,
  patrolRunNow,
  patrolScheduleScript,
  agentEnv,
  type ArchiveEntryView,
  type DownstreamImpactView,
  type DigestPreviewView,
  type PatrolDetailView,
  type PatrolHistoryView,
  type PatrolView,
} from "./api";
import { federationDiffEnvs, type FederationEnvDiffView } from "./api/ai";
import { activeBloatDiagnostics, type BloatDiagnosticsPayloadView } from "./api/active";
import { activeConnection, connections, go, loadLedger, loadOverview, loadProjectStatus, openLineageForTable, openTable, projectRoot, showToast, state, t, toast } from "./state";
import { useQueryPreset } from "./queryBus";
import { askAiWithContext } from "./aiBus";

function askAiAboutImpactGroup(source: string, items: DownstreamImpactView[]): void {
  const affected = items.map((item) => `${item.affected_table} (${item.layer}, ${item.hops}跳)`).join(", ");
  askAiWithContext({
    table: source,
    prompt:
      state.lang === "zh"
        ? `请解读巡检发现的表 ${source} 变更对下游的影响范围与治理建议。受影响表：${affected}`
        : `Explain the downstream impact and governance recommendations for changes on ${source}. Affected tables: ${affected}`,
  });
}

function askAiAboutDiff(): void {
  if (!diffText.value.trim()) return;
  askAiWithContext({
    prompt:
      state.lang === "zh"
        ? "请解读以下巡检快照差异，指出高风险结构变更、可能受影响的报表口径与修复建议。"
        : "Explain the following patrol snapshot diff, highlighting high-risk schema changes and remediation advice.",
    snippet: diffText.value.slice(0, 4000),
  });
}
import { patrolDecisionLabel, patrolGitLabel } from "./i18n";
import { formatStamp } from "./time";

const planEl = ref<HTMLElement | null>(null);
const detailEl = ref<HTMLElement | null>(null);
const previewEl = ref<HTMLElement | null>(null);
const plan = ref<PatrolView | null>(null);
const history = ref<PatrolHistoryView | null>(null);
const planOpen = ref(false);
const busy = ref(false);
const error = ref("");
const lastRun = ref<string>("");
const scriptCopied = ref(false);
const detail = ref<PatrolDetailView | null>(null);
const diffText = ref("");
const diffNote = ref("");
const bloatDiag = ref<BloatDiagnosticsPayloadView | null>(null);
const bloatBusy = ref(false);
const bloatError = ref("");

async function loadBloatDiagnostics(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  bloatBusy.value = true;
  bloatError.value = "";
  try {
    bloatDiag.value = await activeBloatDiagnostics(root);
  } catch (err) {
    bloatError.value = err instanceof Error ? err.message : t("patrolBloatLoadFailed");
  } finally {
    bloatBusy.value = false;
  }
}

watch(
  projectRoot,
  (val) => {
    if (val) void loadBloatDiagnostics();
  },
  { immediate: true },
);
const diffFrom = ref("");
const diffTo = ref("");
const preview = ref<DigestPreviewView | null>(null);
const fedOpen = ref(false);
const fedTargetConnId = ref("");
const fedTargetRoot = ref("");
const fedFromLabel = ref("Dev");
const fedToLabel = ref("Prod");

const fedConnectionOptions = computed(() => {
  const currentId = activeConnection.value?.id ?? "";
  const withRoot = connections.value.filter((item) => Boolean(item.project_root?.trim()));
  const others = withRoot.filter((item) => item.id !== currentId);
  return others.length ? others : withRoot;
});

function onPickFedConnection(connId: string): void {
  fedTargetConnId.value = connId;
  const target = fedConnectionOptions.value.find((item) => item.id === connId);
  if (!target) return;
  fedTargetRoot.value = target.project_root ?? "";
  if (target.name) fedToLabel.value = target.name;
}
const fedBusy = ref(false);
const fedError = ref("");
const fedResult = ref<FederationEnvDiffView | null>(null);
const form = ref({
  enabled: false,
  interval_hours: 24,
  retain: 30,
  archive_dir: "",
  git_commit: false,
  git_template: "",
  policy: { send_on_new_issues: true, send_on_structural_changes: true, send_on_first_run: false },
});

const planError = ref("");

const planModal = useModal({
  open: planOpen,
  container: planEl,
  busy,
  onClose: () => {
    planOpen.value = false;
    planError.value = "";
  },
});

const detailOpen = computed({
  get: () => detail.value !== null,
  set: (open: boolean) => {
    if (!open) detail.value = null;
  },
});

const detailModal = useModal({
  open: detailOpen,
  container: detailEl,
  onClose: () => {
    detail.value = null;
  },
});

const previewOpen = computed({
  get: () => preview.value !== null,
  set: (open: boolean) => {
    if (!open) preview.value = null;
  },
});

const previewModal = useModal({
  open: previewOpen,
  container: previewEl,
  onClose: () => {
    preview.value = null;
  },
});

const entries = computed<ArchiveEntryView[]>(() => history.value?.entries ?? []);
const impactGroups = computed(() => {
  const latest = entries.value[0];
  const impacts: DownstreamImpactView[] = latest?.downstream_impact ?? [];
  const grouped = new Map<string, DownstreamImpactView[]>();
  for (const item of impacts) {
    const list = grouped.get(item.source_table) ?? [];
    list.push(item);
    grouped.set(item.source_table, list);
  }
  return Array.from(grouped.entries())
    .map(([source, items]) => ({
      source,
      items: items.slice().sort((a, b) => a.hops - b.hops || a.affected_table.localeCompare(b.affected_table)),
    }))
    .sort((a, b) => b.items.length - a.items.length || a.source.localeCompare(b.source));
});
const totalImpactedTables = computed(() => {
  const seen = new Set<string>();
  for (const group of impactGroups.value) {
    for (const item of group.items) seen.add(item.affected_table);
  }
  return seen.size;
});

type ImpactLayerFilter = "ALL" | "ADS" | "DWS";
type ArchiveStatusFilter = "all" | "pinned" | "issues" | "changes";
const impactQuery = ref("");
const impactLayer = ref<ImpactLayerFilter>("ALL");
const archiveQuery = ref("");
const archiveFilter = ref<ArchiveStatusFilter>("all");

const filteredImpactGroups = computed(() => {
  const needle = impactQuery.value.trim().toLowerCase();
  const out: { source: string; items: DownstreamImpactView[] }[] = [];
  for (const group of impactGroups.value) {
    const items = group.items.filter((item) => {
      if (impactLayer.value !== "ALL" && item.layer.toUpperCase() !== impactLayer.value) return false;
      if (!needle) return true;
      return `${group.source} ${item.affected_table} ${item.layer} ${item.path.join(" ")}`.toLowerCase().includes(needle);
    });
    if (items.length) out.push({ source: group.source, items });
  }
  return out;
});

const filteredImpactCount = computed(() => {
  const seen = new Set<string>();
  for (const g of filteredImpactGroups.value) {
    for (const item of g.items) seen.add(item.affected_table);
  }
  return seen.size;
});

const filteredEntries = computed(() => {
  const needle = archiveQuery.value.trim().toLowerCase();
  return entries.value.filter((entry) => {
    if (archiveFilter.value === "pinned" && !entry.starred) return false;
    if (archiveFilter.value === "issues" && entry.issue_count <= 0) return false;
    if (archiveFilter.value === "changes" && entry.change_total <= 0) return false;
    if (!needle) return true;
    const hay = `${entry.id} ${formatStamp(entry.created_at, state.lang)} ${(entry.issue_ids ?? []).join(" ")}`.toLowerCase();
    return hay.includes(needle);
  });
});

const latestSummary = computed(() => {
  const latest = entries.value[0];
  if (!latest) return null;
  const prev = entries.value[1] ?? null;
  const impacts = latest.downstream_impact ?? [];
  let adsCount = 0;
  let dwsCount = 0;
  for (const item of impacts) {
    const upper = item.layer.toUpperCase();
    if (upper === "ADS") adsCount += 1;
    else if (upper === "DWS") dwsCount += 1;
  }
  const health: "pass" | "warn" | "fail" =
    adsCount > 0 ? "fail" : latest.issue_count > 0 || latest.change_total > 0 || dwsCount > 0 ? "warn" : "pass";
  const issueDelta = prev ? latest.issue_count - prev.issue_count : null;
  const issueDeltaText = issueDelta === null ? "" : issueDelta > 0 ? `+${issueDelta}` : String(issueDelta);
  return {
    latest,
    health,
    healthLabel: health === "fail" ? t("patrolStatusFail") : health === "warn" ? t("patrolStatusWarn") : t("patrolStatusPass"),
    issueDeltaText,
    adsCount,
    dwsCount,
  };
});

function buildPatrolDigest(entry: ArchiveEntryView): string {
  const impacts = entry.downstream_impact ?? [];
  const hasAds = impacts.some((item) => item.layer.toUpperCase() === "ADS");
  const statusText =
    entry.issue_count === 0 && entry.change_total === 0
      ? t("patrolStatusPass")
      : hasAds
        ? t("patrolStatusFail")
        : t("patrolStatusWarn");
  const conn = activeConnection.value?.name || activeConnection.value?.database || projectRoot.value || "—";
  const lines: string[] = [
    `# dbcanon Patrol Digest — ${statusText}`,
    "",
    `- ${conn} · ${formatStamp(entry.created_at, state.lang)} · \`${shortId(entry.id)}\``,
    `- ${t("patrolKpiScope", entry.table_count, entry.column_count)}`,
    `- ${t("patrolIssues")}: ${entry.issue_count} · ${t("patrolStructural")}: ${entry.change_total} · ${t("patrolKpiImpact")}: ${impacts.length}`,
  ];
  if (impacts.length) {
    lines.push("", `## ${t("patrolImpactTitle")}`);
    const sorted = impacts
      .slice()
      .sort((a, b) => (a.layer.toUpperCase() === "ADS" ? 0 : 1) - (b.layer.toUpperCase() === "ADS" ? 0 : 1) || a.hops - b.hops);
    for (const item of sorted.slice(0, 15)) {
      lines.push(`- [${item.layer}] \`${item.source_table}\` → \`${item.affected_table}\` (${item.hops} hops): ${item.path.join(" → ")}`);
    }
  }
  if ((entry.issue_ids ?? []).length) {
    lines.push("", `## ${t("patrolIssues")}`, ...entry.issue_ids.slice(0, 10).map((id) => `- \`${id}\``));
  }
  return lines.join("\n");
}

async function copyLatestDigest(): Promise<void> {
  const latest = entries.value[0];
  if (!latest) return;
  if (!(await tryCopyText(buildPatrolDigest(latest)))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("patrolDigestCopied"));
}

async function copyEntryDigest(entry: ArchiveEntryView): Promise<void> {
  if (!(await tryCopyText(buildPatrolDigest(entry)))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("patrolDigestCopied"));
}

async function copyPreviewDigest(): Promise<void> {
  if (!preview.value) return;
  if (!(await tryCopyText(`# ${preview.value.title}\n\n${preview.value.text}`))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("patrolDigestCopied"));
}

async function copyDetailIssues(): Promise<void> {
  if (!detail.value) return;
  if (!(await tryCopyText(detail.value.issues_markdown))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

async function copyDiffText(): Promise<void> {
  if (!diffText.value) return;
  if (!(await tryCopyText(diffText.value))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

const comparePanelEl = ref<HTMLElement | null>(null);
const archiveDirPath = computed(() => history.value?.archive_dir ?? plan.value?.archive_dir ?? "");
const archiveCountTitle = computed(() =>
  archiveDirPath.value ? `${t("patrolPlanArchive")}: ${archiveDirPath.value}` : undefined,
);

function jumpToComparePanel(): void {
  comparePanelEl.value?.scrollIntoView({ behavior: "smooth", block: "nearest" });
}

const sparklineData = computed(() => {
  const list = entries.value.slice(0, 20).reverse();
  if (list.length < 2) return null;
  const counts = list.map((e) => e.issue_count);
  const maxVal = Math.max(...counts, 1);
  const minVal = Math.min(...counts, 0);
  const span = Math.max(1, maxVal - minVal);
  const width = 280;
  const height = 40;
  const padX = 6;
  const padY = 6;
  const usableW = width - padX * 2;
  const usableH = height - padY * 2;
  const points = list.map((entry, idx) => {
    const x = padX + (usableW * idx) / Math.max(1, list.length - 1);
    const y = padY + usableH - ((entry.issue_count - minVal) / span) * usableH;
    return { x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10, count: entry.issue_count, stamp: formatStamp(entry.created_at, state.lang) };
  });
  const polyline = points.map((p) => `${p.x},${p.y}`).join(" ");
  const first = counts[0];
  const last = counts[counts.length - 1];
  const trend = last < first ? "down" : last > first ? "up" : "flat";
  const area = `${points[0].x},${height - padY} ${polyline} ${points[points.length - 1].x},${height - padY}`;
  return { width, height, points, polyline, area, trend, latest: last, first, minVal, maxVal };
});

const runDelta = computed(() => {
  if (entries.value.length < 2) return null;
  const idA = diffFrom.value || entries.value[1]?.id || "";
  const idB = diffTo.value || entries.value[0]?.id || "";
  const a = entries.value.find((e) => e.id === idA);
  const b = entries.value.find((e) => e.id === idB);
  if (!a || !b) return null;
  const issueDelta = b.issue_count - a.issue_count;
  const changeDelta = b.change_total - a.change_total;
  const setA = new Set(a.issue_ids ?? []);
  const setB = new Set(b.issue_ids ?? []);
  let added = 0;
  let resolved = 0;
  for (const id of setB) {
    if (!setA.has(id)) added += 1;
  }
  for (const id of setA) {
    if (!setB.has(id)) resolved += 1;
  }
  const fmt = (n: number) => (n > 0 ? `+${n}` : String(n));
  return {
    a,
    b,
    issueDelta,
    issueDeltaText: fmt(issueDelta),
    changeDelta,
    changeDeltaText: fmt(changeDelta),
    added,
    resolved,
  };
});

async function copyRunDeltaMarkdown(): Promise<void> {
  const d = runDelta.value;
  if (!d) return;
  const lines = [
    `# dbcanon Patrol Run Delta`,
    "",
    `- ${t("patrolCompareRunA")}: \`${shortId(d.a.id)}\` (${formatStamp(d.a.created_at, state.lang)}) — ${d.a.issue_count} issues, ${d.a.change_total} changes`,
    `- ${t("patrolCompareRunB")}: \`${shortId(d.b.id)}\` (${formatStamp(d.b.created_at, state.lang)}) — ${d.b.issue_count} issues, ${d.b.change_total} changes`,
    `- ${t("patrolDeltaIssues")}: **${d.issueDeltaText}** (${t("patrolDeltaNew")}: ${d.added}, ${t("patrolDeltaResolved")}: ${d.resolved})`,
    `- ${t("patrolDeltaChanges")}: **${d.changeDeltaText}**`,
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("patrolDeltaCopied"));
}

function buildExecutiveDigest(): string {
  const s = latestSummary.value;
  if (!s) return "";
  const conn = activeConnection.value?.name || activeConnection.value?.database || projectRoot.value || "—";
  const trendLabel = sparklineData.value
    ? sparklineData.value.trend === "down"
      ? state.lang === "zh" ? "改善（问题减少）" : "Improving (issues down)"
      : sparklineData.value.trend === "up"
        ? state.lang === "zh" ? "恶化（问题增加）" : "Regressing (issues up)"
        : state.lang === "zh" ? "持平" : "Stable"
    : state.lang === "zh" ? "样本不足（<2次）" : "Insufficient history (<2 runs)";
  const lines: string[] = [
    t("patrolExecHeading"),
    "",
    `- **${conn}** · ${formatStamp(s.latest.created_at, state.lang)} · \`${shortId(s.latest.id)}\``,
    `- ${t("patrolKpiHealth")}: **${s.healthLabel}**`,
    `- ${t("patrolKpiIssues")}: **${s.latest.issue_count}**${s.issueDeltaText ? ` (${t("patrolKpiDeltaPrev", s.issueDeltaText)})` : ""}`,
    `- ${t("patrolKpiChanges")}: **${s.latest.change_total}** · ${t("patrolKpiScope", s.latest.table_count, s.latest.column_count)}`,
    `- ${t("patrolKpiImpact")}: **${totalImpactedTables.value}** (ADS ${s.adsCount} / DWS ${s.dwsCount})`,
    `- Trend: ${trendLabel}`,
  ];
  const impacts = (s.latest.downstream_impact ?? [])
    .slice()
    .sort((a, b) => (a.layer.toUpperCase() === "ADS" ? 0 : 1) - (b.layer.toUpperCase() === "ADS" ? 0 : 1) || a.hops - b.hops);
  if (impacts.length) {
    lines.push("", `## ${t("patrolImpactTitle")}`);
    for (const item of impacts.slice(0, 10)) {
      lines.push(`- [${item.layer}] \`${item.source_table}\` → \`${item.affected_table}\` (${item.hops} hops)`);
    }
  }
  const actions: string[] = [];
  if (s.adsCount > 0) actions.push(state.lang === "zh" ? `优先排查 ${s.adsCount} 张受影响的 ADS 报表表` : `Investigate ${s.adsCount} affected ADS table(s)`);
  if (s.latest.issue_count > 0) actions.push(state.lang === "zh" ? `推进处理当前 ${s.latest.issue_count} 个未决治理问题` : `Triage ${s.latest.issue_count} open governance issue(s)`);
  if (s.latest.change_total > 0) actions.push(state.lang === "zh" ? `复核 ${s.latest.change_total} 处表结构变更影响` : `Review ${s.latest.change_total} structural change(s)`);
  if (!actions.length) actions.push(state.lang === "zh" ? "当前健康状态良好，维持定期只读巡查" : "Health is green; maintain scheduled read-only patrols");
  lines.push("", `## ${state.lang === "zh" ? "建议行动项" : "Action Items"}`, ...actions.map((a) => `- [ ] ${a}`));
  return lines.join("\n");
}

async function copyExecutiveDigest(): Promise<void> {
  const md = buildExecutiveDigest();
  if (!md) return;
  if (!(await tryCopyText(md))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("patrolExecDigestCopied"));
}

function escapeReportHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function exportPatrolHtmlReport(): void {
  const s = latestSummary.value;
  if (!s) return;
  const latest = s.latest;
  const conn = activeConnection.value?.name || activeConnection.value?.database || projectRoot.value || "dbcanon";
  const stamp = new Date().toISOString().slice(0, 10);
  const generatedAt = new Date().toISOString().replace("T", " ").slice(0, 19) + " UTC";
  const badgeColor = s.health === "fail" ? "#dc2626" : s.health === "warn" ? "#d97706" : "#16a34a";
  const badgeBg = s.health === "fail" ? "#fef2f2" : s.health === "warn" ? "#fffbeb" : "#f0fdf4";
  const sp = sparklineData.value;
  let sparkSvg = "";
  if (sp) {
    const stroke = sp.trend === "up" ? "#dc2626" : sp.trend === "down" ? "#16a34a" : "#0d9488";
    const fill = sp.trend === "up" ? "rgba(220,38,38,0.12)" : sp.trend === "down" ? "rgba(22,163,74,0.12)" : "rgba(13,148,136,0.12)";
    const dots = sp.points.map((p) => `<circle cx="${p.x}" cy="${p.y}" r="2.6" fill="${stroke}"><title>${escapeReportHtml(p.stamp)}: ${p.count}</title></circle>`).join("");
    sparkSvg = `<section class="card"><h2>${escapeReportHtml(t("patrolTrendTitle"))}</h2><svg viewBox="0 0 ${sp.width} ${sp.height}" width="100%" height="64" preserveAspectRatio="none" xmlns="http://www.w3.org/2000/svg"><polygon points="${sp.area}" fill="${fill}"/><polyline points="${sp.polyline}" fill="none" stroke="${stroke}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>${dots}</svg><p class="muted">${escapeReportHtml(t("patrolTrendLatest", sp.latest))} · ${sp.minVal}–${sp.maxVal}</p></section>`;
  }
  const impacts = (latest.downstream_impact ?? [])
    .slice()
    .sort((a, b) => (a.layer.toUpperCase() === "ADS" ? 0 : 1) - (b.layer.toUpperCase() === "ADS" ? 0 : 1) || a.hops - b.hops);
  const impactRows = impacts.length
    ? impacts.map((item) => {
        const lyr = item.layer.toUpperCase();
        const lyrClass = lyr === "ADS" ? "lyr-ads" : lyr === "DWS" ? "lyr-dws" : "";
        return `<tr><td><span class="pill ${lyrClass}">${escapeReportHtml(item.layer)}</span></td><td class="mono">${escapeReportHtml(item.source_table)}</td><td class="mono">${escapeReportHtml(item.affected_table)}</td><td>${item.hops}</td><td class="mono muted">${escapeReportHtml(item.path.join(" → "))}</td></tr>`;
      }).join("")
    : `<tr><td colspan="5" class="muted">${escapeReportHtml(t("patrolImpactNoMatch"))}</td></tr>`;
  const issueIds = latest.issue_ids ?? [];
  const issueRows = issueIds.length
    ? issueIds.map((id) => `<li><code class="mono">${escapeReportHtml(id)}</code></li>`).join("")
    : `<li class="muted">—</li>`;
  const recentRows = entries.value.slice(0, 12).map((e) =>
    `<tr><td class="mono">${escapeReportHtml(formatStamp(e.created_at, state.lang))}</td><td class="mono">${escapeReportHtml(shortId(e.id))}</td><td>${e.issue_count}</td><td>${e.change_total}</td><td class="mono">${e.table_count} / ${e.column_count}</td></tr>`,
  ).join("");
  const html = `<!DOCTYPE html>
<html lang="${state.lang === "zh" ? "zh-CN" : "en"}">
<head>
<meta charset="UTF-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>dbcanon Patrol Report — ${escapeReportHtml(conn)} (${stamp})</title>
<style>
body{margin:0;padding:28px;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif;background:#f8fafc;color:#0f172a;line-height:1.5}
.wrap{max-width:1040px;margin:0 auto;display:flex;flex-direction:column;gap:18px}
header{display:flex;justify-content:space-between;align-items:flex-start;flex-wrap:wrap;gap:12px;background:#fff;border:1px solid #e2e8f0;border-radius:12px;padding:18px 22px}
h1{margin:0;font-size:20px;font-weight:700}
h2{margin:0 0 10px;font-size:14px;font-weight:600;color:#1e293b}
.muted{color:#64748b;font-size:12px;margin:4px 0 0}
.mono{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:12px}
.health{display:inline-flex;align-items:center;padding:5px 12px;border-radius:999px;font-size:12px;font-weight:700;color:${badgeColor};background:${badgeBg};border:1px solid ${badgeColor}33}
.kpis{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:12px}
.kpi{background:#fff;border:1px solid #e2e8f0;border-radius:12px;padding:14px 16px}
.kpi-label{font-size:11px;color:#64748b}
.kpi-val{font-size:24px;font-weight:700;margin:4px 0}
.card{background:#fff;border:1px solid #e2e8f0;border-radius:12px;padding:16px 20px}
table{width:100%;border-collapse:collapse;font-size:12px}
th,td{text-align:left;padding:8px 10px;border-bottom:1px solid #f1f5f9;vertical-align:top}
th{font-weight:600;color:#475569;background:#f8fafc}
.pill{display:inline-block;padding:1px 7px;border-radius:999px;font-size:11px;font-weight:600;border:1px solid #cbd5e1}
.lyr-ads{color:#b91c1c;background:#fef2f2;border-color:#fecaca}
.lyr-dws{color:#b45309;background:#fffbeb;border-color:#fde68a}
ul.issues{margin:0;padding-left:18px;columns:2;gap:16px}
ul.issues li{margin:2px 0;font-size:12px}
@media print{body{background:#fff;padding:12px}.card,header,.kpi{break-inside:avoid}}
@media(max-width:720px){.kpis{grid-template-columns:repeat(2,minmax(0,1fr))}ul.issues{columns:1}}
</style>
</head>
<body>
<div class="wrap">
<header>
<div>
<h1>dbcanon Patrol Governance Report</h1>
<p class="muted">${escapeReportHtml(conn)} · ${escapeReportHtml(formatStamp(latest.created_at, state.lang))} · <span class="mono">${escapeReportHtml(shortId(latest.id))}</span></p>
</div>
<div style="text-align:right">
<span class="health">${escapeReportHtml(s.healthLabel)}</span>
<p class="muted">Generated ${escapeReportHtml(generatedAt)}</p>
</div>
</header>
<div class="kpis">
<div class="kpi"><div class="kpi-label">${escapeReportHtml(t("patrolKpiHealth"))}</div><div class="kpi-val" style="color:${badgeColor}">${escapeReportHtml(s.healthLabel)}</div><div class="muted">${escapeReportHtml(t("patrolEntryCount", entries.value.length))}</div></div>
<div class="kpi"><div class="kpi-label">${escapeReportHtml(t("patrolKpiIssues"))}</div><div class="kpi-val">${latest.issue_count}</div><div class="muted">${s.issueDeltaText ? escapeReportHtml(t("patrolKpiDeltaPrev", s.issueDeltaText)) : "—"}</div></div>
<div class="kpi"><div class="kpi-label">${escapeReportHtml(t("patrolKpiChanges"))}</div><div class="kpi-val">${latest.change_total}</div><div class="muted">${escapeReportHtml(t("patrolKpiScope", latest.table_count, latest.column_count))}</div></div>
<div class="kpi"><div class="kpi-label">${escapeReportHtml(t("patrolKpiImpact"))}</div><div class="kpi-val">${totalImpactedTables.value}</div><div class="muted">ADS ${s.adsCount} · DWS ${s.dwsCount}</div></div>
</div>
${sparkSvg}
<section class="card">
<h2>${escapeReportHtml(t("patrolImpactTitle"))} (${impacts.length})</h2>
<table><thead><tr><th>Layer</th><th>Source</th><th>Affected</th><th>Hops</th><th>Path</th></tr></thead><tbody>${impactRows}</tbody></table>
</section>
<section class="card">
<h2>${escapeReportHtml(t("patrolIssues"))} (${issueIds.length})</h2>
<ul class="issues">${issueRows}</ul>
</section>
<section class="card">
<h2>${escapeReportHtml(t("patrolTimeline"))}</h2>
<table><thead><tr><th>Time</th><th>ID</th><th>${escapeReportHtml(t("patrolIssues"))}</th><th>${escapeReportHtml(t("patrolStructural"))}</th><th>Tables / Cols</th></tr></thead><tbody>${recentRows}</tbody></table>
</section>
</div>
</body>
</html>`;
  const filename = `dbcanon-patrol-report-${stamp}.html`;
  downloadBlob(new Blob([html], { type: "text/html;charset=utf-8" }), filename);
  toast(t("patrolHtmlReportExported", filename));
}

const intervalValid = computed(() => {
  const value = Number(form.value.interval_hours);
  return Number.isInteger(value) && value >= 1 && value <= 720;
});

const retainValid = computed(() => {
  const value = Number(form.value.retain);
  return Number.isInteger(value) && value >= 1 && value <= 365;
});

const intervalError = computed(() => (intervalValid.value ? "" : t("patrolRangeInvalid", 1, 720)));
const retainError = computed(() => (retainValid.value ? "" : t("patrolRangeInvalid", 1, 365)));

const samePair = computed(() => Boolean(diffFrom.value) && diffFrom.value === diffTo.value);

const samePairNote = computed(() =>
  samePair.value ? t("patrolDiffSame", shortId(diffFrom.value)) : "",
);

const enabledText = computed(() => (plan.value?.enabled ? t("patrolEnabled") : t("patrolDisabled")));

function shortId(value: string): string {
  return value.length > 8 ? value.slice(0, 8) : value;
}

function quoteSqlIdent(name: string): string {
  const dialect = activeConnection.value?.type_key ?? "";
  const isDoubleQuote = ["postgres", "postgresql", "pg", "oracle", "mssql", "duckdb", "snowflake"].includes(dialect);
  const q = isDoubleQuote ? '"' : "`";
  return name
    .split(".")
    .map((part) => `${q}${part.replaceAll(q, `${q}${q}`)}${q}`)
    .join(".");
}

function verifyImpactTable(tableName: string): void {
  useQueryPreset(`SELECT * FROM ${quoteSqlIdent(tableName)} LIMIT 20;`, tableName);
  go("query");
}

function applyPlan(view: PatrolView): void {
  plan.value = view;
  form.value = {
    enabled: view.enabled,
    interval_hours: view.interval_hours,
    retain: view.retain,
    archive_dir: view.archive_dir,
    git_commit: view.git_commit,
    git_template: view.git_template,
    policy: { ...view.policy },
  };
}

let patrolLoadSeq = 0;
async function load(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const seq = ++patrolLoadSeq;
  error.value = "";
  try {
    const nextPlan = await patrolConfigGet(root);
    if (seq !== patrolLoadSeq) return;
    const nextHistory = await patrolHistoryList(root);
    if (seq !== patrolLoadSeq) return;
    applyPlan(nextPlan);
    history.value = nextHistory;
    if (!diffFrom.value) diffFrom.value = history.value.entries[1]?.id ?? "";
    if (!diffTo.value) diffTo.value = history.value.entries[0]?.id ?? "";
  } catch (reason) {
    if (seq !== patrolLoadSeq) return;
    error.value = String(reason);
  }
}

async function toggleEnabled(): Promise<void> {
  const root = projectRoot.value;
  const saved = plan.value;
  if (!root || !saved || busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    plan.value = await patrolConfigSave({
      project_root: root,
      enabled: !saved.enabled,
      interval_hours: saved.interval_hours,
      retain: saved.retain,
      archive_dir: saved.archive_dir.trim() || null,
      git_commit: saved.git_commit,
      git_template: saved.git_template.trim() || null,
      policy: saved.policy,
    });
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function savePlan(): Promise<void> {
  const root = projectRoot.value;
  if (!root || busy.value) return;
  if (!intervalValid.value || !retainValid.value) return;
  busy.value = true;
  planError.value = "";
  error.value = "";
  try {
    applyPlan(
      await patrolConfigSave({
        project_root: root,
        enabled: form.value.enabled,
        interval_hours: Number(form.value.interval_hours),
        retain: Number(form.value.retain),
        archive_dir: form.value.archive_dir.trim() || null,
        git_commit: form.value.git_commit,
        git_template: form.value.git_template.trim() || null,
        policy: form.value.policy,
      }),
    );
    planOpen.value = false;
    planError.value = "";
    toast(t("patrolPlanSaved"));
  } catch (reason) {
    planError.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function runNow(): Promise<void> {
  const root = projectRoot.value;
  if (!root || busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    const result = await patrolRunNow({ project_root: root, lang: state.lang });
    lastRun.value = `${result.entry.id} · ${patrolGitLabel(state.lang, result.git)} · ${patrolDecisionLabel(state.lang, result.notify_decision)}`;
    toast(t("patrolRunDone", result.new_issues, result.structural_changes));
    await load();
    void loadLedger();
    void loadOverview();
    void loadProjectStatus();
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

let pinBusy = false;
let detailSeq = 0;

async function pin(entry: ArchiveEntryView): Promise<void> {
  const root = projectRoot.value;
  if (!root || pinBusy) return;
  pinBusy = true;
  error.value = "";
  try {
    plan.value = await patrolPinEntry({ project_root: root, id: entry.id, pinned: !entry.starred });
    history.value = await patrolHistoryList(root);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    pinBusy = false;
  }
}

async function openDetail(entry: ArchiveEntryView): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const seq = ++detailSeq;
  error.value = "";
  try {
    const res = await patrolEntryDetail({ project_root: root, id: entry.id });
    if (seq === detailSeq) detail.value = res;
  } catch (reason) {
    if (seq === detailSeq) {
      const msg = String(reason);
      error.value = msg;
      showToast(msg, { tone: "error" });
    }
  }
}

async function compare(): Promise<void> {
  const root = projectRoot.value;
  if (!root || !diffFrom.value || !diffTo.value || samePair.value) return;
  error.value = "";
  try {
    const result = await patrolDiffEntries({
      project_root: root,
      from: diffFrom.value,
      to: diffTo.value,
      lang: state.lang,
    });
    diffText.value = result.markdown;
    diffNote.value = result.markdown.trim() ? "" : t("patrolDiffEmpty");
  } catch (reason) {
    error.value = String(reason);
  }
}

async function exportScript(os: string): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  planError.value = "";
  scriptCopied.value = false;
  try {
    const discovered = await agentEnv({ project_root: root, allow_readonly_query: false });
    if (!discovered.cli_path) {
      planError.value = t("patrolScriptNoCli");
      return;
    }
    const script = await patrolScheduleScript({
      project_root: root,
      os,
      cli_path: discovered.cli_path,
    });
    toast(t("patrolScriptSaved", script.written_path));
    try {
      if (!(await tryCopyText(script.content))) { showToast(t("copyFailed"), { tone: "error" }); return; }
      scriptCopied.value = true;
    } catch (reason) {
      scriptCopied.value = false;
      toast(String(reason));
    }
  } catch (reason) {
    planError.value = String(reason);
  }
}

onActivated(() => {
  if (projectRoot.value) {
    void load();
    void loadLedger();
    void loadBloatDiagnostics();
  }
});

async function runFedDiff(): Promise<void> {
  const fromRoot = projectRoot.value;
  const toRoot = fedTargetRoot.value.trim();
  if (!fromRoot) return;
  if (!toRoot) {
    fedError.value = t("fedNeedTarget");
    return;
  }
  fedBusy.value = true;
  fedError.value = "";
  try {
    fedResult.value = await federationDiffEnvs({
      from_project_root: fromRoot,
      to_project_root: toRoot,
      from_label: fedFromLabel.value.trim() || undefined,
      to_label: fedToLabel.value.trim() || undefined,
    });
  } catch (reason) {
    fedError.value = String(reason);
    fedResult.value = null;
  } finally {
    fedBusy.value = false;
  }
}

async function copyFedMarkdown(): Promise<void> {
  const res = fedResult.value;
  if (!res) return;
  const lines = res.markdown
    ? res.markdown
    : [
        `# Multi-Env Diff (${res.from_label} -> ${res.to_label})`,
        "",
        res.summary,
        "",
        `- Added tables (${res.added_tables.length}): ${res.added_tables.join(", ") || "none"}`,
        `- Removed tables (${res.removed_tables.length}): ${res.removed_tables.join(", ") || "none"}`,
        `- Modified tables (${res.modified_tables.length}): ${res.modified_tables.map((m) => m.table).join(", ") || "none"}`,
      ].join("\n");
  try {
    if (!(await tryCopyText(lines))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    toast(t("fedMdCopied"));
  } catch (reason) {
    toast(String(reason));
  }
}

async function loadPreview(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  error.value = "";
  try {
    preview.value = await notifyPreviewDigest({ project_root: root, lang: state.lang });
  } catch (reason) {
    error.value = String(reason);
  }
}

watch(projectRoot, () => {
  plan.value = null;
  history.value = null;
  planOpen.value = false;
  detail.value = null;
  preview.value = null;
  diffText.value = "";
  diffNote.value = "";
  diffFrom.value = "";
  diffTo.value = "";
  fedResult.value = null;
  fedError.value = "";
  error.value = "";
  void load();
});

onMounted(() => {
  void load();
});
</script>

<template>
  <div class="canvas-container fluid-wide patrol-page">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("patrolTitle") }}</h1>
      </div>
      <div class="title-actions">
        <button class="btn btn-sm" :disabled="!entries.length" @click="copyLatestDigest()">
          <Icon name="copy" :size="12" />
          <span>{{ t("patrolCopyDigest") }}</span>
        </button>
        <button class="btn btn-sm" :disabled="!entries.length" @click="exportPatrolHtmlReport()">
          <Icon name="export" :size="12" />
          <span>{{ t("patrolExportHtmlReport") }}</span>
        </button>
        <button class="btn btn-sm" :disabled="!projectRoot" @click="planError = ''; planOpen = true">{{ t("patrolPlan") }}</button>
        <button class="btn btn-sm" :disabled="!projectRoot" @click="loadPreview()">{{ t("settingNotifyPreview") }}</button>
        <button class="btn btn-sm btn-primary" :disabled="busy || !projectRoot" @click="runNow()">
          {{ busy ? t("loading") : t("patrolRun") }}
        </button>
      </div>
    </div>

    <section v-if="!projectRoot" class="well patrol-well" role="status">
      <div class="section-note patrol-empty-block">{{ t("patrolNoProject") }}</div>
    </section>

    <template v-else>
      <div class="policy-strip patrol-strip">
        <span class="section-note">{{ t("patrolToggle") }}</span>
        <GovSwitch
          :model-value="plan?.enabled ?? false"
          :label="enabledText"
          :aria-label="t('patrolToggle')"
          :disabled="busy || !plan"
          @update:model-value="toggleEnabled()"
        />
        <span class="policy-sep">·</span>
        <span class="mono section-note">
          {{ history?.next_run_at ? t("patrolNextRun", formatStamp(history.next_run_at, state.lang)) : t("patrolNoPlan") }}
        </span>
      </div>
      <p v-if="lastRun" class="mono section-note patrol-note" role="status">{{ lastRun }}</p>
      <ErrorBanner v-if="error" :summary="error" />

      <section class="well patrol-well" :aria-label="t('fedTitle')">
        <div class="page-title-row" style="margin-bottom:0;align-items:center;">
          <div>
            <button
              type="button"
              class="btn btn-sm"
              :aria-expanded="fedOpen"
              @click="fedOpen = !fedOpen"
            >
              <span>{{ t("fedTitle") }}</span>
            </button>
          </div>
          <button
            v-if="fedOpen && fedResult"
            type="button"
            class="btn btn-sm"
            @click="copyFedMarkdown()"
          >
            <Icon name="copy" :size="12" />
            <span>{{ t("fedCopyMd") }}</span>
          </button>
        </div>

        <div v-if="fedOpen" style="display:flex;flex-direction:column;gap:8px;margin-top:8px;">
          <div style="display:flex;flex-wrap:wrap;gap:8px;align-items:center;">
            <select
              v-if="fedConnectionOptions.length"
              :value="fedTargetConnId"
              class="input"
              style="flex:0 1 220px;"
              :aria-label="t('fedTargetConnLabel')"
              @change="onPickFedConnection(($event.target as HTMLSelectElement).value)"
            >
              <option value="">{{ t("fedTargetConnPlaceholder") }}</option>
              <option v-for="conn in fedConnectionOptions" :key="conn.id" :value="conn.id">
                {{ conn.name }}
              </option>
            </select>
            <input
              v-model="fedTargetRoot"
              type="text"
              class="input"
              style="flex:1 1 240px;"
              :aria-label="t('fedTargetRootLabel')"
              :placeholder="t('fedTargetRootPlaceholder')"
            />
            <input
              v-model="fedFromLabel"
              type="text"
              class="input"
              style="width:110px;"
              :aria-label="t('fedFromLabel')"
              :placeholder="t('fedFromLabel')"
            />
            <input
              v-model="fedToLabel"
              type="text"
              class="input"
              style="width:110px;"
              :aria-label="t('fedToLabel')"
              :placeholder="t('fedToLabel')"
            />
            <button
              type="button"
              class="btn btn-sm btn-primary"
              :disabled="fedBusy"
              @click="runFedDiff()"
            >
              {{ fedBusy ? t("fedComparing") : t("fedCompareBtn") }}
            </button>
          </div>

          <ErrorBanner v-if="fedError" :summary="fedError" />

          <div v-if="fedResult" style="display:flex;flex-direction:column;gap:8px;">
            <div class="section-note">{{ fedResult.summary }}</div>
            <div style="display:flex;flex-wrap:wrap;gap:6px;">
              <span class="badge teal">{{ t("fedAddedTables", fedResult.added_tables.length) }}</span>
              <span class="badge issue">{{ t("fedRemovedTables", fedResult.removed_tables.length) }}</span>
              <span class="badge warn">{{ t("fedModifiedTables", fedResult.modified_tables.length) }}</span>
            </div>

            <div
              v-if="!fedResult.added_tables.length && !fedResult.removed_tables.length && !fedResult.modified_tables.length"
              class="section-note"
            >
              {{ t("fedNoDrift") }}
            </div>

            <div v-if="fedResult.added_tables.length" style="display:flex;flex-wrap:wrap;gap:4px;">
              <button
                v-for="tbl in fedResult.added_tables"
                :key="`add-${tbl}`"
                type="button"
                class="pill mono"
                style="cursor:pointer;"
                @click="openTable(tbl)"
              >
                + {{ tbl }}
              </button>
            </div>
            <div v-if="fedResult.removed_tables.length" style="display:flex;flex-wrap:wrap;gap:4px;">
              <button
                v-for="tbl in fedResult.removed_tables"
                :key="`rem-${tbl}`"
                type="button"
                class="pill mono"
                style="cursor:pointer;"
                @click="openTable(tbl)"
              >
                - {{ tbl }}
              </button>
            </div>
            <div v-if="fedResult.modified_tables.length" style="display:flex;flex-direction:column;gap:6px;">
              <div
                v-for="mod in fedResult.modified_tables"
                :key="`mod-${mod.table}`"
                class="section-note mono"
              >
                <button
                  type="button"
                  class="patrol-impact-source-btn mono"
                  @click="openTable(mod.table)"
                >
                  {{ mod.table }}
                </button>
                <span v-if="mod.added_columns.length"> · +{{ mod.added_columns.join(", ") }}</span>
                <span v-if="mod.removed_columns.length"> · -{{ mod.removed_columns.join(", ") }}</span>
                <span
                  v-for="col in mod.modified_columns"
                  :key="`${mod.table}-${col.column}`"
                >
                  · {{ col.column }}: {{ col.from_type ?? "?" }} → {{ col.to_type ?? "?" }}
                </span>
              </div>
            </div>
          </div>
        </div>
      </section>

      <div v-if="latestSummary" class="patrol-kpi-grid">
        <div class="patrol-kpi-card">
          <span class="patrol-kpi-label">{{ t("patrolKpiHealth") }}</span>
          <div class="patrol-kpi-value-row">
            <span class="patrol-health-pill" :class="`is-${latestSummary.health}`">{{ latestSummary.healthLabel }}</span>
          </div>
          <span class="section-note mono">{{ formatStamp(latestSummary.latest.created_at, state.lang) }}</span>
        </div>
        <div class="patrol-kpi-card">
          <span class="patrol-kpi-label">{{ t("patrolKpiIssues") }}</span>
          <div class="patrol-kpi-value-row">
            <strong class="patrol-kpi-num tabular">{{ latestSummary.latest.issue_count }}</strong>
            <span v-if="latestSummary.issueDeltaText" class="section-note tabular">{{ t("patrolKpiDeltaPrev", latestSummary.issueDeltaText) }}</span>
          </div>
          <span class="section-note" :title="archiveCountTitle">{{ t("patrolEntryCount", entries.length) }}</span>
        </div>
        <div class="patrol-kpi-card">
          <span class="patrol-kpi-label">{{ t("patrolKpiChanges") }}</span>
          <div class="patrol-kpi-value-row">
            <strong class="patrol-kpi-num tabular">{{ latestSummary.latest.change_total }}</strong>
          </div>
          <span class="section-note tabular">{{ t("patrolKpiScope", latestSummary.latest.table_count, latestSummary.latest.column_count) }}</span>
        </div>
        <div class="patrol-kpi-card">
          <span class="patrol-kpi-label">{{ t("patrolKpiImpact") }}</span>
          <div class="patrol-kpi-value-row">
            <strong class="patrol-kpi-num tabular">{{ totalImpactedTables }}</strong>
          </div>
          <span class="section-note mono tabular">ADS {{ latestSummary.adsCount }} · DWS {{ latestSummary.dwsCount }}</span>
        </div>
      </div>

      <div v-if="sparklineData" class="patrol-sparkline-strip">
        <div class="patrol-sparkline-meta">
          <span class="patrol-sparkline-title">{{ t("patrolTrendTitle") }}</span>
          <span class="section-note tabular">{{ t("patrolTrendLatest", sparklineData.latest) }}</span>
        </div>
        <svg
          class="patrol-sparkline-svg"
          :class="`is-${sparklineData.trend}`"
          :viewBox="`0 0 ${sparklineData.width} ${sparklineData.height}`"
          preserveAspectRatio="none"
          role="img"
          :aria-label="t('patrolTrendTitle')"
        >
          <polygon class="patrol-sparkline-area" :points="sparklineData.area" />
          <polyline class="patrol-sparkline-line" :points="sparklineData.polyline" fill="none" />
          <circle
            v-for="(pt, idx) in sparklineData.points"
            :key="idx"
            class="patrol-sparkline-dot"
            :cx="pt.x"
            :cy="pt.y"
            r="2.4"
          >
            <title>{{ pt.stamp }}: {{ pt.count }}</title>
          </circle>
        </svg>
        <button
          v-if="entries.length > 1"
          type="button"
          class="btn btn-sm"
          @click="jumpToComparePanel()"
        >
          <Icon name="barChart" :size="12" />
          <span>{{ t("patrolCompareRunsToggle") }}</span>
        </button>
      </div>

      <section class="well patrol-well" :aria-label="t('patrolBloatTitle')">
        <div class="section-head">
          <h2 class="section-title">{{ t("patrolBloatTitle") }}</h2>
          <button type="button" class="btn btn-sm" :disabled="bloatBusy" @click="loadBloatDiagnostics()">
            {{ t("patrolBloatRefresh") }}
          </button>
        </div>
        <ErrorBanner v-if="bloatError" :summary="bloatError" />
        <div v-else-if="bloatDiag" class="patrol-delta-metrics tabular">
          <span class="patrol-delta-pill">
            {{ t("patrolBloatFindings", bloatDiag.bloat_findings.length) }}
          </span>
          <span class="patrol-delta-pill">
            {{ t("patrolBloatShadows", bloatDiag.shadow_copies.length) }}
          </span>
          <span v-if="!bloatDiag.bloat_findings.length && !bloatDiag.shadow_copies.length" class="section-note">
            {{ t("patrolBloatEmpty") }}
          </span>
        </div>
        <div v-if="bloatDiag?.bloat_findings.length" class="patrol-impact-groups">
          <div v-for="item in bloatDiag.bloat_findings.slice(0, 8)" :key="`${item.table}-${item.reason}`" class="patrol-impact-group">
            <button type="button" class="patrol-impact-source-btn mono" @click="openTable(item.table)">
              {{ item.table }}
            </button>
            <span class="section-note">{{ item.reason }} ({{ item.column_count }})</span>
            <button type="button" class="btn btn-sm btn-quiet" @click="openLineageForTable(item.table)">
              {{ state.lang === "en" ? "Lineage" : "血缘" }}
            </button>
          </div>
        </div>
        <div v-if="bloatDiag?.shadow_copies.length" class="patrol-impact-groups">
          <div class="section-note" style="font-weight:600;">{{ t("patrolBloatShadowsTitle") }}</div>
          <div
            v-for="group in bloatDiag.shadow_copies.slice(0, 8)"
            :key="`${group.primary_table}-${group.copies.join(',')}`"
            class="patrol-impact-group"
            style="flex-wrap:wrap;"
          >
            <button type="button" class="patrol-impact-source-btn mono" @click="openTable(group.primary_table)">
              {{ group.primary_table }}
            </button>
            <button type="button" class="btn btn-sm btn-quiet" @click="openLineageForTable(group.primary_table)">
              {{ state.lang === "en" ? "Lineage" : "血缘" }}
            </button>
            <span class="patrol-delta-pill tabular">{{ t("patrolBloatSimilarity", Math.round(group.max_similarity * 100)) }}</span>
            <span class="section-note">{{ group.reason }}</span>
            <div style="display:flex;flex-wrap:wrap;gap:6px;">
              <button
                v-for="copyName in group.copies"
                :key="copyName"
                type="button"
                class="btn btn-sm mono"
                @click="openTable(copyName)"
              >
                {{ copyName }}
              </button>
            </div>
          </div>
        </div>
      </section>

      <div v-if="impactGroups.length" class="well patrol-well patrol-impact-card" role="alert">
        <div class="section-head">
          <h2 class="section-title">{{ t("patrolImpactTitle") }}</h2>
          <span class="badge mono patrol-impact-badge">{{ t("patrolImpactBadge", totalImpactedTables) }}</span>
        </div>
        <div class="patrol-filter-bar">
          <div class="dc-search patrol-filter-search">
            <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
            <input v-model="impactQuery" class="input" type="text" :placeholder="t('patrolImpactSearch')" />
          </div>
          <div class="patrol-filter-chips">
            <button type="button" class="patrol-chip" :class="{ active: impactLayer === 'ALL' }" @click="impactLayer = 'ALL'">{{ t("patrolImpactLayerAll") }}</button>
            <button type="button" class="patrol-chip is-ads" :class="{ active: impactLayer === 'ADS' }" @click="impactLayer = 'ADS'">ADS</button>
            <button type="button" class="patrol-chip is-dws" :class="{ active: impactLayer === 'DWS' }" @click="impactLayer = 'DWS'">DWS</button>
            <span class="section-note tabular">{{ filteredImpactCount }} / {{ totalImpactedTables }}</span>
          </div>
        </div>
        <div v-if="!filteredImpactGroups.length" class="section-note">{{ t("patrolImpactNoMatch") }}</div>
        <div v-else class="patrol-impact-groups">
          <div v-for="group in filteredImpactGroups" :key="group.source" class="patrol-impact-group">
            <div class="patrol-impact-head">
              <button type="button" class="patrol-impact-source-btn mono" @click="openTable(group.source)">
                {{ t("patrolImpactSource", group.source, group.items.length) }}
              </button>
              <button type="button" class="btn btn-sm" @click="askAiAboutImpactGroup(group.source, group.items)">
                <Icon name="spark" :size="12" />
                <span>{{ state.lang === "zh" ? "问 AI 解读变更" : "Ask AI" }}</span>
              </button>
            </div>
            <ul class="patrol-impact-list">
              <li v-for="item in group.items" :key="`${item.source_table}-${item.affected_table}`" class="patrol-impact-row">
                <span class="badge mono patrol-layer-badge" :class="`patrol-layer-${item.layer.toLowerCase()}`">{{ item.layer }}</span>
                <span class="mono">{{ item.affected_table }}</span>
                <span class="section-note tabular">{{ t("patrolImpactHops", item.hops) }}</span>
                <span class="section-note mono patrol-impact-path">{{ item.path.join(" → ") }}</span>
                <span class="patrol-impact-actions">
                  <button type="button" class="btn btn-sm" @click="openTable(item.affected_table)">{{ t("patrolOpenTable") }}</button>
                  <button type="button" class="btn btn-sm" @click="openLineageForTable(item.affected_table)">{{ state.lang === "en" ? "Lineage" : "血缘" }}</button>
                  <button type="button" class="btn btn-sm" @click="verifyImpactTable(item.affected_table)">{{ t("patrolVerifyQuery") }}</button>
                </span>
              </li>
            </ul>
          </div>
        </div>
      </div>

      <div class="well patrol-well">
        <div class="section-head">
          <h2 class="section-title">{{ t("patrolTimeline") }}</h2>
          <span class="badge mono" :title="archiveCountTitle">{{ t("patrolEntryCount", entries.length) }}</span>
        </div>
        <div v-if="entries.length" class="patrol-filter-bar">
          <div class="dc-search patrol-filter-search">
            <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
            <input v-model="archiveQuery" class="input" type="text" :placeholder="t('patrolArchiveSearch')" />
          </div>
          <div class="patrol-filter-chips">
            <button type="button" class="patrol-chip" :class="{ active: archiveFilter === 'all' }" @click="archiveFilter = 'all'">{{ t("patrolFilterAll") }}</button>
            <button type="button" class="patrol-chip" :class="{ active: archiveFilter === 'pinned' }" @click="archiveFilter = 'pinned'">{{ t("patrolFilterPinned") }}</button>
            <button type="button" class="patrol-chip" :class="{ active: archiveFilter === 'issues' }" @click="archiveFilter = 'issues'">{{ t("patrolFilterIssues") }}</button>
            <button type="button" class="patrol-chip" :class="{ active: archiveFilter === 'changes' }" @click="archiveFilter = 'changes'">{{ t("patrolFilterChanges") }}</button>
            <button
              v-if="archiveFilter !== 'all' || archiveQuery.trim()"
              type="button"
              class="btn btn-sm btn-quiet"
              @click="archiveFilter = 'all'; archiveQuery = ''"
            >
              {{ t("patrolFilterReset") }}
            </button>
          </div>
        </div>
        <div v-if="entries.length && !filteredEntries.length" class="section-note">{{ t("patrolFilterEmpty") }}</div>
        <div v-else-if="entries.length" class="archive-timeline">
          <div v-for="entry in filteredEntries" :key="entry.id" class="policy-strip patrol-strip">
            <span class="mono patrol-entry-time">{{ formatStamp(entry.created_at, state.lang) }}</span>
            <span class="section-note">{{ t("patrolIssues") }} {{ entry.issue_count }}</span>
            <span class="section-note">{{ t("patrolStructural") }} {{ entry.change_total }}</span>
            <span class="section-note mono">{{ entry.table_count }} / {{ entry.column_count }}</span>
            <span v-if="entry.starred" class="badge mono">{{ t("patrolPin") }}</span>
            <div class="patrol-entry-actions">
              <button type="button" class="btn btn-sm" :title="t('patrolCopyDigest')" @click="copyEntryDigest(entry)">
                <Icon name="copy" :size="12" />
              </button>
              <button class="btn btn-sm" @click="openDetail(entry)">{{ t("patrolDetail") }}</button>
              <button class="btn btn-sm" @click="pin(entry)">{{ entry.starred ? t("patrolUnpin") : t("patrolPin") }}</button>
            </div>
          </div>
        </div>
        <div v-else class="archive-timeline">
          <div class="section-note patrol-empty-block">{{ t("patrolEmptyTitle") }}</div>
          <p class="section-note">{{ t("patrolEmptyHint") }}</p>
        </div>
      </div>

      <div v-if="entries.length > 1" ref="comparePanelEl" class="well patrol-well-tight patrol-delta-panel">
        <div class="section-head">
          <h2 class="section-title">{{ t("patrolDiffTitle") }}</h2>
        </div>
        <div class="patrol-diff-row">
          <select v-model="diffFrom" class="select patrol-diff-select" :aria-label="t('patrolCompareRunA')">
            <option v-for="entry in entries" :key="entry.id" :value="entry.id">
              {{ formatStamp(entry.created_at, state.lang) }} · {{ shortId(entry.id) }}
            </option>
          </select>
          <span class="section-note">→</span>
          <select v-model="diffTo" class="select patrol-diff-select" :aria-label="t('patrolCompareRunB')">
            <option v-for="entry in entries" :key="entry.id" :value="entry.id">
              {{ formatStamp(entry.created_at, state.lang) }} · {{ shortId(entry.id) }}
            </option>
          </select>
          <button class="btn btn-sm" :disabled="samePair" @click="compare()">{{ t("patrolCompare") }}</button>
          <button v-if="runDelta" type="button" class="btn btn-sm" @click="copyRunDeltaMarkdown()">
            <Icon name="copy" :size="12" />
            <span>{{ t("patrolCopyDeltaMd") }}</span>
          </button>
          <button v-if="diffText" type="button" class="btn btn-sm" @click="copyDiffText()">
            <Icon name="copy" :size="12" />
            <span>{{ t("patrolCopyDiff") }}</span>
          </button>
          <button v-if="diffText" type="button" class="btn btn-sm" @click="askAiAboutDiff()">
            <Icon name="spark" :size="12" />
            <span>{{ state.lang === "zh" ? "问 AI 解读变更" : "Ask AI" }}</span>
          </button>
        </div>
        <div v-if="runDelta" class="patrol-delta-metrics tabular">
          <span class="patrol-delta-pill" :class="runDelta.issueDelta > 0 ? 'is-up' : runDelta.issueDelta < 0 ? 'is-down' : ''">
            {{ t("patrolDeltaIssues") }}: <strong>{{ runDelta.issueDeltaText }}</strong>
          </span>
          <span class="patrol-delta-pill is-up">
            {{ t("patrolDeltaNew") }}: <strong>+{{ runDelta.added }}</strong>
          </span>
          <span class="patrol-delta-pill is-down">
            {{ t("patrolDeltaResolved") }}: <strong>-{{ runDelta.resolved }}</strong>
          </span>
          <span class="patrol-delta-pill">
            {{ t("patrolDeltaChanges") }}: <strong>{{ runDelta.changeDeltaText }}</strong>
          </span>
        </div>
        <p v-if="samePairNote" class="cw-warn" role="alert">
          <Icon name="alert" :size="12" />
          <span>{{ samePairNote }}</span>
        </p>
        <p v-if="diffNote" class="section-note patrol-note" role="status">
          <Icon name="check" :size="12" />
          <span>{{ diffNote }}</span>
        </p>
        <VimViewer v-if="diffText" :text="diffText" filename="diff.patch" max-height="320px" class="patrol-note" />
      </div>
    </template>

    <div v-if="planOpen" class="backdrop drawer-backdrop" @click.self="planModal.closeFromOverlay()">
      <aside ref="planEl" class="drawer-sheet wide" role="dialog" aria-modal="true" :aria-label="t('patrolPlan')">
        <div class="modal-head">
          <div class="modal-title">{{ t("patrolPlan") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="planModal.close()">
            <Icon name="close" :size="14" />
          </button>
        </div>
        <div class="modal-body">
          <ErrorBanner v-if="planError" :summary="planError" />
          <div class="setting-row">
            <label class="setting-label" for="patrol-interval">{{ t("patrolPlanInterval") }}</label>
            <div class="setting-field-group">
              <input
                id="patrol-interval"
                v-model.number="form.interval_hours"
                class="input patrol-range-input"
                type="number"
                min="1"
                max="720"
                :aria-invalid="intervalError ? 'true' : undefined"
                :aria-describedby="intervalError ? 'patrol-interval-error' : undefined"
              />
              <span v-if="intervalError" id="patrol-interval-error" class="setting-inline-error" role="alert">
                <Icon name="alert" :size="12" />
                <span>{{ intervalError }}</span>
              </span>
            </div>
          </div>
          <div class="setting-row">
            <label class="setting-label" for="patrol-retain">{{ t("patrolPlanRetain") }}</label>
            <div class="setting-field-group">
              <input
                id="patrol-retain"
                v-model.number="form.retain"
                class="input patrol-range-input"
                type="number"
                min="1"
                max="365"
                :aria-invalid="retainError ? 'true' : undefined"
                :aria-describedby="retainError ? 'patrol-retain-error' : undefined"
              />
              <span v-if="retainError" id="patrol-retain-error" class="setting-inline-error" role="alert">
                <Icon name="alert" :size="12" />
                <span>{{ retainError }}</span>
              </span>
            </div>
          </div>
          <div class="setting-row">
            <label class="setting-label" for="patrol-archive">{{ t("patrolPlanArchive") }}</label>
            <input id="patrol-archive" v-model="form.archive_dir" class="input mono" type="text" autocomplete="off" />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPlanGit") }}</span>
            <GovSwitch v-model="form.git_commit" :label="t('patrolPlanGit')" :aria-label="t('patrolPlanGit')" />
          </div>
          <div class="setting-row">
            <label class="setting-label" for="patrol-template">{{ t("patrolPlanTemplate") }}</label>
            <input id="patrol-template" v-model="form.git_template" class="input mono" type="text" autocomplete="off" />
          </div>
          <div class="section-head setting-sub-tabs">
            <h2 class="section-title">{{ t("patrolPlanPolicy") }}</h2>
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPolicyNew") }}</span>
            <GovSwitch
              v-model="form.policy.send_on_new_issues"
              :label="t('patrolPolicyNew')"
              :aria-label="t('patrolPolicyNew')"
            />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPolicyStructural") }}</span>
            <GovSwitch
              v-model="form.policy.send_on_structural_changes"
              :label="t('patrolPolicyStructural')"
              :aria-label="t('patrolPolicyStructural')"
            />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPolicyFirst") }}</span>
            <GovSwitch
              v-model="form.policy.send_on_first_run"
              :label="t('patrolPolicyFirst')"
              :aria-label="t('patrolPolicyFirst')"
            />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolScriptExport") }}</span>
            <div class="patrol-script-actions">
              <button class="btn btn-sm" @click="exportScript('windows')">Windows</button>
              <button class="btn btn-sm" @click="exportScript('macos')">macOS</button>
              <button class="btn btn-sm" @click="exportScript('linux')">Linux</button>
            </div>
          </div>
          <p v-if="scriptCopied" class="section-note patrol-note" role="status">
            <Icon name="check" :size="12" />
            <span>{{ t("patrolScriptCopied") }}</span>
          </p>
          <div class="patrol-detail-actions">
            <button class="btn btn-primary" :disabled="busy || !intervalValid || !retainValid" @click="savePlan()">
              {{ t("patrolPlanSave") }}
            </button>
            <button class="btn" @click="planModal.close()">{{ t("cancel") }}</button>
          </div>
        </div>
      </aside>
    </div>

    <div v-if="detail" class="backdrop drawer-backdrop" @click.self="detailModal.closeFromOverlay()">
      <aside ref="detailEl" class="drawer-sheet wide" role="dialog" aria-modal="true" :aria-label="t('patrolDetail')">
        <div class="modal-head">
          <div>
            <div class="modal-title mono">{{ detail.entry.id }}</div>
            <div class="section-note">{{ formatStamp(detail.entry.created_at, state.lang) }}</div>
          </div>
          <div class="patrol-entry-actions">
            <button
              v-if="detail.issues_markdown"
              type="button"
              class="btn btn-sm"
              @click="detailModal.close(); go('issues')"
            >
              {{ state.lang === "en" ? "Open Issues" : "前往问题清单" }}
            </button>
            <button type="button" class="btn btn-sm" @click="copyDetailIssues()">
              <Icon name="copy" :size="12" />
              <span>{{ t("patrolCopyIssues") }}</span>
            </button>
            <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="detailModal.close()">
              <Icon name="close" :size="14" />
            </button>
          </div>
        </div>
        <div class="modal-body">
          <div class="policy-strip patrol-strip">
            <span class="section-note">{{ t("patrolIssues") }} {{ detail.entry.issue_count }}</span>
            <span class="section-note">{{ t("patrolStructural") }} {{ detail.entry.change_total }}</span>
            <span class="section-note mono">{{ detail.entry.table_count }} / {{ detail.entry.column_count }}</span>
          </div>
          <VimViewer :text="detail.issues_markdown" filename="issues.md" max-height="460px" class="patrol-note" />
        </div>
      </aside>
    </div>

    <div v-if="preview" class="backdrop" @click.self="previewModal.closeFromOverlay()">
      <div ref="previewEl" class="modal-sheet patrol-preview-sheet" role="dialog" aria-modal="true" :aria-label="t('settingNotifyPreview')">
        <div class="modal-head">
          <div>
            <div class="modal-title">{{ t("settingNotifyPreview") }}</div>
            <div class="section-note">{{ patrolDecisionLabel(state.lang, preview.send_decision) }}</div>
          </div>
          <div class="patrol-entry-actions">
            <button type="button" class="btn btn-sm" @click="copyPreviewDigest()">
              <Icon name="copy" :size="12" />
              <span>{{ t("patrolCopyDigest") }}</span>
            </button>
            <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="previewModal.close()">
              <Icon name="close" :size="14" />
            </button>
          </div>
        </div>
        <div class="modal-body">
          <p class="mono patrol-preview-title">{{ preview.title }}</p>
          <VimViewer :text="preview.text" :filename="preview.title" max-height="320px" class="patrol-note" />
          <p class="section-note patrol-preview-note">
            {{ t("patrolNewIssues") }} {{ preview.new_issues }} · {{ t("patrolIssues") }} {{ preview.total_issues }}
          </p>
        </div>
      </div>
    </div>
  </div>
</template>
