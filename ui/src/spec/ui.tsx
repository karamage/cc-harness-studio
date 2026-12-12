// Spec Studio 共通の小さな UI 部品とユーティリティ
import type { ReactNode } from 'react';
import { useI18n } from '../i18n';

/** 日英の文言をその場で切り替える（Spec Studio はコンポーネント内に文言を同居させる） */
export function useTx() {
  const { locale } = useI18n();
  return {
    locale,
    tx: (ja: string, en: string) => (locale === 'en' ? en : ja),
  };
}

/** meta-lang の値（列挙子は `{ty, variant}`）を表示用文字列にする */
export function fmtVal(v: unknown): string {
  if (v == null) return 'None';
  if (typeof v === 'object') {
    const o = v as Record<string, unknown>;
    if ('variant' in o) return String(o.variant);
    if (Array.isArray(v)) return `[${v.map(fmtVal).join(', ')}]`;
    return `{ ${Object.entries(o)
      .map(([k, x]) => `${k}: ${fmtVal(x)}`)
      .join(', ')} }`;
  }
  return String(v);
}

export function Badge({
  tone = 'slate',
  children,
  title,
}: {
  tone?: 'green' | 'amber' | 'rose' | 'indigo' | 'slate' | 'cyan' | 'violet';
  children: ReactNode;
  title?: string;
}) {
  const cls = {
    green: 'bg-emerald-500/12 text-emerald-300 border-emerald-500/35',
    amber: 'bg-amber-500/12 text-amber-300 border-amber-500/35',
    rose: 'bg-rose-500/12 text-rose-300 border-rose-500/40',
    indigo: 'bg-indigo-500/15 text-indigo-200 border-indigo-500/40',
    slate: 'bg-[#151c2b] text-slate-300 border-[#253049]',
    cyan: 'bg-cyan-500/12 text-cyan-200 border-cyan-500/35',
    violet: 'bg-violet-500/12 text-violet-200 border-violet-500/35',
  }[tone];
  return (
    <span title={title} className={`inline-flex items-center gap-1 px-1.5 py-px rounded border text-[10.5px] font-medium leading-4 ${cls}`}>
      {children}
    </span>
  );
}

export function Card({ children, className = '' }: { children: ReactNode; className?: string }) {
  return <div className={`rounded-lg border border-[#1c2537] bg-[#0d121c] ${className}`}>{children}</div>;
}

export function SectionTitle({ children, right }: { children: ReactNode; right?: ReactNode }) {
  return (
    <div className="flex items-center justify-between mb-2 mt-1">
      <h3 className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">{children}</h3>
      {right}
    </div>
  );
}

export function Stat({ label, value, tone }: { label: string; value: ReactNode; tone?: string }) {
  return (
    <div className="min-w-0">
      <div className="text-[10px] text-slate-500 truncate">{label}</div>
      <div className={`text-sm font-semibold font-mono ${tone ?? 'text-slate-100'}`}>{value}</div>
    </div>
  );
}

export function EmptyState({ icon, title, body }: { icon?: ReactNode; title: string; body?: ReactNode }) {
  return (
    <div className="h-full flex flex-col items-center justify-center text-center px-8 py-10 gap-2">
      {icon && <div className="text-slate-600 mb-1">{icon}</div>}
      <div className="text-sm text-slate-300 font-medium">{title}</div>
      {body && <div className="text-xs text-slate-500 max-w-sm leading-relaxed">{body}</div>}
    </div>
  );
}

export function JumpLink({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return (
    <button
      onClick={onClick}
      className="text-[11px] font-mono text-indigo-300 hover:text-indigo-200 hover:underline underline-offset-2"
    >
      {children}
    </button>
  );
}
