<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "../Icon.vue";
import { tryCopyText } from "../clipboard";
import { tableDetail, type CatalogColumn, type CatalogTable } from "../api";
import { showToast, t, toast } from "../state";
import { useModal } from "../useModal";

type DdlDialect = "mysql" | "doris" | "postgres" | "sqlite" | "sqlserver";
type DiffStatus = "added" | "removed" | "type_changed" | "comment_changed" | "same";

interface DiffRow {
  name: string;
  status: DiffStatus;
  curType: string;
  curComment: string;
  tgtType: string;
  tgtComment: string;
}

interface ErNeighbor {
  name: string;
  schema: string;
  shortName: string;
  columnCount: number;
  relation: "fk" | "lineage" | "schema";
  label: string;
  viaCol: string;
}

const props = defineProps<{
  table: CatalogTable | null;
  columns: CatalogColumn[];
  allTables: CatalogTable[];
  projectRoot: string;
  dialectKey: string;
  directUpstreamTables: string[];
  directDownstreamTables: string[];
  ddlOpen: boolean;
  compareOpen: boolean;
  erOpen: boolean;
}>();

const emit = defineEmits<{
  "update:ddlOpen": [value: boolean];
  "update:compareOpen": [value: boolean];
  "update:erOpen": [value: boolean];
  "open-table": [name: string];
}>();

function keysOf(row: CatalogColumn): string[] {
  const keys: string[] = [];
  if (row.primary_key) keys.push("PK");
  if (row.unique && !row.primary_key) keys.push("UK");
  return keys;
}

function commentOf(row: CatalogColumn): string {
  return (row.source_comment ?? "").trim() || (row.draft_comment ?? "").trim();
}

function businessOf(row: CatalogColumn): string {
  return (row.confirmed_note ?? "").trim();
}

function quoteIdent(name: string, driver: string): string {
  if (driver === "mysql" || driver === "doris" || driver === "starrocks") return `\`${name.replace(/`/g, "``")}\``;
  if (driver === "sqlserver" || driver === "mssql") return `[${name.replace(/]/g, "]]")}]`;
  return `"${name.replace(/"/g, '""')}"`;
}

function escSqlStr(text: string): string {
  return text.replace(/'/g, "''");
}

function inferDialect(): DdlDialect {
  const key = props.dialectKey.toLowerCase();
  if (key.includes("postgres") || key === "pg") return "postgres";
  if (key.includes("sqlite")) return "sqlite";
  if (key.includes("sqlserver") || key.includes("mssql")) return "sqlserver";
  if (key.includes("doris") || key.includes("starrocks")) return "doris";
  return "mysql";
}

const ddlEl = ref<HTMLElement | null>(null);
const ddlDialect = ref<DdlDialect>("mysql");
const ddlCopied = ref(false);
const ddlOpenRef = computed(() => props.ddlOpen);
const ddlModal = useModal({
  open: ddlOpenRef,
  container: ddlEl,
  onClose: () => {
    emit("update:ddlOpen", false);
  },
});

watch(
  () => props.ddlOpen,
  (isOpen) => {
    if (isOpen) {
      ddlDialect.value = inferDialect();
      ddlCopied.value = false;
    }
  },
);

const generatedDdl = computed(() => {
  const current = props.table;
  if (!current) return "";
  const d = ddlDialect.value;
  const tblRef =
    d === "sqlite" || !current.schema
      ? quoteIdent(current.name, d)
      : `${quoteIdent(current.schema, d)}.${quoteIdent(current.name, d)}`;
  const bodyLines: string[] = [];
  const pkCols: string[] = [];
  const uniqCols: string[] = [];
  for (const col of props.columns) {
    const keys = keysOf(col);
    if (keys.includes("PK")) pkCols.push(col.name);
    else if (keys.includes("UK") || keys.includes("UQ")) uniqCols.push(col.name);
    const nullClause = col.nullable ? "NULL" : "NOT NULL";
    const desc = (businessOf(col) || commentOf(col)).trim();
    const commentClause = (d === "mysql" || d === "doris") && desc ? ` COMMENT '${escSqlStr(desc)}'` : "";
    bodyLines.push(`  ${quoteIdent(col.name, d)} ${col.data_type || "TEXT"} ${nullClause}${commentClause}`);
  }
  if (pkCols.length) {
    bodyLines.push(`  PRIMARY KEY (${pkCols.map((n) => quoteIdent(n, d)).join(", ")})`);
  }
  for (const u of uniqCols) {
    bodyLines.push(`  UNIQUE (${quoteIdent(u, d)})`);
  }
  const tblComment = (current.comment ?? "").trim();
  if (d === "mysql" || d === "doris") {
    const tail = tblComment ? `) COMMENT='${escSqlStr(tblComment)}';` : ");";
    return `CREATE TABLE ${tblRef} (\n${bodyLines.join(",\n")}\n${tail}`;
  }
  const base = `CREATE TABLE ${tblRef} (\n${bodyLines.join(",\n")}\n);`;
  if (d === "postgres") {
    const extra: string[] = [];
    if (tblComment) extra.push(`COMMENT ON TABLE ${tblRef} IS '${escSqlStr(tblComment)}';`);
    for (const col of props.columns) {
      const desc = (businessOf(col) || commentOf(col)).trim();
      if (desc) extra.push(`COMMENT ON COLUMN ${tblRef}.${quoteIdent(col.name, d)} IS '${escSqlStr(desc)}';`);
    }
    return extra.length ? `${base}\n\n${extra.join("\n")}` : base;
  }
  return base;
});

async function copyDdl(): Promise<void> {
  if (!generatedDdl.value) return;
  if (!(await tryCopyText(generatedDdl.value))) {
    showToast(t("copyFailed"), { tone: "error" });
    return;
  }
  ddlCopied.value = true;
  toast(t("tableDdlCopied"));
  window.setTimeout(() => {
    ddlCopied.value = false;
  }, 1800);
}

const compareEl = ref<HTMLElement | null>(null);
const compareTargetName = ref("");
const compareLoading = ref(false);
const compareError = ref("");
const compareColumns = ref<CatalogColumn[]>([]);
const compareFilter = ref<"all" | DiffStatus>("all");
const compareView = ref<"diff" | "ddl">("diff");
const compareDdlDialect = ref<DdlDialect>("mysql");
const compareDdlCopied = ref(false);
let compareSeq = 0;

const compareOpenRef = computed(() => props.compareOpen);
const compareModal = useModal({
  open: compareOpenRef,
  container: compareEl,
  onClose: () => {
    emit("update:compareOpen", false);
  },
});

const compareOptions = computed(() =>
  props.allTables.filter((item) => item.name !== props.table?.name),
);

async function loadCompareTarget(): Promise<void> {
  const root = props.projectRoot;
  const targetName = compareTargetName.value;
  if (!root || !targetName) {
    compareColumns.value = [];
    return;
  }
  const seq = ++compareSeq;
  compareLoading.value = true;
  compareError.value = "";
  try {
    const res = await tableDetail(root, targetName, false);
    if (seq === compareSeq) {
      compareColumns.value = Array.isArray(res?.columns) ? res.columns : [];
    }
  } catch (err) {
    if (seq === compareSeq) {
      compareError.value = t("tableCompareFailed", err instanceof Error ? err.message : String(err));
      compareColumns.value = [];
    }
  } finally {
    if (seq === compareSeq) compareLoading.value = false;
  }
}

watch(
  () => props.compareOpen,
  (isOpen) => {
    if (isOpen) {
      compareView.value = "diff";
      compareDdlDialect.value = inferDialect();
      compareDdlCopied.value = false;
      if (!compareTargetName.value && compareOptions.value.length) {
        compareTargetName.value = compareOptions.value[0].name;
        void loadCompareTarget();
      }
    }
  },
);

const schemaDiffRows = computed<DiffRow[]>(() => {
  if (!compareTargetName.value || compareLoading.value) return [];
  const curMap = new Map(props.columns.map((col) => [col.name.toLowerCase(), col]));
  const tgtMap = new Map(compareColumns.value.map((col) => [col.name.toLowerCase(), col]));
  const names = new Set<string>([...curMap.keys(), ...tgtMap.keys()]);
  const out: DiffRow[] = [];
  for (const key of names) {
    const cur = curMap.get(key);
    const tgt = tgtMap.get(key);
    if (cur && !tgt) {
      out.push({
        name: cur.name,
        status: "added",
        curType: cur.data_type || "",
        curComment: (businessOf(cur) || commentOf(cur)).trim(),
        tgtType: "",
        tgtComment: "",
      });
    } else if (!cur && tgt) {
      out.push({
        name: tgt.name,
        status: "removed",
        curType: "",
        curComment: "",
        tgtType: tgt.data_type || "",
        tgtComment: (businessOf(tgt) || commentOf(tgt)).trim(),
      });
    } else if (cur && tgt) {
      const curType = cur.data_type || "";
      const tgtType = tgt.data_type || "";
      const curComment = (businessOf(cur) || commentOf(cur)).trim();
      const tgtComment = (businessOf(tgt) || commentOf(tgt)).trim();
      let status: DiffStatus = "same";
      if (curType.toLowerCase() !== tgtType.toLowerCase()) status = "type_changed";
      else if (curComment !== tgtComment) status = "comment_changed";
      out.push({ name: cur.name, status, curType, curComment, tgtType, tgtComment });
    }
  }
  const order: Record<DiffStatus, number> = {
    added: 0,
    removed: 1,
    type_changed: 2,
    comment_changed: 3,
    same: 4,
  };
  return out.sort((a, b) => order[a.status] - order[b.status] || a.name.localeCompare(b.name));
});

const schemaDiffCounts = computed(() => {
  const counts = { added: 0, removed: 0, type_changed: 0, comment_changed: 0, same: 0 };
  for (const row of schemaDiffRows.value) counts[row.status] += 1;
  return counts;
});

const filteredDiffRows = computed(() =>
  compareFilter.value === "all"
    ? schemaDiffRows.value
    : schemaDiffRows.value.filter((row) => row.status === compareFilter.value),
);

function diffStatusLabel(status: DiffStatus): string {
  if (status === "added") return t("tableCompareFilterAdded");
  if (status === "removed") return t("tableCompareFilterRemoved");
  if (status === "type_changed") return t("tableCompareFilterType");
  if (status === "comment_changed") return t("tableCompareFilterComment");
  return t("tableCompareFilterSame");
}

async function copySchemaDiffMarkdown(): Promise<void> {
  const curName = props.table?.name ?? "";
  const tgtName = compareTargetName.value;
  if (!curName || !tgtName || !schemaDiffRows.value.length) return;
  const lines = [
    `## Schema Diff: \`${curName}\` vs \`${tgtName}\``,
    "",
    "| Column | Status | Current | Target |",
    "| --- | --- | --- | --- |",
    ...schemaDiffRows.value.map((row) => {
      const curDesc = row.curType ? `${row.curType}${row.curComment ? ` (${row.curComment})` : ""}` : "—";
      const tgtDesc = row.tgtType ? `${row.tgtType}${row.tgtComment ? ` (${row.tgtComment})` : ""}` : "—";
      return `| \`${row.name}\` | ${diffStatusLabel(row.status)} | ${curDesc} | ${tgtDesc} |`;
    }),
  ];
  if (!(await tryCopyText(lines.join("\n")))) {
    showToast(t("copyFailed"), { tone: "error" });
    return;
  }
  toast(t("tableCompareCopied"));
}

const generatedMigrationDdl = computed(() => {
  const curName = props.table?.name ?? "";
  const tgtRaw = compareTargetName.value;
  if (!curName || !tgtRaw || !schemaDiffRows.value.length) return "";
  const d = compareDdlDialect.value;
  const tgtOpt = compareOptions.value.find((item) => item.name === tgtRaw);
  const tgtSchema = tgtOpt?.schema ?? "";
  const tgtBareName = tgtSchema && tgtRaw.startsWith(`${tgtSchema}.`) ? tgtRaw.slice(tgtSchema.length + 1) : tgtRaw.includes(".") ? tgtRaw.slice(tgtRaw.lastIndexOf(".") + 1) : tgtRaw;
  const tblRef =
    d === "sqlite" || !tgtSchema
      ? quoteIdent(tgtBareName, d)
      : `${quoteIdent(tgtSchema, d)}.${quoteIdent(tgtBareName, d)}`;
  const curMap = new Map(props.columns.map((col) => [col.name.toLowerCase(), col]));
  const stmts: string[] = [];
  for (const row of schemaDiffRows.value) {
    if (row.status === "same") continue;
    const qCol = quoteIdent(row.name, d);
    const curCol = curMap.get(row.name.toLowerCase());
    const colType = row.curType || curCol?.data_type || "TEXT";
    const nullClause = curCol?.nullable === false ? "NOT NULL" : "NULL";
    const desc = (row.curComment || "").trim();
    if (row.status === "added") {
      if (d === "mysql" || d === "doris") {
        const commentPart = desc ? ` COMMENT '${escSqlStr(desc)}'` : "";
        stmts.push(`ALTER TABLE ${tblRef} ADD COLUMN ${qCol} ${colType} ${nullClause}${commentPart};`);
      } else if (d === "postgres") {
        stmts.push(`ALTER TABLE ${tblRef} ADD COLUMN ${qCol} ${colType} ${nullClause};`);
        if (desc) stmts.push(`COMMENT ON COLUMN ${tblRef}.${qCol} IS '${escSqlStr(desc)}';`);
      } else if (d === "sqlite") {
        const sqliteNull = curCol?.nullable === false ? " NOT NULL" : "";
        stmts.push(`ALTER TABLE ${tblRef} ADD COLUMN ${qCol} ${colType}${sqliteNull};`);
      } else {
        stmts.push(`ALTER TABLE ${tblRef} ADD ${qCol} ${colType} ${nullClause};`);
        if (desc) {
          stmts.push(`EXEC sp_addextendedproperty @name = N'MS_Description', @value = N'${escSqlStr(desc)}', @level0type = N'SCHEMA', @level0name = N'${escSqlStr(tgtSchema || "dbo")}', @level1type = N'TABLE', @level1name = N'${escSqlStr(tgtBareName)}', @level2type = N'COLUMN', @level2name = N'${escSqlStr(row.name)}';`);
        }
      }
    } else if (row.status === "type_changed") {
      if (d === "mysql" || d === "doris") {
        const commentPart = desc ? ` COMMENT '${escSqlStr(desc)}'` : "";
        stmts.push(`ALTER TABLE ${tblRef} MODIFY COLUMN ${qCol} ${colType} ${nullClause}${commentPart};`);
      } else if (d === "postgres") {
        stmts.push(`ALTER TABLE ${tblRef} ALTER COLUMN ${qCol} TYPE ${colType};`);
        if (desc && desc !== row.tgtComment) stmts.push(`COMMENT ON COLUMN ${tblRef}.${qCol} IS '${escSqlStr(desc)}';`);
      } else if (d === "sqlite") {
        stmts.push(`-- Review only: SQLite does not support ALTER COLUMN TYPE for ${row.name} (${row.tgtType || "unknown"} -> ${colType}); recreate table to migrate.`);
      } else {
        stmts.push(`ALTER TABLE ${tblRef} ALTER COLUMN ${qCol} ${colType} ${nullClause};`);
      }
    } else if (row.status === "comment_changed") {
      if (d === "mysql" || d === "doris") {
        stmts.push(`ALTER TABLE ${tblRef} MODIFY COLUMN ${qCol} ${colType} ${nullClause} COMMENT '${escSqlStr(desc)}';`);
      } else if (d === "postgres") {
        stmts.push(`COMMENT ON COLUMN ${tblRef}.${qCol} IS '${escSqlStr(desc)}';`);
      } else if (d === "sqlite") {
        stmts.push(`-- Review only: SQLite does not support column comments for ${row.name}: ${desc.replace(/\r?\n/g, " ")}`);
      } else {
        stmts.push(`EXEC sp_updateextendedproperty @name = N'MS_Description', @value = N'${escSqlStr(desc)}', @level0type = N'SCHEMA', @level0name = N'${escSqlStr(tgtSchema || "dbo")}', @level1type = N'TABLE', @level1name = N'${escSqlStr(tgtBareName)}', @level2type = N'COLUMN', @level2name = N'${escSqlStr(row.name)}';`);
      }
    } else if (row.status === "removed") {
      stmts.push(`-- Review only (not dropped automatically): column ${row.name} (${row.tgtType || "unknown"}) exists only in target table`);
    }
  }
  return stmts.join("\n");
});

async function copyMigrationDdl(): Promise<void> {
  if (!generatedMigrationDdl.value) return;
  if (!(await tryCopyText(generatedMigrationDdl.value))) {
    showToast(t("copyFailed"), { tone: "error" });
    return;
  }
  compareDdlCopied.value = true;
  toast(t("tableCompareDdlCopied"));
  window.setTimeout(() => {
    compareDdlCopied.value = false;
  }, 1800);
}

const erEl = ref<HTMLElement | null>(null);
const erCopied = ref(false);
const erOpenRef = computed(() => props.erOpen);
const erModal = useModal({
  open: erOpenRef,
  container: erEl,
  onClose: () => {
    emit("update:erOpen", false);
  },
});

watch(
  () => props.erOpen,
  (isOpen) => {
    if (isOpen) erCopied.value = false;
  },
);

const erNeighbors = computed<ErNeighbor[]>(() => {
  const current = props.table;
  if (!current) return [];
  const all = props.allTables;
  const curNameLower = current.name.toLowerCase();
  const byBare = new Map<string, CatalogTable>();
  for (const tbl of all) {
    if (tbl.name.toLowerCase() === curNameLower) continue;
    const bare = tbl.name.includes(".") ? tbl.name.slice(tbl.name.lastIndexOf(".") + 1) : tbl.name;
    if (!byBare.has(bare.toLowerCase())) byBare.set(bare.toLowerCase(), tbl);
  }
  const results: ErNeighbor[] = [];
  const seen = new Set<string>();
  const add = (tbl: CatalogTable, relation: ErNeighbor["relation"], label: string, viaCol: string) => {
    const key = tbl.name.toLowerCase();
    if (key === curNameLower || seen.has(key) || results.length >= 6) return;
    seen.add(key);
    const shortName = tbl.name.includes(".") ? tbl.name.slice(tbl.name.lastIndexOf(".") + 1) : tbl.name;
    results.push({
      name: tbl.name,
      schema: tbl.schema,
      shortName,
      columnCount: tbl.column_count,
      relation,
      label,
      viaCol,
    });
  };
  for (const col of props.columns) {
    const lower = col.name.toLowerCase();
    if (!lower.endsWith("_id") || lower === "id") continue;
    const stem = lower.slice(0, -3);
    const hit = byBare.get(stem) ?? byBare.get(`${stem}s`) ?? byBare.get(`${stem}es`);
    if (hit) add(hit, "fk", t("tableErRelFk"), col.name);
  }
  for (const name of [...props.directUpstreamTables, ...props.directDownstreamTables]) {
    const bare = (name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : name).toLowerCase();
    const hit = all.find((tbl) => tbl.name.toLowerCase() === name.toLowerCase()) ?? byBare.get(bare);
    if (hit) add(hit, "lineage", t("tableErRelLineage"), "");
  }
  for (const tbl of all) {
    if (results.length >= 6) break;
    if (current.schema && tbl.schema === current.schema) {
      add(tbl, "schema", t("tableErRelSchema"), "");
    }
  }
  return results;
});

function isFkColumn(col: CatalogColumn): boolean {
  const lower = col.name.toLowerCase();
  return !col.primary_key && lower.endsWith("_id") && lower !== "id";
}

const erSvgLayout = computed(() => {
  const left = erNeighbors.value.filter((_, idx) => idx % 2 === 0);
  const right = erNeighbors.value.filter((_, idx) => idx % 2 === 1);
  const center = { x: 280, y: 40, w: 260, h: Math.min(340, 56 + Math.min(10, props.columns.length) * 24) };
  const makeSide = (list: ErNeighbor[], isLeft: boolean) => {
    const count = list.length;
    const cardW = 196;
    const cardH = 66;
    const gap = count > 1 ? Math.min(34, Math.max(16, (340 - count * cardH) / (count - 1))) : 0;
    const totalH = count * cardH + Math.max(0, count - 1) * gap;
    const startY = Math.max(30, center.y + (center.h - totalH) / 2);
    return list.map((nb, idx) => {
      const x = isLeft ? 24 : 600;
      const y = startY + idx * (cardH + gap);
      const sx = isLeft ? x + cardW : x;
      const sy = y + cardH / 2;
      const tx = isLeft ? center.x : center.x + center.w;
      const ty = center.y + 38 + (idx + 0.5) * ((center.h - 54) / Math.max(1, count));
      const midX = (sx + tx) / 2;
      const path = `M ${sx} ${sy} C ${midX} ${sy}, ${midX} ${ty}, ${tx} ${ty}`;
      return { nb, x, y, w: cardW, h: cardH, path, lx: midX, ly: (sy + ty) / 2 - 4 };
    });
  };
  return {
    center,
    displayCols: props.columns.slice(0, 10),
    leftNodes: makeSide(left, true),
    rightNodes: makeSide(right, false),
  };
});

function sanitizeMermaidIdent(name: string): string {
  return name.replace(/[^A-Za-z0-9_]/g, "_");
}

function buildMermaidEr(): string {
  const current = props.table;
  if (!current) return "";
  const curId = sanitizeMermaidIdent(current.name);
  const lines = ["erDiagram"];
  for (const nb of erNeighbors.value) {
    const nbId = sanitizeMermaidIdent(nb.shortName);
    const rel = nb.viaCol || nb.relation;
    lines.push(`  ${curId} }o--|| ${nbId} : "${rel}"`);
  }
  lines.push(`  ${curId} {`);
  for (const col of props.columns.slice(0, 24)) {
    const tName = sanitizeMermaidIdent((col.data_type || "string").split("(")[0]);
    const cName = sanitizeMermaidIdent(col.name);
    const tag = col.primary_key ? " PK" : isFkColumn(col) ? " FK" : "";
    lines.push(`    ${tName} ${cName}${tag}`);
  }
  lines.push("  }");
  return lines.join("\n");
}

async function copyMermaidEr(): Promise<void> {
  const text = buildMermaidEr();
  if (!text) return;
  if (!(await tryCopyText(text))) {
    showToast(t("copyFailed"), { tone: "error" });
    return;
  }
  erCopied.value = true;
  toast(t("tableErCopied"));
  window.setTimeout(() => {
    erCopied.value = false;
  }, 1800);
}

function jumpToErNeighbor(name: string): void {
  emit("update:erOpen", false);
  emit("open-table", name);
}
</script>

<template>
  <div v-if="ddlOpen && table" class="backdrop" @click.self="ddlModal.closeFromOverlay()">
    <div ref="ddlEl" class="modal-sheet ddl-modal-sheet" role="dialog" aria-modal="true" :aria-label="t('tableDdlTitle')">
      <div class="modal-head">
        <div>
          <div class="modal-title">{{ t("tableDdlTitle") }}</div>
          <div class="section-note mono">{{ table.schema }}.{{ table.name }}</div>
        </div>
        <button type="button" class="dc-btn dc-btn--icon dc-btn--sm" :aria-label="t('tableDdlClose')" @click="ddlModal.close()">
          <Icon name="close" :size="14" />
        </button>
      </div>
      <div class="modal-body">
        <div class="ddl-toolbar">
          <span class="section-note">{{ t("tableDdlDialectLabel") }}</span>
          <div class="ddl-dialect-group">
            <button
              v-for="d in (['mysql', 'doris', 'postgres', 'sqlite', 'sqlserver'] as const)"
              :key="d"
              type="button"
              class="dc-btn dc-btn--sm"
              :class="{ 'dc-btn--primary': ddlDialect === d }"
              @click="ddlDialect = d"
            >
              {{ d }}
            </button>
          </div>
          <button type="button" class="dc-btn dc-btn--sm dc-btn--primary ddl-copy-btn" @click="copyDdl()">
            <Icon :name="ddlCopied ? 'check' : 'copy'" :size="12" />
            <span>{{ ddlCopied ? t("tableDdlCopied") : t("tableDdlCopy") }}</span>
          </button>
        </div>
        <pre class="ddl-pre"><code>{{ generatedDdl }}</code></pre>
        <p class="section-note">{{ t("tableDdlHint") }}</p>
      </div>
    </div>
  </div>

  <div v-if="compareOpen && table" class="backdrop drawer-backdrop" @click.self="compareModal.closeFromOverlay()">
    <aside ref="compareEl" class="drawer-sheet table-compare-drawer" role="dialog" aria-modal="true" :aria-label="t('tableCompareTitle')">
      <div class="modal-head">
        <div>
          <div class="modal-title">{{ t("tableCompareTitle") }}</div>
          <div class="section-note mono">{{ table.schema }}.{{ table.name }}</div>
        </div>
        <button type="button" class="dc-btn dc-btn--icon dc-btn--sm" :aria-label="t('close')" @click="compareModal.close()">
          <Icon name="close" :size="14" />
        </button>
      </div>
      <div class="modal-body table-compare-body">
        <div class="table-compare-controls">
          <label class="table-compare-select-label">
            <span class="section-note">{{ t("tableCompareSelectLabel") }}</span>
            <select v-model="compareTargetName" class="dc-select dc-select--sm mono" @change="loadCompareTarget()">
              <option value="" disabled>{{ t("tableComparePlaceholder") }}</option>
              <option v-for="opt in compareOptions" :key="opt.name" :value="opt.name">
                {{ opt.schema ? `${opt.schema}.${opt.name}` : opt.name }}
              </option>
            </select>
          </label>
          <button
            type="button"
            class="dc-btn dc-btn--sm dc-btn--primary"
            :disabled="!schemaDiffRows.length"
            @click="copySchemaDiffMarkdown()"
          >
            <Icon name="copy" :size="12" />
            <span>{{ t("tableCompareCopyMd") }}</span>
          </button>
        </div>

        <div v-if="schemaDiffRows.length" class="table-compare-view-tabs" role="tablist">
          <button
            type="button"
            class="dc-btn dc-btn--sm"
            :class="{ 'dc-btn--primary': compareView === 'diff' }"
            :aria-selected="compareView === 'diff'"
            role="tab"
            @click="compareView = 'diff'"
          >
            <Icon name="table" :size="12" />
            <span>{{ t("tableCompareViewDiff") }}</span>
          </button>
          <button
            type="button"
            class="dc-btn dc-btn--sm"
            :class="{ 'dc-btn--primary': compareView === 'ddl' }"
            :aria-selected="compareView === 'ddl'"
            role="tab"
            @click="compareView = 'ddl'"
          >
            <Icon name="terminal" :size="12" />
            <span>{{ t("tableCompareViewDdl") }}</span>
          </button>
        </div>

        <div v-if="schemaDiffRows.length && compareView === 'diff'" class="table-compare-filters">
          <button type="button" class="dc-btn dc-btn--sm" :class="{ 'dc-btn--primary': compareFilter === 'all' }" @click="compareFilter = 'all'">
            {{ t("tableCompareFilterAll") }} ({{ schemaDiffRows.length }})
          </button>
          <button type="button" class="dc-btn dc-btn--sm" :class="{ 'dc-btn--primary': compareFilter === 'added' }" @click="compareFilter = 'added'">
            {{ t("tableCompareFilterAdded") }} ({{ schemaDiffCounts.added }})
          </button>
          <button type="button" class="dc-btn dc-btn--sm" :class="{ 'dc-btn--primary': compareFilter === 'removed' }" @click="compareFilter = 'removed'">
            {{ t("tableCompareFilterRemoved") }} ({{ schemaDiffCounts.removed }})
          </button>
          <button type="button" class="dc-btn dc-btn--sm" :class="{ 'dc-btn--primary': compareFilter === 'type_changed' }" @click="compareFilter = 'type_changed'">
            {{ t("tableCompareFilterType") }} ({{ schemaDiffCounts.type_changed }})
          </button>
          <button type="button" class="dc-btn dc-btn--sm" :class="{ 'dc-btn--primary': compareFilter === 'comment_changed' }" @click="compareFilter = 'comment_changed'">
            {{ t("tableCompareFilterComment") }} ({{ schemaDiffCounts.comment_changed }})
          </button>
          <button type="button" class="dc-btn dc-btn--sm" :class="{ 'dc-btn--primary': compareFilter === 'same' }" @click="compareFilter = 'same'">
            {{ t("tableCompareFilterSame") }} ({{ schemaDiffCounts.same }})
          </button>
        </div>

        <div v-if="compareLoading" class="section-note">{{ t("tableCompareLoading") }}</div>
        <div v-else-if="compareError" class="table-compare-error" role="alert">{{ compareError }}</div>
        <div v-else-if="!compareTargetName" class="section-note">{{ t("tableCompareEmpty") }}</div>
        <div v-else-if="compareView === 'ddl'" class="table-compare-ddl-panel">
          <div class="ddl-toolbar">
            <span class="section-note">{{ t("tableCompareDdlDialect") }}</span>
            <div class="ddl-dialect-group">
              <button
                v-for="d in (['mysql', 'doris', 'postgres', 'sqlite', 'sqlserver'] as const)"
                :key="d"
                type="button"
                class="dc-btn dc-btn--sm"
                :class="{ 'dc-btn--primary': compareDdlDialect === d }"
                @click="compareDdlDialect = d"
              >
                {{ d }}
              </button>
            </div>
            <button
              type="button"
              class="dc-btn dc-btn--sm dc-btn--primary ddl-copy-btn"
              :disabled="!generatedMigrationDdl"
              @click="copyMigrationDdl()"
            >
              <Icon :name="compareDdlCopied ? 'check' : 'copy'" :size="12" />
              <span>{{ compareDdlCopied ? t("tableCompareDdlCopied") : t("tableCompareDdlCopy") }}</span>
            </button>
          </div>
          <p class="section-note table-compare-ddl-hint">{{ t("tableCompareDdlHint") }}</p>
          <pre v-if="generatedMigrationDdl" class="ddl-pre table-compare-ddl-pre"><code>{{ generatedMigrationDdl }}</code></pre>
          <div v-else class="section-note">{{ t("tableCompareDdlEmpty") }}</div>
        </div>
        <div v-else-if="!filteredDiffRows.length" class="section-note">{{ t("tableCompareNoMatch") }}</div>
        <div v-else class="table-wrap table-compare-wrap">
          <table class="precision-table table-compare-table">
            <thead>
              <tr>
                <th>{{ t("tableCompareCol") }}</th>
                <th>{{ t("tableCompareStatus") }}</th>
                <th>{{ t("tableCompareCurrent") }}</th>
                <th>{{ t("tableCompareTarget") }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in filteredDiffRows" :key="row.name" :class="`diff-row--${row.status}`">
                <td class="mono">{{ row.name }}</td>
                <td>
                  <span class="table-diff-pill" :class="`is-${row.status}`">{{ diffStatusLabel(row.status) }}</span>
                </td>
                <td>
                  <div class="mono">{{ row.curType || "—" }}</div>
                  <div v-if="row.curComment" class="section-note">{{ row.curComment }}</div>
                </td>
                <td>
                  <div class="mono">{{ row.tgtType || "—" }}</div>
                  <div v-if="row.tgtComment" class="section-note">{{ row.tgtComment }}</div>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </aside>
  </div>

  <div v-if="erOpen && table" class="backdrop" @click.self="erModal.closeFromOverlay()">
    <div ref="erEl" class="modal-sheet er-modal-sheet" role="dialog" aria-modal="true" :aria-label="t('tableErTitle')">
      <div class="modal-head">
        <div>
          <div class="modal-title">{{ t("tableErTitle") }}</div>
          <div class="section-note mono">{{ table.schema }}.{{ table.name }}</div>
        </div>
        <div class="er-head-actions">
          <button type="button" class="dc-btn dc-btn--sm dc-btn--primary" @click="copyMermaidEr()">
            <Icon :name="erCopied ? 'check' : 'copy'" :size="12" />
            <span>{{ erCopied ? t("tableErCopied") : t("tableErCopyMermaid") }}</span>
          </button>
          <button type="button" class="dc-btn dc-btn--icon dc-btn--sm" :aria-label="t('tableErClose')" @click="erModal.close()">
            <Icon name="close" :size="14" />
          </button>
        </div>
      </div>
      <div class="modal-body er-modal-body">
        <div class="er-canvas">
          <svg class="er-svg" viewBox="0 0 820 420" role="img" :aria-label="t('tableErTitle')">
            <g v-for="node in erSvgLayout.leftNodes" :key="`el-${node.nb.name}`">
              <path :d="node.path" class="er-edge" />
              <text :x="node.lx" :y="node.ly" text-anchor="middle" class="er-edge-label">
                {{ node.nb.viaCol || node.nb.label }}
              </text>
            </g>
            <g v-for="node in erSvgLayout.rightNodes" :key="`er-${node.nb.name}`">
              <path :d="node.path" class="er-edge" />
              <text :x="node.lx" :y="node.ly" text-anchor="middle" class="er-edge-label">
                {{ node.nb.viaCol || node.nb.label }}
              </text>
            </g>

            <g class="er-card-center">
              <rect
                :x="erSvgLayout.center.x"
                :y="erSvgLayout.center.y"
                :width="erSvgLayout.center.w"
                :height="erSvgLayout.center.h"
                rx="10"
                class="er-card-bg er-card-bg--center"
              />
              <rect
                :x="erSvgLayout.center.x"
                :y="erSvgLayout.center.y"
                :width="erSvgLayout.center.w"
                height="34"
                rx="10"
                class="er-card-head"
              />
              <text :x="erSvgLayout.center.x + 12" :y="erSvgLayout.center.y + 21" class="er-card-title">
                {{ table.name.length > 22 ? `${table.name.slice(0, 21)}…` : table.name }}
              </text>
              <g v-for="(col, ci) in erSvgLayout.displayCols" :key="`ec-${col.name}`">
                <text :x="erSvgLayout.center.x + 12" :y="erSvgLayout.center.y + 54 + ci * 24" class="er-col-name">
                  {{ col.primary_key ? "PK " : isFkColumn(col) ? "FK " : "" }}{{ col.name.length > 14 ? `${col.name.slice(0, 13)}…` : col.name }}
                </text>
                <text
                  :x="erSvgLayout.center.x + erSvgLayout.center.w - 12"
                  :y="erSvgLayout.center.y + 54 + ci * 24"
                  text-anchor="end"
                  class="er-col-type"
                >
                  {{ (col.data_type || "").split("(")[0] }}{{ col.nullable ? "" : " !" }}
                </text>
              </g>
            </g>

            <g
              v-for="node in erSvgLayout.leftNodes"
              :key="`nl-${node.nb.name}`"
              class="er-card-neighbor"
              role="button"
              tabindex="0"
              @click="jumpToErNeighbor(node.nb.name)"
              @keydown.enter.prevent="jumpToErNeighbor(node.nb.name)"
            >
              <rect :x="node.x" :y="node.y" :width="node.w" :height="node.h" rx="8" class="er-card-bg" />
              <text :x="node.x + 12" :y="node.y + 26" class="er-nb-title">
                {{ node.nb.shortName.length > 20 ? `${node.nb.shortName.slice(0, 19)}…` : node.nb.shortName }}
              </text>
              <text :x="node.x + 12" :y="node.y + 47" class="er-nb-meta">
                {{ node.nb.label }} · {{ t("tableColsShort", node.nb.columnCount) }}
              </text>
            </g>

            <g
              v-for="node in erSvgLayout.rightNodes"
              :key="`nr-${node.nb.name}`"
              class="er-card-neighbor"
              role="button"
              tabindex="0"
              @click="jumpToErNeighbor(node.nb.name)"
              @keydown.enter.prevent="jumpToErNeighbor(node.nb.name)"
            >
              <rect :x="node.x" :y="node.y" :width="node.w" :height="node.h" rx="8" class="er-card-bg" />
              <text :x="node.x + 12" :y="node.y + 26" class="er-nb-title">
                {{ node.nb.shortName.length > 20 ? `${node.nb.shortName.slice(0, 19)}…` : node.nb.shortName }}
              </text>
              <text :x="node.x + 12" :y="node.y + 47" class="er-nb-meta">
                {{ node.nb.label }} · {{ t("tableColsShort", node.nb.columnCount) }}
              </text>
            </g>
          </svg>
        </div>
        <p class="section-note">{{ erNeighbors.length ? t("tableErHint") : t("tableErNoNeighbors") }}</p>
      </div>
    </div>
  </div>
</template>

<style scoped>
.table-compare-error {
  padding: 8px 12px;
  border-radius: 8px;
  border: 1px solid var(--dc-danger-line);
  background: var(--dc-danger-soft);
  color: var(--dc-danger-ink);
  font-size: 12.5px;
}
</style>
