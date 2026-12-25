import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

const root = process.cwd();
const budgetPath = path.join(root, "size-budget.json");
const assetsDir = path.join(root, "apps", "desktop", "dist", "assets");

if (!fs.existsSync(budgetPath)) {
  console.error("FAIL: missing size-budget.json");
  process.exit(1);
}

const budget = JSON.parse(fs.readFileSync(budgetPath, "utf8"));

if (!fs.existsSync(assetsDir)) {
  console.error("FAIL: apps/desktop/dist/assets not found; run frontend build first");
  process.exit(1);
}

function gzipBytes(filePath) {
  const buf = fs.readFileSync(filePath);
  return zlib.gzipSync(buf, { level: 9 }).length;
}

const files = fs.readdirSync(assetsDir);
const jsChunks = files
  .filter((name) => name.endsWith(".js"))
  .map((name) => {
    const full = path.join(assetsDir, name);
    return { name, gzipKb: gzipBytes(full) / 1024 };
  })
  .sort((a, b) => b.gzipKb - a.gzipKb);

const mainJs = jsChunks.find((chunk) => /^index-.*\.js$/.test(chunk.name)) ?? jsChunks[0];
const cssTotalGzipKb = files
  .filter((name) => name.endsWith(".css"))
  .reduce((sum, name) => sum + gzipBytes(path.join(assetsDir, name)) / 1024, 0);

const failures = [];
if (!mainJs) {
  failures.push("No JS chunks found in apps/desktop/dist/assets");
} else if (mainJs.gzipKb > budget.jsMainChunkGzipKb) {
  failures.push(
    `Main JS chunk ${mainJs.name} is ${mainJs.gzipKb.toFixed(2)} KB gzip (budget ${budget.jsMainChunkGzipKb} KB)`,
  );
}

if (cssTotalGzipKb > budget.cssTotalGzipKb) {
  failures.push(
    `Total CSS is ${cssTotalGzipKb.toFixed(2)} KB gzip (budget ${budget.cssTotalGzipKb} KB)`,
  );
}

const cliCandidates = [
  path.join(root, "target", "release", "dbcanon.exe"),
  path.join(root, "target", "release", "dbcanon"),
];
const cliPath = cliCandidates.find((p) => fs.existsSync(p));
let cliInfo = "skipped (binary not built)";
if (cliPath && typeof budget.cliBinaryMb === "number") {
  const cliMb = fs.statSync(cliPath).size / (1024 * 1024);
  cliInfo = `${cliMb.toFixed(2)} MB / ${budget.cliBinaryMb} MB`;
  if (cliMb > budget.cliBinaryMb) {
    failures.push(`CLI binary is ${cliMb.toFixed(2)} MB (budget ${budget.cliBinaryMb} MB)`);
  }
}

if (failures.length > 0) {
  for (const msg of failures) console.error(`FAIL: ${msg}`);
  process.exit(1);
}

console.log(
  `Size budget passed: main JS ${mainJs.name} ${mainJs.gzipKb.toFixed(2)}/${budget.jsMainChunkGzipKb} KB gzip, CSS ${cssTotalGzipKb.toFixed(2)}/${budget.cssTotalGzipKb} KB gzip, CLI ${cliInfo}.`,
);
