import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const sourceRoot = path.join(root, "src");

function walk(dir) {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(full));
    else if (/\.(ts|vue|css)$/.test(entry.name)) out.push(full);
  }
  return out;
}

test("desktop source contains no comments", () => {
  const offenders = [];
  for (const file of walk(sourceRoot)) {
    const text = fs.readFileSync(file, "utf8");
    const withoutStrings = text
      .replace(/`(?:\\[\s\S]|[^\\`])*`/g, "")
      .replace(/"(?:\\[\s\S]|[^\\"\n])*"/g, "")
      .replace(/'(?:\\[\s\S]|[^\\'\n])*'/g, "");
    const lineComment = /\/\//.test(withoutStrings);
    const blockComment = /\/\*[\s\S]*?\*\//.test(withoutStrings);
    const htmlComment = /<!--[\s\S]*?-->/.test(text);
    if (lineComment || blockComment || htmlComment) {
      offenders.push(path.relative(root, file));
    }
  }
  assert.deepEqual(offenders, []);
});
