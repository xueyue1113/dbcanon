import { invoke } from "../tauri.ts";
import {
  commands,
  describeError,
  queryCancelArgs,
  queryHistoryListArgs,
  savedSqlListArgs,
  savedSqlOpenArgs,
  savedSqlSaveArgs,
} from "../ipc.ts";
import type {
  ConnectionTarget,
  QueryCancelResult,
  QueryHistoryListResult,
  QueryLimits,
  QueryOutcome,
  QuerySource,
  SavedSqlEntry,
  SavedSqlOpenResult,
  SavedSqlSaveResult,
} from "../types.ts";

export interface QueryExecuteRequest {
  execution_id: string;
  target: ConnectionTarget;
  sql: string;
  limits: QueryLimits;
  source: QuerySource;
  project_root?: string | null;
  sql_file?: string | null;
}

export interface QueryBackend {
  execute(input: QueryExecuteRequest): Promise<QueryOutcome>;
  cancel(executionId: string): Promise<QueryCancelResult>;
  history(limit: number, cursor?: string | null): Promise<QueryHistoryListResult>;
  savedList(projectRoot: string): Promise<SavedSqlEntry[]>;
  savedSave(
    projectRoot: string,
    target: ConnectionTarget,
    sql: string,
    includeInGovernance: boolean,
    path?: string | null,
  ): Promise<SavedSqlSaveResult>;
  savedOpen(projectRoot: string, path: string): Promise<SavedSqlOpenResult>;
}

export async function tauriExecute(input: QueryExecuteRequest): Promise<QueryOutcome> {
  const args = {
    input: {
      execution_id: input.execution_id,
      target: input.target,
      sql: input.sql,
      limits: input.limits,
      source: input.source,
      project_root: input.project_root ?? null,
      sql_file: input.sql_file ?? null,
    },
  };
  return invoke<QueryOutcome>(commands.queryExecute, args);
}

export const tauriQueryBackend: QueryBackend = {
  execute: tauriExecute,
  async cancel(executionId) {
    return invoke<QueryCancelResult>(commands.queryCancel, queryCancelArgs(executionId));
  },
  async history(limit, cursor) {
    return invoke<QueryHistoryListResult>(commands.queryHistoryList, queryHistoryListArgs(limit, cursor));
  },
  async savedList(projectRoot) {
    return invoke<SavedSqlEntry[]>(commands.savedSqlList, savedSqlListArgs(projectRoot));
  },
  async savedSave(projectRoot, target, sql, includeInGovernance, path) {
    return invoke<SavedSqlSaveResult>(
      commands.savedSqlSave,
      savedSqlSaveArgs(projectRoot, target, sql, includeInGovernance, path),
    );
  },
  async savedOpen(projectRoot, path) {
    return invoke<SavedSqlOpenResult>(commands.savedSqlOpen, savedSqlOpenArgs(projectRoot, path));
  },
};

export function queryError(kind: string, reason: unknown) {
  return { kind, message: describeError(reason) };
}
