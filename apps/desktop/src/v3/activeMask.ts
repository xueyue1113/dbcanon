const CN_MOBILE_RE = /(?<!\d)(1[3-9]\d)\d{4}(\d{4})(?!\d)/g;
const CN_ID_RE = /(?<!\d)([1-9]\d{2})\d{11}(\d{3}[\dXx])(?!\d)/g;
const EMAIL_RE = /\b([A-Za-z0-9._%+-])[A-Za-z0-9._%+-]*(@[A-Za-z0-9.-]+\.[A-Za-z]{2,})\b/g;
const SENSITIVE_COL_RE = /(phone|mobile|id_card|idcard|email|password|passwd|secret|token|bank_card|bankcard)/i;

export function maskDisplayCellValue(text: string): string {
  if (!text) return text;
  let masked = text.replace(EMAIL_RE, "$1***$2");
  masked = masked.replace(CN_ID_RE, "$1***********$2");
  masked = masked.replace(CN_MOBILE_RE, "$1****$2");
  return masked;
}

export function looksSensitiveDisplayValue(text: string): boolean {
  if (!text) return false;
  CN_MOBILE_RE.lastIndex = 0;
  CN_ID_RE.lastIndex = 0;
  EMAIL_RE.lastIndex = 0;
  return CN_MOBILE_RE.test(text) || CN_ID_RE.test(text) || EMAIL_RE.test(text);
}

export function isSensitiveMaskColumn(
  colName?: string | null,
  sensitiveCols?: ReadonlySet<string> | null,
): boolean {
  const raw = (colName ?? "").trim().toLowerCase();
  if (!raw) return false;
  const short = raw.split(".").pop() ?? raw;
  if (sensitiveCols && (sensitiveCols.has(raw) || sensitiveCols.has(short))) {
    return true;
  }
  return SENSITIVE_COL_RE.test(short);
}

function maskSensitiveColumnValue(text: string): string {
  const trimmed = text.trim();
  if (!trimmed) return text;
  if (looksSensitiveDisplayValue(trimmed)) return maskDisplayCellValue(trimmed);
  if (trimmed.length <= 2) return "**";
  if (trimmed.length <= 6) return `${trimmed[0]}${"*".repeat(trimmed.length - 1)}`;
  return `${trimmed.slice(0, 2)}${"*".repeat(Math.min(6, trimmed.length - 4))}${trimmed.slice(-2)}`;
}

export function maskCellValue(
  val: string,
  colName?: string | null,
  sensitiveCols?: ReadonlySet<string> | null,
): string {
  if (!val) return val;
  if (isSensitiveMaskColumn(colName, sensitiveCols)) {
    return maskSensitiveColumnValue(val);
  }
  return maskDisplayCellValue(val);
}
