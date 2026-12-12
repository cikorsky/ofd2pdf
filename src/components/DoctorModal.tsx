import { RefreshCw, X } from 'lucide-react';

import type { MESSAGES } from '../i18n';
import type { DoctorReport } from '../ipc/client';

interface DoctorModalProps {
  open: boolean;
  report: DoctorReport | null;
  loading: boolean;
  t: (typeof MESSAGES)['zh-CN'] | (typeof MESSAGES)['en'];
  onRefresh: () => void;
  onClose: () => void;
}

export function DoctorModal({
  open,
  report,
  loading,
  t,
  onRefresh,
  onClose,
}: DoctorModalProps) {
  if (!open) return null;

  const fontEntries = Object.entries(report?.fontStatus?.fonts ?? {});

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{t.doctorTitle}</h2>
          <button type="button" className="icon-btn" onClick={onClose} title={t.doctorClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          {report && (
            <>
              <div className="check-list">
                {report.checks.map((c) => (
                  <div key={c.name} className="check-item">
                    <div className="check-item-main">
                      <strong>{c.name}</strong>
                      <div className="check-item-path">{c.detail}</div>
                      {c.hint && <div className="check-item-path">{c.hint}</div>}
                    </div>
                    <span className={`badge ${c.ok ? 'badge-ok' : 'badge-err'}`}>
                      {c.ok ? 'OK' : 'FAIL'}
                    </span>
                  </div>
                ))}
              </div>

              <div>
                <div className="param-label" style={{ marginBottom: 8 }}>
                  {t.doctorIndexedCount(report.fontStatus.indexed_count)}
                </div>
                <div className="check-list">
                  {fontEntries.map(([name, path]) => (
                    <div key={name} className="check-item">
                      <div className="check-item-main">
                        <strong>{name}</strong>
                        <div className="check-item-path">{path || '—'}</div>
                      </div>
                      <span className={`badge ${path ? 'badge-ok' : 'badge-warn'}`}>
                        {path ? 'FOUND' : 'MISS'}
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            </>
          )}
        </div>

        <div className="modal-footer">
          <button type="button" className="btn" onClick={onRefresh} disabled={loading}>
            <RefreshCw size={14} />
            {t.doctorRefresh}
          </button>
          <button type="button" className="btn btn-primary" onClick={onClose}>
            {t.doctorClose}
          </button>
        </div>
      </div>
    </div>
  );
}
