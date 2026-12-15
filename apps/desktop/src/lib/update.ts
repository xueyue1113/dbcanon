import { invoke } from "../tauri";

export interface AppVersionInfo {
  version: string;
  identifier: string;
  target: string;
}

export interface UpdateCheck {
  current: string;
  latest: string | null;
  notes: string | null;
  published: string | null;
  available: boolean;
}

export function displayVersion(version: string | null): string {
  if (!version) return "";
  const parts = version.split(".");
  if (parts.length !== 3) return version;
  const [major, minor, patch] = parts;
  if (major === "0" && minor === "0" && /^\d+$/.test(patch)) {
    return `0.${patch.padStart(3, "0")}`;
  }
  return version;
}

export const appVersion = (): Promise<AppVersionInfo> => invoke<AppVersionInfo>("app_version");

export const checkUpdate = (): Promise<UpdateCheck> => invoke<UpdateCheck>("update_check");

export const installUpdate = (): Promise<void> => invoke<void>("update_install");
export const restartApp = (): Promise<void> => invoke<void>("app_restart");
export type AutoUpdateInterval = "30m" | "1h" | "1d";

export const AUTO_UPDATE_INTERVALS: {
  value: AutoUpdateInterval;
  labelKey: string;
  ms: number;
}[] = [
  { value: "30m", labelKey: "updateInterval30m", ms: 30 * 60 * 1000 },
  { value: "1h", labelKey: "updateInterval1h", ms: 60 * 60 * 1000 },
  { value: "1d", labelKey: "updateInterval1d", ms: 24 * 60 * 60 * 1000 },
];

export function autoUpdateIntervalMs(value: AutoUpdateInterval): number {
  return AUTO_UPDATE_INTERVALS.find((item) => item.value === value)?.ms ?? AUTO_UPDATE_INTERVALS[2].ms;
}
