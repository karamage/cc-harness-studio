import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { ChevronRight, CornerDownLeft, FileText, Search } from 'lucide-react';
import { useL } from '../i18n/useL';
import { SeverityIcon } from '../workbench/BottomPanel';
import { fuzzy, type FuzzyMatch } from '../workbench/fuzzy';
import { type Shortcut, label as keyLabel } from '../workbench/keys';
import { useWorkbench, workbench } from '../workbench/store';
import type { Problem } from '../workbench/types';
import { Highlight, Kbd, ROLE_META } from '../workbench/ui';

export interface Command {
  id: string;
  title: string;
  /** 表示しないが検索には使う語 */
  keywords?: string;
  key?: Shortcut;
  icon?: ReactNode;
  run: () => void;
}

interface Row {
  id: string;
  group: string;
  title: string;
  at: number[];
  sub?: string;
  icon: ReactNode;
  key?: string;
  run: () => void;
}

interface Props {
  /** 開いたときの入力。">" で始めるとコマンドだけを探す */
  initial: string;
  commands: Command[];
  problems: Problem[];
  onOpenFile: (path: string, line?: number) => void;
  onOpenProblem: (p: Problem) => void;
  onClose: () => void;
}

const name = (p: string) => p.slice(p.lastIndexOf('/') + 1);
const dir = (p: string) => p.slice(0, Math.max(0, p.lastIndexOf('/')));

/** ファイル名での一致を、途中のフォルダ名での一致より上に出す。 */
function matchPath(q: string, path: string): (FuzzyMatch & { inName: boolean }) | null {
  const own = fuzzy(q, name(path));
  if (own) return { score: own.score + 30, at: own.at, inName: true };
  const m = fuzzy(q, path);
  return m && { ...m, inName: false };
}

export function CommandPalette({ initial, commands, problems, onOpenFile, onOpenProblem, onClose }: Props) {
  const L = useL();
  const [query, setQuery] = useState(initial);
  const [index, setIndex] = useState(0);
  const listing = useWorkbench((s) => s.listing);
  const tabs = useWorkbench((s) => s.tabs);
  const active = useWorkbench((s) => s.active);
  const list = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    input.current?.focus();
    return () => {
      // 選んだ先がフォーカスを取らなかったときだけ、元の場所へ戻す
      if (!document.activeElement || document.activeElement === document.body) before?.focus();
    };
  }, []);

  const rows = useMemo((): Row[] => {
    const commandsOnly = query.startsWith('>');
    const q = (commandsOnly ? query.slice(1) : query).trim();
    const lineOnly = /^:(\d+)$/.exec(q);
    if (lineOnly && active) {
      return [
        {
          id: 'line',
          group: L('移動', 'Go to'),
          title: L(`${name(active)} の ${lineOnly[1]} 行目`, `Line ${lineOnly[1]} of ${name(active)}`),
          at: [],
          icon: <FileText className="h-3.5 w-3.5 text-slate-400" />,
          run: () => onOpenFile(active, +lineOnly[1]),
        },
      ];
    }
    const cmd = commands
      .map((c) => {
        const m = fuzzy(q, c.title);
        return { c, at: m?.at ?? [], score: m?.score ?? (fuzzy(q, `${c.title} ${c.keywords ?? ''}`)?.score ?? -1) - 40, hit: !!m || !!fuzzy(q, `${c.title} ${c.keywords ?? ''}`) };
      })
      .filter((x) => x.hit)
      .sort((a, b) => (q ? b.score - a.score : 0))
      .map(
        ({ c, at }): Row => ({
          id: `c:${c.id}`,
          group: L('コマンド', 'Commands'),
          title: c.title,
          at,
          icon: c.icon ?? <ChevronRight className="h-3.5 w-3.5 text-slate-500" />,
          key: c.key && keyLabel(c.key),
          run: c.run,
        }),
      );
    if (commandsOnly) return cmd;

    // `path:12` の行番号は検索語から外す
    const withLine = /^(.*\S):(\d+)$/.exec(q);
    const fq = withLine ? withLine[1] : q;
    const line = withLine ? +withLine[2] : undefined;
    const roles = new Map(listing?.files.map((f) => [f.path, f.role]));
    const fileRow = (path: string, group: string, at: number[]): Row => {
      const role = roles.get(path);
      const Icon = role ? ROLE_META[role].icon : FileText;
      return {
        id: `f:${path}`,
        group,
        title: name(path),
        at,
        sub: dir(path),
        icon: <Icon className={`h-3.5 w-3.5 ${role ? ROLE_META[role].color : 'text-slate-500'}`} />,
        run: () => onOpenFile(path, line),
      };
    };
    if (!q) {
      const open = tabs.map((t) => t.path).filter((p) => p !== active);
      const seen = new Set(tabs.map((t) => t.path));
      return [
        ...open.map((p) => fileRow(p, L('開いているファイル', 'Open files'), [])),
        ...(listing?.files ?? []).filter((f) => !seen.has(f.path)).slice(0, 12).map((f) => fileRow(f.path, L('ファイル', 'Files'), [])),
        ...cmd.slice(0, 6),
      ];
    }
    const files = [
      ...(listing?.files ?? []).map((f) => ({ path: f.path, bonus: 25 })),
      ...(listing?.others ?? []).map((path) => ({ path, bonus: 0 })),
    ]
      .map((f) => ({ ...f, m: matchPath(fq, f.path) }))
      .filter((x) => x.m)
      .sort((a, b) => b.m!.score + b.bonus - (a.m!.score + a.bonus))
      .slice(0, 30)
      .map((x) => fileRow(x.path, L('ファイル', 'Files'), x.m!.inName ? x.m!.at : []));
    const found = problems
      .filter((p) => fuzzy(q, `${p.title} ${p.code}`))
      .slice(0, 6)
      .map(
        (p): Row => ({
          id: `p:${p.key}`,
          group: L('問題', 'Problems'),
          title: p.title,
          at: [],
          sub: p.path,
          icon: <SeverityIcon s={p.severity} />,
          run: () => onOpenProblem(p),
        }),
      );
    return [...files, ...cmd.slice(0, 8), ...found];
  }, [query, commands, problems, listing, tabs, active, L, onOpenFile, onOpenProblem]);

  useEffect(() => setIndex(0), [query]);
  const at = Math.min(index, rows.length - 1);
  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
  }, [at]);

  const run = (r: Row | undefined) => {
    if (!r) return;
    onClose();
    r.run();
  };

  return (
    <div className="no-print fixed inset-0 z-50 flex items-start justify-center bg-black/40 px-4 pt-[12vh]" onMouseDown={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={L('ファイルとコマンドを探す', 'Search files and commands')}
        className="w-full max-w-2xl overflow-hidden rounded-xl border border-line-strong bg-float shadow-2xl shadow-black/60"
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2 border-b border-line px-3.5">
          <Search className="h-4 w-4 shrink-0 text-slate-500" />
          <input
            ref={input}
            value={query}
            role="combobox"
            aria-expanded="true"
            aria-controls="palette-list"
            aria-activedescendant={rows[at] ? `palette-${at}` : undefined}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === 'Escape') {
                e.preventDefault();
                onClose();
              } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                e.preventDefault();
                if (rows.length) setIndex((at + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length);
              } else if (e.key === 'Enter') {
                e.preventDefault();
                run(rows[at]);
              } else if (e.key === 'Tab') {
                e.preventDefault();
              }
            }}
            placeholder={L('ファイル名で探す。> でコマンド、:12 で行へ移動', 'Search files. > for commands, :12 for a line')}
            className="h-11 w-full bg-transparent text-[13.5px] text-slate-100 outline-none placeholder:text-slate-500"
          />
        </div>
        <div ref={list} id="palette-list" role="listbox" className="max-h-[52vh] overflow-y-auto p-1.5">
          {rows.length === 0 && <p className="px-3 py-6 text-center text-xs text-slate-400">{L('見つかりません', 'Nothing found')}</p>}
          {rows.map((r, i) => (
            <div key={r.id}>
              {r.group !== rows[i - 1]?.group && <div className="px-2.5 pb-1 pt-2 text-[11px] text-slate-500">{r.group}</div>}
              <div
                id={`palette-${i}`}
                role="option"
                aria-selected={i === at}
                onMouseMove={() => i !== at && setIndex(i)}
                onClick={() => run(r)}
                className={`flex h-8 cursor-pointer items-center gap-2.5 rounded-md px-2.5 text-[12.5px] ${i === at ? 'bg-hover text-slate-50' : 'text-slate-200'}`}
              >
                <span className="shrink-0">{r.icon}</span>
                <span className="shrink-0 truncate" style={{ maxWidth: '70%' }}>
                  <Highlight text={r.title} at={r.at} />
                </span>
                <span className="min-w-0 flex-1 truncate text-[11.5px] text-slate-500">{r.sub}</span>
                {r.key ? <Kbd>{r.key}</Kbd> : i === at && <CornerDownLeft className="h-3 w-3 shrink-0 text-slate-500" />}
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
