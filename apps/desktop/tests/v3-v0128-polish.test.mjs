import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { extractAliases, completionCandidates } from "../src/v3/sqlCompletion.ts";

const here = path.dirname(fileURLToPath(import.meta.url));
const desktopRoot = path.resolve(here, "..");
const repoRoot = path.resolve(desktopRoot, "..", "..");

function readDesktop(rel) {
  return fs.readFileSync(path.join(desktopRoot, rel), "utf8");
}

test("v0.1.28 CSS removes all legacy .dc-liquid-shell overrides", () => {
  const cssDir = path.join(desktopRoot, "src", "styles");
  const walk = (dir, acc = []) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full, acc);
      else if (entry.isFile() && entry.name.endsWith(".css")) acc.push(full);
    }
    return acc;
  };
  const offenders = [];
  for (const file of walk(cssDir)) {
    const src = fs.readFileSync(file, "utf8");
    if (src.includes(".dc-liquid-shell")) {
      offenders.push(path.relative(desktopRoot, file));
    }
  }
  assert.deepEqual(offenders, []);
});

test("v0.1.28 SideRail hides .kbd and .nav-badges in collapsed state", () => {
  const src = readDesktop("src/v3/SideRail.vue");
  assert.match(src, /v-if="!state\.railCollapsed"[^>]*class="kbd"/);
  assert.match(src, /v-if="!state\.railCollapsed && \(issueCount > 0 \|\| pendingAiCount > 0\)" class="nav-badges"/);
});

test("v0.1.28 Overview, Table, and Issues integrate 60fps virtualization and rapid workflows", () => {
  const overview = readDesktop("src/v3/OverviewPage.vue");
  const table = readDesktop("src/v3/TablePage.vue");
  const issues = readDesktop("src/v3/IssuesPage.vue");
  assert.match(overview, /useVirtualWindow/);
  assert.match(overview, /ov-virt-scroll/);
  assert.match(overview, /ov-col-finder-virt-scroll/);
  assert.match(table, /col-virt-scroll/);
  assert.match(table, /annotationSave/);
  assert.match(table, /inlineCommittedByKey/);
  assert.match(issues, /useVirtualList/);
  assert.match(issues, /triage-undo-toast/);
  assert.match(issues, /registryUndo/);
});

test("v0.1.28 sqlCompletion resolves table aliases and prioritizes alias columns with comments", () => {
  const sql = "SELECT o. FROM ods.ods_erp_order_header AS o JOIN dim_shop s ON o.shop_id = s.shop_id";
  const aliases = extractAliases(sql);
  assert.equal(aliases.get("o"), "ods_erp_order_header");
  assert.equal(aliases.get("s"), "dim_shop");

  const catalog = {
    tables: [
      { name: "ods_erp_order_header", comment: "Order header" },
      { name: "dim_shop", comment: "Store dim" },
    ],
    columns: [
      { table: "ods_erp_order_header", name: "order_id", data_type: "bigint", comment: "Primary order id" },
      { table: "ods_erp_order_header", name: "shop_id", data_type: "varchar", comment: "Store code" },
      { table: "dim_shop", name: "shop_name", data_type: "varchar", comment: "Store display name" },
    ],
  };
  const caret = sql.indexOf("o.") + 2;
  const result = completionCandidates({ sql, caret, catalog });
  assert.ok(result);
  assert.ok(result.items.some((it) => it.label === "order_id" && it.detail.includes("Primary order id")));
  assert.ok(result.items.some((it) => it.label === "shop_id" && it.detail.includes("Store code")));
  assert.ok(!result.items.some((it) => it.label === "shop_name"));
});

test("v0.1.28 QueryPage decomposes QueryResultGrid, supports cell drill-down and tab draft persistence", () => {
  const query = readDesktop("src/v3/QueryPage.vue");
  const grid = readDesktop("src/v3/query/QueryResultGrid.vue");
  assert.match(query, /import QueryResultGrid from "\.\/query\/QueryResultGrid\.vue"/);
  assert.match(query, /dbcanon\.v3\.queryTabs/);
  assert.match(grid, /copyWhereClause/);
  assert.match(grid, /appendWhereToSql/);
  assert.match(grid, /GROUP BY/);
});

test("v0.1.28 Lineage supports N-hop focus, shortest path, and upstream meaning inheritance", () => {
  const lineage = readDesktop("src/v3/LineagePage.vue");
  const drawer = readDesktop("src/v3/lineage/LineageDetailDrawer.vue");
  assert.match(lineage, /HOP_OPTIONS/);
  assert.match(lineage, /shortestPathResult/);
  assert.match(drawer, /inheritUpstreamMeaning/);
  assert.match(drawer, /annotationSave/);
});

test("v0.1.28 Spotlight CommandPalette, Scan Diff card, and useVirtualList container watch exist", () => {
  const cmdk = readDesktop("src/v3/CommandPalette.vue");
  const state = readDesktop("src/v3/state.ts");
  const shell = readDesktop("src/v3/AppShell.vue");
  const vlist = readDesktop("src/v3/composables/useVirtualList.ts");
  assert.match(cmdk, /fuzzyScore/);
  assert.match(cmdk, /savedSqlItems/);
  assert.match(state, /export const lastScanDiff/);
  assert.match(state, /export function dismissScanDiff/);
  assert.match(shell, /lastScanDiff/);
  assert.match(vlist, /watch\(\s*containerRef/);
});

test("v0.1.28 Rust desktop splits catalog, registry_query, and lineage into directory modules", () => {
  const srcDir = path.join(repoRoot, "crates", "dbcanon-desktop", "src");
  for (const modName of ["catalog", "registry_query", "lineage"]) {
    assert.equal(fs.existsSync(path.join(srcDir, `${modName}.rs`)), false);
    assert.equal(fs.existsSync(path.join(srcDir, modName, "mod.rs")), true);
  }
  assert.equal(fs.existsSync(path.join(repoRoot, "scripts", "visual-geometry-gate.mjs")), true);
});
