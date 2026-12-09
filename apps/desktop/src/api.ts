import { invoke } from "./tauri";
import {
  commands,
  assetsGenerateArgs,
  assetsImportArgs,
  confirmConceptArgs,
  connectionSaveArgs,
  describeError,
  exportReportArgs,
  loadRegistryArgs,
  scanArgs,
  type ConnectionForm,
  type ConnectionTestResult,
  type ConnectionTypeDescriptor,
  type ConnectionRecord,
} from "./ipc";
import type { AssetsGenerateResult, AssetsImportResult, ExportResult, Registry, ScanResult } from "./types";

export type { ConnectionForm } from "./ipc";
export { describeError };

export async function scan(form: ConnectionForm, connectionId?: string | null): Promise<ScanResult> {
  return invoke<ScanResult>(commands.scan, scanArgs(form, connectionId));
}

export async function loadRegistry(projectRoot: string): Promise<Registry> {
  return invoke<Registry>(commands.loadRegistry, loadRegistryArgs(projectRoot));
}

export async function confirmConcept(
  projectRoot: string,
  table: string,
  column: string,
  conceptId: string,
  note: string | null,
): Promise<Registry> {
  return invoke<Registry>(commands.confirmConcept, confirmConceptArgs(projectRoot, table, column, conceptId, note));
}

export async function exportReport(projectRoot: string): Promise<ExportResult> {
  return invoke<ExportResult>(commands.exportReport, exportReportArgs(projectRoot));
}

export async function assetsGenerate(
  form: ConnectionForm,
  outDir: string,
  connectionId?: string | null,
): Promise<AssetsGenerateResult> {
  return invoke<AssetsGenerateResult>(commands.assetsGenerate, assetsGenerateArgs(form, outDir, connectionId));
}

export async function assetsImportKb(
  form: ConnectionForm,
  kbDir: string,
  outDir: string,
): Promise<AssetsImportResult> {
  return invoke<AssetsImportResult>(
    commands.assetsImportKb,
    assetsImportArgs(kbDir, outDir)
  );
}

export async function assetsLoad(outDir: string): Promise<AssetsGenerateResult> {
  return invoke<AssetsGenerateResult>(commands.assetsLoad, { input: { out_dir: outDir } });
}

export async function openPath(path: string): Promise<void> {
  return invoke<void>(commands.openPath, { input: { path } });
}

export async function connectionCatalog(): Promise<ConnectionTypeDescriptor[]> {
  return invoke<ConnectionTypeDescriptor[]>(commands.connectionCatalog);
}

export async function connectionList(): Promise<ConnectionRecord[]> {
  return invoke<ConnectionRecord[]>(commands.connectionList);
}

export async function connectionSave(
  form: ConnectionForm,
  name: string,
  id: string | null,
  password: string | null,
): Promise<{ connection: ConnectionRecord }> {
  return invoke<{ connection: ConnectionRecord }>(commands.connectionSave, connectionSaveArgs(form, name, id, password));
}

export async function connectionDelete(connectionId: string): Promise<void> {
  return invoke<void>(commands.connectionDelete, { input: { connection_id: connectionId } });
}

export async function connectionTest(connectionId: string): Promise<ConnectionTestResult> {
  return invoke<ConnectionTestResult>(commands.connectionTest, { input: { connection_id: connectionId } });
}

export async function connectionImportLegacy(profiles: unknown[]): Promise<number> {
  return invoke<number>(commands.connectionImportLegacy, { input: { profiles } });
}
