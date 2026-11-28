import { useEffect, useRef, useState } from 'react';
import { BookOpen, Check, ChevronDown, Clock, FolderOpen, FolderSearch } from 'lucide-react';
import { useI18n } from '../i18n';

interface Props {
  repoName: string | null;
  repoRoot: string | null;
  recent: string[];
  sampleRepo: string | null;
  onPickFolder: () => void;
  onOpenPath: (path: string) => void;
}

// ネイティブメニューと同じ ⌘O 表記をデスクトップ／ブラウザ共通で出す
const isMac = typeof navigator !== 'undefined' && /Mac/i.test(navigator.platform);
const OPEN_SHORTCUT = isMac ? '⌘O' : 'Ctrl+O';

/** ネイティブデスクトップ（WKWebView）内で動いているか。desktop.rs が初期化スクリプトで立てる。 */
export const isDesktopHost =
  typeof window !== 'undefined' && (window as { __HC_DESKTOP__?: boolean }).__HC_DESKTOP__ === true;

function baseName(p: string): string {
  const parts = p.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? p;
}

/** ヘッダーのフォルダ切替ドロップダウン（現在のフォルダ・フォルダを開く・最近使ったフォルダ・サンプル）。 */
export function RepoSwitcher({ repoName, repoRoot, recent, sampleRepo, onPickFolder, onOpenPath }: Props) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    window.addEventListener('mousedown', onDown);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [open]);

  const others = recent.filter((p) => p !== repoRoot);
  const run = (fn: () => void) => {
    setOpen(false);
    fn();
  };

  return (
    <div ref={rootRef} className="relative">
      <button
        onClick={() => setOpen((v) => !v)}
        className={`pl-2 pr-1.5 py-1 rounded-md border text-xs font-medium text-slate-100 flex items-center gap-1.5 max-w-[260px] ${
          open
            ? 'bg-[#1c2539] border-[#33415f]'
            : 'bg-[#131927] hover:bg-[#1c2539] border-[#222d44]'
        }`}
        title={repoRoot ?? t('header.openRepo')}
      >
        <FolderOpen className="w-3.5 h-3.5 text-amber-400 shrink-0" />
        <span className="truncate">{repoName ?? t('header.loading')}</span>
        <ChevronDown className="w-3.5 h-3.5 text-slate-400 shrink-0" />
      </button>

      {open && (
        <div className="absolute left-0 top-full mt-1.5 w-[380px] z-50 rounded-lg border border-[#26314a] bg-[#0f1420] shadow-2xl shadow-black/60 py-1.5 text-xs">
          {repoRoot && (
            <div className="px-3 pt-1 pb-2 border-b border-[#1c2436]">
              <div className="text-[10.5px] text-slate-500 mb-0.5">{t('repo.current')}</div>
              <div className="font-mono text-[11px] text-slate-300 break-all">{repoRoot}</div>
            </div>
          )}

          <button
            onClick={() => run(onPickFolder)}
            className="w-full px-3 py-2 flex items-center gap-2 hover:bg-[#1a2236] text-slate-100"
          >
            <FolderSearch className="w-3.5 h-3.5 text-amber-400" />
            <span className="flex-1 text-left">{t('repo.openFolder')}</span>
            <kbd className="px-1 rounded bg-[#1d273c] text-[10px] font-mono text-slate-400">
              {OPEN_SHORTCUT}
            </kbd>
          </button>

          {others.length > 0 && (
            <>
              <div className="px-3 pt-2 pb-1 text-[10.5px] text-slate-500 flex items-center gap-1 border-t border-[#1c2436] mt-1">
                <Clock className="w-3 h-3" />
                {t('repo.recent')}
              </div>
              {others.map((p) => (
                <button
                  key={p}
                  onClick={() => run(() => onOpenPath(p))}
                  className="w-full px-3 py-1.5 flex flex-col items-start hover:bg-[#1a2236]"
                  title={p}
                >
                  <span className="text-slate-100">{baseName(p)}</span>
                  <span className="font-mono text-[10.5px] text-slate-500 truncate max-w-full">{p}</span>
                </button>
              ))}
            </>
          )}

          {sampleRepo && (
            <div className="border-t border-[#1c2436] mt-1 pt-1">
              <button
                onClick={() => run(() => onOpenPath(sampleRepo))}
                disabled={sampleRepo === repoRoot}
                className="w-full px-3 py-1.5 flex items-center gap-2 hover:bg-[#1a2236] text-sky-300 disabled:text-slate-500 disabled:hover:bg-transparent"
              >
                <BookOpen className="w-3.5 h-3.5" />
                <span className="flex-1 text-left">{t('header.openSample')}</span>
                {sampleRepo === repoRoot && <Check className="w-3.5 h-3.5" />}
              </button>
            </div>
          )}

          {isDesktopHost && (
            <div className="px-3 pt-2 pb-0.5 text-[10.5px] text-slate-500 border-t border-[#1c2436] mt-1">
              {t('repo.hint')}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
