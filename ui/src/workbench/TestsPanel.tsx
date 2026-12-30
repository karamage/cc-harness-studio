import { useMemo } from 'react';
import { AlertTriangle, CheckCircle2, CircleDashed, Loader2, Play, RotateCcw, Settings2, XCircle } from 'lucide-react';
import { useL } from '../i18n/useL';
import { type CaseStatus, countBy, outcomeLabel, sortCases, type TestCaseReport } from './harnessTests';
import { openInEditor } from './open';
import { isDirty, useWorkbench } from './store';
import type { HarnessTests } from './useHarnessTests';

export function TestsPanel({ tests }: { tests: HarnessTests }) {
  const L = useL();
  const { report, error, running, run } = tests;
  const cases = useMemo(() => sortCases(report?.cases ?? []), [report]);
  const n = countBy(cases);
  // 結果は保存済みの内容で決まる。下書きの影響だと誤解されないように知らせる
  const drafts = useWorkbench((s) => Object.values(s.docs).some((d) => isDirty(d) && /^\.(claude\/settings\.json$|harness\/|claude\/hooks\/)/.test(d.path)));

  if (error || !report) {
    return (
      <div role={error ? 'alert' : undefined} className="grid h-full place-items-center px-6 text-center text-xs text-slate-400">
        {error || L('調べています…', 'Checking…')}
      </div>
    );
  }
  if (!cases.length && !report.errors.length) {
    return (
      <div className="grid h-full place-items-center px-6 text-center text-xs leading-relaxed text-slate-400">
        {L(
          'テストはまだありません。ガードレール画面のテストベンチで操作を試し、「テストとして保存」を押すとここに並びます。',
          'No tests yet. Try an action in the Guardrails testbench and choose “Save as test” to add one.',
        )}
      </div>
    );
  }
  return (
    <div className="flex h-full flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2 text-xs">
        <span role="status" className="flex flex-wrap gap-x-3 tabular-nums">
          {report.errors.length > 0 && <span className="text-rose-300">{L(`読み込み失敗 ${report.errors.length}`, `${report.errors.length} unreadable`)}</span>}
          <span className={n.failed ? 'text-rose-300' : 'text-slate-400'}>{L(`失敗 ${n.failed}`, `${n.failed} failed`)}</span>
          {n.undetermined > 0 && <span className="text-amber-300">{L(`判定不能 ${n.undetermined}`, `${n.undetermined} undetermined`)}</span>}
          {n.not_run > 0 && <span className="text-slate-300">{L(`未実行 ${n.not_run}`, `${n.not_run} not run`)}</span>}
          <span className={n.passed ? 'text-emerald-300' : 'text-slate-400'}>{L(`合格 ${n.passed}`, `${n.passed} passed`)}</span>
        </span>
        <span className="min-w-0 flex-1 truncate text-slate-500">
          {drafts
            ? L('保存済みの内容で判定しています。適用していない編集は含みません。', 'Based on saved files. Edits you have not applied are not included.')
            : L('Hook だけの結果です。permissions による許可・拒否は含みません。', 'Hooks only. Permission rules are not included.')}
        </span>
        <button
          type="button"
          disabled={running || !cases.length}
          onClick={() => run()}
          title={L('呼ばれる Hook のコマンドを、このリポジトリで実際に実行します', 'Runs the matching hook commands in this repository')}
          className="flex h-7 items-center gap-1.5 rounded-md bg-indigo-600 px-3 font-medium text-white hover:bg-indigo-500 disabled:opacity-40"
        >
          {running ? <Loader2 className="h-3 w-3 animate-spin" /> : <Play className="h-3 w-3" />}
          {running ? L('実行中', 'Running') : L('すべて実行', 'Run all')}
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto border-t border-line pb-2">
        {report.errors.map((e) => (
          <button
            key={e.path}
            type="button"
            onClick={() => openInEditor(e.path)}
            className="flex w-full items-start gap-2 px-3 py-1.5 text-left text-xs hover:bg-hover"
          >
            <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-400" />
            <span className="min-w-0">
              <span className="text-slate-100">{L(`${e.path} を読めません`, `Cannot read ${e.path}`)}</span>
              <span className="block break-words text-[11px] text-slate-400">{e.message}</span>
            </span>
          </button>
        ))}
        {cases.map((c) => (
          <Row key={c.id} c={c} settingsPath={report.settings_path} running={running} onRun={() => run([c.id])} />
        ))}
      </div>
    </div>
  );
}

export const STATUS_ICON: Record<CaseStatus, { icon: typeof XCircle; color: string; ja: string; en: string }> = {
  passed: { icon: CheckCircle2, color: 'text-emerald-400', ja: '合格', en: 'Passed' },
  failed: { icon: XCircle, color: 'text-rose-400', ja: '失敗', en: 'Failed' },
  not_run: { icon: CircleDashed, color: 'text-slate-400', ja: '未実行', en: 'Not run' },
  undetermined: { icon: AlertTriangle, color: 'text-amber-400', ja: '判定不能', en: 'Undetermined' },
};

function Row({ c, settingsPath, running, onRun }: { c: TestCaseReport; settingsPath: string; running: boolean; onRun: () => void }) {
  const L = useL();
  const { icon: Icon, color, ja, en } = STATUS_ICON[c.status];
  const { given } = c;
  const subject = [given.tool ?? given.agent ?? given.source, given.target ?? given.command ?? given.prompt].filter(Boolean).join(' ');
  // 結果が照合だけで決まるケースは、実行しても変わらない
  const runnable = c.matching.status === 'matched' && c.expect.result !== 'not_matched';
  const output = c.status === 'failed' ? c.executions.map((e) => (e.stderr || e.stdout).trim()).filter(Boolean).join('\n') : '';
  const action = 'flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-slate-300 hover:bg-line-strong hover:text-slate-100 disabled:opacity-40';
  return (
    <div className="px-3 py-1.5 text-xs hover:bg-hover/60">
      <div className="flex items-center gap-2">
        <Icon role="img" aria-label={L(ja, en)} className={`h-3.5 w-3.5 shrink-0 ${color}`} />
        <button
          type="button"
          title={`${c.path}:${c.line}`}
          onClick={() => openInEditor(c.path, c.line)}
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
        >
          <span className="truncate text-slate-100">{c.name}</span>
          <span className="hidden min-w-0 flex-1 truncate text-slate-500 lg:block">
            {given.stage} {subject}
          </span>
        </button>
        <span className="shrink-0 text-slate-400">
          {L('期待', 'Expected')} {outcomeLabel(c.expect.result, L)}
          {c.actual && c.status !== 'passed' && (
            <span className="text-rose-300">
              {' → '}
              {outcomeLabel(c.actual, L)}
            </span>
          )}
        </span>
        {c.matching.line && (
          <button type="button" onClick={() => openInEditor(settingsPath, c.matching.line)} title={`${settingsPath}:${c.matching.line}`} className={action}>
            <Settings2 className="h-3 w-3" />
            {L('設定の該当行へ', 'Go to setting')}
          </button>
        )}
        {runnable && (
          <button type="button" disabled={running} onClick={onRun} className={action}>
            {c.executions.length ? <RotateCcw className="h-3 w-3" /> : <Play className="h-3 w-3" />}
            {c.executions.length ? L('再実行', 'Run again') : L('実行', 'Run')}
          </button>
        )}
      </div>
      {(c.status === 'failed' || c.status === 'undetermined') && (
        <div className="ml-[22px] mt-0.5 text-[11px] text-slate-300">
          {c.reason}
          {output && output !== c.reason && <pre className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap break-words text-slate-400">{output}</pre>}
        </div>
      )}
    </div>
  );
}
