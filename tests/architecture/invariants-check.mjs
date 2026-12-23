import { readdirSync, readFileSync, existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const violations = [];

function read(rel) {
  return readFileSync(path.join(root, rel), "utf8");
}

function walkExt(dir, ext, out = []) {
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walkExt(full, ext, out);
    else if (entry.name.endsWith(ext)) out.push(full);
  }
  return out;
}

function walkRs(dir, out = []) {
  return walkExt(dir, ".rs", out);
}

const rootToml = read("Cargo.toml");
const cargoLock = read("Cargo.lock");
if (/name\s*=\s*"openssl(-sys)?"/.test(cargoLock) || /\bopenssl(-sys)?\b/.test(rootToml)) {
  violations.push("[zero-openssl] openssl or openssl-sys detected in Cargo.toml / Cargo.lock");
}

const driversCargo = read("crates/dbcanon-drivers/Cargo.toml");
const cliCargo = read("crates/dbcanon-cli/Cargo.toml");
const desktopCargo = read("crates/dbcanon-desktop/Cargo.toml");
const depCheck = read("tests/architecture/dependency-check.mjs");
const ciYml = read(".github/workflows/ci.yml");

const driverDirs = readdirSync(path.join(root, "crates"), { withFileTypes: true })
  .filter((e) => e.isDirectory() && e.name.startsWith("dbcanon-driver-"))
  .map((e) => e.name)
  .sort();

for (const crateName of driverDirs) {
  const shortName = crateName.replace("dbcanon-driver-", "");
  if (!rootToml.includes(`"crates/${crateName}"`)) {
    violations.push(`[driver-wiring] ${crateName} missing from workspace Cargo.toml`);
  }
  if (!driversCargo.includes(crateName)) {
    violations.push(`[driver-wiring] ${crateName} missing from crates/dbcanon-drivers/Cargo.toml`);
  }
  if (!cliCargo.includes(`dbcanon-drivers/${shortName}`)) {
    violations.push(`[driver-wiring] feature ${shortName} missing from crates/dbcanon-cli/Cargo.toml`);
  }
  if (!desktopCargo.includes(crateName)) {
    violations.push(`[driver-wiring] ${crateName} missing from crates/dbcanon-desktop/Cargo.toml`);
  }
  if (!depCheck.includes(`"${crateName}"`)) {
    violations.push(`[driver-wiring] ${crateName} missing from tests/architecture/dependency-check.mjs`);
  }
  if (shortName !== "sqlite" && !ciYml.includes(shortName)) {
    violations.push(`[driver-wiring] ${shortName} missing from .github/workflows/ci.yml`);
  }
  const srcFiles = walkRs(path.join(root, "crates", crateName, "src"));
  const hasAstGuard = srcFiles.some((f) => readFileSync(f, "utf8").includes("check_readonly_sql"));
  if (!hasAstGuard) {
    violations.push(`[readonly-guard] ${crateName} does not invoke check_readonly_sql`);
  }
}

const typesLib = read("crates/dbcanon-types/src/lib.rs");
if (/pub\s+password\s*:/.test(typesLib)) {
  violations.push("[secret-hygiene] ConnectionConfig/ConnectionTarget must never store a pub password field");
}

const tauriConf = JSON.parse(read("crates/dbcanon-desktop/tauri.conf.json"));
const csp = tauriConf?.app?.security?.csp;
if (typeof csp !== "string" || csp.trim().length === 0) {
  violations.push("[tauri-csp] tauri.conf.json must define a non-empty app.security.csp");
} else if (csp.includes("unsafe-eval")) {
  violations.push("[tauri-csp] tauri.conf.json CSP must not allow unsafe-eval");
}

const forbiddenLegacy = [
  "gov_cmd",
  "GovCommand",
  "gov_command",
  "default_gov",
  "model_error_to_gov",
  "issue_gov_row",
  "mapping_gov_row",
];
for (const file of walkRs(path.join(root, "crates"))) {
  const content = readFileSync(file, "utf8");
  for (const token of forbiddenLegacy) {
    if (content.includes(token)) {
      violations.push(`[legacy-naming] ${path.relative(root, file)} contains forbidden legacy symbol '${token}'`);
    }
  }
}

const i18nFiles = [];
const i18nSinglePath = path.join(root, "apps/desktop/src/v3/i18n.ts");
const i18nDirPath = path.join(root, "apps/desktop/src/v3/i18n");
if (existsSync(i18nSinglePath)) i18nFiles.push(i18nSinglePath);
i18nFiles.push(...walkExt(i18nDirPath, ".ts").sort());

if (i18nFiles.length > 0) {
  const zhBlocks = [];
  const enBlocks = [];
  for (const file of i18nFiles) {
    const content = readFileSync(file, "utf8");
    for (const m of content.matchAll(/(?:export\s+)?const\s+(?:ZH|zh)(?:_[A-Za-z0-9_]+)?\b[^=]*=\s*\{([\s\S]*?)\r?\n\};/g)) {
      zhBlocks.push(m[1]);
    }
    for (const m of content.matchAll(/(?:export\s+)?const\s+(?:EN|en)(?:_[A-Za-z0-9_]+)?\b[^=]*=\s*\{([\s\S]*?)\r?\n\};/g)) {
      enBlocks.push(m[1]);
    }
  }
  if (zhBlocks.length === 0 || enBlocks.length === 0) {
    violations.push("[i18n-parity] unable to locate ZH and EN dictionaries in apps/desktop/src/v3/i18n(.ts|/**/*.ts)");
  } else {
    const extractKeys = (blocks) => {
      const keys = new Set();
      for (const block of blocks) {
        for (const m of block.matchAll(/^\s+([A-Za-z0-9_]+)\s*:/gm)) {
          keys.add(m[1]);
        }
      }
      return keys;
    };
    const zhKeys = extractKeys(zhBlocks);
    const enKeys = extractKeys(enBlocks);
    for (const key of zhKeys) {
      if (!enKeys.has(key)) violations.push(`[i18n-parity] key '${key}' in ZH missing from EN`);
    }
    for (const key of enKeys) {
      if (!zhKeys.has(key)) violations.push(`[i18n-parity] key '${key}' in EN missing from ZH`);
    }
    for (const block of enBlocks) {
      for (const line of block.split(/\r?\n/)) {
        if (/[\u4e00-\u9fff]/.test(line) && !line.includes("settingLangZh")) {
          violations.push(`[i18n-parity] CJK leak in EN dictionary: ${line.trim()}`);
        }
      }
    }
  }
}

if (violations.length > 0) {
  console.error("Invariant check failed:");
  for (const v of violations) console.error("  - " + v);
  process.exit(1);
}

console.log(`Checked ${driverDirs.length} drivers, CSP, zero-OpenSSL, legacy naming, and i18n parity: all invariants passed.`);
