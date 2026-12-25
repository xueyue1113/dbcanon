const CN_MOBILE_RE = /(?<!\d)(1[3-9]\d)\d{4}(\d{4})(?!\d)/g;
const CN_ID_RE = /(?<!\d)([1-9]\d{2})\d{11}(\d{3}[\dXx])(?!\d)/g;
const EMAIL_RE = /\b([A-Za-z0-9._%+-])[A-Za-z0-9._%+-]*(@[A-Za-z0-9.-]+\.[A-Za-z]{2,})\b/g;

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
