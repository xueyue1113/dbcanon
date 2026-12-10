import type { ThemeMode } from "../types";
import type { UiLang } from "./i18n";

export interface WorkbenchSettings {
  theme: ThemeMode;
  lang: UiLang;
  density: "compact" | "comfortable";
  showConfidence: boolean;
  wrapLongText: boolean;
}

export const defaultSettings: WorkbenchSettings = {
  theme: "system",
  lang: "en",
  density: "comfortable",
  showConfidence: true,
  wrapLongText: false,
};

export function parseSettings(raw: string | null): WorkbenchSettings {
  if (!raw) return { ...defaultSettings };
  try {
    const value = JSON.parse(raw) as Partial<WorkbenchSettings>;
    return {
      theme: value.theme === "light" || value.theme === "dark" || value.theme === "system" ? value.theme : defaultSettings.theme,
      lang: value.lang === "en" || value.lang === "zh" ? value.lang : defaultSettings.lang,
      density: value.density === "compact" || value.density === "comfortable" ? value.density : defaultSettings.density,
      showConfidence: typeof value.showConfidence === "boolean" ? value.showConfidence : defaultSettings.showConfidence,
      wrapLongText: typeof value.wrapLongText === "boolean" ? value.wrapLongText : defaultSettings.wrapLongText,
    };
  } catch {
    return { ...defaultSettings };
  }
}

export function serializeSettings(settings: WorkbenchSettings): string {
  return JSON.stringify(settings);
}

export function resolvedTheme(theme: ThemeMode, systemDark: boolean): "light" | "dark" {
  if (theme === "system") return systemDark ? "dark" : "light";
  return theme;
}
