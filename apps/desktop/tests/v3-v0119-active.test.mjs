import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import {
  looksSensitiveDisplayValue,
  maskDisplayCellValue,
} from "../src/v3/activeMask.ts";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const desktopRoot = path.resolve(__dirname, "..");
const repoRoot = path.resolve(desktopRoot, "..", "..");

const EXPECTED_COMMANDS = [
  "active_masking_view_sql",
  "active_column_impact",
  "active_quality_recommend",
  "active_quality_save_rules",
  "active_waivers_list",
  "active_waiver_add",
  "active_bloat_diagnostics",
  "active_security_audit",
  "active_merge_preview",
];

test("all 9 active governance commands are wired in api/active.ts and Rust lib.rs", () => {
  const apiSrc = fs.readFileSync(
    path.join(desktopRoot, "src/v3/api/active.ts"),
    "utf8",
  );
  const indexSrc = fs.readFileSync(
    path.join(desktopRoot, "src/v3/api/index.ts"),
    "utf8",
  );
  const libRs = fs.readFileSync(
    path.join(repoRoot, "crates/dbcanon-desktop/src/lib.rs"),
    "utf8",
  );
  assert.match(indexSrc, /export \* from "\.\/active\.ts"/);
  for (const cmd of EXPECTED_COMMANDS) {
    assert.ok(apiSrc.includes(`"${cmd}"`), `missing ${cmd} in api/active.ts`);
    assert.ok(libRs.includes(cmd), `missing ${cmd} in dbcanon-desktop/src/lib.rs`);
  }
});

test("maskDisplayCellValue masks phones, ID cards, and emails without touching plain values", () => {
  assert.equal(maskDisplayCellValue("13812345678"), "138****5678");
  assert.equal(
    maskDisplayCellValue("110101199001011234"),
    "110***********1234",
  );
  assert.equal(maskDisplayCellValue("alice@example.com"), "a***@example.com");
  assert.equal(maskDisplayCellValue("ORD-2026-0001"), "ORD-2026-0001");
  assert.equal(looksSensitiveDisplayValue("13812345678"), true);
  assert.equal(looksSensitiveDisplayValue("alice@example.com"), true);
  assert.equal(looksSensitiveDisplayValue("42"), false);
});

test("all 5 desktop v3 pages integrate active governance controls", () => {
  const tablePage = fs.readFileSync(
    path.join(desktopRoot, "src/v3/TablePage.vue"),
    "utf8",
  );
  const lineagePage = fs.readFileSync(
    path.join(desktopRoot, "src/v3/LineagePage.vue"),
    "utf8",
  );
  const queryPage = fs.readFileSync(
    path.join(desktopRoot, "src/v3/QueryPage.vue"),
    "utf8",
  );
  const issuesPage = fs.readFileSync(
    path.join(desktopRoot, "src/v3/IssuesPage.vue"),
    "utf8",
  );
  const patrolPage = fs.readFileSync(
    path.join(desktopRoot, "src/v3/PatrolPage.vue"),
    "utf8",
  );
  assert.ok(tablePage.includes("activeMaskingViewSql"));
  assert.ok(tablePage.includes("activeColumnImpact"));
  assert.ok(tablePage.includes("activeQualityRecommend"));
  assert.ok(tablePage.includes("activeQualitySaveRules"));
  assert.ok(lineagePage.includes("activeSecurityAudit"));
  assert.ok(queryPage.includes("maskDisplayCellValue"));
  assert.ok(issuesPage.includes("activeWaiversList"));
  assert.ok(issuesPage.includes("activeWaiverAdd"));
  assert.ok(patrolPage.includes("activeBloatDiagnostics"));
});
