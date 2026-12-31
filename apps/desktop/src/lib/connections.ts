import type { ConnectionForm, ConnectionRecord, ConnectionTypeDescriptor, ConnectionFieldSpec } from "../ipc";

export type { ConnectionForm };

export type ConnectionStatus = "尚未读取" | "已加载" | "缺少资产清单" | "读取失败" | "打开失败";

export interface ConnectionProfile {
  id: string;
  name: string;
  form: ConnectionForm;
  hasPassword: boolean;
  lastStatus: ConnectionStatus;
  updatedAt: string;
}

export const CONNECTIONS_KEY = "dbcanon.desktop.connections";
export const ACTIVE_CONNECTION_KEY = "dbcanon.desktop.activeConnection";
export const LEGACY_CONNECTIONS_KEY = "gov.desktop.connections";
export const LEGACY_ACTIVE_CONNECTION_KEY = "gov.desktop.activeConnection";

export const defaultConnectionForm: ConnectionForm = {
  project_root: "",
  driver: "sqlite",
  sqlite_path: "",
  host: "",
  port: 9030,
  database: "",
  username: "",
  sql_directory: "",
  with_profile: false,
};

const DRIVER_LABELS: Record<string, string> = {
  sqlite: "SQLite",
  mysql: "MySQL",
  doris: "Apache Doris",
  starrocks: "StarRocks",
  clickhouse: "ClickHouse",
  mssql: "SQL Server",
  postgres: "PostgreSQL",
};

export function driverLabel(driver: string): string {
  const key = driver.trim().toLowerCase();
  return DRIVER_LABELS[key] ?? (key || "未知类型");
}

export function defaultProfileName(form: ConnectionForm): string {
  const driver = form.driver.trim().toLowerCase();
  const label = driver === "sqlite"
    ? form.sqlite_path.trim().split(/[\\/]/).pop() ?? ""
    : form.database.trim() || form.host.trim();
  return label || driverLabel(driver);
}

function readText(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

export function normalizeForm(value: unknown): ConnectionForm {
  const source = value && typeof value === "object" ? value as Record<string, unknown> : {};
  const driver = readText(source.driver).toLowerCase() || "sqlite";
  const port = typeof source.port === "number" || typeof source.port === "string"
    ? source.port
    : defaultConnectionForm.port;
  return {
    project_root: readText(source.project_root),
    driver,
    sqlite_path: readText(source.sqlite_path),
    host: readText(source.host),
    port,
    database: readText(source.database),
    username: readText(source.username),
    sql_directory: readText(source.sql_directory),
    with_profile: Boolean(source.with_profile),
  };
}

export function sanitizeProfileDraft(value: ConnectionForm): ConnectionForm {
  const form = normalizeForm(value);
  const sqlite = form.driver.trim().toLowerCase() === "sqlite";
  return {
    ...form,
    host: sqlite ? "" : form.host,
    port: sqlite ? defaultConnectionForm.port : form.port,
    database: sqlite ? "" : form.database,
    username: sqlite ? "" : form.username,
    sqlite_path: sqlite ? form.sqlite_path : "",
  };
}

export function endpointLabel(form: ConnectionForm): string {
  const driver = form.driver.trim().toLowerCase();
  if (driver === "sqlite") {
    return form.sqlite_path.trim() || "未选择 SQLite 文件";
  }
  const host = form.host.trim();
  const port = String(form.port).trim();
  const address = host ? (port ? `${host}:${port}` : host) : "未填写主机";
  return `${address} / ${form.database.trim() || "未填写库"}`;
}

export function profileStatusText(profile: ConnectionProfile, activeId: string | null): string {
  return profile.id === activeId ? "当前使用" : profile.lastStatus;
}

export function recordToForm(record: ConnectionRecord): ConnectionForm {
  return {
    project_root: record.project_root,
    driver: record.type_key,
    sqlite_path: record.sqlite_path ?? "",
    host: record.host ?? "",
    port: record.port ?? defaultConnectionForm.port,
    database: record.database ?? "",
    username: record.username ?? "",
    sql_directory: record.sql_directory ?? "",
    with_profile: false,
  };
}

export function recordToProfile(record: ConnectionRecord): ConnectionProfile {
  return {
    id: record.id,
    name: record.name,
    form: recordToForm(record),
    hasPassword: record.has_password,
    lastStatus: "尚未读取",
    updatedAt: record.updated_at,
  };
}

function netField(key: string, label: string, kind: ConnectionFieldSpec["kind"], required: boolean, def: string | null, secret: boolean): ConnectionFieldSpec {
  return { key, label, kind, required, default: def, secret, placeholder: null };
}

function netFields(port: number): ConnectionFieldSpec[] {
  return [
    netField("host", "主机", "text", true, null, false),
    netField("port", "端口", "number", true, String(port), false),
    netField("database", "数据库", "text", false, null, false),
    netField("username", "用户名", "text", true, null, false),
    netField("password", "密码", "password", true, null, true),
  ];
}

export interface ParsedConnectionUrl {
  driver: "postgres" | "mysql" | "doris" | "starrocks" | "clickhouse" | "mssql" | "sqlite";
  host: string;
  port: number | null;
  database: string;
  username: string;
  password: string;
  sqlite_path: string;
}

export function parseConnectionUrl(raw: string): ParsedConnectionUrl | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const separator = "://";
  const sepIndex = trimmed.indexOf(separator);
  if (sepIndex <= 0) return null;
  const scheme = trimmed.slice(0, sepIndex).toLowerCase();
  const restWithQuery = trimmed.slice(sepIndex + separator.length);
  if (scheme === "sqlite" || scheme === "sqlite3") {
    const rest = restWithQuery.split("?")[0];
    if (!rest) return null;
    const normalized = rest.startsWith("/") && /^\/[a-zA-Z]:/.test(rest) ? rest.slice(1) : rest;
    return {
      driver: "sqlite",
      host: "",
      port: null,
      database: "",
      username: "",
      password: "",
      sqlite_path: decodeURIComponent(normalized),
    };
  }
  let driver: "postgres" | "mysql" | "doris" | "starrocks" | "clickhouse" | "mssql" | null = null;
  let defaultPort = 5432;
  if (scheme === "postgres" || scheme === "postgresql" || scheme === "pg") {
    driver = "postgres";
    defaultPort = 5432;
  } else if (scheme === "mysql" || scheme === "mariadb") {
    driver = "mysql";
    defaultPort = 3306;
  } else if (scheme === "doris") {
    driver = "doris";
    defaultPort = 9030;
  } else if (scheme === "starrocks") {
    driver = "starrocks";
    defaultPort = 9030;
  } else if (scheme === "clickhouse" || scheme === "ch") {
    driver = "clickhouse";
    defaultPort = 8123;
  } else if (scheme === "mssql" || scheme === "sqlserver") {
    driver = "mssql";
    defaultPort = 1433;
  }
  if (!driver) return null;
  try {
    const parsed = new URL(`http${separator}${restWithQuery}`);
    const host = parsed.hostname;
    if (!host) return null;
    const port = parsed.port ? Number(parsed.port) : defaultPort;
    const database = decodeURIComponent(parsed.pathname.replace(/^\/+/, ""));
    const username = decodeURIComponent(parsed.username);
    const password = decodeURIComponent(parsed.password);
    return {
      driver,
      host,
      port: Number.isInteger(port) && port > 0 && port <= 65535 ? port : defaultPort,
      database,
      username,
      password,
      sqlite_path: "",
    };
  } catch {
    return null;
  }
}

export function fallbackConnectionCatalog(): ConnectionTypeDescriptor[] {
  const network = (key: string, label: string, port: number, enabled: boolean): ConnectionTypeDescriptor => ({
    key,
    label,
    default_port: port,
    form_kind: "standard",
    runtime_mode: "native",
    support_level: "operate",
    local_file: false,
    required_fields: ["host", "port", "username"],
    fields: netFields(port),
    capabilities: [],
    enabled,
    note: enabled ? null : "驱动尚未启用，可保存配置但暂不能读取或测试",
  });
  return [
    {
      key: "sqlite",
      label: "SQLite",
      default_port: null,
      form_kind: "file",
      runtime_mode: "file",
      support_level: "operate",
      local_file: true,
      required_fields: [],
      fields: [
        netField("sqlite_path", "SQLite 文件", "path", false, null, false),
        netField("sql_directory", "SQL 来源目录（可选）", "text", false, null, false),
      ],
      capabilities: [],
      enabled: true,
      note: null,
    },
    network("postgres", "PostgreSQL", 5432, true),
    network("mysql", "MySQL", 3306, true),
    network("doris", "Apache Doris", 9030, true),
    network("starrocks", "StarRocks", 9030, true),
    network("clickhouse", "ClickHouse", 8123, true),
    network("mssql", "SQL Server", 1433, true),
  ];
}
