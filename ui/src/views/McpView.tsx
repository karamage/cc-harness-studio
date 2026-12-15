import { useEffect, useState } from 'react';
import { AlertTriangle, Check, CheckCheck, CircleCheck, Copy, FileDiff, Globe, LockKeyhole, Minus, PlugZap, Plus, Search, Terminal, X } from 'lucide-react';
import { request } from '../api';
import { useI18n } from '../i18n';
import type { HarnessGraph, McpClient, McpReport, McpRow, McpSelection, TransactionPlan } from '../types';

const clients: Record<McpClient, [string, string]> = {
  claude: ['Claude Code', '.mcp.json'],
  codex: ['Codex', '.codex/config.toml'],
  gemini: ['Gemini CLI', '.gemini/settings.json'],
};
const all = Object.keys(clients) as McpClient[];
const filters = ['all', 'missing', 'conflict', 'review', 'aligned'] as const;
const styles = {
  missing: ['text-sky-300', Plus],
  aligned: ['text-emerald-300', CircleCheck],
  conflict: ['text-amber-300', AlertTriangle],
  review: ['text-violet-300', LockKeyhole],
} as const;

type Props = { graph: HarnessGraph; onPreview: (plan: TransactionPlan) => void };

export function McpView({ graph, onPreview }: Props) {
  const { locale } = useI18n();
  const tr = (en: string, ja: string) => locale === 'ja' ? ja : en;
  const [scope, setScope] = useState(all);
  const [report, setReport] = useState<McpReport>();
  const [error, setError] = useState('');
  const [filter, setFilter] = useState<typeof filters[number]>('all');
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [selection, setSelection] = useState<McpSelection>();
  const labels = {
    all: tr('All servers', 'すべて'), aligned: tr('Aligned', '一致'),
    missing: tr('Missing', '不足'), conflict: tr('Conflict', '競合'), review: tr('Review', '要確認'),
  };
  const reasons = {
    private: tr('Private settings or variables', '認証情報・変数などを含む'),
    custom: tr('Client-specific options or SSE', '固有の設定または SSE'),
    name: tr('Use letters, digits, _ or -', '名前に英数字と _ - 以外を使用'),
    invalid: tr('Invalid definition', '設定形式が不正'),
    arguments: tr('Arguments differ', '引数が異なります'),
    command: tr('Commands differ', 'コマンドが異なります'),
    endpoint: tr('URLs differ', '接続先が異なります'),
    transport: tr('Transports differ', '通信方式が異なります'),
  };

  useEffect(() => {
    let active = true;
    request<McpReport>('/api/mcp/inspect', { method: 'POST', body: JSON.stringify(scope) })
      .then(next => {
        if (!active) return;
        setError('');
        setReport(next);
        setSelection(prev => prev?.revision === next.revision ? prev : undefined);
      })
      .catch(e => {
        if (!active) return;
        setReport(undefined);
        setSelection(undefined);
        setError(String(e));
      });
    return () => { active = false; };
  }, [graph, scope, locale]);

  const rows = report?.rows ?? [];
  const visible = rows.filter(r => (filter === 'all' || r.status === filter)
    && r.name.toLowerCase().includes(query.trim().toLowerCase()));
  const selected = selection?.additions ?? [];
  const checked = (client: McpClient, name: string) => selected.some(s => s.client === client && s.name === name);
  const missing = (client: McpClient) => visible.filter(r => r.status === 'missing' && !r.present.includes(client));
  const toggle = (client: McpClient, items: McpRow[]) => {
    if (!report) return;
    const names = new Set(items.map(r => r.name));
    const additions = selected.filter(s => s.client !== client || !names.has(s.name));
    if (!items.every(r => checked(client, r.name))) {
      additions.push(...items.map(r => ({ client, name: r.name })));
    }
    setSelection({ revision: report.revision, clients: report.clients, additions });
  };
  const preview = async () => {
    if (!selection) return;
    setBusy(true);
    try {
      const plan = await request<TransactionPlan>('/api/mcp/preview', { method: 'POST', body: JSON.stringify(selection) });
      setError('');
      onPreview({ ...plan, mcp: selection });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  const command = 'hc-mcp --check' + (scope.length === 3 ? '' : ' --clients ' + scope.join(','));
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(command);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      setError(tr('Copy the command manually.', 'コマンドを手動でコピーしてください。'));
    }
  };
  return (
    <div className="h-full overflow-auto bg-[#0a0e16]">
      <div className="max-w-7xl min-h-full mx-auto px-5 lg:px-9 py-6 flex flex-col gap-5">
        <header className="flex flex-wrap items-center justify-between gap-4">
          <div>
            <h1 className="flex gap-2.5 items-center text-xl font-semibold tracking-tight text-white">
              <PlugZap className="size-5 text-indigo-300" /> MCP Sync
            </h1>
            <p className="text-slate-400 mt-1.5 text-xs">
              {tr('Compare project files and add missing servers. Existing entries stay untouched.', 'プロジェクト設定を比較し、既存の定義を残して不足分だけを追加します。')}
            </p>
          </div>
          <fieldset className="flex items-center gap-2">
            <legend className="sr-only">{tr('Compare clients', '比較対象')}</legend>
            {all.map(c => <label key={c} className="flex items-center gap-2 rounded-md border border-[#273149] bg-[#121927] px-3 py-2 text-xs text-slate-200">
              <input type="checkbox" className="accent-indigo-500" checked={scope.includes(c)}
                disabled={busy || (scope.length === 2 && scope.includes(c))}
                onChange={() => {
                  setReport(undefined); setSelection(undefined); setFilter('all');
                  setScope(all.filter(x => x === c ? !scope.includes(x) : scope.includes(x)));
                }} />
              {clients[c][0]}
            </label>)}
          </fieldset>
        </header>
        {error && <div role="alert" className="rounded-md border border-amber-800 bg-amber-950/30 p-3 text-amber-200">{error}</div>}
        {report && <>
          <div className="flex flex-wrap justify-between gap-3 items-center">
            <div className="flex gap-1 flex-wrap">
              {filters.map(f => <button key={f} aria-pressed={f === filter} onClick={() => setFilter(f)}
                className={`flex gap-2 items-center px-3 py-2 text-xs rounded-md ${f === filter ? 'bg-indigo-500/15 text-indigo-200 ring-1 ring-inset ring-indigo-400/40' : 'text-slate-400 hover:bg-slate-800'}`}>
                {labels[f]} <span className={`font-mono font-medium ${f === 'all' ? '' : styles[f][0]}`}>{f === 'all' ? rows.length : rows.filter(r => r.status === f).length}</span>
              </button>)}
            </div>
            <label className="flex gap-2 items-center border border-[#283148] bg-[#0d121e] rounded-md px-3 py-2 text-slate-400 focus-within:border-indigo-400">
              <Search className="size-3.5" />
              <input type="search" className="outline-none text-xs w-40 text-slate-200" value={query}
                aria-label={tr('Search servers', 'サーバー検索')} placeholder={tr('Search servers…', 'サーバー検索…')} onChange={e => setQuery(e.target.value)} />
            </label>
          </div>
          <div className="rounded-xl overflow-auto border border-[#222d41] bg-[#0e1420]">
            <table className="w-full min-w-[750px] text-left text-xs">
              <thead className="bg-[#141c2c] text-slate-300">
                <tr>
                  <th className="pl-5 py-4 font-medium">{tr('Server', 'サーバー')}</th>
                  {scope.map(c => {
                    const items = missing(c);
                    const clear = items.every(r => checked(c, r.name));
                    const hint = (clear ? tr('Clear visible', '表示分の選択解除') : tr('Select visible', '表示中の不足分を選択')) + ' · ' + clients[c][0];
                    return <th key={c} className="px-3 py-3 text-center font-medium">
                      <div className="inline-flex items-center gap-2">
                        {clients[c][0]}
                        <button disabled={!items.length} aria-label={hint} title={hint}
                          className="text-indigo-300 disabled:opacity-25 hover:text-white" onClick={() => toggle(c, items)}>
                          {clear && items.length ? <Minus className="size-4" /> : <CheckCheck className="size-4" />}
                        </button>
                      </div>
                      <code className="block mt-1 text-[10.5px] text-slate-400">{clients[c][1]}</code>
                    </th>;
                  })}
                  <th className="py-4 pr-5 font-medium">{tr('Comparison', '比較結果')}</th>
                </tr>
              </thead>
              <tbody>
                {visible.map(r => {
                  const [color, Icon] = styles[r.status];
                  return <tr key={r.name} className="border-t border-[#20293b] hover:bg-[#141d2d]">
                    <th className="py-3.5 pl-5 pr-2 font-medium">
                      <span className="block text-[13px] text-slate-100 break-all max-w-56">{r.name}</span>
                      {r.transport && <span className="mt-1 flex gap-1 items-center text-[10px] text-slate-400 font-mono">
                        {r.transport === 'http' ? <Globe className="size-3" /> : <Terminal className="size-3" />}{r.transport}
                      </span>}
                    </th>
                    {scope.map(c => {
                      const active = checked(c, r.name);
                      return <td key={c} className="p-2 text-center">
                        {r.present.includes(c)
                          ? <span className="inline-flex items-center gap-1 text-slate-300"><Check className="size-3.5 text-emerald-400" />{tr('Present', '設定済み')}</span>
                          : r.status !== 'missing' ? <span className="text-slate-500">—</span>
                          : <button aria-pressed={active} aria-label={`${r.name} · ${clients[c][0]}`} onClick={() => toggle(c, [r])}
                              className={`inline-flex justify-center items-center gap-1 rounded-md border px-2.5 py-1.5 min-w-20 ${active ? 'bg-indigo-500/20 text-indigo-200 border-indigo-400/70' : 'text-sky-300 border-dashed border-sky-400/35 hover:bg-sky-400/10'}`}>
                              {active ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}
                              {active ? tr('Selected', '選択中') : tr('Add', '追加')}
                            </button>}
                      </td>;
                    })}
                    <td className="pr-5 py-3">
                      <span className={`flex items-center gap-1.5 font-medium ${color}`}><Icon className="size-3.5" />{labels[r.status]}</span>
                      {r.issue && <div className="mt-1 text-[11px] text-slate-400">{reasons[r.issue]}</div>}
                    </td>
                  </tr>;
                })}
              </tbody>
            </table>
            {!visible.length && <div className="text-center text-sm text-slate-400 px-4 py-12">
              {rows.length ? tr('No matches. Clear the search or change the filter.', '該当なし。検索条件またはフィルターを変更してください。')
                : tr('No project servers found. Add a definition to one of the files above, then rescan.', 'MCP サーバーが見つかりません。上記のファイルに定義を追加し、再スキャンしてください。')}
            </div>}
          </div>
          <p className="text-slate-400 text-xs">
            {tr('Only portable stdio and HTTP definitions can be added. Review conflicts and client-specific settings in the source files.', '共通形式の stdio と HTTP のみ追加できます。競合やクライアント固有の設定は各ファイルで確認してください。')}
          </p>
          <footer className="sticky bottom-0 mt-auto flex flex-wrap gap-3 items-center justify-between py-3 bg-[#0a0e16] border-t border-[#20293b]">
            <button onClick={copy} title={tr('Copy CI command', 'CI コマンドをコピー')} className="flex items-center gap-2 text-xs text-slate-400 hover:text-white">
              <Terminal className="size-4" /><code>{command}</code>
              {copied ? <Check className="size-3.5 text-emerald-300" /> : <Copy className="size-3.5" />}
            </button>
            <div className="flex gap-4 items-center">
              <span aria-live="polite" className="text-xs text-slate-300">{tr(`${selected.length} selected`, `${selected.length} 件選択中`)}</span>
              {!!selected.length && <button onClick={() => setSelection(undefined)} className="flex items-center gap-1 text-xs text-slate-400 hover:text-white"><X className="size-3" />{tr('Clear', '解除')}</button>}
              <button disabled={!selected.length || busy} onClick={preview} className="rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 px-4 py-2 text-xs text-white flex gap-2 items-center font-medium">
                <FileDiff className="size-4" />{tr('Preview changes', '差分を確認')}
              </button>
            </div>
          </footer>
        </>}
        {!report && !error && <p role="status">{tr('Reading project settings…', '設定を読み込み中…')}</p>}
      </div>
    </div>
  );
}
