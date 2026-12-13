import { useState } from 'react';
import { GitCompareArrows, Loader2, ShieldAlert, ShieldCheck } from 'lucide-react';
import { proseApi, type CompatBase } from '../api';
import type { CompatReport, ProseOptions } from '../types';
import { Badge, Card, EmptyState, useTx } from '../../spec/ui';

interface Props {
  path: string | null;
  text: string;
  savedText: string | null;
  options: ProseOptions;
  onJumpLine: (line: number) => void;
  notify: (kind: 'ok' | 'err', text: string) => void;
}

type BaseKind = 'saved' | 'HEAD' | 'custom';

export function CompatPanel({ path, text, savedText, options, onJumpLine, notify }: Props) {
  const { tx } = useTx();
  const [kind, setKind] = useState<BaseKind>(savedText != null ? 'saved' : 'HEAD');
  const [rev, setRev] = useState('main');
  const [report, setReport] = useState<CompatReport | null>(null);
  const [busy, setBusy] = useState(false);
  /** 結果を計算したときの入力。本文・比較元・ファイルが変わったら結果を「古い」と示す */
  const [reportKey, setReportKey] = useState('');
  const currentKey = `${path}\u0000${kind}\u0000${rev}\u0000${savedText ?? ''}\u0000${text}`;
  const stale = report != null && reportKey !== currentKey;

  if (!path) {
    return <EmptyState icon={<GitCompareArrows className="w-8 h-8" />} title={tx('保存済みの仕様書で使えます', 'Available for saved specs')} />;
  }

  const runCompat = async () => {
    let base: CompatBase;
    if (kind === 'saved') {
      if (savedText == null) return;
      base = { kind: 'text', text: savedText, label: `saved:${path}` };
    } else {
      base = { kind: 'git', rev: kind === 'HEAD' ? 'HEAD' : rev };
    }
    setBusy(true);
    try {
      const key = currentKey;
      setReport(await proseApi.compat(text, path, base, options));
      setReportKey(key);
    } catch (e) {
      notify('err', String(e));
    } finally {
      setBusy(false);
    }
  };

  const groups: Array<['breaking' | 'warning' | 'compatible', string, 'rose' | 'amber' | 'green']> = [
    ['breaking', tx('破壊的変更', 'Breaking'), 'rose'],
    ['warning', tx('要確認', 'Warnings'), 'amber'],
    ['compatible', tx('互換な追加', 'Compatible'), 'green'],
  ];

  return (
    <div className="p-3 space-y-3">
      <Card className="p-3">
        <div className="text-[12.5px] font-semibold text-slate-100">{tx('この変更は誰かを壊すか？', 'Does this change break anyone?')}</div>
        <p className="text-[11.5px] text-slate-400 mt-1 leading-relaxed">
          {tx(
            '旧版の判定表が扱っていた全入力を新版で評価し、列挙子の削除・入力範囲の縮小・遷移の削除・数値制約の厳格化を破壊的変更として検出します。入力は反変、出力は共変として判定します。',
            'Every input the old decision tables handled is evaluated against the new ones; removed variants, narrowed inputs, removed transitions and tightened constraints are breaking. Inputs are contravariant, outputs covariant.',
          )}
        </p>
        <div className="flex items-center gap-1.5 mt-3 flex-wrap">
          <span className="text-[11px] text-slate-400">{tx('比較元', 'Base')}:</span>
          {(['saved', 'HEAD', 'custom'] as const).map((k) => (
            <button
              key={k}
              disabled={k === 'saved' && savedText == null}
              onClick={() => setKind(k)}
              className={`px-2 py-0.5 rounded text-[11px] disabled:opacity-30 ${kind === k ? 'bg-[#1b2540] text-slate-100' : 'text-slate-400 hover:text-slate-100'}`}
            >
              {k === 'saved' ? tx('保存済み', 'Saved') : k === 'HEAD' ? 'git HEAD' : tx('リビジョン', 'Revision')}
            </button>
          ))}
          {kind === 'custom' && (
            <input
              value={rev}
              onChange={(e) => setRev(e.target.value)}
              placeholder="origin/main"
              className="w-32 bg-[#0a0e16] border border-[#25304a] rounded-md px-2 py-0.5 text-[11.5px] font-mono text-slate-100 outline-none focus:border-indigo-500"
            />
          )}
          <button
            onClick={() => void runCompat()}
            disabled={busy}
            className="ml-auto px-2.5 py-1 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 text-[11.5px] text-white inline-flex items-center gap-1"
          >
            {busy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <GitCompareArrows className="w-3.5 h-3.5" />} {tx('比較', 'Compare')}
          </button>
        </div>
      </Card>

      {report && stale && (
        <button
          onClick={() => void runCompat()}
          className="w-full text-left text-[11.5px] px-3 py-2 rounded-md border border-amber-500/30 bg-amber-500/8 text-amber-200 hover:bg-amber-500/12"
        >
          {tx('本文か比較元が変わりました。クリックで比較し直します。', 'The spec or the base changed — click to compare again.')}
        </button>
      )}
      {report && (
        <div className={stale ? 'opacity-50' : ''}>
          <div className="flex items-center gap-2">
            {report.compatible ? <ShieldCheck className="w-5 h-5 text-emerald-400" /> : <ShieldAlert className="w-5 h-5 text-rose-400" />}
            <span className={`text-[13px] font-semibold ${report.compatible ? 'text-emerald-200' : 'text-rose-200'}`}>
              {report.compatible ? tx('後方互換です', 'Backward compatible') : tx('破壊的変更があります', 'Breaking changes')}
            </span>
            <span className="ml-auto text-[10.5px] font-mono text-slate-500">
              {report.old_path} → {report.new_path}
            </span>
          </div>
          {report.changes.length === 0 && <div className="text-[11.5px] text-slate-500">{tx('意味のある変更はありません。', 'No semantic changes.')}</div>}
          {groups.map(([impact, label, tone]) => {
            const xs = report.changes.filter((c) => c.impact === impact);
            if (xs.length === 0) return null;
            return (
              <div key={impact}>
                <div className="flex items-center gap-2 mb-1">
                  <Badge tone={tone}>{label}</Badge>
                  <span className="text-[10.5px] font-mono text-slate-500">{xs.length}</span>
                </div>
                <div className="space-y-1">
                  {xs.map((c, i) => (
                    <button
                      key={i}
                      onClick={() => c.new_line && onJumpLine(c.new_line)}
                      className="w-full text-left rounded-md border border-[#1c2537] bg-[#0d121c] hover:border-[#2c3a58] px-2.5 py-1.5"
                    >
                      <div className="text-[11.5px] text-slate-100">
                        <span className="font-mono text-slate-500 mr-1.5">{c.code}</span>
                        {c.message}
                      </div>
                      <div className="text-[10.5px] font-mono text-slate-500">
                        {c.subject}
                        {c.old_line || c.new_line ? ` · L${c.old_line ?? '–'} → L${c.new_line ?? '–'}` : ''}
                      </div>
                      {c.detail && <div className="text-[10.5px] text-slate-400 mt-0.5">{c.detail}</div>}
                      {c.help && <div className="text-[10.5px] text-indigo-200/80 mt-0.5">help: {c.help}</div>}
                    </button>
                  ))}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
