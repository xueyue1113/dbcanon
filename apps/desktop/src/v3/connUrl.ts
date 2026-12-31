export interface ParsedConnectionUrl {
  driver: string;
  engineId?: string;
  host: string;
  port: number | null;
  database: string;
  username: string;
  password: string;
  sqlitePath: string;
}

export const CONNECTION_COLORS = ["teal", "blue", "violet", "amber", "rose", "slate", "lime"];

export const CONNECTION_COLOR_SWATCH: Record<string, string> = {
  teal: "var(--teal)",
  blue: "#2563EB",
  violet: "#7C3AED",
  amber: "#D97706",
  rose: "#DB2777",
  slate: "#64748B",
  lime: "#65A30D",
};

const SCHEMES: Record<string, { driver: string; engineId: string; defaultPort: number | null }> = {
  mysql: { driver: "mysql", engineId: "mysql", defaultPort: 3306 },
  mariadb: { driver: "mysql", engineId: "mariadb", defaultPort: 3306 },
  tidb: { driver: "mysql", engineId: "tidb", defaultPort: 4000 },
  oceanbase: { driver: "mysql", engineId: "oceanbase", defaultPort: 2881 },
  polardb: { driver: "mysql", engineId: "polardb", defaultPort: 3306 },
  postgres: { driver: "postgres", engineId: "postgres", defaultPort: 5432 },
  postgresql: { driver: "postgres", engineId: "postgres", defaultPort: 5432 },
  pg: { driver: "postgres", engineId: "postgres", defaultPort: 5432 },
  opengauss: { driver: "postgres", engineId: "opengauss", defaultPort: 5432 },
  gaussdb: { driver: "postgres", engineId: "opengauss", defaultPort: 5432 },
  greenplum: { driver: "postgres", engineId: "greenplum", defaultPort: 5432 },
  cockroachdb: { driver: "postgres", engineId: "cockroachdb", defaultPort: 26257 },
  redshift: { driver: "postgres", engineId: "redshift", defaultPort: 5439 },
  doris: { driver: "doris", engineId: "doris", defaultPort: 9030 },
  starrocks: { driver: "starrocks", engineId: "starrocks", defaultPort: 9030 },
  clickhouse: { driver: "clickhouse", engineId: "clickhouse", defaultPort: 8123 },
  ch: { driver: "clickhouse", engineId: "clickhouse", defaultPort: 8123 },
  mssql: { driver: "mssql", engineId: "mssql", defaultPort: 1433 },
  sqlserver: { driver: "mssql", engineId: "mssql", defaultPort: 1433 },
  sqlite: { driver: "sqlite", engineId: "sqlite", defaultPort: null },
  sqlite3: { driver: "sqlite", engineId: "sqlite", defaultPort: null },
};

function safeDecode(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

export function parseConnectionUrl(raw: string): ParsedConnectionUrl | null {
  const text = raw.trim();
  if (!text) return null;
  const schemeEnd = text.indexOf("://");
  if (schemeEnd <= 0) return null;
  const scheme = text.slice(0, schemeEnd).toLowerCase();
  const mapped = SCHEMES[scheme];
  if (!mapped) return null;
  const driver = mapped.driver;
  const rest = text.slice(schemeEnd + 3);
  if (driver === "sqlite") {
    const trimmed = rest.startsWith("///") ? `/${rest.slice(3)}` : rest;
    return {
      driver,
      engineId: mapped.engineId,
      host: "",
      port: null,
      database: "",
      username: "",
      password: "",
      sqlitePath: safeDecode(trimmed),
    };
  }
  const queryIndex = rest.indexOf("?");
  const body = queryIndex >= 0 ? rest.slice(0, queryIndex) : rest;
  const slashIndex = body.indexOf("/");
  const authority = slashIndex >= 0 ? body.slice(0, slashIndex) : body;
  const database = slashIndex >= 0 ? safeDecode(body.slice(slashIndex + 1)) : "";
  let username = "";
  let password = "";
  let hostPart = authority;
  const atIndex = authority.lastIndexOf("@");
  if (atIndex >= 0) {
    const credentials = authority.slice(0, atIndex);
    hostPart = authority.slice(atIndex + 1);
    const colonIndex = credentials.indexOf(":");
    if (colonIndex >= 0) {
      username = safeDecode(credentials.slice(0, colonIndex));
      password = safeDecode(credentials.slice(colonIndex + 1));
    } else {
      username = safeDecode(credentials);
    }
  }
  let host = hostPart;
  let port: number | null = null;
  if (hostPart.startsWith("[")) {
    const closeIdx = hostPart.indexOf("]");
    if (closeIdx > 1) {
      host = hostPart.slice(1, closeIdx);
      const after = hostPart.slice(closeIdx + 1);
      if (after.startsWith(":")) {
        const candidate = after.slice(1);
        if (/^\d+$/.test(candidate)) port = Number(candidate);
      }
    }
  } else {
    const portIndex = hostPart.lastIndexOf(":");
    if (portIndex > 0) {
      const candidate = hostPart.slice(portIndex + 1);
      if (/^\d+$/.test(candidate)) {
        port = Number(candidate);
        host = hostPart.slice(0, portIndex);
      }
    }
  }
  return {
    driver,
    engineId: mapped.engineId,
    host: safeDecode(host),
    port: port ?? mapped.defaultPort,
    database,
    username,
    password,
    sqlitePath: "",
  };
}

export interface MaskedUrlInput {
  driver: string;
  sqlitePath: string;
  host: string;
  port: number | string;
  database: string;
  username: string;
  hasPassword: boolean;
}

export function maskedConnectionUrl(input: MaskedUrlInput): string {
  const driver = input.driver.trim().toLowerCase();
  if (driver === "sqlite") {
    return input.sqlitePath.trim() ? `sqlite:///${input.sqlitePath.trim()}` : "";
  }
  const host = input.host.trim();
  if (!host) return "";
  const formattedHost = host.includes(":") && !host.startsWith("[") ? `[${host}]` : host;
  const port = String(input.port).trim();
  const user = input.username.trim();
  const credentials = user ? `${user}${input.hasPassword ? ":••••" : ""}@` : "";
  const database = input.database.trim();
  return `${driver}://${credentials}${formattedHost}${port ? `:${port}` : ""}${database ? `/${database}` : ""}`;
}

export interface SmartJsonResult {
  driver?: string;
  engineId?: string;
  host?: string;
  port?: number;
  database?: string;
  username?: string;
  password?: string;
  sqlitePath?: string;
  name?: string;
}

export function parseSmartQueryJson(raw: string): SmartJsonResult | null {
  const text = raw.trim();
  if (!text) return null;
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const record = value as Record<string, unknown>;
  const source =
    typeof record.connection === "object" && record.connection !== null
      ? (record.connection as Record<string, unknown>)
      : record;
  if (typeof source.url === "string") {
    const parsed = parseConnectionUrl(source.url);
    if (parsed) {
      return {
        driver: parsed.driver,
        engineId: parsed.engineId,
        host: parsed.host,
        port: parsed.port ?? undefined,
        database: parsed.database,
        username: parsed.username,
        password: parsed.password,
        sqlitePath: parsed.sqlitePath,
      };
    }
  }
  const pick = (keys: string[]): string | undefined => {
    for (const key of keys) {
      const value = source[key];
      if (typeof value === "string" && value.trim()) return value.trim();
    }
    return undefined;
  };
  const rawDriver = pick(["driver", "type", "kind", "type_key"])?.toLowerCase();
  const mapped = rawDriver ? SCHEMES[rawDriver] : undefined;
  const result: SmartJsonResult = {
    driver: mapped?.driver ?? rawDriver,
    engineId: mapped?.engineId ?? rawDriver,
    host: pick(["host", "hostname"]),
    database: pick(["database", "db", "dbname"]),
    username: pick(["username", "user"]),
    password: pick(["password", "passwd"]),
    sqlitePath: pick(["sqlite_path", "file", "path"]),
    name: pick(["name", "label"]),
  };
  const port = source.port;
  if (typeof port === "number" && Number.isFinite(port)) result.port = port;
  if (typeof port === "string" && /^\d+$/.test(port.trim())) result.port = Number(port.trim());
  if (!result.port && mapped?.defaultPort) result.port = mapped.defaultPort;
  if (!result.driver && !result.host && !result.sqlitePath) return null;
  return result;
}
