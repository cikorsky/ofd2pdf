import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open } from '@tauri-apps/plugin-dialog';

export type ConvertMode = 'hybrid' | 'cli' | 'gui';

export interface DoctorCheck {
  name: string;
  ok: boolean;
  detail: string;
  hint?: string | null;
}

export interface FontCheckReport {
  search_dirs: string[];
  indexed_count: number;
  fonts: Record<string, string | null>;
}

export interface DoctorReport {
  ok: boolean;
  checks: DoctorCheck[];
  fontStatus: FontCheckReport;
}

export interface InspectedItem {
  id: string;
  input: string;
  fileName: string;
  sourceSize: number;
  output: string;
  action: 'convert' | 'skip';
  reason: string;
}

export type QueueRowStatus =
  | 'pending'
  | 'skipped'
  | 'running'
  | 'success'
  | 'dry-run'
  | 'failed';

export interface QueueRow extends InspectedItem {
  status: QueueRowStatus;
  outputSize?: number;
  engineUsed?: string;
  fallbackUsed?: boolean;
  fallbackReason?: string;
  embeddedFonts?: number;
  totalFonts?: number;
  elapsedMs?: number;
  error?: string;
}

export interface BatchConvertRequest {
  jobs: Array<{
    input: string;
    output: string;
    action: 'convert' | 'skip';
    reason: string;
  }>;
  mode: ConvertMode;
  embedFonts: boolean;
  fallback: boolean;
  timeoutSeconds: number;
  fontDirs: string[];
  dryRun: boolean;
}

export interface JobStartedPayload {
  input: string;
  output: string;
}

export interface JobResultPayload {
  input: string;
  output: string;
  status: 'success' | 'failed' | 'skipped' | 'dry-run';
  attempts: number;
  reason?: string;
  outputSize?: number;
  engineUsed?: string;
  fallbackUsed: boolean;
  fallbackReason?: string;
  embeddedFonts?: number;
  totalFonts?: number;
  elapsedMs?: number;
  error?: string;
}

export interface BatchFinishedPayload {
  cancelled: boolean;
  success: number;
  failed: number;
  skipped: number;
  dryRun: number;
  logFile: string;
}

export function formatBytes(bytes?: number | null): string {
  if (bytes === undefined || bytes === null || Number.isNaN(bytes)) return '—';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function formatDuration(ms?: number | null): string {
  if (ms === undefined || ms === null || Number.isNaN(ms)) return '';
  if (ms < 1000) return `${ms} ms`;
  return `${(ms / 1000).toFixed(2)} s`;
}

export function mergeQueueItems(
  existing: QueueRow[],
  incoming: InspectedItem[],
): QueueRow[] {
  const byId = new Map<string, QueueRow>();
  for (const row of existing) {
    byId.set(row.id, row);
  }
  for (const item of incoming) {
    const prev = byId.get(item.id);
    const nextStatus: QueueRowStatus = item.action === 'skip' ? 'skipped' : 'pending';
    if (prev && prev.status === 'running') {
      continue;
    }
    byId.set(item.id, {
      ...item,
      status: nextStatus,
      outputSize: prev && item.output === prev.output ? prev.outputSize : undefined,
      engineUsed: prev && item.output === prev.output ? prev.engineUsed : undefined,
      fallbackUsed: prev && item.output === prev.output ? prev.fallbackUsed : undefined,
      fallbackReason: prev && item.output === prev.output ? prev.fallbackReason : undefined,
      embeddedFonts: prev && item.output === prev.output ? prev.embeddedFonts : undefined,
      totalFonts: prev && item.output === prev.output ? prev.totalFonts : undefined,
      elapsedMs: prev && item.output === prev.output ? prev.elapsedMs : undefined,
      error: undefined,
    });
  }
  return Array.from(byId.values());
}

export function summarizeQueue(rows: QueueRow[]) {
  let convert = 0;
  let skipped = 0;
  let success = 0;
  let failed = 0;
  for (const r of rows) {
    if (r.status === 'skipped') skipped += 1;
    else if (r.status === 'success') success += 1;
    else if (r.status === 'failed') failed += 1;
    else convert += 1;
  }
  return { total: rows.length, convert, skipped, success, failed };
}

export function parseBackendError(err: unknown): string {
  const raw = typeof err === 'string' ? err : err instanceof Error ? err.message : String(err);
  try {
    const parsed = JSON.parse(raw) as { code?: string; message?: string };
    if (parsed && parsed.message) {
      return parsed.code ? `[${parsed.code}] ${parsed.message}` : parsed.message;
    }
  } catch {
    // not JSON
  }
  return raw;
}

export const REPO_URL = 'https://github.com/cikorsky/ofd2pdf';
export const REPO_LABEL = 'github.com/cikorsky/ofd2pdf';

export async function fetchAppVersion(): Promise<string> {
  return invoke<string>('app_version');
}

export async function openRepoUrl(url: string = REPO_URL): Promise<void> {
  await invoke('open_repo_url', { url });
}

export async function fetchDoctorStatus(fontDirs: string[]): Promise<DoctorReport> {
  return invoke<DoctorReport>('doctor_status', { fontDirs });
}

export async function inspectInputs(
  paths: string[],
  outputDir: string | null,
  recursive: boolean,
): Promise<InspectedItem[]> {
  return invoke<InspectedItem[]>('inspect_inputs', {
    paths,
    outputDir,
    recursive,
  });
}

export async function startBatchConvert(req: BatchConvertRequest) {
  return invoke<{ totalJobs: number; logFile: string }>('start_batch_convert', { req });
}

export async function cancelBatch(): Promise<boolean> {
  return invoke<boolean>('cancel_batch');
}

export async function revealInFolder(path: string): Promise<void> {
  await invoke('reveal_in_folder', { path });
}

export async function openPdfFile(path: string): Promise<void> {
  await invoke('open_pdf_file', { path });
}

export async function pickOfdFiles(): Promise<string[]> {
  const selected = await open({
    multiple: true,
    directory: false,
    filters: [{ name: 'OFD Documents', extensions: ['ofd', 'OFD'] }],
  });
  if (!selected) return [];
  return Array.isArray(selected) ? selected : [selected];
}

export async function pickFolder(multiple = false): Promise<string[]> {
  const selected = await open({
    multiple,
    directory: true,
  });
  if (!selected) return [];
  return Array.isArray(selected) ? selected : [selected];
}

export async function subscribeDragDrop(
  onHoverChange: (hovering: boolean) => void,
  onDropPaths: (paths: string[]) => void,
): Promise<UnlistenFn> {
  return getCurrentWebview().onDragDropEvent((event) => {
    const payload = event.payload;
    if (payload.type === 'enter' || payload.type === 'over') {
      onHoverChange(true);
    } else if (payload.type === 'leave') {
      onHoverChange(false);
    } else if (payload.type === 'drop') {
      onHoverChange(false);
      if (payload.paths.length > 0) {
        onDropPaths(payload.paths);
      }
    }
  });
}

export async function subscribeBatchEvents(handlers: {
  onJobStarted: (p: JobStartedPayload) => void;
  onJobResult: (p: JobResultPayload) => void;
  onBatchFinished: (p: BatchFinishedPayload) => void;
}): Promise<UnlistenFn> {
  const u1 = await listen<JobStartedPayload>('ofd2pdf:job-started', (e) =>
    handlers.onJobStarted(e.payload),
  );
  const u2 = await listen<JobResultPayload>('ofd2pdf:job-result', (e) =>
    handlers.onJobResult(e.payload),
  );
  const u3 = await listen<BatchFinishedPayload>('ofd2pdf:batch-finished', (e) =>
    handlers.onBatchFinished(e.payload),
  );
  return () => {
    u1();
    u2();
    u3();
  };
}
