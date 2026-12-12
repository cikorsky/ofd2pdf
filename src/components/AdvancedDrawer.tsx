import { FolderPlus, Trash2, X } from 'lucide-react';

import type { MESSAGES } from '../i18n';
import { pickFolder } from '../ipc/client';

interface AdvancedDrawerProps {
  open: boolean;
  embedFonts: boolean;
  fallback: boolean;
  timeoutSeconds: number;
  fontDirs: string[];
  t: (typeof MESSAGES)['zh-CN'] | (typeof MESSAGES)['en'];
  onChangeEmbedFonts: (v: boolean) => void;
  onChangeFallback: (v: boolean) => void;
  onChangeTimeout: (v: number) => void;
  onChangeFontDirs: (dirs: string[]) => void;
  onClose: () => void;
}

export function AdvancedDrawer({
  open,
  embedFonts,
  fallback,
  timeoutSeconds,
  fontDirs,
  t,
  onChangeEmbedFonts,
  onChangeFallback,
  onChangeTimeout,
  onChangeFontDirs,
  onClose,
}: AdvancedDrawerProps) {
  if (!open) return null;

  async function handleAddFontDir() {
    const picked = await pickFolder(true);
    if (picked.length === 0) return;
    const merged = Array.from(new Set([...fontDirs, ...picked]));
    onChangeFontDirs(merged);
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{t.advTitle}</h2>
          <button type="button" className="icon-btn" onClick={onClose} title={t.advDone}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          <label className="checkbox-label">
            <input
              type="checkbox"
              checked={embedFonts}
              onChange={(e) => onChangeEmbedFonts(e.target.checked)}
            />
            {t.advEmbedFonts}
          </label>

          <label className="checkbox-label">
            <input
              type="checkbox"
              checked={fallback}
              onChange={(e) => onChangeFallback(e.target.checked)}
            />
            {t.advFallback}
          </label>

          <div className="field-row">
            <span className="param-label">{t.advTimeout}</span>
            <input
              type="number"
              min={5}
              max={600}
              className="number-input"
              value={timeoutSeconds}
              onChange={(e) => {
                const n = Number(e.target.value);
                if (Number.isFinite(n) && n >= 1) onChangeTimeout(Math.floor(n));
              }}
            />
          </div>

          <div>
            <div className="field-row" style={{ marginBottom: 8 }}>
              <span className="param-label">{t.advFontDirs}</span>
              <button type="button" className="btn btn-sm" onClick={handleAddFontDir}>
                <FolderPlus size={14} />
                {t.advAddFontDir}
              </button>
            </div>
            {fontDirs.length === 0 ? (
              <div className="check-item-path">{t.advNoFontDirs}</div>
            ) : (
              <div className="check-list">
                {fontDirs.map((dir) => (
                  <div key={dir} className="check-item">
                    <div className="check-item-main check-item-path" style={{ marginTop: 0 }}>
                      {dir}
                    </div>
                    <button
                      type="button"
                      className="icon-btn"
                      title={t.advRemove}
                      onClick={() => onChangeFontDirs(fontDirs.filter((d) => d !== dir))}
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn-primary" onClick={onClose}>
            {t.advDone}
          </button>
        </div>
      </div>
    </div>
  );
}
