import { Component, useCallback, useEffect, useRef, type ReactNode } from 'react';
import type { HarnessRole } from './types';
import {
  Bot,
  Boxes,
  FileText,
  GitBranch,
  Package,
  Plug,
  Ruler,
  ScrollText,
  Shield,
  Terminal,
  type LucideIcon,
} from 'lucide-react';

export const ROLE_META: Record<HarnessRole, { icon: LucideIcon; color: string; ja: string; en: string; create?: string }> = {
  instruction: { icon: FileText, color: 'text-sky-300', ja: '指示書', en: 'Instructions', create: 'context' },
  rule: { icon: Ruler, color: 'text-indigo-300', ja: 'ルール', en: 'Rules', create: 'context' },
  skill: { icon: Package, color: 'text-emerald-300', ja: 'スキル', en: 'Skills', create: 'skill' },
  agent: { icon: Bot, color: 'text-violet-300', ja: 'サブエージェント', en: 'Subagents', create: 'agent' },
  command: { icon: Terminal, color: 'text-fuchsia-300', ja: 'コマンド', en: 'Commands', create: 'command' },
  hook: { icon: Shield, color: 'text-rose-300', ja: 'フックと権限', en: 'Hooks & permissions', create: 'hook' },
  mcp: { icon: Plug, color: 'text-cyan-300', ja: 'MCP', en: 'MCP', create: 'mcp' },
  workflow: { icon: GitBranch, color: 'text-amber-300', ja: 'ワークフロー', en: 'Workflows', create: 'workflow' },
  spec: { icon: ScrollText, color: 'text-teal-300', ja: '仕様', en: 'Specs' },
  harness: { icon: Boxes, color: 'text-slate-300', ja: 'その他', en: 'Other' },
};

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="rounded border border-line-strong bg-raise px-1.5 py-px font-sans text-[10.5px] text-slate-400">
      {children}
    </kbd>
  );
}

export function IconButton({
  title,
  onClick,
  children,
  active,
  className = '',
  disabled,
}: {
  title: string;
  onClick: () => void;
  children: ReactNode;
  active?: boolean;
  className?: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      title={title}
      aria-label={title}
      aria-pressed={active}
      disabled={disabled}
      onClick={onClick}
      className={`grid h-7 w-7 shrink-0 place-items-center rounded-md transition-colors disabled:opacity-40 ${
        active ? 'bg-hover text-slate-100' : 'text-slate-400 hover:bg-hover hover:text-slate-100'
      } ${className}`}
    >
      {children}
    </button>
  );
}

/** 一致した文字を目立たせる。 */
export function Highlight({ text, at }: { text: string; at: number[] }) {
  if (!at.length) return <>{text}</>;
  const hit = new Set(at);
  const parts: ReactNode[] = [];
  let i = 0;
  while (i < text.length) {
    const on = hit.has(i);
    let j = i;
    while (j < text.length && hit.has(j) === on) j++;
    parts.push(
      on ? (
        <b key={i} className="font-semibold text-indigo-300">
          {text.slice(i, j)}
        </b>
      ) : (
        text.slice(i, j)
      ),
    );
    i = j;
  }
  return <>{parts}</>;
}

/** 領域の境目をドラッグ、または矢印キーで動かす。ダブルクリックで既定に戻す。 */
export function Resizer({
  side,
  value,
  min,
  max,
  initial,
  onChange,
  label,
}: {
  /** 大きさを変える領域が、つまみのどちら側にあるか */
  side: 'left' | 'right' | 'bottom';
  value: number;
  min: number;
  max: number;
  initial: number;
  onChange: (v: number) => void;
  label: string;
}) {
  const drag = useRef<{ start: number; value: number } | null>(null);
  const vertical = side === 'bottom';
  const sign = side === 'left' ? 1 : -1;
  const clamp = (v: number) => Math.round(Math.min(max, Math.max(min, v)));
  return (
    <div
      role="separator"
      tabIndex={0}
      aria-label={label}
      aria-orientation={vertical ? 'horizontal' : 'vertical'}
      aria-valuenow={value}
      aria-valuemin={min}
      aria-valuemax={max}
      className={`no-print group relative z-20 shrink-0 bg-line outline-none ${
        vertical ? 'h-px cursor-row-resize' : 'w-px cursor-col-resize'
      }`}
      onDoubleClick={() => onChange(initial)}
      onPointerDown={(e) => {
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = { start: vertical ? e.clientY : e.clientX, value };
      }}
      onPointerMove={(e) => {
        if (!drag.current) return;
        const d = (vertical ? e.clientY : e.clientX) - drag.current.start;
        onChange(clamp(drag.current.value + d * sign));
      }}
      onPointerUp={() => (drag.current = null)}
      onPointerCancel={() => (drag.current = null)}
      onKeyDown={(e) => {
        const step = { ArrowLeft: -16, ArrowUp: -16, ArrowRight: 16, ArrowDown: 16 }[e.key];
        if (!step) return;
        e.preventDefault();
        onChange(clamp(value + step * sign));
      }}
    >
      <div
        className={`absolute transition-colors group-hover:bg-indigo-500/70 group-focus-visible:bg-indigo-500 ${
          vertical ? '-top-[3px] h-[6px] w-full' : '-left-[3px] h-full w-[6px]'
        }`}
      />
    </div>
  );
}

/** Esc と外側のクリックで閉じ、開く前のフォーカスを戻す小さなメニュー。 */
export function Popover({
  onClose,
  className,
  style,
  children,
}: {
  onClose: () => void;
  className: string;
  style?: React.CSSProperties;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    ref.current?.querySelector<HTMLElement>('button, input')?.focus();
    const down = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) close.current();
    };
    window.addEventListener('mousedown', down, true);
    return () => {
      window.removeEventListener('mousedown', down, true);
      if (!document.activeElement || document.activeElement === document.body) before?.focus();
    };
  }, []);
  const onKeyDown = useCallback((e: React.KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.stopPropagation();
      close.current();
      return;
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    const items = [...(ref.current?.querySelectorAll<HTMLElement>('button:not(:disabled)') ?? [])];
    if (!items.length) return;
    e.preventDefault();
    const i = items.indexOf(document.activeElement as HTMLElement);
    items[(i + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length].focus();
  }, []);
  return (
    <div ref={ref} className={`z-50 rounded-lg border border-line-strong bg-float p-1 shadow-2xl shadow-black/60 ${className}`} style={style} onKeyDown={onKeyDown}>
      {children}
    </div>
  );
}

export function MenuItem({
  onClick,
  children,
  danger,
  disabled,
  hint,
}: {
  onClick: () => void;
  children: ReactNode;
  danger?: boolean;
  disabled?: boolean;
  hint?: string;
}) {
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      className={`flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs outline-none transition-colors hover:bg-hover focus-visible:bg-hover disabled:opacity-40 ${
        danger ? 'text-rose-300' : 'text-slate-200'
      }`}
    >
      <span className="flex min-w-0 flex-1 items-center gap-2">{children}</span>
      {hint && <span className="text-[10.5px] text-slate-500">{hint}</span>}
    </button>
  );
}

/** 1 つの画面で起きた例外を、アプリ全体に広げない。 */
export class ErrorBoundary extends Component<
  { children: ReactNode; title: string; retry: string; resetKey?: unknown },
  { error: Error | null }
> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  componentDidUpdate(prev: { resetKey?: unknown }) {
    if (this.state.error && prev.resetKey !== this.props.resetKey) this.setState({ error: null });
  }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div role="alert" className="flex h-full flex-col items-center justify-center gap-3 p-8 text-center text-xs">
        <div className="text-sm font-semibold text-slate-100">{this.props.title}</div>
        <pre className="max-w-xl overflow-auto whitespace-pre-wrap font-mono text-[11px] text-slate-400">
          {this.state.error.message}
        </pre>
        <button
          type="button"
          onClick={() => this.setState({ error: null })}
          className="rounded-md bg-indigo-600 px-3 py-1.5 font-medium text-white hover:bg-indigo-500"
        >
          {this.props.retry}
        </button>
      </div>
    );
  }
}
