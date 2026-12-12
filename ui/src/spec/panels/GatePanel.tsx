import { useEffect, useState } from 'react';
import { CheckCircle2, CircleSlash, FileSearch, Loader2, Play, PlugZap, ShieldCheck, TriangleAlert, XCircle } from 'lucide-react';
import { specApi } from '../api';
import type { FileContract, GateRun, GateStatus } from '../types';
import { Badge, Card, SectionTitle, useTx } from '../ui';

interface Props {
  path: string | null;
  text: string;
  canRun: boolean;
  onJumpLine: (line: number) => void;
  onInstallHooks: () => void;
  notify: (kind: 'ok' | 'err', text: string) => void;
}

const STATUS_ICON: Record<GateStatus, React.ReactNode> = {
  pass: <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400" />,
  fail: <XCircle className="w-3.5 h-3.5 text-rose-400" />,
  warn: <TriangleAlert className="w-3.5 h-3.5 text-amber-400" />,
  skip: <CircleSlash className="w-3.5 h-3.5 text-slate-500" />,
};

export function GatePanel({ path, text, canRun, onJumpLine, onInstallHooks, notify }: Props) {
  const { tx } = useTx();
  const [run, setRun] = useState<GateRun | null>(null);
  const [running, setRunning] = useState(false);
  const [file, setFile] = useState('');
  const [sources, setSources] = useState<string[]>([]);
  const [contract, setContract] = useState<FileContract | null>(null);
  const [loadingContract, setLoadingContract] = useState(false);

  useEffect(() => {
    void specApi.sourceFiles().then(setSources).catch(() => {});
  }, [path]);

  const runGate = async () => {
    if (!path) return;
    setRunning(true);
    try {
      setRun(await specApi.gate(path, text));
    } catch (e) {
      notify('err', String(e));
    } finally {
      setRunning(false);
    }
  };

  const loadContract = async (f: string) => {
    if (!path || !f.trim()) return;
    setLoadingContract(true);
    try {
      setContract(await specApi.contract(path, text, f.trim()));
    } catch (e) {
      notify('err', String(e));
    } finally {
      setLoadingContract(false);
    }
  };

  const r = run?.report;

  return (
    <div className="p-3 space-y-5">
      <section>
        <SectionTitle
          right={
            <button
              onClick={() => void runGate()}
              disabled={!canRun || running || !path}
              className="px-2.5 py-1 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:opacity-40 text-white text-[11.5px] font-medium inline-flex items-center gap-1.5"
            >
              {running ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Play className="w-3.5 h-3.5" />}
              {tx('Gate を実行', 'Run gate')}
            </button>
          }
        >
          <span className="inline-flex items-center gap-1.5">
            <ShieldCheck className="w-3.5 h-3.5" /> {tx('Quality Gate（リポジトリに対する静的検査）', 'Quality Gate (static checks against the repo)')}
          </span>
        </SectionTitle>
        <p className="text-[11px] text-slate-500 leading-relaxed mb-2">
          {tx(
            '未保存の編集内容のまま、境界・import・ロック・ファイル規則を現在のリポジトリに対して評価します。安全のため run / cases / forall / bind などコマンドを起動するチェックは実行しません（CLI の `meta check` で実行できます）。',
            'Evaluates boundaries, imports, locks and file rules against the repo using your unsaved buffer. For safety, checks that spawn commands (run / cases / forall / bind) are skipped — run `meta check` in a terminal for those.',
          )}
        </p>
        {!path && <div className="text-[11px] text-amber-300">{tx('先にファイル名を決めて保存してください。', 'Save the spec to a path first.')}</div>}
        {r && (
          <div className="space-y-2">
            <Card className={`p-2.5 flex items-center gap-3 ${r.passed ? 'border-emerald-500/35' : 'border-rose-500/40'}`}>
              {r.passed ? <CheckCircle2 className="w-6 h-6 text-emerald-400" /> : <XCircle className="w-6 h-6 text-rose-400" />}
              <div className="flex-1">
                <div className={`text-sm font-semibold ${r.passed ? 'text-emerald-200' : 'text-rose-200'}`}>
                  {r.passed ? tx('Gate 通過', 'Gate passed') : tx('Gate 不合格', 'Gate failed')}
                </div>
                <div className="text-[11px] text-slate-400 font-mono">
                  pass {r.counts.pass} · fail {r.counts.fail} · warn {r.counts.warn} · skip {r.counts.skip} · {r.duration_ms}ms · base {r.base}
                </div>
              </div>
            </Card>
            {r.requirements.map((req, i) => (
              <Card key={i} className="px-2.5 py-2">
                <div className="flex items-center gap-2">
                  {STATUS_ICON[req.status]}
                  <button onClick={() => onJumpLine(req.line)} className="font-mono text-[12px] text-slate-100 hover:underline">
                    {req.id ?? tx('（仕様直下）', '(spec body)')}
                  </button>
                  {req.title && <span className="text-[11.5px] text-slate-400 truncate">{req.title}</span>}
                </div>
                <ul className="mt-1 space-y-1">
                  {req.checks.map((c, j) => (
                    <li key={j} className="pl-5">
                      <div className="flex items-center gap-1.5 text-[11.5px]">
                        {STATUS_ICON[c.status]}
                        <button onClick={() => onJumpLine(c.line)} className="font-mono text-slate-300 hover:underline truncate text-left">
                          {c.label}
                        </button>
                        {c.waived_by && <Badge tone="amber">waived</Badge>}
                      </div>
                      {c.status !== 'pass' && c.summary && <div className="text-[11px] text-slate-400 pl-5">{c.summary}</div>}
                      {c.findings.slice(0, 8).map((f, k) => (
                        <div key={k} className="text-[11px] font-mono text-rose-200/90 pl-5 truncate">
                          {f.file}
                          {f.line ? `:${f.line}` : ''} — {f.message}
                        </div>
                      ))}
                      {c.status === 'fail' && c.hint && <div className="text-[11px] text-indigo-200/80 pl-5">hint: {c.hint}</div>}
                      {c.status === 'fail' &&
                        c.adrs?.map((a) => (
                          <div key={a.id} className="text-[11px] pl-5 text-violet-200/90">
                            {a.id}: {a.rationale}
                            {a.rejected?.length ? (
                              <span className="text-rose-200/80"> · {tx('却下済み', 'rejected')}: {a.rejected.map((x) => x.slug).join(', ')}</span>
                            ) : null}
                          </div>
                        ))}
                    </li>
                  ))}
                </ul>
              </Card>
            ))}
            {run!.skipped_exec.length > 0 && (
              <div className="text-[11px] text-slate-500">
                {tx('スキップした実行系チェック', 'Skipped exec checks')}: {run!.skipped_exec.length}
                <ul className="mt-1 font-mono text-slate-600">
                  {run!.skipped_exec.slice(0, 10).map((s) => (
                    <li key={s} className="truncate">
                      {s}
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </div>
        )}
      </section>

      <section>
        <SectionTitle>
          <span className="inline-flex items-center gap-1.5">
            <FileSearch className="w-3.5 h-3.5" /> {tx('ファイル編集契約（meta contract）', 'File edit contract (meta contract)')}
          </span>
        </SectionTitle>
        <p className="text-[11px] text-slate-500 mb-2">
          {tx(
            'エージェントがそのファイルを編集する前に受け取る、境界・ロック・統治 ADR・検証コマンドの要約です。',
            'What a coding agent receives before editing the file: boundaries, locks, governing ADRs and the verify command.',
          )}
        </p>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void loadContract(file);
          }}
          className="flex gap-1.5"
        >
          <input
            list="spec-source-files"
            value={file}
            onChange={(e) => setFile(e.target.value)}
            placeholder="src/payments/charge.ts"
            className="flex-1 bg-[#0f1522] border border-[#25304a] rounded-md px-2 py-1 text-[12px] font-mono text-slate-100 outline-none focus:border-indigo-500"
          />
          <datalist id="spec-source-files">
            {sources.map((s) => (
              <option key={s} value={s} />
            ))}
          </datalist>
          <button
            type="submit"
            disabled={!canRun || !path || loadingContract}
            className="px-2.5 py-1 rounded-md bg-[#172036] hover:bg-[#1e2944] border border-[#283657] text-[11.5px] text-indigo-100 disabled:opacity-40"
          >
            {loadingContract ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : tx('表示', 'Show')}
          </button>
        </form>
        {contract && (
          <Card className="mt-2 p-2.5 text-[11.5px] space-y-1.5">
            <div className="flex items-center gap-2">
              <span className="font-mono text-slate-100">{contract.file}</span>
              {!contract.exists && <Badge tone="amber">{tx('未作成', 'not found')}</Badge>}
              {contract.protected && <Badge tone="rose">protected</Badge>}
              {contract.owner && <Badge tone="indigo">{contract.owner}</Badge>}
              {contract.layer && <Badge tone="slate">layer {contract.layer[1]}</Badge>}
            </div>
            {contract.owner_doc && <div className="text-slate-400">{contract.owner_doc}</div>}
            {contract.uses.length > 0 && (
              <div>
                <span className="text-slate-500">{tx('依存してよい', 'May use')}: </span>
                <span className="font-mono text-slate-200">{contract.uses.join(', ')}</span>
              </div>
            )}
            {contract.must_not_import.length > 0 && (
              <div>
                <div className="text-slate-500">{tx('import 禁止', 'Must not import')}</div>
                {contract.must_not_import.map((m, i) => (
                  <div key={i} className="font-mono text-rose-200 pl-2">
                    {m.target} <span className="text-slate-500">via {m.source}</span>
                    {m.adrs?.length ? <span className="text-violet-300"> per {m.adrs.join(', ')}</span> : null}
                    {m.reason && <span className="font-sans text-slate-400"> — {m.reason}</span>}
                  </div>
                ))}
              </div>
            )}
            {contract.locked_anchors.length > 0 && (
              <div>
                <div className="text-slate-500">{tx('ロック済みシグネチャ・区間', 'Locked signatures & sections')}</div>
                {contract.locked_anchors.map((l, i) => (
                  <div key={i} className="font-mono pl-2 text-slate-200">
                    <Badge tone={l.status === 'matched' ? 'green' : l.status === 'unlocked' ? 'slate' : 'rose'}>{l.status}</Badge> {l.kind} {l.name}
                    {l.line ? ` (line ${l.line})` : ''}
                  </div>
                ))}
              </div>
            )}
            {contract.adrs.map((a) => (
              <div key={a.id} className="pl-2 border-l-2 border-violet-500/40">
                <div className="text-violet-200 font-mono">
                  {a.id} <span className="font-sans text-slate-200">{a.title}</span>
                </div>
                {a.rationale && <div className="text-slate-400">{a.rationale}</div>}
                {a.rejected?.map((x) => (
                  <div key={x.slug} className="text-rose-200/90">
                    ✕ {x.slug}: <span className="text-slate-400">{x.reason}</span>
                  </div>
                ))}
              </div>
            ))}
            {contract.rules.length > 0 && (
              <ul className="list-disc pl-5 text-slate-300">
                {contract.rules.map((x) => (
                  <li key={x}>{x}</li>
                ))}
              </ul>
            )}
            <div className="font-mono text-[11px] text-cyan-200 bg-[#0a0e16] rounded px-2 py-1">$ {contract.verify_command}</div>
          </Card>
        )}
      </section>

      <section>
        <SectionTitle>
          <span className="inline-flex items-center gap-1.5">
            <PlugZap className="w-3.5 h-3.5" /> {tx('Claude Code ハーネスへ配線', 'Wire into the Claude Code harness')}
          </span>
        </SectionTitle>
        <p className="text-[11px] text-slate-500 mb-2 leading-relaxed">
          {tx(
            '.claude/settings.json に PreToolUse ガード（保護ファイルの改ざんを事前にブロック）と Stop ゲート（Gate 不合格ならエージェントを止めずに作業を続けさせる）を追加します。適用前に差分を確認できます。',
            'Adds a PreToolUse guard (blocks edits to protected files) and a Stop gate (keeps the agent working until the gate passes) to .claude/settings.json. You review the diff before applying.',
          )}
        </p>
        <button
          onClick={onInstallHooks}
          disabled={!path}
          className="px-2.5 py-1 rounded-md bg-[#172036] hover:bg-[#1e2944] border border-[#283657] text-[11.5px] text-indigo-100 disabled:opacity-40 inline-flex items-center gap-1.5"
        >
          <PlugZap className="w-3.5 h-3.5" /> {tx('フック配線の差分を作成', 'Create hook wiring diff')}
        </button>
      </section>
    </div>
  );
}
