import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";

const ROOT = path.resolve(import.meta.dirname, "../../..");

function read(rel) {
  return fs.readFileSync(path.join(ROOT, rel), "utf8");
}

test("v0.1.20 enterprise Rust commands are declared and registered", () => {
  const cmdSrc = read("crates/dbcanon-desktop/src/enterprise_cmd.rs");
  const libSrc = read("crates/dbcanon-desktop/src/lib.rs");
  const expected = [
    "enterprise_ai_readiness",
    "enterprise_finops_attribution",
    "enterprise_compliance_check",
    "enterprise_dsar_map",
    "enterprise_entity_codegen",
    "enterprise_backfill_plan",
    "enterprise_profiles_list",
    "enterprise_portal_html",
  ];
  assert.match(libSrc, /mod enterprise_cmd;/);
  for (const name of expected) {
    assert.match(cmdSrc, new RegExp(`pub fn ${name}\\(`));
    assert.match(libSrc, new RegExp(`\\b${name}\\b`));
  }
});

test("v0.1.20 enterprise API module exports all 8 wrappers and re-exports from index", () => {
  const apiSrc = read("apps/desktop/src/v3/api/enterprise.ts");
  const indexSrc = read("apps/desktop/src/v3/api/index.ts");
  const expected = [
    "enterpriseAiReadiness",
    "enterpriseFinopsAttribution",
    "enterpriseComplianceCheck",
    "enterpriseDsarMap",
    "enterpriseEntityCodegen",
    "enterpriseBackfillPlan",
    "enterpriseProfilesList",
    "enterprisePortalHtml",
  ];
  assert.match(indexSrc, /export \* from "\.\/enterprise\.ts";/);
  for (const fn of expected) {
    assert.match(apiSrc, new RegExp(`export function ${fn}\\(`));
  }
});

test("v0.1.20 UI integrations and i18n keys exist with ZH/EN parity", () => {
  const ov = read("apps/desktop/src/v3/OverviewPage.vue");
  const tbl = read("apps/desktop/src/v3/TablePage.vue");
  const stg = read("apps/desktop/src/v3/settings/SettingsGeneral.vue");
  assert.match(ov, /enterpriseAiReadiness/);
  assert.match(ov, /enterpriseFinopsAttribution/);
  assert.match(ov, /enterpriseComplianceCheck/);
  assert.match(tbl, /enterpriseEntityCodegen/);
  assert.match(tbl, /<option value="rust">rust<\/option>/);
  assert.match(tbl, /<option value="typescript">typescript<\/option>/);
  assert.match(tbl, /<option value="python">python<\/option>/);
  assert.match(tbl, /<option value="go">go<\/option>/);
  assert.match(tbl, /<option value="java">java<\/option>/);
  assert.match(stg, /dbcanon\.v3\.roleProfile/);
  assert.match(stg, /security_officer/);

  for (const rel of [
    "apps/desktop/src/v3/i18n/overview.ts",
    "apps/desktop/src/v3/i18n/table.ts",
    "apps/desktop/src/v3/i18n/settings.ts",
  ]) {
    const src = read(rel);
    const parts = src.split(/export const EN_/);
    assert.equal(parts.length, 2, `${rel} should have ZH and EN blocks`);
    const enBlock = parts[1]
      .split(/\r?\n/)
      .filter((line) => !line.includes("settingLangZh:"))
      .join("\n");
    assert.equal(/[\u4e00-\u9fff]/.test(enBlock), false, `${rel} EN block must not contain CJK`);
  }
});
