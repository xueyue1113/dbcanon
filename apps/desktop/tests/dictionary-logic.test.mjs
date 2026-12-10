import assert from "node:assert/strict";
import test from "node:test";
import "./support/ts-loader.mjs";
import { statusMeta, isEchoOfName, isLatinOnly, NONE_CALIBER } from "../src/lib/dictionary.ts";

test("statusMeta keeps point, text and colour for every status", () => {
  for (const status of ["confirmed", "suggest", "conflict", "none"]) {
    const meta = statusMeta(status);
    assert.ok(meta.label.length > 0);
    assert.ok(meta.mark.length > 0);
    assert.match(meta.token, /var\(--st-/);
  }
  assert.equal(statusMeta("confirmed").label, "已确认");
  assert.equal(statusMeta("none").label, "无依据");
  assert.equal(NONE_CALIBER.includes("无依据"), true);
});

test("field-name echo detection filters comments that only repeat the column name", () => {
  assert.equal(isEchoOfName("plant", "PLANT"), true);
  assert.equal(isEchoOfName("zsyzk", "ZSYZK"), true);
  assert.equal(isEchoOfName("唯一会员编号", "member_code"), false);
});

test("latin-only comments are flagged for translation, Chinese are not", () => {
  assert.equal(isLatinOnly("Client"), true);
  assert.equal(isLatinOnly("会员编号"), false);
});
