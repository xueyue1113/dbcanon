import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const css = readFileSync(path.join(root, "src", "styles", "app.css"), "utf8");

function block(selector) {
  const start = css.indexOf(selector + " {");
  assert.ok(start >= 0, "missing CSS block: " + selector);
  const end = css.indexOf("}", start);
  return css.slice(start, end + 1);
}

test("sidebar no longer clips the connection dropdown menu", () => {
  const rail = block(".rail");
  assert.ok(rail.includes("overflow: visible"));
  assert.ok(rail.includes("z-index"));
  const menu = block(".conn-menu");
  assert.ok(menu.includes("z-index"));
  assert.ok(menu.includes("min-width:"));
  const sideRail = readFileSync(path.join(root, "src", "v3", "SideRail.vue"), "utf8");
  assert.ok(sideRail.includes('class="conn-menu-item conn-menu-create"'));
});

test("modal dialogs share padded bodies and right-aligned footers", () => {
  const foot = block(".modal-foot");
  assert.ok(foot.includes("justify-content: flex-end"));
  assert.ok(block(".modal-close").includes("width:"));
  const issues = readFileSync(path.join(root, "src", "v3", "IssuesPage.vue"), "utf8");
  assert.ok(issues.includes('class="modal-sheet batch-sheet"'));
  assert.ok(issues.includes('<div class="modal-body">'));
  assert.ok(issues.includes('<div class="modal-foot">'));
  assert.ok(issues.includes('class="batch-progress-track"'));
});
test("readonly query page renders a code-editor card with line numbers and result card", () => {
  const query = readFileSync(path.join(root, "src", "v3", "QueryPage.vue"), "utf8");
  assert.ok(query.includes('class="sql-editor-card"'));
  assert.ok(query.includes('class="sql-gutter"'));
  assert.ok(query.includes('class="sql-editor-input"'));
  assert.ok(query.includes('class="sql-editor-foot"'));
  assert.ok(query.includes('class="query-result-card"'));
  assert.ok(query.includes('@keydown="onEditorKeydown"'));
  const shell = readFileSync(path.join(root, "tests", "v3-shell.test.mjs"), "utf8");
  assert.ok(shell.includes("只读校验"));
});
test("readonly query page renders a code-editor card with line numbers and result card", () => {
  const query = readFileSync(path.join(root, "src", "v3", "QueryPage.vue"), "utf8");
  assert.ok(query.includes('class="sql-editor-card"'));
  assert.ok(query.includes('class="sql-gutter"'));
  assert.ok(query.includes('class="sql-editor-input"'));
  assert.ok(query.includes('class="sql-editor-foot"'));
  assert.ok(query.includes('class="query-result-card"'));
  assert.ok(query.includes('@keydown="onEditorKeydown"'));
  const shell = readFileSync(path.join(root, "tests", "v3-shell.test.mjs"), "utf8");
  assert.ok(shell.includes("只读校验"));
});
