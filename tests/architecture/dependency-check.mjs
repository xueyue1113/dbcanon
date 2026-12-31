import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

function loadMetadata(extraArgs) {
  const stdout = execFileSync("cargo", ["metadata", "--format-version", "1", ...extraArgs], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  return JSON.parse(stdout);
}

function buildGraph(metadata) {
  const pkgById = new Map();
  const workspacePkgByName = new Map();
  const workspaceIds = new Set(metadata.workspace_members ?? []);
  for (const pkg of metadata.packages ?? []) {
    pkgById.set(pkg.id, pkg);
    if (workspaceIds.has(pkg.id)) {
      workspacePkgByName.set(pkg.name, pkg);
    }
  }
  const nodeById = new Map();
  for (const node of metadata.resolve?.nodes ?? []) {
    nodeById.set(node.id, node);
  }
  return { pkgById, workspacePkgByName, nodeById };
}

function normalTransitiveDeps(graph, rootName) {
  const rootPkg = graph.workspacePkgByName.get(rootName);
  if (!rootPkg) {
    throw new Error(`Workspace package not found in metadata: ${rootName}`);
  }
  const visited = new Set();
  const queue = [rootPkg.id];
  const deps = new Set();
  while (queue.length > 0) {
    const currentId = queue.shift();
    if (visited.has(currentId)) {
      continue;
    }
    visited.add(currentId);
    const node = graph.nodeById.get(currentId);
    if (!node) {
      continue;
    }
    for (const dep of node.deps ?? []) {
      const isNormal = (dep.dep_kinds ?? []).some((kindInfo) => kindInfo.kind === null);
      if (!isNormal) {
        continue;
      }
      const depPkg = graph.pkgById.get(dep.pkg);
      if (depPkg) {
        deps.add(depPkg.name);
      }
      if (!visited.has(dep.pkg)) {
        queue.push(dep.pkg);
      }
    }
  }
  return deps;
}

function assertNonePresent(violations, label, actualSet, forbiddenList) {
  for (const forbidden of forbiddenList) {
    if (actualSet.has(forbidden)) {
      violations.push(`${label} must not depend on ${forbidden}`);
    }
  }
}

function checkDagRules(graph, modeLabel, violations) {
  const allDbDrivers = [
    "dbcanon-drivers",
    "dbcanon-driver-sqlite",
    "dbcanon-driver-mysql",
    "dbcanon-driver-postgres",
    "dbcanon-driver-doris",
    "dbcanon-driver-clickhouse",
    "dbcanon-driver-starrocks",
    "dbcanon-driver-mssql",
  ];
  const upperLayers = ["dbcanon-core", "dbcanon-cli", "dbcanon-desktop"];
  const sdkPackages = ["rusqlite", "sqlx", "sqlx-core", "sqlx-mysql", "sqlx-postgres", "reqwest", "tiberius"];

  assertNonePresent(
    violations,
    `[${modeLabel}] dbcanon-types`,
    normalTransitiveDeps(graph, "dbcanon-types"),
    [
      "dbcanon-sql",
      "dbcanon-driver",
      ...allDbDrivers,
      "dbcanon-query",
      "dbcanon-ai",
      "dbcanon-export",
      ...upperLayers,
      ...sdkPackages,
    ],
  );

  assertNonePresent(
    violations,
    `[${modeLabel}] dbcanon-sql`,
    normalTransitiveDeps(graph, "dbcanon-sql"),
    [
      "dbcanon-driver",
      ...allDbDrivers,
      "dbcanon-query",
      "dbcanon-ai",
      "dbcanon-export",
      ...upperLayers,
      ...sdkPackages,
    ],
  );

  assertNonePresent(
    violations,
    `[${modeLabel}] dbcanon-driver`,
    normalTransitiveDeps(graph, "dbcanon-driver"),
    [
      ...allDbDrivers,
      "dbcanon-query",
      "dbcanon-ai",
      "dbcanon-export",
      ...upperLayers,
      ...sdkPackages,
    ],
  );

  assertNonePresent(
    violations,
    `[${modeLabel}] dbcanon-core`,
    normalTransitiveDeps(graph, "dbcanon-core"),
    [
      ...allDbDrivers,
      "dbcanon-query",
      "dbcanon-cli",
      "dbcanon-desktop",
      "rusqlite",
      "sqlx",
      "sqlx-core",
      "sqlx-mysql",
      "sqlx-postgres",
    ],
  );

  for (const driverPkg of allDbDrivers) {
    assertNonePresent(
      violations,
      `[${modeLabel}] ${driverPkg}`,
      normalTransitiveDeps(graph, driverPkg),
      ["dbcanon-core", "dbcanon-export", "dbcanon-ai", "dbcanon-query", "dbcanon-cli", "dbcanon-desktop"],
    );
  }

  for (const leafService of ["dbcanon-export", "dbcanon-ai", "dbcanon-query"]) {
    assertNonePresent(
      violations,
      `[${modeLabel}] ${leafService}`,
      normalTransitiveDeps(graph, leafService),
      [
        ...allDbDrivers,
        ...upperLayers,
        "rusqlite",
        "sqlx",
        "sqlx-core",
        "sqlx-mysql",
        "sqlx-postgres",
      ],
    );
  }
}

function checkPatrolAndNotify(graph, modeLabel, violations) {
  const drivers = [
    "dbcanon-drivers",
    "dbcanon-driver-sqlite",
    "dbcanon-driver-mysql",
    "dbcanon-driver-postgres",
    "dbcanon-driver-doris",
    "dbcanon-driver-clickhouse",
    "dbcanon-driver-starrocks",
    "dbcanon-driver-mssql",
  ];
  const forbiddenForPatrol = [
    ...drivers,
    "dbcanon-query",
    "dbcanon-cli",
    "dbcanon-desktop",
    "dbcanon-notify",
    "rusqlite",
    "sqlx",
    "lettre",
  ];
  if (modeLabel === "default") {
    forbiddenForPatrol.push("dbcanon-ai", "keyring", "reqwest");
  }
  const forbiddenForNotify = [
    ...drivers,
    "dbcanon-core",
    "dbcanon-export",
    "dbcanon-query",
    "dbcanon-ai",
    "dbcanon-cli",
    "dbcanon-desktop",
    "dbcanon-patrol",
    "rusqlite",
    "sqlx",
    "reqwest",
  ];
  assertNonePresent(
    violations,
    `[${modeLabel}] dbcanon-patrol`,
    normalTransitiveDeps(graph, "dbcanon-patrol"),
    forbiddenForPatrol,
  );
  assertNonePresent(
    violations,
    `[${modeLabel}] dbcanon-notify`,
    normalTransitiveDeps(graph, "dbcanon-notify"),
    forbiddenForNotify,
  );
}


const defaultMeta = loadMetadata([]);
const allFeaturesMeta = loadMetadata(["--all-features"]);

const defaultGraph = buildGraph(defaultMeta);
const allFeaturesGraph = buildGraph(allFeaturesMeta);

const violations = [];

checkDagRules(defaultGraph, "default", violations);
checkDagRules(allFeaturesGraph, "all-features", violations);
checkPatrolAndNotify(defaultGraph, "default", violations);
checkPatrolAndNotify(allFeaturesGraph, "all-features", violations);

const forbiddenDefaultDriverAndAiDeps = [
  "sqlx",
  "sqlx-core",
  "sqlx-mysql",
  "sqlx-postgres",
  "dbcanon-driver-mysql",
  "dbcanon-driver-postgres",
  "dbcanon-driver-doris",
  "dbcanon-driver-clickhouse",
  "dbcanon-driver-starrocks",
  "dbcanon-driver-mssql",
  "dbcanon-ai",
];

for (const pkgName of ["dbcanon-drivers", "dbcanon-core", "dbcanon-cli"]) {
  assertNonePresent(
    violations,
    `[default-features] ${pkgName}`,
    normalTransitiveDeps(defaultGraph, pkgName),
    [...forbiddenDefaultDriverAndAiDeps, "reqwest"],
  );
}

assertNonePresent(
  violations,
  "[default-features] dbcanon-desktop",
  normalTransitiveDeps(defaultGraph, "dbcanon-desktop"),
  forbiddenDefaultDriverAndAiDeps,
);

const driversPkg = defaultGraph.workspacePkgByName.get("dbcanon-drivers");
if ((driversPkg.features?.default ?? []).length > 0) {
  violations.push(`[default-features] dbcanon-drivers default feature list must be empty, got: ${JSON.stringify(driversPkg.features.default)}`);
}
for (const dep of driversPkg.dependencies ?? []) {
  if (dep.name.startsWith("dbcanon-driver-") && !dep.optional) {
    violations.push(`[default-features] dbcanon-drivers dependency ${dep.name} must be optional`);
  }
}

const corePkg = defaultGraph.workspacePkgByName.get("dbcanon-core");
if ((corePkg.features?.default ?? []).length > 0) {
  violations.push(`[default-features] dbcanon-core default feature list must be empty, got: ${JSON.stringify(corePkg.features.default)}`);
}

for (const pkgName of ["dbcanon-cli", "dbcanon-desktop"]) {
  const pkg = defaultGraph.workspacePkgByName.get(pkgName);
  const defaults = pkg.features?.default ?? [];
  for (const feat of defaults) {
    if (feat !== "sqlite") {
      violations.push(`[default-features] ${pkgName} default feature must not enable ${feat}`);
    }
  }
}

const forbiddenOpenssl = new Set(["openssl", "openssl-sys"]);
for (const pkg of allFeaturesMeta.packages ?? []) {
  if (forbiddenOpenssl.has(pkg.name)) {
    violations.push(`[all-features] forbidden OpenSSL package resolved: ${pkg.name} ${pkg.version}`);
  }
}

if (violations.length > 0) {
  console.error(`Dependency check failed with ${violations.length} violation(s):`);
  for (const violation of violations) {
    console.error(`- ${violation}`);
  }
  process.exit(1);
}

console.log("Dependency check passed: crate DAG, default feature isolation, and zero-OpenSSL invariants hold.");
