import { useEffect, useMemo, useRef, useState } from 'react';
import { ArrowDown, ArrowUp, Copy, Plus, Table2, Trash2, Wand2, AlertTriangle, CheckCircle2, FlaskConical } from 'lucide-react';
import type { ProofView, SpecAnalysis, SpecDiagnostic, SpecRange } from '../types';
import { insertFirstMatch, locateTable, parseWitness, replaceTable, widenWitness, type TableGrid } from '../tableModel';
import { Badge, Card, EmptyState, fmtVal, useTx } from '../ui';

interface Props {
  text: string;
  analysis: SpecAnalysis | null;
  lastProof: ProofView | null;
  focusTable: string | null;
  onFocusTable: (name: string) => void;
  onTextChange: (next: string) => void;
  onJump: (r: SpecRange) => void;
  onJumpLine: (line: number) => void;
}

/** 文字列中の位置 → 1 始まりの行番号 */
function lineOf(text: string, pos: number): number {
  let n = 1;
  for (let i = 0; i < pos && i < text.length; i++) if (text.charCodeAt(i) === 10) n++;
  return n;
}

function defaultOutput(retTy: string, grid: TableGrid): string {
  if (/^Bool\b/.test(retTy)) return 'false';
  if (/^Int\b/.test(retTy)) return '0';
  return grid.rows[0]?.output ?? '_';
}

export function TablePanel({ text, analysis, lastProof, focusTable, onFocusTable, onTextChange, onJump, onJumpLine }: Props) {
  const { tx } = useTx();
  // デバウンスされたセル確定が古いテキストを基準にしないよう、常に最新テキストを参照する
  const textRef = useRef(text);
  textRef.current = text;
  const tables = analysis?.tables ?? [];
  const meta = tables.find((t) => t.name === focusTable) ?? tables[0] ?? null;
  const grid = useMemo(() => (meta ? locateTable(text, meta.name) : null), [text, meta]);
  const proof = (analysis?.proof ?? lastProof)?.decisions.find((d) => d.name === meta?.name) ?? null;

  if (!analysis) return <EmptyState title={tx('解析中…', 'Analyzing…')} />;
  if (!meta) {
    return (
      <EmptyState
        icon={<Table2 className="w-8 h-8" />}
        title={tx('決定表がありません', 'No decision tables')}
        body={tx(
          'エディタで「decision」と入力すると決定表を追加できます。決定表は網羅性・無矛盾性・死に行なしが自動で証明されます。',
          'Type “decision” in the editor to add one. Tables are automatically proved complete, consistent and dead-row free.',
        )}
      />
    );
  }
  if (!grid) {
    return <EmptyState title={tx('表を読み取れませんでした', 'Could not read the table')} body={tx('ヘッダ行 `| a | -> | out |` を確認してください。', 'Check the header row `| a | -> | out |`.')} />;
  }

  const headerLine = lineOf(text, grid.from);
  const rowLine = (i: number) => headerLine + 1 + i;
  const declLine = meta.range.line;
  const declEndLine = meta.range.end_line;
  const inDecl = (d: SpecDiagnostic) => d.range.line >= declLine && d.range.line <= declEndLine;
  const tableDiags = analysis.diagnostics.filter(inDecl);
  const rowDiags = (i: number) =>
    tableDiags.filter((d) => d.range.line === rowLine(i) || d.secondary?.[0].line === rowLine(i));

  const update = (fn: (g: TableGrid) => void) => {
    const latestText = textRef.current;
    const fresh = locateTable(latestText, meta.name);
    if (!fresh) return;
    const next: TableGrid = { ...fresh, rows: fresh.rows.map((r) => ({ ...r, inputs: [...r.inputs] })) };
    fn(next);
    onTextChange(replaceTable(latestText, next));
  };

  const witnessDiag = tableDiags.find((d) => d.code === 'E0510');
  const witness = witnessDiag ? parseWitness(witnessDiag.notes) : null;
  const conflict = tableDiags.find((d) => d.code === 'E0511');
  const typeOf = (name: string) => meta.params.find(([n]) => n === name)?.[1] ?? '';

  return (
    <div className="h-full flex flex-col">
      <div className="px-3 py-2 border-b border-[#182032] flex items-center gap-2 flex-wrap">
        <select
          value={meta.name}
          onChange={(e) => onFocusTable(e.target.value)}
          className="bg-[#0f1522] border border-[#25304a] rounded-md text-xs px-2 py-1 font-mono text-amber-200"
        >
          {tables.map((t) => (
            <option key={t.name} value={t.name}>
              decision {t.name}
            </option>
          ))}
        </select>
        <Badge tone="slate">policy {meta.policy}</Badge>
        {meta.bound && <Badge tone="cyan">bind</Badge>}
        {tableDiags.some((d) => d.severity === 'error') ? (
          <Badge tone="rose">
            <AlertTriangle className="w-3 h-3" /> {tableDiags.filter((d) => d.severity === 'error').length} {tx('件のエラー', 'error(s)')}
          </Badge>
        ) : proof ? (
          <Badge tone="green">
            <CheckCircle2 className="w-3 h-3" /> {tx('網羅・無矛盾を証明', 'complete & consistent')}
          </Badge>
        ) : null}
        <div className="flex-1" />
        <button onClick={() => onJump(meta.range)} className="text-[11px] text-indigo-300 hover:underline">
          {tx('ソースへ', 'Go to source')}
        </button>
      </div>

      <div className="flex-1 min-h-0 overflow-auto p-3 space-y-3">
        {meta.doc && <div className="text-[12px] text-slate-400">{meta.doc}</div>}

        {/* 反例に基づくクイックフィックス */}
        {witnessDiag && (
          <Card className="p-2.5 border-rose-500/35 bg-rose-500/5">
            <div className="text-[12px] text-rose-200 font-medium">
              {witnessDiag.code} · {witnessDiag.message}
            </div>
            {witnessDiag.notes?.map((n) => (
              <div key={n} className="text-[11.5px] font-mono text-rose-100/90 mt-0.5">
                {n}
              </div>
            ))}
            <div className="flex gap-2 mt-2">
              {witness && (
                <button
                  onClick={() =>
                    update((g) => {
                      g.rows.push({
                        inputs: widenWitness(g, witness, typeOf),
                        output: defaultOutput(meta.ret_ty, g),
                        comment: '',
                      });
                    })
                  }
                  className="text-[11px] px-2 py-1 rounded bg-rose-500/15 hover:bg-rose-500/25 border border-rose-500/40 text-rose-100 inline-flex items-center gap-1"
                >
                  <Wand2 className="w-3 h-3" /> {tx('この反例をカバーする行を追加', 'Add a row covering this counterexample')}
                </button>
              )}
              <button
                onClick={() =>
                  update((g) => {
                    g.rows.push({ inputs: g.header.map(() => '_'), output: defaultOutput(meta.ret_ty, g), comment: '' });
                  })
                }
                className="text-[11px] px-2 py-1 rounded bg-[#151c2b] hover:bg-[#1b2438] border border-[#2a3652] text-slate-200"
              >
                {tx('フォールバック行 `_` を追加', 'Add a `_` fallback row')}
              </button>
            </div>
          </Card>
        )}
        {conflict && (
          <Card className="p-2.5 border-amber-500/35 bg-amber-500/5">
            <div className="text-[12px] text-amber-200 font-medium">
              {conflict.code} · {conflict.message}
            </div>
            {conflict.notes?.map((n) => (
              <div key={n} className="text-[11.5px] font-mono text-amber-100/90 mt-0.5">
                {n}
              </div>
            ))}
            {conflict.help && <div className="text-[11px] text-amber-100/70 mt-1">{conflict.help}</div>}
            {meta.policy !== 'first_match' && (
              <button
                onClick={() => {
                  const next = insertFirstMatch(textRef.current, meta.name);
                  if (next) onTextChange(next);
                }}
                className="mt-2 text-[11px] px-2 py-1 rounded bg-amber-500/15 hover:bg-amber-500/25 border border-amber-500/40 text-amber-100 inline-flex items-center gap-1"
              >
                <Wand2 className="w-3 h-3" /> {tx('上から優先（policy first_match）に切り替える', 'Switch to top-down priority (policy first_match)')}
              </button>
            )}
          </Card>
        )}

        {/* その他の診断（型エラー・死に行など） */}
        {tableDiags
          .filter((d) => d.code !== 'E0510' && d.code !== 'E0511')
          .map((d, i) => (
            <button
              key={i}
              onClick={() => onJump(d.range)}
              className={`w-full text-left rounded-lg border px-2.5 py-2 ${
                d.severity === 'error' ? 'border-rose-500/35 bg-rose-500/5' : 'border-amber-500/35 bg-amber-500/5'
              }`}
            >
              <div className={`text-[12px] font-medium ${d.severity === 'error' ? 'text-rose-200' : 'text-amber-200'}`}>
                {d.code} · L{d.range.line} · {d.message}
              </div>
              {d.label && <div className="text-[11px] text-slate-300 mt-0.5">↳ {d.label}</div>}
              {d.notes?.map((n) => (
                <div key={n} className="text-[11px] font-mono text-slate-300/90 mt-0.5 whitespace-pre-wrap">
                  {n}
                </div>
              ))}
              {d.help && <div className="text-[11px] text-indigo-200/80 mt-0.5">help: {d.help}</div>}
            </button>
          ))}

        {/* グリッド本体 */}
        <div className="rounded-lg border border-[#1c2537] overflow-hidden">
          <table className="w-full text-[12px] font-mono border-collapse">
            <thead>
              <tr className="bg-[#111828] text-slate-300">
                <th className="w-8 text-[10px] text-slate-600 font-normal">#</th>
                {grid.header.map((h) => (
                  <th key={h} className="text-left px-2 py-1.5 border-l border-[#1c2537] font-semibold">
                    <div className="text-sky-200">{h}</div>
                    <div className="text-[10px] font-normal text-slate-500 truncate max-w-[180px]" title={typeOf(h)}>
                      {typeOf(h)}
                    </div>
                  </th>
                ))}
                <th className="w-6 border-l border-[#1c2537] text-slate-600">→</th>
                <th className="text-left px-2 py-1.5 border-l border-[#1c2537] font-semibold bg-[#131b2d]">
                  <div className="text-amber-200">{grid.outHeader || 'out'}</div>
                  <div className="text-[10px] font-normal text-slate-500">{meta.ret_ty}</div>
                </th>
                <th className="w-[104px]" />
              </tr>
            </thead>
            <tbody>
              {grid.rows.map((row, i) => {
                const diags = rowDiags(i);
                const bad = diags.some((d) => d.severity === 'error');
                return (
                  <tr
                    key={i}
                    className={`group border-t border-[#1a2232] ${bad ? 'bg-rose-500/8' : 'hover:bg-[#0f1624]'}`}
                    title={diags.map((d) => `${d.code}: ${d.message}${d.label ? ` — ${d.label}` : ''}`).join('\n')}
                  >
                    <td className="text-center text-[10px] text-slate-600">
                      <button onClick={() => onJumpLine(rowLine(i))} className="hover:text-indigo-300">
                        {bad ? <AlertTriangle className="w-3 h-3 text-rose-400 inline" /> : i + 1}
                      </button>
                    </td>
                    {grid.header.map((_, c) => (
                      <td key={c} className="border-l border-[#1a2232] p-0">
                        <Cell
                          value={row.inputs[c] ?? '_'}
                          onCommit={(v) =>
                            update((g) => {
                              g.rows[i].inputs[c] = v;
                            })
                          }
                        />
                      </td>
                    ))}
                    <td className="border-l border-[#1a2232] text-center text-slate-600">→</td>
                    <td className="border-l border-[#1a2232] p-0 bg-[#0e1523]">
                      <Cell
                        value={row.output}
                        accent
                        onCommit={(v) =>
                          update((g) => {
                            g.rows[i].output = v;
                          })
                        }
                      />
                    </td>
                    <td className="px-1">
                      <div className="flex gap-0.5 opacity-0 group-hover:opacity-100 transition">
                        <RowBtn
                          title={tx('上へ', 'Move up')}
                          disabled={i === 0}
                          onClick={() => update((g) => g.rows.splice(i - 1, 2, g.rows[i], g.rows[i - 1]))}
                        >
                          <ArrowUp className="w-3 h-3" />
                        </RowBtn>
                        <RowBtn
                          title={tx('下へ', 'Move down')}
                          disabled={i === grid.rows.length - 1}
                          onClick={() => update((g) => g.rows.splice(i, 2, g.rows[i + 1], g.rows[i]))}
                        >
                          <ArrowDown className="w-3 h-3" />
                        </RowBtn>
                        <RowBtn title={tx('複製', 'Duplicate')} onClick={() => update((g) => g.rows.splice(i + 1, 0, { ...g.rows[i], inputs: [...g.rows[i].inputs] }))}>
                          <Copy className="w-3 h-3" />
                        </RowBtn>
                        <RowBtn title={tx('削除', 'Delete')} disabled={grid.rows.length <= 1} onClick={() => update((g) => g.rows.splice(i, 1))}>
                          <Trash2 className="w-3 h-3" />
                        </RowBtn>
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          <button
            onClick={() =>
              update((g) => {
                g.rows.push({ inputs: g.header.map(() => '_'), output: defaultOutput(meta.ret_ty, g), comment: '' });
              })
            }
            className="w-full py-1.5 text-[11px] text-slate-400 hover:text-slate-100 hover:bg-[#101727] border-t border-[#1a2232] inline-flex items-center justify-center gap-1"
          >
            <Plus className="w-3 h-3" /> {tx('行を追加', 'Add row')}
          </button>
        </div>

        <div className="text-[10.5px] text-slate-500 leading-relaxed">
          {tx(
            'パターン: `_` 任意 · `Free` 値 · `0..=999` 範囲 · `< 10` 比較 · `Free, Pro` / `(Free | Pro)` 選択 · `Some(p)` / `None`。編集は即座にソースへ反映され、再検証されます。',
            'Patterns: `_` any · `Free` value · `0..=999` range · `< 10` comparison · `Free, Pro` / `(Free | Pro)` alternatives · `Some(p)` / `None`. Edits are written to the source and re-verified instantly.',
          )}
        </div>

        {/* 合成テストベクトル */}
        {proof && proof.vectors.length > 0 && (
          <div>
            <div className="text-[10.5px] uppercase tracking-wider text-slate-500 mb-1.5 flex items-center gap-1">
              <FlaskConical className="w-3 h-3" /> {tx('証明から合成されたテストベクトル', 'Test vectors synthesized from the proof')} ({proof.vectors.length})
            </div>
            <div className="rounded-lg border border-[#1c2537] max-h-56 overflow-auto">
              <table className="w-full text-[11px] font-mono">
                <tbody>
                  {proof.vectors.slice(0, 200).map((v, i) => (
                    <tr key={i} className="border-t border-[#161e2d] first:border-t-0">
                      <td className="px-2 py-0.5 text-slate-600 w-12">L{v.row_line}</td>
                      <td className="px-2 py-0.5 text-slate-300">
                        {v.args.map(([k, x]) => `${k}=${fmtVal(x)}`).join(', ')}
                      </td>
                      <td className="px-2 py-0.5 text-amber-200 text-right">→ {fmtVal(v.expected)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

/** 入力中はローカル状態で保持し、少し遅れてソースへ書き戻すセル */
function Cell({ value, onCommit, accent }: { value: string; onCommit: (v: string) => void; accent?: boolean }) {
  const [draft, setDraft] = useState(value);
  const focused = useRef(false);
  const timer = useRef<number | null>(null);
  useEffect(() => {
    if (!focused.current) setDraft(value);
  }, [value]);
  const flush = (v: string) => {
    if (timer.current) window.clearTimeout(timer.current);
    timer.current = null;
    const trimmed = v.trim();
    if (trimmed && trimmed !== value) onCommit(trimmed);
  };
  return (
    <input
      value={draft}
      spellCheck={false}
      onFocus={() => (focused.current = true)}
      onBlur={() => {
        focused.current = false;
        flush(draft);
        if (!draft.trim()) setDraft(value);
      }}
      onChange={(e) => {
        const v = e.target.value;
        setDraft(v);
        if (timer.current) window.clearTimeout(timer.current);
        timer.current = window.setTimeout(() => flush(v), 350);
      }}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          (e.target as HTMLInputElement).blur();
        } else if (e.key === 'Escape') {
          setDraft(value);
          (e.target as HTMLInputElement).blur();
        }
      }}
      className={`w-full bg-transparent px-2 py-1.5 outline-none focus:bg-indigo-500/10 focus:shadow-[inset_0_0_0_1px_rgba(129,140,248,0.6)] ${
        accent ? 'text-amber-100' : 'text-slate-100'
      }`}
    />
  );
}

function RowBtn({ children, onClick, title, disabled }: { children: React.ReactNode; onClick: () => void; title: string; disabled?: boolean }) {
  return (
    <button
      onClick={onClick}
      title={title}
      disabled={disabled}
      className="p-1 rounded text-slate-400 hover:text-slate-100 hover:bg-[#1a2336] disabled:opacity-25"
    >
      {children}
    </button>
  );
}
