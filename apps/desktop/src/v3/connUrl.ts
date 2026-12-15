export interface ParsedConnectionUrl {
  driver: string;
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

const SCHEMES: Record<string, string> = {
  mysql: "mysql",
  mariadb: "mysql",
  postgres: "postgres",
  postgresql: "postgres",
  pg: "postgres",
  doris: "doris",
  sqlite: "sqlite",
  sqlite3: "sqlite",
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
  const driver = SCHEMES[scheme];
  if (!driver) return null;
  const rest = text.slice(schemeEnd + 3);
  if (driver === "sqlite") {
    const trimmed = rest.startsWith("///") ? `/${rest.slice(3)}` : rest;
    return {
      driver,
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
  const portIndex = hostPart.lastIndexOf(":");
  if (portIndex > 0) {
    const candidate = hostPart.slice(portIndex + 1);
    if (/^\d+$/.test(candidate)) {
      port = Number(candidate);
      host = hostPart.slice(0, portIndex);
    }
  }
  return {
    driver,
    host: safeDecode(host),
    port,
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
  const port = String(input.port).trim();
  const user = input.username.trim();
  const credentials = user ? `${user}${input.hasPassword ? ":••••" : ""}@` : "";
  const database = input.database.trim();
  return `${driver}://${credentials}${host}${port ? `:${port}` : ""}${database ? `/${database}` : ""}`;
}

export interface SmartJsonResult {
  driver?: string;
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
  const result: SmartJsonResult = {
    driver: pick(["driver", "type", "kind", "type_key"]),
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
  if (!result.driver && !result.host && !result.sqlitePath) return null;
  return result;
}
