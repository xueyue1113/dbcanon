import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i];
    if (!token.startsWith("--")) continue;
    const next = argv[i + 1];
    if (next === undefined || next.startsWith("--")) {
      args[token.slice(2)] = true;
    } else {
      args[token.slice(2)] = next;
      i += 1;
    }
  }
  return args;
}

function fail(message) {
  console.error(`release-assets: ${message}`);
  process.exit(1);
}

function sha256(file) {
  return createHash("sha256").update(readFileSync(file)).digest("hex");
}

function assetName(url) {
  const clean = String(url).split("?")[0].split("#")[0];
  const last = clean.slice(clean.lastIndexOf("/") + 1);
  try {
    return decodeURIComponent(last);
  } catch {
    return last;
  }
}

const args = parseArgs(process.argv.slice(2));
const dir = path.resolve(args.dir || "release-artifacts");
const expectedVersion = String(args.version || "").trim();
if (!expectedVersion) fail("--version is required");
if (!existsSync(dir)) fail(`directory not found: ${dir}`);

const manifestPath = path.join(dir, "latest.json");
if (!existsSync(manifestPath)) fail(`missing ${manifestPath}`);

let manifest;
try {
  manifest = JSON.parse(readFileSync(manifestPath, "utf8").replace(/^\uFEFF/, ""));
} catch (error) {
  fail(`latest.json is not valid JSON: ${error.message}`);
}

if (manifest.version !== expectedVersion) {
  fail(`latest.json version is ${manifest.version}, expected ${expectedVersion}`);
}
const platforms = manifest.platforms && typeof manifest.platforms === "object" ? manifest.platforms : {};
const names = Object.keys(platforms);
if (names.length === 0) fail("latest.json lists no platforms");
if (!platforms["windows-x86_64"]) fail("latest.json has no windows-x86_64 entry");

const requiredFiles = new Set();
const problems = [];
for (const name of names) {
  const entry = platforms[name];
  if (!entry || typeof entry.signature !== "string" || entry.signature.trim() === "") {
    problems.push(`${name}: missing signature`);
    continue;
  }
  if (typeof entry.url !== "string" || entry.url.trim() === "") {
    problems.push(`${name}: missing url`);
    continue;
  }
  const asset = assetName(entry.url);
  const assetPath = path.join(dir, asset);
  const sigPath = `${assetPath}.sig`;
  if (!existsSync(assetPath)) problems.push(`${name}: asset ${asset} not found in ${dir}`);
  if (!existsSync(sigPath)) {
    problems.push(`${name}: signature file ${asset}.sig not found in ${dir}`);
  } else if (readFileSync(sigPath, "utf8").trim() !== entry.signature.trim()) {
    problems.push(`${name}: latest.json signature does not match ${asset}.sig`);
  }
  requiredFiles.add(asset);
  requiredFiles.add(`${asset}.sig`);
}

if (args.sums) {
  const sumsPath = path.join(dir, "SHA256SUMS.txt");
  if (!existsSync(sumsPath)) {
    problems.push(`missing ${sumsPath}`);
  } else {
    const listed = new Map();
    for (const line of readFileSync(sumsPath, "utf8").split(/\r?\n/)) {
      const trimmed = line.trim();
      if (!trimmed) continue;
      const match = trimmed.match(/^([0-9a-f]{64})\s+\*?(.+)$/);
      if (!match) {
        problems.push(`SHA256SUMS.txt has an unrecognized line: ${trimmed}`);
        continue;
      }
      const [, hash, file] = match;
      listed.set(file, hash);
      const filePath = path.join(dir, file);
      if (!existsSync(filePath)) {
        problems.push(`SHA256SUMS.txt lists missing file ${file}`);
      } else if (sha256(filePath) !== hash) {
        problems.push(`SHA256SUMS.txt hash mismatch for ${file}`);
      }
    }
    for (const file of requiredFiles) {
      if (!listed.has(file)) problems.push(`SHA256SUMS.txt does not cover ${file}`);
    }
  }
}

if (problems.length > 0) {
  for (const problem of problems) console.error(`release-assets: ${problem}`);
  process.exit(1);
}

console.log(`release-assets: ok ${manifest.version} (${names.join(", ")})`);
