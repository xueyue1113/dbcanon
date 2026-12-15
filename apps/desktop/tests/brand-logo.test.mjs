import assert from "node:assert/strict";
import test from "node:test";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

test("in-app brand mark uses the shared product logo asset", () => {
  assert.ok(existsSync(path.join(root, "public", "logo.png")));
  const sideRail = readFileSync(path.join(root, "src", "v3", "SideRail.vue"), "utf8");
  assert.match(sideRail, /<img src="\/logo\.png" alt="" \/>/);
  assert.doesNotMatch(sideRail, /Icon name="brand"/);
  const icons = readFileSync(path.join(root, "src", "v3", "Icon.vue"), "utf8");
  assert.doesNotMatch(icons, /\bbrand:\s*"/);
  const shell = readFileSync(path.join(root, "index.html"), "utf8");
  assert.match(shell, /<link rel="icon" type="image\/png" href="\/logo\.png" \/>/);
  assert.match(shell, /<img class="boot-logo" src="\/logo\.png" alt="" \/>/);
});
