<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "../Icon.vue";
import { tableDetail, type CatalogColumn, type CatalogTable } from "../api";
import { state, t } from "../state";

type BuilderAgg = "NONE" | "COUNT" | "SUM" | "AVG" | "MIN" | "MAX";
type BuilderFilterOp = "=" | "!=" | ">" | ">=" | "<" | "<=" | "LIKE" | "IS NULL" | "IS NOT NULL";
const BUILDER_AGGS: BuilderAgg[] = ["NONE", "COUNT", "SUM", "AVG", "MIN", "MAX"];
const BUILDER_OPS: BuilderFilterOp[] = ["=", "!=", ">", ">=", "<", "<=", "LIKE", "IS NULL", "IS NOT NULL"];

const props = defineProps<{
  open: boolean;
  tables: CatalogTable[];
  loadedColumns: CatalogColumn[];
  projectRoot: string;
  dialectKey: string;
  running: boolean;
  scopeKey: string;
}>();

const emit = defineEmits<{
  close: [];
  apply: [sql: string, runAfter: boolean];
  "columns-loaded": [cols: CatalogColumn[]];
}>();

const builderTable = ref("");
const builderLoadingCols = ref(false);
const builderColumns = ref<{ name: string; dataType: string; selected: boolean; agg: BuilderAgg }[]>([]);
const builderFilters = ref<{ id: number; col: string; op: BuilderFilterOp; val: string }[]>([]);
const builderOrderCol = ref("");
const builderOrderDir = ref<"ASC" | "DESC">("ASC");
const builderLimit = ref<50 | 100 | 500 | 1000>(100);
let builderFilterSeq = 1;

function qText(zh: string, en: string): string {
  return state.lang === "zh" ? zh : en;
}

function shortTableName(name: string): string {
  const parts = name.split(".");
  return parts[parts.length - 1] || name;
}

function builderQuoteIdent(name: string): string {
  const key = props.dialectKey.toLowerCase();
  if (key.includes("mysql") || key.includes("doris") || key.includes("starrocks")) return `\`${name.replace(/`/g, "``")}\``;
  if (key.includes("sqlserver") || key.includes("mssql")) return `[${name.replace(/]/g, "]]")}]`;
  return `"${name.replace(/"/g, '""')}"`;
}

function builderIsSqlServer(): boolean {
  const key = props.dialectKey.toLowerCase();
  return key.includes("sqlserver") || key.includes("mssql");
}

async function loadBuilderColumns(tableName: string): Promise<void> {
  builderFilters.value = [];
  builderOrderCol.value = "";
  if (!tableName) {
    builderColumns.value = [];
    return;
  }
  const short = shortTableName(tableName).toLowerCase();
  let cols = props.loadedColumns.filter(
    (c) => c.table.toLowerCase() === tableName.toLowerCase() || shortTableName(c.table).toLowerCase() === short,
  );
  if (!cols.length && props.projectRoot) {
    builderLoadingCols.value = true;
    try {
      const res = await tableDetail(props.projectRoot, tableName, false);
      if (Array.isArray(res?.columns) && res.columns.length) {
        emit("columns-loaded", res.columns);
        cols = res.columns;
      }
    } finally {
      builderLoadingCols.value = false;
    }
  }
  builderColumns.value = cols.map((c, idx) => ({
    name: c.name,
    dataType: c.data_type || "",
    selected: idx < 8,
    agg: "NONE" as BuilderAgg,
  }));
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen && !builderTable.value && props.tables.length) {
      builderTable.value = props.tables[0].name;
      void loadBuilderColumns(props.tables[0].name);
    }
  },
);

watch(
  () => props.scopeKey,
  () => {
    builderTable.value = "";
    builderColumns.value = [];
    builderFilters.value = [];
    builderOrderCol.value = "";
  },
);

function addBuilderFilter(): void {
  const firstCol = builderColumns.value[0]?.name ?? "";
  builderFilters.value.push({ id: builderFilterSeq++, col: firstCol, op: "=", val: "" });
}

function removeBuilderFilter(id: number): void {
  builderFilters.value = builderFilters.value.filter((item) => item.id !== id);
}

function formatBuilderValue(op: BuilderFilterOp, raw: string): string {
  const trimmed = raw.trim();
  if (op !== "LIKE" && /^-?\d+(\.\d+)?$/.test(trimmed)) return trimmed;
  return `'${trimmed.replace(/'/g, "''")}'`;
}

const builderGeneratedSql = computed(() => {
  if (!builderTable.value) return "";
  const isMssql = builderIsSqlServer();
  const tblRef = builderTable.value.includes(".")
    ? builderTable.value
        .split(".")
        .map((part) => builderQuoteIdent(part))
        .join(".")
    : builderQuoteIdent(builderTable.value);
  const picked = builderColumns.value.filter((c) => c.selected);
  const hasAgg = picked.some((c) => c.agg !== "NONE");
  const selectParts = picked.length
    ? picked.map((c) => {
        const q = builderQuoteIdent(c.name);
        if (c.agg === "NONE") return q;
        return `${c.agg}(${q}) AS ${builderQuoteIdent(`${c.agg.toLowerCase()}_${c.name}`)}`;
      })
    : ["*"];
  const groupParts = hasAgg ? picked.filter((c) => c.agg === "NONE").map((c) => builderQuoteIdent(c.name)) : [];
  const whereParts: string[] = [];
  for (const f of builderFilters.value) {
    if (!f.col) continue;
    const q = builderQuoteIdent(f.col);
    if (f.op === "IS NULL" || f.op === "IS NOT NULL") {
      whereParts.push(`${q} ${f.op}`);
    } else if (f.val.trim() !== "") {
      whereParts.push(`${q} ${f.op} ${formatBuilderValue(f.op, f.val)}`);
    }
  }
  const head = isMssql ? `SELECT TOP ${builderLimit.value} ${selectParts.join(", ")}` : `SELECT ${selectParts.join(", ")}`;
  const lines = [head, `FROM ${tblRef}`];
  if (whereParts.length) lines.push(`WHERE ${whereParts.join("\n  AND ")}`);
  if (groupParts.length) lines.push(`GROUP BY ${groupParts.join(", ")}`);
  if (builderOrderCol.value) lines.push(`ORDER BY ${builderQuoteIdent(builderOrderCol.value)} ${builderOrderDir.value}`);
  if (!isMssql) lines.push(`LIMIT ${builderLimit.value}`);
  return `${lines.join("\n")};`;
});

function applyBuilderSql(runAfter: boolean): void {
  const sql = builderGeneratedSql.value;
  if (!sql) return;
  emit("apply", sql, runAfter);
}
</script>

<template>
  <div v-if="open" class="query-builder-panel" role="region" :aria-label="qText('可视化 SQL 构建器', 'Visual SQL Builder')">
    <div class="query-builder-head">
      <div class="query-builder-title">
        <Icon name="grid" :size="13" />
        <span>{{ qText("可视化 SQL 构建器", "Visual SQL Builder") }}</span>
      </div>
      <button type="button" class="btn btn-sm btn-ghost" :aria-label="t('close')" @click="emit('close')">
        <Icon name="close" :size="12" />
      </button>
    </div>
    <div class="query-builder-row">
      <label class="query-builder-field">
        <span>{{ qText("数据表", "Table") }}</span>
        <select v-model="builderTable" class="input query-builder-select mono" @change="loadBuilderColumns(builderTable)">
          <option value="" disabled>{{ qText("请选择数据表", "Select a table") }}</option>
          <option v-for="tbl in tables" :key="`qb-t-${tbl.name}`" :value="tbl.name">
            {{ tbl.name }}
          </option>
        </select>
      </label>
      <label class="query-builder-field">
        <span>{{ qText("排序列", "Order by") }}</span>
        <select v-model="builderOrderCol" class="input query-builder-select mono">
          <option value="">{{ qText("无", "None") }}</option>
          <option v-for="col in builderColumns" :key="`qb-o-${col.name}`" :value="col.name">{{ col.name }}</option>
        </select>
      </label>
      <select v-if="builderOrderCol" v-model="builderOrderDir" class="input query-builder-select mono">
        <option value="ASC">ASC</option>
        <option value="DESC">DESC</option>
      </select>
      <label class="query-builder-field">
        <span>LIMIT</span>
        <select v-model.number="builderLimit" class="input query-builder-select mono tabular">
          <option :value="50">50</option>
          <option :value="100">100</option>
          <option :value="500">500</option>
          <option :value="1000">1000</option>
        </select>
      </label>
    </div>
    <div class="query-builder-section-label">{{ qText("字段与聚合（选择聚合后自动生成 GROUP BY）", "Columns & Aggregations (auto GROUP BY when aggregated)") }}</div>
    <div v-if="builderLoadingCols" class="section-note">{{ qText("正在加载字段...", "Loading columns...") }}</div>
    <div v-else-if="builderColumns.length" class="query-builder-cols">
      <div v-for="col in builderColumns" :key="`qb-c-${col.name}`" class="query-builder-col-item">
        <label class="query-builder-col-check">
          <input v-model="col.selected" type="checkbox" />
          <span class="mono query-builder-col-name" :title="`${col.name} (${col.dataType})`">{{ col.name }}</span>
        </label>
        <select v-if="col.selected" v-model="col.agg" class="input query-builder-agg-select mono">
          <option v-for="agg in BUILDER_AGGS" :key="`qb-a-${agg}`" :value="agg">{{ agg }}</option>
        </select>
      </div>
    </div>
    <div v-else class="section-note">{{ qText("当前表暂无已扫描字段，仍可生成 SELECT * 查询。", "No cached columns for this table; defaults to SELECT *.") }}</div>
    <div class="query-builder-filters">
      <div class="query-builder-row">
        <span class="query-builder-section-label">WHERE</span>
        <button type="button" class="btn btn-sm" @click="addBuilderFilter()">
          <Icon name="plus" :size="11" />
          <span>{{ qText("添加条件", "Add filter") }}</span>
        </button>
      </div>
      <div v-for="flt in builderFilters" :key="flt.id" class="query-builder-filter-row">
        <select v-model="flt.col" class="input query-builder-select mono">
          <option v-for="col in builderColumns" :key="`qb-fc-${col.name}`" :value="col.name">{{ col.name }}</option>
        </select>
        <select v-model="flt.op" class="input query-builder-select mono">
          <option v-for="op in BUILDER_OPS" :key="`qb-op-${op}`" :value="op">{{ op }}</option>
        </select>
        <input
          v-if="flt.op !== 'IS NULL' && flt.op !== 'IS NOT NULL'"
          v-model="flt.val"
          type="text"
          class="input query-builder-filter-val mono"
          :placeholder="qText('筛选值', 'Filter value')"
        />
        <button type="button" class="btn btn-sm btn-ghost" :aria-label="qText('删除条件', 'Remove filter')" @click="removeBuilderFilter(flt.id)">
          <Icon name="trash" :size="11" />
        </button>
      </div>
    </div>
    <pre v-if="builderGeneratedSql" class="query-builder-preview mono"><code>{{ builderGeneratedSql }}</code></pre>
    <div class="query-builder-foot">
      <button type="button" class="btn btn-sm" :disabled="!builderGeneratedSql" @click="applyBuilderSql(false)">
        <Icon name="check" :size="11" />
        <span>{{ qText("应用到编辑器", "Apply to Editor") }}</span>
      </button>
      <button type="button" class="btn btn-sm btn-primary" :disabled="!builderGeneratedSql || running" @click="applyBuilderSql(true)">
        <Icon name="play" :size="11" />
        <span>{{ qText("应用并执行", "Apply & Run") }}</span>
      </button>
    </div>
  </div>
</template>
