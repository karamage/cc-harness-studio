import { useEffect, useMemo, useRef, useState } from 'react';
import { ChevronRight, Copy, CornerDownRight, ListFilter, Lock, Plus, Trash2, Pencil } from 'lucide-react';
import { copyText } from '../clipboard';
import { useL } from '../i18n/useL';
import { useActions } from './actions';
import { workbenchApi } from './api';
import { fuzzy } from './fuzzy';
import { isDirty, useWorkbench, workbench } from './store';
import type { HarnessFile, HarnessRole, Problem } from './types';
import { Highlight, IconButton, MenuItem, Popover, ROLE_META } from './ui';

const ROLES = Object.keys(ROLE_META) as HarnessRole[];

interface Row {
  key: string;
  kind: 'role' | 'bundle' | 'file';
  depth: number;
  label: string;
  /** 同じ名前を見分けるための場所 */
  dir?: string;
  role: HarnessRole;
  file?: HarnessFile;
  open?: boolean;
  count?: number;
  at?: number[];
}

const base = (p: string) => p.slice(p.lastIndexOf('/') + 1);
const dir = (p: string) => (p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '');

const GIT_LABEL: Record<string, [string, string, string]> = {
  M: ['変更あり', 'Modified', 'text-amber-300'],
  A: ['追加', 'Added', 'text-emerald-300'],
  U: ['未追跡', 'Untracked', 'text-emerald-300'],
  R: ['名前を変更', 'Renamed', 'text-sky-300'],
};

export function Explorer({ problems }: { problems: Problem[] }) {
  const L = useL();
  const actions = useActions();
  const listing = useWorkbench((s) => s.listing);
  const listError = useWorkbench((s) => s.listError);
  const docs = useWorkbench((s) => s.docs);
  const active = useWorkbench((s) => s.active);
  const [closed, setClosed] = useState<Set<string>>(new Set());
  const [filter, setFilter] = useState('');
  const [cursor, setCursor] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ file: HarnessFile; x: number; y: number } | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const tree = useRef<HTMLDivElement>(null);

  const worst = useMemo(() => {
    const m = new Map<string, 'error' | 'warning'>();
    for (const p of problems) {
      if (p.severity === 'info' || m.get(p.path) === 'error') continue;
      m.set(p.path, p.severity);
    }
    return m;
  }, [problems]);

  const rows = useMemo((): Row[] => {
    const out: Row[] = [];
    const known = new Set(listing?.files.map((f) => f.path));
    // まだ保存していない新しいファイルも、同じ場所に出す
    const drafts: HarnessFile[] = Object.values(docs)
      .filter((d) => d.base === null && isDirty(d) && !known.has(d.path))
      .map((d) => ({ path: d.path, role: 'harness', tokens: 0, writable: true, bundle: null, link_to: null, git: 'A' }));
    const files = [...(listing?.files ?? []), ...drafts];
    if (filter.trim()) {
      return files
        .map((file) => ({ file, m: fuzzy(filter, file.path) }))
        .filter((r) => r.m)
        .sort((a, b) => b.m!.score - a.m!.score)
        .map(({ file, m }) => ({
          key: file.path,
          kind: 'file' as const,
          depth: 0,
          label: file.path,
          role: file.role,
          file,
          at: m!.at,
        }));
    }
    for (const role of ROLES) {
      const group = files.filter((f) => f.role === role);
      if (!group.length) continue;
      const key = `role:${role}`;
      out.push({ key, kind: 'role', depth: 0, label: L(ROLE_META[role].ja, ROLE_META[role].en), role, open: !closed.has(key), count: group.length });
      if (closed.has(key)) continue;
      const names = new Map<string, number>();
      for (const f of group) names.set(base(f.path), (names.get(base(f.path)) ?? 0) + 1);
      const bundles = new Map<string, HarnessFile[]>();
      for (const f of group) {
        if (role === 'skill' && f.bundle) bundles.set(f.bundle, [...(bundles.get(f.bundle) ?? []), f]);
        else out.push({ key: f.path, kind: 'file', depth: 1, label: base(f.path), dir: dir(f.path), role, file: f });
      }
      for (const [bundle, list] of bundles) {
        const main = list.find((f) => f.path === `${bundle}/SKILL.md`);
        // 同梱ファイルがないスキルは、フォルダを挟まずに 1 行で出す
        if (main && list.length === 1) {
          out.push({ key: main.path, kind: 'file', depth: 1, label: base(bundle), role, file: main });
          continue;
        }
        const bk = `bundle:${bundle}`;
        out.push({ key: bk, kind: 'bundle', depth: 1, label: base(bundle), role, open: !closed.has(bk), count: list.length });
        if (closed.has(bk)) continue;
        for (const f of main ? [main, ...list.filter((x) => x !== main)] : list) {
          out.push({ key: f.path, kind: 'file', depth: 2, label: f.path.slice(bundle.length + 1), role, file: f });
        }
      }
    }
    return out;
  }, [listing, docs, filter, closed, L]);

  const focusKey = rows.some((r) => r.key === cursor) ? cursor : rows.some((r) => r.key === active) ? active : rows[0]?.key;

  // 開いているファイルが見える位置まで動かす
  useEffect(() => {
    if (active) tree.current?.querySelector(`[data-key="${CSS.escape(active)}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [active, listing]);

  const toggle = (key: string, open?: boolean) =>
    setClosed((cur) => {
      const next = new Set(cur);
      (open ?? cur.has(key)) ? next.delete(key) : next.add(key);
      return next;
    });

  const move = (key: string | undefined) => {
    if (!key) return;
    setCursor(key);
    tree.current?.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`)?.focus();
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (renaming) return;
    const i = rows.findIndex((r) => r.key === focusKey);
    const row = rows[i];
    if (!row) return;
    const parent = () => rows.slice(0, i).reverse().find((r) => r.depth < row.depth)?.key;
    switch (e.key) {
      case 'ArrowDown':
        move(rows[i + 1]?.key);
        break;
      case 'ArrowUp':
        move(rows[i - 1]?.key);
        break;
      case 'Home':
        move(rows[0]?.key);
        break;
      case 'End':
        move(rows[rows.length - 1]?.key);
        break;
      case 'ArrowRight':
        if (row.kind !== 'file' && !row.open) toggle(row.key, true);
        else move(rows[i + 1]?.key);
        break;
      case 'ArrowLeft':
        if (row.kind !== 'file' && row.open) toggle(row.key, false);
        else move(parent());
        break;
      case 'Enter':
        row.file ? workbench.openFile(row.file.path) : toggle(row.key);
        break;
      case ' ':
        row.file ? workbench.openFile(row.file.path, { preview: true }) : toggle(row.key);
        break;
      case 'F2':
        if (row.file?.writable) setRenaming(row.key);
        break;
      default:
        return;
    }
    e.preventDefault();
  };

  const plan = async (title: string, writes: { path: string; content: string; base: null }[], deletes: string[]) => {
    try {
      actions.stage(await workbenchApi.plan({ repo_root: workbench.get().repoRoot ?? '', title, writes, deletes }));
    } catch (e) {
      actions.notify('err', e instanceof Error ? e.message : String(e));
    }
  };

  const rename = async (file: HarnessFile, to: string) => {
    setRenaming(null);
    const target = to.trim();
    if (!target || target === file.path) return;
    const doc = workbench.get().docs[file.path];
    if (isDirty(doc)) {
      actions.notify('err', L('先に編集中の変更を適用するか、元に戻してください', 'Apply or discard your edits first'));
      return;
    }
    const view = await workbenchApi.read(file.path).catch(() => null);
    if (!view) return;
    await plan(L(`名前を変更: ${file.path} → ${target}`, `Rename ${file.path} → ${target}`), [{ path: target, content: view.content, base: null }], [file.path]);
  };

  const duplicate = async (file: HarnessFile) => {
    const view = await workbenchApi.read(file.path).catch(() => null);
    if (!view) return;
    const dot = file.path.lastIndexOf('.');
    const target = `${file.path.slice(0, dot)}-copy${file.path.slice(dot)}`;
    await workbench.propose(target, null, view.content, true);
  };

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-1 px-2 pb-2">
        <label className="flex h-7 min-w-0 flex-1 items-center gap-1.5 rounded-md border border-line bg-base px-2 focus-within:border-indigo-400/60">
          <ListFilter className="h-3 w-3 shrink-0 text-slate-500" />
          <input
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') setFilter('');
              if (e.key === 'ArrowDown') {
                e.preventDefault();
                move(rows[0]?.key);
              }
              if (e.key === 'Enter' && !e.nativeEvent.isComposing && rows[0]?.file) workbench.openFile(rows[0].file.path);
            }}
            placeholder={L('絞り込み', 'Filter')}
            aria-label={L('ファイルを絞り込む', 'Filter files')}
            className="w-full bg-transparent text-xs text-slate-100 outline-none placeholder:text-slate-500"
          />
        </label>
        <IconButton title={L('新しく作る', 'New…')} onClick={() => actions.openCreate()}>
          <Plus className="h-3.5 w-3.5" />
        </IconButton>
      </div>

      <div ref={tree} role="tree" aria-label={L('ハーネスのファイル', 'Harness files')} className="min-h-0 flex-1 overflow-y-auto pb-4" onKeyDown={onKeyDown}>
        {listError && <div className="px-3 py-2 text-xs text-rose-300">{listError}</div>}
        {!listing && !listError && (
          <div className="space-y-2 px-3 py-2" aria-hidden>
            {[70, 50, 85, 60, 75].map((w) => (
              <div key={w} className="h-3 animate-pulse rounded bg-hover" style={{ width: `${w}%` }} />
            ))}
          </div>
        )}
        {listing && !rows.length && (
          <div className="px-3 py-3 text-xs leading-relaxed text-slate-400">
            {filter
              ? L('一致するファイルはありません', 'No matching files')
              : L('ハーネスのファイルがまだありません。', 'There are no harness files yet.')}
            {!filter && (
              <button type="button" onClick={() => actions.openCreate('context')} className="mt-2 block text-indigo-300 hover:text-indigo-200">
                {L('最初の指示書を作る', 'Create the first instruction file')}
              </button>
            )}
          </div>
        )}
        {rows.map((row) => {
          const Icon = ROLE_META[row.role].icon;
          const f = row.file;
          const dirty = f && isDirty(docs[f.path]);
          const sev = f && worst.get(f.path);
          const git = f?.git ? (GIT_LABEL[f.git] ?? GIT_LABEL.M) : null;
          const selected = !!f && f.path === active;
          return (
            <div
              key={row.key}
              data-key={row.key}
              role="treeitem"
              aria-level={row.depth + 1}
              aria-expanded={row.kind === 'file' ? undefined : row.open}
              aria-selected={selected}
              tabIndex={row.key === focusKey ? 0 : -1}
              title={f?.path}
              onFocus={() => setCursor(row.key)}
              onClick={() => (f ? workbench.openFile(f.path, { preview: true }) : toggle(row.key))}
              onDoubleClick={() => f && workbench.openFile(f.path)}
              onContextMenu={(e) => {
                if (!f) return;
                e.preventDefault();
                setMenu({ file: f, x: e.clientX, y: e.clientY });
              }}
              style={{ paddingLeft: 8 + row.depth * 12 }}
              className={`group flex h-[26px] cursor-pointer items-center gap-1.5 pr-2 text-[12.5px] ${
                row.kind === 'role' ? 'mt-1 text-[11.5px] font-semibold text-slate-300' : ''
              } ${selected ? 'bg-indigo-500/20 text-slate-50' : 'hover:bg-hover'}`}
            >
              {row.kind !== 'file' && (
                <ChevronRight className={`h-3 w-3 shrink-0 text-slate-500 transition-transform ${row.open ? 'rotate-90' : ''}`} />
              )}
              {(row.kind !== 'file' || filter) && <Icon className={`h-3.5 w-3.5 shrink-0 ${ROLE_META[row.role].color}`} />}
              {row.kind === 'file' && !filter && <span className="w-3 shrink-0" />}
              {renaming === row.key && f ? (
                <RenameInput path={f.path} onDone={(v) => void rename(f, v)} />
              ) : (
                <>
                  <span
                    className={`truncate ${
                      sev === 'error' ? 'text-rose-300' : sev === 'warning' ? 'text-amber-200' : git ? git[2] : row.kind === 'file' ? 'text-slate-300' : ''
                    }`}
                  >
                    {row.at ? <Highlight text={row.label} at={row.at} /> : row.label}
                  </span>
                  {row.dir && <span className="min-w-0 flex-1 truncate text-[11px] text-slate-500">{row.dir}</span>}
                </>
              )}
              <span className="ml-auto flex shrink-0 items-center gap-1.5 pl-1 text-[10.5px]">
                {f?.link_to && <CornerDownRight className="h-3 w-3 text-slate-500" aria-label={L(`${f.link_to} へのリンク`, `Link to ${f.link_to}`)} />}
                {f && !f.writable && !f.link_to && <Lock className="h-2.5 w-2.5 text-slate-500" aria-label={L('読み取り専用', 'Read-only')} />}
                {dirty ? (
                  <span className="h-2 w-2 rounded-full bg-indigo-400" title={L('未保存の変更', 'Unsaved changes')} />
                ) : (
                  git && (
                    <span className={git[2]} title={L(git[0], git[1])}>
                      {f!.git}
                    </span>
                  )
                )}
                {row.kind === 'role' && ROLE_META[row.role].create && (
                  <button
                    type="button"
                    tabIndex={-1}
                    aria-label={L(`${row.label}を追加`, `Add to ${row.label}`)}
                    title={L(`${row.label}を追加`, `Add to ${row.label}`)}
                    onClick={(e) => {
                      e.stopPropagation();
                      actions.openCreate(ROLE_META[row.role].create);
                    }}
                    className="hidden rounded p-0.5 text-slate-400 hover:bg-line-strong hover:text-slate-100 group-hover:block"
                  >
                    <Plus className="h-3 w-3" />
                  </button>
                )}
                {row.count !== undefined && <span className="font-normal tabular-nums text-slate-500 group-hover:hidden">{row.count}</span>}
              </span>
            </div>
          );
        })}
      </div>

      {menu && (
        <Popover
          onClose={() => setMenu(null)}
          className="fixed w-52"
          style={{ left: Math.min(menu.x, window.innerWidth - 220), top: Math.min(menu.y, window.innerHeight - 180) }}
        >
          <MenuItem
            hint="F2"
            disabled={!menu.file.writable}
            onClick={() => {
              setRenaming(menu.file.path);
              setMenu(null);
            }}
          >
            <Pencil className="h-3.5 w-3.5" />
            {L('名前・場所を変更', 'Rename or move')}
          </MenuItem>
          <MenuItem
            disabled={!menu.file.writable}
            onClick={() => {
              void duplicate(menu.file);
              setMenu(null);
            }}
          >
            <Copy className="h-3.5 w-3.5" />
            {L('複製', 'Duplicate')}
          </MenuItem>
          <MenuItem
            onClick={() => {
              void copyText(menu.file.path);
              setMenu(null);
            }}
          >
            <Copy className="h-3.5 w-3.5" />
            {L('パスをコピー', 'Copy path')}
          </MenuItem>
          <div className="my-1 h-px bg-line" />
          <MenuItem
            danger
            disabled={!menu.file.writable}
            onClick={() => {
              void plan(L(`削除: ${menu.file.path}`, `Delete ${menu.file.path}`), [], [menu.file.path]);
              setMenu(null);
            }}
          >
            <Trash2 className="h-3.5 w-3.5" />
            {L('削除…', 'Delete…')}
          </MenuItem>
        </Popover>
      )}
    </div>
  );
}

function RenameInput({ path, onDone }: { path: string; onDone: (v: string) => void }) {
  const ref = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  const finish = (v: string) => {
    if (done.current) return;
    done.current = true;
    onDone(v);
  };
  useEffect(() => {
    const el = ref.current!;
    el.focus();
    const name = path.lastIndexOf('/') + 1;
    const dot = path.lastIndexOf('.');
    el.setSelectionRange(name, dot > name ? dot : path.length);
  }, [path]);
  return (
    <input
      ref={ref}
      defaultValue={path}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === 'Enter' && !e.nativeEvent.isComposing) finish(e.currentTarget.value);
        if (e.key === 'Escape') finish(path);
      }}
      onBlur={() => finish(path)}
      className="min-w-0 flex-1 rounded border border-indigo-400/60 bg-base px-1 font-mono text-[11.5px] text-slate-100 outline-none"
    />
  );
}
