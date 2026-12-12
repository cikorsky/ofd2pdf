import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  FilePlus2,
  FileText,
  FolderOpen,
  FolderPlus,
  Languages,
  Play,
  SlidersHorizontal,
  Square,
  Trash2,
  Upload,
} from 'lucide-react';

import { AdvancedDrawer } from './components/AdvancedDrawer';
import { DoctorModal } from './components/DoctorModal';
import { MESSAGES, type Locale } from './i18n';
import {
  REPO_URL,
  cancelBatch,
  fetchAppVersion,
  fetchDoctorStatus,
  formatBytes,
  formatDuration,
  inspectInputs,
  mergeQueueItems,
  openPdfFile,
  openRepoUrl,
  parseBackendError,
  pickFolder,
  pickOfdFiles,
  revealInFolder,
  startBatchConvert,
  subscribeBatchEvents,
  subscribeDragDrop,
  summarizeQueue,
  type ConvertMode,
  type DoctorReport,
  type QueueRow,
} from './ipc/client';

function GithubLogo() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M12 0C5.37 0 0 5.37 0 12c0 5.31 3.435 9.795 8.205 11.385.6.105.825-.255.825-.57 0-.285-.015-1.23-.015-2.235-3.015.555-3.795-.735-4.035-1.41-.135-.345-.72-1.41-1.23-1.695-.42-.225-1.02-.78-.015-.795.945-.015 1.62.87 1.845 1.23 1.08 1.815 2.805 1.305 3.495.99.105-.78.42-1.305.765-1.605-2.67-.3-5.46-1.335-5.46-5.925 0-1.305.465-2.385 1.23-3.225-.12-.3-.54-1.53.12-3.18 0 0 1.005-.315 3.3 1.23.96-.27 1.98-.405 3-.405s2.04.135 3 .405c2.295-1.56 3.3-1.23 3.3-1.23.66 1.65.24 2.88.12 3.18.765.84 1.23 1.905 1.23 3.225 0 4.605-2.805 5.625-5.475 5.925.435.375.81 1.095.81 2.22 0 1.605-.015 2.895-.015 3.3 0 .315.225.69.825.57A12.02 12.02 0 0 0 24 12c0-6.63-5.37-12-12-12z" />
    </svg>
  );
}

export function App() {
  const [locale, setLocale] = useState<Locale>('zh-CN');
  const t = MESSAGES[locale];

  const [mode, setMode] = useState<ConvertMode>('hybrid');
  const [outputDir, setOutputDir] = useState<string | null>(null);
  const [recursive, setRecursive] = useState(false);
  const [embedFonts, setEmbedFonts] = useState(true);
  const [fallback, setFallback] = useState(true);
  const [timeoutSeconds, setTimeoutSeconds] = useState(120);
  const [fontDirs, setFontDirs] = useState<string[]>([]);

  const [rows, setRows] = useState<QueueRow[]>([]);
  const [isDragging, setIsDragging] = useState(false);
  const [isRunning, setIsRunning] = useState(false);
  const [isStopping, setIsStopping] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);

  const [doctorReport, setDoctorReport] = useState<DoctorReport | null>(null);
  const [doctorLoading, setDoctorLoading] = useState(false);
  const [doctorOpen, setDoctorOpen] = useState(false);
  const [advOpen, setAdvOpen] = useState(false);
  const [appVersion, setAppVersion] = useState('3.0.0-alpha.1');

  useEffect(() => {
    fetchAppVersion()
      .then((v) => {
        if (v) setAppVersion(v);
      })
      .catch(() => {});
  }, []);

  const refreshDoctor = useCallback(async (dirs: string[]) => {
    setDoctorLoading(true);
    try {
      const report = await fetchDoctorStatus(dirs);
      setDoctorReport(report);
    } catch (err) {
      setErrorBanner(parseBackendError(err));
    } finally {
      setDoctorLoading(false);
    }
  }, []);

  useEffect(() => {
    void refreshDoctor(fontDirs);
  }, [fontDirs, refreshDoctor]);

  const handleImportPaths = useCallback(
    async (paths: string[]) => {
      if (paths.length === 0) return;
      setErrorBanner(null);
      try {
        const items = await inspectInputs(paths, outputDir, recursive);
        setRows((prev) => mergeQueueItems(prev, items));
      } catch (err) {
        setErrorBanner(parseBackendError(err));
      }
    },
    [outputDir, recursive],
  );

  const handleOutputDirChange = useCallback(
    async (nextDir: string | null) => {
      setOutputDir(nextDir);
      if (rows.length === 0) return;
      try {
        const existingInputs = rows.map((r) => r.input);
        const refreshed = await inspectInputs(existingInputs, nextDir, false);
        const byInput = new Map(refreshed.map((item) => [item.input, item]));
        setRows((prev) =>
          prev.map((row) => {
            const updated = byInput.get(row.input);
            if (!updated || row.status === 'running') return row;
            return {
              ...row,
              output: updated.output,
              action: updated.action,
              reason: updated.reason,
              status: updated.action === 'skip' ? 'skipped' : 'pending',
              outputSize: undefined,
              engineUsed: undefined,
              fallbackUsed: undefined,
              fallbackReason: undefined,
              embeddedFonts: undefined,
              totalFonts: undefined,
              elapsedMs: undefined,
              error: undefined,
            };
          }),
        );
      } catch (err) {
        setErrorBanner(parseBackendError(err));
      }
    },
    [rows],
  );

  useEffect(() => {
    let unlistenDrag: (() => void) | undefined;
    subscribeDragDrop(setIsDragging, (paths) => {
      void handleImportPaths(paths);
    })
      .then((fn) => {
        unlistenDrag = fn;
      })
      .catch(() => {});

    return () => {
      unlistenDrag?.();
    };
  }, [handleImportPaths]);

  useEffect(() => {
    let unlistenBatch: (() => void) | undefined;
    subscribeBatchEvents({
      onJobStarted: (p) => {
        setRows((prev) =>
          prev.map((row) =>
            row.input === p.input ? { ...row, status: 'running', error: undefined } : row,
          ),
        );
      },
      onJobResult: (p) => {
        setRows((prev) =>
          prev.map((row) => {
            if (row.input !== p.input) return row;
            return {
              ...row,
              status: p.status,
              outputSize: p.outputSize,
              engineUsed: p.engineUsed,
              fallbackUsed: p.fallbackUsed,
              fallbackReason: p.fallbackReason,
              embeddedFonts: p.embeddedFonts,
              totalFonts: p.totalFonts,
              elapsedMs: p.elapsedMs,
              error: p.error ?? (p.status === 'failed' ? p.reason : undefined),
            };
          }),
        );
      },
      onBatchFinished: () => {
        setIsRunning(false);
        setIsStopping(false);
      },
    })
      .then((fn) => {
        unlistenBatch = fn;
      })
      .catch(() => {});

    return () => {
      unlistenBatch?.();
    };
  }, []);

  const summary = useMemo(() => summarizeQueue(rows), [rows]);

  const doctorFontSummary = useMemo(() => {
    const entries = Object.values(doctorReport?.fontStatus?.fonts ?? {});
    const found = entries.filter(Boolean).length;
    return { found, total: entries.length };
  }, [doctorReport]);

  async function handleAddFiles() {
    const files = await pickOfdFiles();
    await handleImportPaths(files);
  }

  async function handleAddFolder() {
    const folders = await pickFolder(true);
    await handleImportPaths(folders);
  }

  async function handlePickOutputDir() {
    const picked = await pickFolder(false);
    if (picked[0]) {
      await handleOutputDirChange(picked[0]);
    }
  }

  async function handleRun(dryRun: boolean) {
    if (rows.length === 0 || isRunning) return;
    setErrorBanner(null);
    setIsRunning(true);
    setIsStopping(false);
    try {
      await startBatchConvert({
        jobs: rows.map((r) => ({
          input: r.input,
          output: r.output,
          action: r.action,
          reason: r.reason,
        })),
        mode,
        embedFonts,
        fallback,
        timeoutSeconds,
        fontDirs,
        dryRun,
      });
    } catch (err) {
      setIsRunning(false);
      setErrorBanner(parseBackendError(err));
    }
  }

  async function handleStop() {
    setIsStopping(true);
    try {
      await cancelBatch();
    } catch (err) {
      setErrorBanner(parseBackendError(err));
    }
  }

  function renderEngineCell(row: QueueRow) {
    if (!row.engineUsed) return '—';
    if (row.engineUsed === 'wpscli') return t.engineCli;
    if (row.engineUsed === 'wps-gui') {
      return row.fallbackUsed ? t.engineGuiFallback : t.engineGui;
    }
    return row.engineUsed;
  }

  function renderStatusBadge(row: QueueRow) {
    const timeSuffix = row.elapsedMs ? ` (${formatDuration(row.elapsedMs)})` : '';
    switch (row.status) {
      case 'skipped':
        return <span className="badge badge-warn">{t.statusSkipped}</span>;
      case 'running':
        return <span className="badge badge-info">{t.statusRunning}</span>;
      case 'success':
        return (
          <span className="badge badge-ok">
            {t.statusSuccess}
            {timeSuffix}
          </span>
        );
      case 'dry-run':
        return <span className="badge badge-info">{t.statusDryRun}</span>;
      case 'failed':
        return <span className="badge badge-err">{t.statusFailed}</span>;
      default:
        return <span className="badge badge-neutral">{t.statusPending}</span>;
    }
  }

  return (
    <div className="workbench" onDragOver={(e) => e.preventDefault()} onDrop={(e) => e.preventDefault()}>
      {/* Layer 1: Header & Horizontal Top Parameter Strip */}
      <header className="top-header">
        <div className="brand-block">
          <div className="brand-title-row">
            <h1>{t.appTitle}</h1>
            <span className="version-badge">v{appVersion}</span>
          </div>
          <p>{t.appSubtitle}</p>
        </div>
        <div className="header-actions">
          <button
            type="button"
            className="pill-btn repo-pill"
            onClick={() => void openRepoUrl(REPO_URL)}
            title={`${t.openGithubTitle} (${REPO_URL})`}
            aria-label={t.openGithubTitle}
          >
            <GithubLogo />
          </button>
          <button
            type="button"
            className="pill-btn"
            onClick={() => setDoctorOpen(true)}
            title={t.doctorTitle}
          >
            <span className={`status-dot ${doctorReport?.ok ? 'ok' : 'fail'}`} />
            <span>{doctorReport?.ok ? t.doctorReady : t.doctorMissing}</span>
            {doctorFontSummary.total > 0 && (
              <span className="mono">
                {t.doctorFontSummary(doctorFontSummary.found, doctorFontSummary.total)}
              </span>
            )}
          </button>
          <button
            type="button"
            className="pill-btn"
            onClick={() => setLocale((prev) => (prev === 'zh-CN' ? 'en' : 'zh-CN'))}
          >
            <Languages size={14} />
            {t.langSwitch}
          </button>
        </div>
      </header>

      <section className="param-strip">
        <div className="param-group">
          <span className="param-label">{t.modeLabel}</span>
          <div className="segmented">
            <button
              type="button"
              className={mode === 'hybrid' ? 'active' : ''}
              disabled={isRunning}
              onClick={() => setMode('hybrid')}
            >
              {t.modeHybrid}
            </button>
            <button
              type="button"
              className={mode === 'cli' ? 'active' : ''}
              disabled={isRunning}
              onClick={() => setMode('cli')}
            >
              {t.modeCli}
            </button>
            <button
              type="button"
              className={mode === 'gui' ? 'active' : ''}
              disabled={isRunning}
              onClick={() => setMode('gui')}
            >
              {t.modeGui}
            </button>
          </div>
        </div>

        <div className="param-group">
          <span className="param-label">{t.outputLabel}</span>
          <span className="output-path-tag" title={outputDir ?? t.outputSameDir}>
            {outputDir ?? t.outputSameDir}
          </span>
          <button
            type="button"
            className="btn btn-sm"
            disabled={isRunning}
            onClick={() => void handlePickOutputDir()}
          >
            {t.outputChoose}
          </button>
          {outputDir && (
            <button
              type="button"
              className="btn btn-sm btn-ghost"
              disabled={isRunning}
              onClick={() => void handleOutputDirChange(null)}
            >
              {t.outputReset}
            </button>
          )}
        </div>

        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={recursive}
            disabled={isRunning}
            onChange={(e) => setRecursive(e.target.checked)}
          />
          {t.recursiveLabel}
        </label>
      </section>

      {errorBanner && <div className="banner-error">{errorBanner}</div>}

      {/* Layer 2: Dropzone + Structured Queue Table */}
      <main className="workspace-main">
        <div className={`dropzone-bar ${isDragging ? 'drag-active' : ''}`}>
          <div className="dropzone-hint">
            <Upload size={16} />
            <span>{isDragging ? t.dropHintActive : t.dropHintIdle}</span>
          </div>
          <div className="dropzone-actions">
            <button
              type="button"
              className="btn"
              disabled={isRunning}
              onClick={() => void handleAddFiles()}
            >
              <FilePlus2 size={14} />
              {t.addFiles}
            </button>
            <button
              type="button"
              className="btn"
              disabled={isRunning}
              onClick={() => void handleAddFolder()}
            >
              <FolderPlus size={14} />
              {t.addFolder}
            </button>
          </div>
        </div>

        <div className="table-scroll">
          {rows.length === 0 ? (
            <div className="empty-state">
              <FileText size={32} />
              <strong>{t.emptyTitle}</strong>
              <span>{t.emptyDesc}</span>
            </div>
          ) : (
            <table className="queue-table">
              <thead>
                <tr>
                  <th className="col-name">{t.colName}</th>
                  <th className="col-src-size">{t.colSourceSize}</th>
                  <th className="col-out-size">{t.colOutputSize}</th>
                  <th className="col-engine">{t.colEngine}</th>
                  <th className="col-fonts">{t.colFonts}</th>
                  <th className="col-status">{t.colStatus}</th>
                  <th className="col-actions">{t.colActions}</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => {
                  const canOpenPdf = row.status === 'success' || row.status === 'skipped';
                  return (
                    <tr key={row.id} className={row.status === 'running' ? 'row-running' : ''}>
                      <td className="col-name">
                        <div className="file-name-cell" title={`${row.fileName}\n${row.input}`}>
                          {row.fileName}
                        </div>
                        {row.error && (
                          <div className="file-error-note" title={row.error}>
                            {row.error}
                          </div>
                        )}
                      </td>
                      <td className="col-src-size mono">{formatBytes(row.sourceSize)}</td>
                      <td className="col-out-size mono">{formatBytes(row.outputSize)}</td>
                      <td className="col-engine" title={row.fallbackReason ?? undefined}>
                        {renderEngineCell(row)}
                      </td>
                      <td className="col-fonts mono">
                        {row.totalFonts !== undefined
                          ? `${row.embeddedFonts ?? 0}/${row.totalFonts}`
                          : '—'}
                      </td>
                      <td className="col-status">{renderStatusBadge(row)}</td>
                      <td className="col-actions">
                        <div className="row-actions">
                          <button
                            type="button"
                            className="icon-btn"
                            title={t.actionRevealSource}
                            onClick={() => void revealInFolder(row.input)}
                          >
                            <FolderOpen size={15} />
                          </button>
                          <button
                            type="button"
                            className="icon-btn"
                            disabled={!canOpenPdf}
                            title={t.actionOpenPdf}
                            onClick={() => void openPdfFile(row.output)}
                          >
                            <FileText size={15} />
                          </button>
                          <button
                            type="button"
                            className="icon-btn"
                            disabled={!canOpenPdf}
                            title={t.actionRevealOutput}
                            onClick={() => void revealInFolder(row.output)}
                          >
                            <FolderPlus size={15} />
                          </button>
                          <button
                            type="button"
                            className="icon-btn"
                            disabled={isRunning}
                            title={t.actionRemove}
                            onClick={() =>
                              setRows((prev) => prev.filter((item) => item.id !== row.id))
                            }
                          >
                            <Trash2 size={15} />
                          </button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </div>
      </main>

      {/* Layer 3: Bottom Action & Progress Bar */}
      <footer className="bottom-bar">
        <div className="bottom-left">
          <button
            type="button"
            className="btn"
            disabled={isRunning}
            onClick={() => setAdvOpen(true)}
          >
            <SlidersHorizontal size={14} />
            {t.advancedOptions}
          </button>
          <button
            type="button"
            className="btn btn-ghost"
            disabled={isRunning || rows.length === 0}
            onClick={() => setRows([])}
          >
            <Trash2 size={14} />
            {t.clearQueue}
          </button>
        </div>

        <div className="bottom-right">
          <span className="summary-text">
            {t.summaryText(
              summary.total,
              summary.convert,
              summary.skipped,
              summary.success,
              summary.failed,
            )}
          </span>
          <button
            type="button"
            className="btn"
            disabled={isRunning || rows.length === 0}
            onClick={() => void handleRun(true)}
          >
            {t.previewPlan}
          </button>
          {isRunning ? (
            <button
              type="button"
              className="btn btn-danger"
              disabled={isStopping}
              onClick={() => void handleStop()}
            >
              <Square size={14} />
              {isStopping ? t.stopping : t.stopConvert}
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-primary"
              disabled={rows.length === 0}
              onClick={() => void handleRun(false)}
            >
              <Play size={14} />
              {t.startConvert}
            </button>
          )}
        </div>
      </footer>

      <DoctorModal
        open={doctorOpen}
        report={doctorReport}
        loading={doctorLoading}
        t={t}
        onRefresh={() => void refreshDoctor(fontDirs)}
        onClose={() => setDoctorOpen(false)}
      />

      <AdvancedDrawer
        open={advOpen}
        embedFonts={embedFonts}
        fallback={fallback}
        timeoutSeconds={timeoutSeconds}
        fontDirs={fontDirs}
        t={t}
        onChangeEmbedFonts={setEmbedFonts}
        onChangeFallback={setFallback}
        onChangeTimeout={setTimeoutSeconds}
        onChangeFontDirs={setFontDirs}
        onClose={() => setAdvOpen(false)}
      />
    </div>
  );
}

export default App;
