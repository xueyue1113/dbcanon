import { invoke } from "../../tauri";

export interface TriggerPolicyView {
  send_on_new_issues: boolean;
  send_on_structural_changes: boolean;
  send_on_first_run: boolean;
}

export interface PatrolView {
  enabled: boolean;
  interval_hours: number;
  retain: number;
  archive_dir: string;
  git_commit: boolean;
  git_template: string;
  policy: TriggerPolicyView;
  entries: number;
  latest_at: string | null;
  next_run_at: string | null;
}

export function patrolConfigGet(projectRoot: string): Promise<PatrolView> {
  return invoke<PatrolView>("patrol_config_get", { input: { project_root: projectRoot, lang: null } });
}

export function patrolConfigSave(input: {
  project_root: string;
  enabled: boolean;
  interval_hours: number;
  retain: number;
  archive_dir: string | null;
  git_commit: boolean;
  git_template: string | null;
  policy: TriggerPolicyView;
}): Promise<PatrolView> {
  return invoke<PatrolView>("patrol_config_save", { input });
}

export interface DownstreamImpactView {
  source_table: string;
  affected_table: string;
  layer: string;
  hops: number;
  path: string[];
}

export interface ArchiveEntryView {
  id: string;
  created_at: string;
  starred: boolean;
  table_count: number;
  column_count: number;
  issue_count: number;
  issue_ids: string[];
  change_total: number;
  downstream_impact?: DownstreamImpactView[];
}

export interface PatrolRunResultView {
  entry: ArchiveEntryView;
  new_issues: number;
  structural_changes: number;
  change_total: number;
  pruned: string[];
  git: string;
  git_committed: boolean;
  notify_decision: string;
  notify_channels: string[];
  first_run: boolean;
}

export function patrolRunNow(input: { project_root: string; lang?: string }): Promise<PatrolRunResultView> {
  return invoke<PatrolRunResultView>("patrol_run_now", {
    input: { project_root: input.project_root, lang: input.lang ?? null },
  });
}

export interface PatrolHistoryView {
  archive_dir: string;
  entries: ArchiveEntryView[];
  latest_at: string | null;
  next_run_at: string | null;
}

export function patrolHistoryList(projectRoot: string): Promise<PatrolHistoryView> {
  return invoke<PatrolHistoryView>("patrol_history_list", {
    input: { project_root: projectRoot, lang: null },
  });
}

export interface PatrolDetailView {
  entry: ArchiveEntryView;
  issues_markdown: string;
}

export function patrolEntryDetail(input: { project_root: string; id: string }): Promise<PatrolDetailView> {
  return invoke<PatrolDetailView>("patrol_entry_detail", { input });
}

export interface PatrolDiffView {
  from: string;
  to: string;
  markdown: string;
}

export function patrolDiffEntries(input: {
  project_root: string;
  from: string;
  to: string;
  lang?: string;
}): Promise<PatrolDiffView> {
  return invoke<PatrolDiffView>("patrol_diff_entries", {
    input: { ...input, lang: input.lang ?? null },
  });
}

export function patrolPinEntry(input: { project_root: string; id: string; pinned: boolean }): Promise<PatrolView> {
  return invoke<PatrolView>("patrol_pin_entry", { input });
}

export interface PatrolScriptView {
  file_name: string;
  content: string;
  written_path: string;
}

export function patrolScheduleScript(input: {
  project_root: string;
  os: string;
  cli_path?: string | null;
}): Promise<PatrolScriptView> {
  return invoke<PatrolScriptView>("patrol_schedule_script", {
    input: { project_root: input.project_root, os: input.os, cli_path: input.cli_path ?? null },
  });
}

export interface SmtpView {
  host: string;
  port: number | null;
  security: string;
  username: string | null;
  from: string;
  to: string[];
  has_password: boolean;
}

export interface WebhookView {
  id: string | null;
  kind: string;
  name: string | null;
  url_masked: string;
}

export interface NotifyView {
  smtp: SmtpView | null;
  webhooks: WebhookView[];
  policy: TriggerPolicyView;
  retry: { attempts: number; base_delay_ms: number };
  configured: boolean;
}

export function notifyConfigGet(): Promise<NotifyView> {
  return invoke<NotifyView>("notify_config_get", {});
}

export function notifyConfigSave(input: {
  smtp: {
    host: string;
    port: number | null;
    security: string;
    username: string | null;
    from: string;
    to: string[];
    password: string | null;
    clear: boolean;
  } | null;
  webhooks: { id: string | null; kind: string; name: string | null; url: string | null; remove: boolean }[];
  policy: TriggerPolicyView | null;
}): Promise<NotifyView> {
  return invoke<NotifyView>("notify_config_save", { input });
}

export interface ChannelView {
  channel: string;
  ok: boolean;
  message: string;
}

export interface DispatchView {
  results: ChannelView[];
  all_ok: boolean;
}

export function notifySendTest(lang?: string): Promise<DispatchView> {
  return invoke<DispatchView>("notify_send_test", { input: { lang: lang ?? null } });
}

export interface DigestPreviewView {
  title: string;
  text: string;
  html: string;
  send_decision: string;
  new_issues: number;
  total_issues: number;
  structural_changes: number;
}

export function notifyPreviewDigest(input: { project_root: string; lang?: string }): Promise<DigestPreviewView> {
  return invoke<DigestPreviewView>("notify_preview_digest", {
    input: { project_root: input.project_root, lang: input.lang ?? null },
  });
}
