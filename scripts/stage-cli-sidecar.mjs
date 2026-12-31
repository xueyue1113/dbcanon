import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function parseArgs(argv) {
  const opts = {
    profile: "release",
    features: "sqlite mysql postgres doris clickhouse starrocks mssql ai",
    target: "",
    targetDir: process.env.CARGO_TARGET_DIR || path.join(repoRoot, "target"),
    bin: "",
    skipBuild: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--profile") {
      opts.profile = argv[++i] || "";
    } else if (arg === "--features") {
      opts.features = argv[++i] || "";
    } else if (arg === "--target") {
      opts.target = argv[++i] || "";
    } else if (arg === "--target-dir") {
      opts.targetDir = argv[++i] || "";
    } else if (arg === "--bin") {
      opts.bin = argv[++i] || "";
    } else if (arg === "--skip-build") {
      opts.skipBuild = true;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }

  if (opts.profile !== "release" && opts.profile !== "debug") {
    throw new Error(`Invalid --profile value: ${opts.profile} (expected release or debug)`);
  }
  if (!opts.targetDir) {
    throw new Error("Missing --target-dir value");
  }
  return opts;
}

function detectHostTriple() {
  const output = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const match = output.match(/^host:\s*(\S+)/m);
  if (!match) {
    throw new Error("Failed to detect host target triple from `rustc -vV`");
  }
  return match[1];
}

function assertWindowsConsolePe(filePath) {
  const buf = fs.readFileSync(filePath);
  if (buf.length < 0x40 || buf[0] !== 0x4d || buf[1] !== 0x5a) {
    throw new Error(`Invalid PE binary: ${filePath}`);
  }
  const peOffset = buf.readUInt32LE(0x3c);
  if (peOffset + 0x5e > buf.length) {
    throw new Error(`Truncated PE header: ${filePath}`);
  }
  const peSig = buf.toString("ascii", peOffset, peOffset + 4);
  if (peSig !== "PE\u0000\u0000") {
    throw new Error(`Invalid PE signature in ${filePath}`);
  }
  const subsystem = buf.readUInt16LE(peOffset + 0x5c);
  if (subsystem !== 3) {
    throw new Error(`Expected Windows console PE subsystem (3) for ${filePath}, got ${subsystem}`);
  }
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const explicitTarget = opts.target.trim();
  const triple = explicitTarget || detectHostTriple();
  const isWindows = triple.includes("windows");
  const ext = isWindows ? ".exe" : "";
  const normalizedFeatures = opts.features
    .split(/[\s,]+/)
    .map((f) => f.trim())
    .filter(Boolean)
    .join(",");

  if (!opts.bin && !opts.skipBuild) {
    const cargoArgs = ["build", "-p", "dbcanon-cli"];
    if (normalizedFeatures) {
      cargoArgs.push("--features", normalizedFeatures);
    }
    if (opts.profile === "release") {
      cargoArgs.push("--release");
    }
    if (explicitTarget) {
      cargoArgs.push("--target", explicitTarget);
    }
    execFileSync("cargo", cargoArgs, {
      cwd: repoRoot,
      env: {
        ...process.env,
        ...(opts.targetDir ? { CARGO_TARGET_DIR: opts.targetDir } : {}),
      },
      stdio: "inherit",
    });
  }

  const srcPath = opts.bin
    ? path.resolve(opts.bin)
    : path.join(
        opts.targetDir,
        ...(explicitTarget ? [explicitTarget] : []),
        opts.profile,
        `dbcanon${ext}`,
      );

  if (!fs.existsSync(srcPath)) {
    throw new Error(`CLI binary not found: ${srcPath}`);
  }
  const stat = fs.statSync(srcPath);
  if (!stat.isFile() || stat.size === 0) {
    throw new Error(`CLI binary is empty or not a file: ${srcPath}`);
  }
  if (isWindows) {
    assertWindowsConsolePe(srcPath);
  }

  const destDir = path.join(repoRoot, "crates", "dbcanon-desktop", "binaries");
  fs.mkdirSync(destDir, { recursive: true });
  const destPath = path.join(destDir, `dbcanon-${triple}${ext}`);
  fs.copyFileSync(srcPath, destPath);
  if (!isWindows) {
    fs.chmodSync(destPath, 0o755);
  }

  const mib = (stat.size / (1024 * 1024)).toFixed(2);
  console.log(`Staged CLI sidecar: ${destPath} (${mib} MiB)`);
}

main();
