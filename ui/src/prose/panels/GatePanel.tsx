import { useState } from 'react';
import { CircleCheck, FileCog, Loader2, PlugZap, ShieldAlert, ShieldCheck, Workflow } from 'lucide-react';
import { proseApi } from '../api';
import type { GateRun, ProseOptions } from '../types';
import { Badge, Card, SectionTitle, useTx } from '../../spec/ui';
import type { TransactionPlan } from '../../types';

interface Props {
  path: string | null;
  text: string;
  ok: boolean;
  options: ProseOptions;
  onJumpLine: (line: number) => void;
  onStagePlan: (plan: TransactionPlan) => void;
  onOpenScene: (scene: string) => void;
  notify: (kind: 'ok' | 'err', text: string) => void;
}

export function GatePanel({ path, text, ok, options, onJumpLine, onStagePlan, onOpenScene, notify }: Props) {
  const { tx } = useTx();
  const [run, setRun] = useState<GateRun | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const guard = async (key: string, f: () => Promise<void>) => {
    setBusy(key);
    try {
      await f();
    } catch (e) {
      notify('err', String(e));
    } finally {
      setBusy(null);
    }
  };

  const noPath = !path;
  return (
    <div className="p-3 space-y-3">
      <Card className="p-3">
        <div className="text-[12.5px] font-semibold text-slate-100">{tx('Markdown から Quality Gate へ', 'From Markdown to a Quality Gate')}</div>
        <p className="text-[11.5px] text-slate-400 mt-1 leading-relaxed">
          {tx(
            'rubicon は仕様書の要件・判定表・状態機械・検証句を meta-lang の Quality Gate にコンパイルします。ゲートは CI やコーディングエージェントのフックで実行され、仕様を破るコードを決定論的に止めます。正本は常に Markdown で、生成された .meta は手で編集しません。',
            'rubicon compiles the requirements, decision tables, state machines and Verify clauses into a meta-lang Quality Gate. CI and coding-agent hooks run it to stop code that breaks the spec — deterministically. The Markdown stays the source of truth; never hand-edit the generated .meta.',
          )}
        </p>
        <div className="grid grid-cols-2 gap-2 mt-3">
          <ActionButton
            icon={<FileCog className="w-4 h-4 text-indigo-300" />}
            title={tx('ゲートを書き出す', 'Write the gate')}
            sub={tx('.meta を差分付きで保存', 'save .meta with a diff')}
            disabled={noPath}
            busy={busy === 'build'}
            onClick={() =>
              guard('build', async () => {
                const plan = await proseApi.buildGate(text, path!, options);
                if (plan.changes.length === 0) notify('ok', tx('ゲートは最新です', 'The gate is up to date'));
                else onStagePlan(plan);
              })
            }
          />
          <ActionButton
            icon={<CircleCheck className="w-4 h-4 text-emerald-300" />}
            title={tx('静的ゲートを実行', 'Run the static gate')}
            sub={tx('コードベースを検査（コマンド実行なし）', 'check the codebase (no commands run)')}
            disabled={noPath || !ok}
            busy={busy === 'run'}
            onClick={() =>
              guard('run', async () => {
                setRun(await proseApi.gate(text, path!, options));
              })
            }
          />
          <ActionButton
            icon={<PlugZap className="w-4 h-4 text-amber-300" />}
            title={tx('Claude Code に配線', 'Wire into Claude Code')}
            sub={tx('停止前に仕様の論理を検査', 'check the spec before the agent stops')}
            disabled={noPath}
            busy={busy === 'hook'}
            onClick={() =>
              guard('hook', async () => {
                const res = await proseApi.installHooks(path!);
                if (res.plan) onStagePlan(res.plan);
                else notify('ok', tx('フックは既に配線済みです', 'The hook is already wired'));
              })
            }
          />
          <ActionButton
            icon={<Workflow className="w-4 h-4 text-cyan-300" />}
            title={tx('CI ワークフロー', 'CI workflow')}
            sub={tx('PR ごとに検査＋破壊的変更を阻止', 'check every PR + block breaking changes')}
            disabled={false}
            busy={false}
            onClick={() => onOpenScene('github-actions')}
          />
        </div>
        {noPath && <div className="text-[11px] text-amber-300/80 mt-2">{tx('先に仕様書を保存してください。', 'Save the spec first.')}</div>}
        {!ok && !noPath && <div className="text-[11px] text-rose-300/80 mt-2">{tx('エラーを解消するとゲートを実行できます。', 'Fix the errors to run the gate.')}</div>}
      </Card>

      {run && (
        <div>
          <SectionTitle
            right={
              <span className="text-[10.5px] font-mono text-slate-500">
                {run.report.duration_ms}ms · pass {run.report.counts.pass} · fail {run.report.counts.fail} · warn {run.report.counts.warn}
              </span>
            }
          >
            <span className="inline-flex items-center gap-1.5">
              {run.report.passed ? <ShieldCheck className="w-4 h-4 text-emerald-400" /> : <ShieldAlert className="w-4 h-4 text-rose-400" />}
              {run.report.passed ? tx('ゲート通過', 'Gate passed') : tx('ゲート不合格', 'Gate failed')}
            </span>
          </SectionTitle>
          <div className="space-y-1.5">
            {run.report.requirements.map((r, i) => (
              <div key={i} className="rounded-md border border-[#1c2537] bg-[#0d121c] px-2.5 py-1.5">
                <button onClick={() => r.md_line && onJumpLine(r.md_line)} className="w-full flex items-center gap-2 text-left">
                  <StatusDot s={r.status} />
                  <span className="text-[12px] font-mono text-slate-100">{r.id ?? (r.synthetic ? 'gate' : `L${r.line}`)}</span>
                  <span className="text-[11px] text-slate-400 truncate">{r.title}</span>
                </button>
                {r.checks.map((c, j) => (
                  <div key={j} className="pl-4 mt-1">
                    <button onClick={() => c.md_line && onJumpLine(c.md_line)} className="flex items-center gap-1.5 text-left">
                      <StatusDot s={c.status} small />
                      <span className="text-[11px] text-slate-300">{c.label}</span>
                      <span className="text-[10px] text-slate-500 truncate">{c.summary}</span>
                    </button>
                    {c.findings.slice(0, 5).map((f, k) => (
                      <div key={k} className="pl-4 text-[10.5px] font-mono text-rose-200/80 truncate" title={f.snippet ?? f.message}>
                        {f.file ? `${f.file}${f.line ? `:${f.line}` : ''} ` : ''}
                        {f.message}
                      </div>
                    ))}
                    {c.status === 'fail' && c.hint && <div className="pl-4 text-[10.5px] text-indigo-200/80">hint: {c.hint}</div>}
                  </div>
                ))}
              </div>
            ))}
          </div>
          {run.skipped_exec.length > 0 && (
            <div className="mt-2 text-[10.5px] text-slate-500">
              <Badge tone="amber">{tx('安全のためスキップ', 'Skipped for safety')}</Badge>{' '}
              {run.skipped_exec.join(' · ')}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function ActionButton({
  icon,
  title,
  sub,
  disabled,
  busy,
  onClick,
}: {
  icon: React.ReactNode;
  title: string;
  sub: string;
  disabled: boolean;
  busy: boolean;
  onClick: () => void;
}) {
  return (
    <button
      disabled={disabled || busy}
      onClick={onClick}
      className="text-left rounded-lg border border-[#1f2a40] bg-[#0b1019] hover:border-indigo-500/50 disabled:opacity-40 disabled:hover:border-[#1f2a40] p-2.5"
    >
      <div className="flex items-center gap-1.5">
        {busy ? <Loader2 className="w-4 h-4 animate-spin text-slate-400" /> : icon}
        <span className="text-[12px] font-semibold text-slate-100">{title}</span>
      </div>
      <div className="text-[10.5px] text-slate-500 mt-0.5">{sub}</div>
    </button>
  );
}

function StatusDot({ s, small }: { s: string; small?: boolean }) {
  const c = s === 'pass' ? 'bg-emerald-400' : s === 'fail' ? 'bg-rose-400' : s === 'warn' ? 'bg-amber-400' : 'bg-slate-600';
  return <span className={`${small ? 'w-1.5 h-1.5' : 'w-2 h-2'} rounded-full shrink-0 ${c}`} />;
}
