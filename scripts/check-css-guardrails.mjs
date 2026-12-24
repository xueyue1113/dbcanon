import fs from "node:fs";
import path from "node:path";

const STYLES_DIR = path.resolve("apps/desktop/src/styles");
const MAX_IMPORTANT = 4;

function walk(dir, acc = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walk(full, acc);
    else if (entry.isFile() && entry.name.endsWith(".css")) acc.push(full);
  }
  return acc;
}

const files = walk(STYLES_DIR).sort();
let importantCount = 0;
let commentCount = 0;
const pureBlacks = [];
let legacyRefs = 0;

const legacyRe = /var\(--(?:line-hair|line-well|line-ctrl|bg-sheet|bg-well|bg-hover|ink-[123]|teal|issue|fs-xs|fs-sm|r-sm|r-md|ease-out|font-mono)\b/g;

for (const file of files) {
  const rel = path.relative(process.cwd(), file);
  const src = fs.readFileSync(file, "utf8");
  const imp = src.match(/!important/g);
  if (imp) importantCount += imp.length;
  const cmts = src.match(/\/\*[\s\S]*?\*\//g);
  if (cmts) commentCount += cmts.length;
  if (!file.endsWith("tokens.css")) {
    const blacks = src.match(/#000000\b|#000\b/gi);
    if (blacks) pureBlacks.push(`${rel} (${blacks.length})`);
  }
  const leg = src.match(legacyRe);
  if (leg) legacyRefs += leg.length;
}

const failures = [];
if (importantCount > MAX_IMPORTANT) {
  failures.push(`CSS !important count ${importantCount} exceeds ratchet ${MAX_IMPORTANT}`);
}
if (commentCount > 0) {
  failures.push(`Found ${commentCount} CSS comments (must be 0)`);
}
if (pureBlacks.length > 0) {
  failures.push(`Pure black hex outside tokens.css: ${pureBlacks.join(", ")}`);
}

if (failures.length > 0) {
  for (const msg of failures) console.error(`FAIL: ${msg}`);
  process.exit(1);
}

console.log(
  `CSS guardrails passed: ${files.length} files, ${importantCount}/${MAX_IMPORTANT} !important, 0 comments, 0 pure-black literals outside tokens.css (${legacyRefs} legacy token refs tracked).`,
);
