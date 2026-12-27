import { useCallback, useRef, useState } from 'react';
import { CheckCircle2, X, XCircle } from 'lucide-react';
import { useL } from '../i18n/useL';

export interface Toast {
  id: number;
  kind: 'ok' | 'err';
  text: string;
  action?: { label: string; run: () => void };
}

export function useToasts() {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const next = useRef(0);
  const timers = useRef(new Map<number, number>());
  const dismiss = useCallback((id: number) => {
    window.clearTimeout(timers.current.get(id));
    timers.current.delete(id);
    setToasts((list) => list.filter((t) => t.id !== id));
  }, []);
  /** 読む・押す時間が要るもの（失敗と、操作付きの通知）は長く出す。 */
  const push = useCallback(
    (kind: Toast['kind'], text: string, action?: Toast['action']) => {
      const id = ++next.current;
      // 同じ文面を重ねない
      setToasts((list) => [...list.filter((t) => t.text !== text), { id, kind, text, action }].slice(-2));
      timers.current.set(id, window.setTimeout(() => dismiss(id), kind === 'err' || action ? 10_000 : 4_000));
    },
    [dismiss],
  );
  return { toasts, push, dismiss };
}

export function Toasts({ toasts, onDismiss }: { toasts: Toast[]; onDismiss: (id: number) => void }) {
  const L = useL();
  return (
    <div className="no-print pointer-events-none fixed left-1/2 top-[84px] z-[60] flex w-max max-w-[min(92vw,560px)] -translate-x-1/2 flex-col items-center gap-2" aria-live="polite">
      {toasts.map((t) => (
        <div
          key={t.id}
          role={t.kind === 'err' ? 'alert' : 'status'}
          className="pointer-events-auto flex max-w-full items-start gap-2.5 rounded-lg border border-line-strong bg-float py-2 pl-3 pr-2 text-xs text-slate-100 shadow-2xl shadow-black/60"
        >
          {t.kind === 'ok' ? <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-400" /> : <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-400" />}
          <span className="min-w-0 break-words leading-5">{t.text}</span>
          {t.action && (
            <button
              type="button"
              onClick={() => {
                onDismiss(t.id);
                t.action!.run();
              }}
              className="shrink-0 rounded px-1.5 font-medium leading-5 text-indigo-300 hover:bg-hover hover:text-indigo-100"
            >
              {t.action.label}
            </button>
          )}
          <button type="button" aria-label={L('通知を閉じる', 'Dismiss')} onClick={() => onDismiss(t.id)} className="shrink-0 rounded p-1 text-slate-500 hover:text-slate-100">
            <X className="h-3 w-3" />
          </button>
        </div>
      ))}
    </div>
  );
}
