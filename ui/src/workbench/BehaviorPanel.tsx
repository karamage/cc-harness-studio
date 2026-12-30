import { type ReactNode, useMemo } from 'react';
import { AlertTriangle, ArrowRight, Loader2, Play, RotateCcw, Settings2, XCircle } from 'lucide-react';
import { useL } from '../i18n/useL';
import { type AgentTools, type BehaviorDiff, type CaseDiff, direction, knownOutcome, sortDiffs, summarize } from './behavior';
import { outcomeLabel, type TestCaseReport } from './harnessTests';
import { openInEditor } from './open';
import { workbench } from './store';
import { STATUS_ICON } from './TestsPanel';
import type { BehaviorState } from './useBehaviorDiff';
import { openSkillLab } from './useSkillLab';

type L = (ja: string, en: string) => string;

/** 保存済みの内容と、変更案を適用した内容で、同じテストの結果や読み込む指示を比べる。 */
export function BehaviorPanel({ state, partial }: { state: BehaviorState; partial: boolean }) {
  const L = useL();
  const { diff, error, stale, running, run } = state;
  const cases = useMemo(() => sortDiffs(diff?.cases ?? []), [diff]);
  if (!diff) {
    return (
      <div role={error ? 'alert' : 'status'} className="grid h-full flex-1 place-items-center whitespace-pre-wrap px-6 text-center text-xs text-slate-400">
        {error || L('比べています…', 'Comparing…')}
      </div>
    );
  }
  const n = summarize(diff);
  const runnable = diff.cases.some((c) => isRunnable(c));
  const quiet = !diff.contexts.length && !diff.skills.length && !diff.agents.length && !diff.permissions.length;
  return (
    <div className="@container flex min-w-0 flex-1 flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 px-3 py-1.5 text-xs">
        <span role="status" className="flex flex-wrap gap-x-3 tabular-nums">
          <span className={n.changed ? 'text-amber-200' : 'text-slate-400'}>{L(`変わる ${n.changed}`, `${n.changed} changed`)}</span>
          {n.opens > 0 && <span className="text-rose-300">{L(`新たに通る ${n.opens}`, `${n.opens} now allowed`)}</span>}
          {n.stops > 0 && <span className="text-sky-300">{L(`新たに止まる ${n.stops}`, `${n.stops} now stopped`)}</span>}
          {n.failed > 0 && <span className="text-rose-300">{L(`失敗 ${n.failed}`, `${n.failed} failed`)}</span>}
          {n.undetermined > 0 && <span className="text-amber-300">{L(`判定不能 ${n.undetermined}`, `${n.undetermined} undetermined`)}</span>}
          {n.not_run > 0 && <span className="text-slate-300">{L(`未実行 ${n.not_run}`, `${n.not_run} not run`)}</span>}
          <span className="text-slate-400">{L(`変わらない ${n.unchanged}`, `${n.unchanged} unchanged`)}</span>
        </span>
        {error ? (
          <span role="alert" className="min-w-0 flex-1 truncate text-rose-300" title={error}>
            {error}
          </span>
        ) : (
          <span className="min-w-0 flex-1 truncate text-slate-500">
            {stale
              ? L('選んだ内容で比べ直しています…', 'Comparing your selection…')
              : partial
                ? L('選んだ変更だけを適用したときの結果です。permissions による許可・拒否は含みません。', 'Results for the selected changes only. Permission rules are not included.')
                : L('テストの結果は Hook だけのものです。permissions による許可・拒否は含みません。', 'Test results cover hooks only, not permission rules.')}
          </span>
        )}
        <button
          type="button"
          disabled={running || stale || !runnable}
          onClick={() => run()}
          title={L(
            '変更の前後で呼ばれる Hook のコマンドを、このリポジトリの一時的な写しの中で実際に実行します',
            'Runs the matching hook commands, before and after the change, in temporary copies of this repository',
          )}
          className="flex h-7 items-center gap-1.5 rounded-md bg-indigo-600 px-3 font-medium text-white hover:bg-indigo-500 disabled:opacity-40"
        >
          {running ? <Loader2 className="h-3 w-3 animate-spin" /> : <Play className="h-3 w-3" />}
          {running ? L('実行中', 'Running') : L('Hook を実行して比べる', 'Run hooks and compare')}
        </button>
      </div>
      <div aria-busy={stale} className={`min-h-0 flex-1 overflow-y-auto border-t border-line pb-3 ${stale ? 'opacity-50' : ''}`}>
        {diff.errors.map((e) => (
          <Notice key={`${e.in_draft} ${e.path}`} error>
            {e.in_draft ? L(`適用後の ${e.path} を読めません`, `Cannot read ${e.path} after the change`) : L(`保存済みの ${e.path} を読めません`, `Cannot read the saved ${e.path}`)}: {e.message}
          </Notice>
        ))}
        {diff.dropped_tests.length > 0 && (
          <Notice>
            {L('この変更で、次のテストが無くなるか、条件が書き換わります: ', 'This change removes or rewrites these tests: ')}
            {diff.dropped_tests.join(L('、', ', '))}
          </Notice>
        )}
        {cases.length > 0 ? (
          <table className="w-full table-fixed text-left text-xs">
            <thead className="text-[11px] text-slate-500">
              <tr>
                <th className="py-1 pl-3 font-normal">{L('テスト', 'Test')}</th>
                <th className="w-24 py-1 font-normal @2xl:w-36">{L('保存済み', 'Saved')}</th>
                <th className="w-24 py-1 font-normal @2xl:w-36">{L('適用後', 'After')}</th>
                <th className="w-20 py-1 pr-3 font-normal @2xl:w-52">
                  <span className="sr-only">{L('操作', 'Actions')}</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {cases.map((c) => (
                <CaseRow key={c.id} c={c} diff={diff} busy={running || stale} onRun={() => run([c.id])} state={state} />
              ))}
            </tbody>
          </table>
        ) : (
          diff.errors.length === 0 && (
            <p className="px-3 py-2 text-xs leading-relaxed text-slate-400">
              {L(
                'Hook の結果を比べるテストがありません。守りたい操作は、ガードレール画面のテストベンチから「テストとして保存」で追加できます。',
                'There are no tests to compare hook results with. Add one from the Guardrails testbench with “Save as test”.',
              )}
            </p>
          )
        )}
        <Static diff={diff} />
        {quiet && (
          <p className="px-3 pt-2 text-[11px] text-slate-500">
            {L('読み込む指示書、Skill の選択条件、サブエージェントのツール、permissions は変わりません。', 'Loaded instructions, skill triggers, subagent tools and permissions do not change.')}
          </p>
        )}
      </div>
    </div>
  );
}

function Notice({ children, error }: { children: ReactNode; error?: boolean }) {
  const Icon = error ? XCircle : AlertTriangle;
  return (
    <div className={`flex items-start gap-2 border-b px-3 py-1.5 text-xs ${error ? 'border-rose-400/20 bg-rose-400/10 text-rose-200' : 'border-amber-400/20 bg-amber-400/10 text-amber-200'}`}>
      <Icon className="mt-0.5 h-3 w-3 shrink-0" />
      <span className="min-w-0 break-words">{children}</span>
    </div>
  );
}

/** 結果が照合だけで決まるケースは、実行しても変わらない。 */
const isRunnable = (c: CaseDiff) => [c.before, c.after].some((r) => r.matching.status === 'matched' && r.expect.result !== 'not_matched');

function resultLabel(c: TestCaseReport, L: L): string {
  const o = knownOutcome(c);
  if (o) return outcomeLabel(o, L);
  if (c.matching.status === 'undetermined') return L('判定不能', 'Undetermined');
  return c.expect.result === 'not_matched' ? L('呼ばれる', 'Called') : L('呼ばれる（未実行）', 'Called (not run)');
}

function CaseRow({ c, diff, busy, onRun, state }: { c: CaseDiff; diff: BehaviorDiff; busy: boolean; onRun: () => void; state: BehaviorState }) {
  const L = useL();
  const { before, after } = c;
  const { icon: Icon, color, ja, en } = STATUS_ICON[after.status];
  const { given } = after;
  const subject = [given.tool ?? given.agent ?? given.source, given.target ?? given.command ?? given.prompt].filter(Boolean).join(' ');
  const changed = c.change === 'changed';
  const dir = direction(c);
  const explain = changed || after.status === 'failed' || c.change === 'undetermined';
  const ran = before.executions.length + after.executions.length > 0;
  const runLabel = ran ? L('このケースを再実行', 'Run again') : L('このケースを実行', 'Run this case');
  const output = after.status === 'failed' ? after.executions.map((e) => (e.stderr || e.stdout).trim()).filter(Boolean).join('\n') : '';
  const action = 'flex shrink-0 items-center gap-1 whitespace-nowrap rounded px-1.5 py-0.5 text-slate-300 hover:bg-line-strong hover:text-slate-100 disabled:opacity-40';

  const openSetting = () => {
    const change = state.plan?.changes.find((x) => x.rel_path === diff.settings_path);
    // エディタに出るのが変更後の内容のときだけ、変更後の行番号を使う
    const editor = workbench.get().docs[diff.settings_path]?.content;
    const showsAfter = !change || editor === change.new_content;
    openInEditor(diff.settings_path, (showsAfter ? after : before).matching.line);
  };

  return (
    <tr className={`align-top ${changed ? 'bg-amber-400/5' : ''} hover:bg-hover/60`}>
      <td className="py-1.5 pl-3 pr-3">
        <div className="flex items-start gap-2">
          <Icon role="img" aria-label={L(ja, en)} className={`mt-0.5 h-3.5 w-3.5 shrink-0 ${color}`} />
          <div className="min-w-0 flex-1">
            <button type="button" title={`${after.path}:${after.line}`} onClick={() => openInEditor(after.path, after.line)} className="block max-w-full truncate text-left text-slate-100 hover:underline">
              {after.name}
            </button>
            <div className="truncate text-[11px] text-slate-500" title={subject}>
              {given.stage} {subject}
            </div>
            {explain && (
              <div className="mt-0.5 break-words text-[11px] text-slate-300">
                {after.status === 'failed' && <span className="text-rose-300">{L(`期待は「${outcomeLabel(after.expect.result, L)}」。`, `Expected ${outcomeLabel(after.expect.result, L)}. `)}</span>}
                {!changed && after.status === 'failed' && before.status === 'failed' && L('変更前から失敗しています。', 'It already fails before this change. ')}
                {after.reason}
                {output && output !== after.reason && <pre className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap text-slate-400">{output}</pre>}
              </div>
            )}
          </div>
        </div>
      </td>
      <td className="py-1.5 pr-2 text-slate-400">{resultLabel(before, L)}</td>
      <td className="py-1.5 pr-2">
        <span className={changed ? 'font-medium text-amber-200' : 'text-slate-400'}>{resultLabel(after, L)}</span>
        {dir && <span className={`block text-[11px] ${dir === 'opens' ? 'text-rose-300' : 'text-sky-300'}`}>{dir === 'opens' ? L('新たに通る', 'Now allowed') : L('新たに止まる', 'Now stopped')}</span>}
      </td>
      <td className="py-1 pr-3">
        <div className="flex justify-end gap-1">
          {(after.matching.line ?? before.matching.line) && (
            <button type="button" title={L('設定の該当行へ', 'Go to setting')} aria-label={L('設定の該当行へ', 'Go to setting')} onClick={openSetting} className={action}>
              <Settings2 className="h-3 w-3" />
              <span className="hidden @2xl:inline">{L('設定の該当行へ', 'Go to setting')}</span>
            </button>
          )}
          {isRunnable(c) && (
            <button type="button" title={runLabel} aria-label={runLabel} disabled={busy} onClick={onRun} className={action}>
              {ran ? <RotateCcw className="h-3 w-3" /> : <Play className="h-3 w-3" />}
              <span className="hidden @2xl:inline">{runLabel}</span>
            </button>
          )}
        </div>
      </td>
    </tr>
  );
}

/** Hook 以外の違い。設定と指示書を読むだけで分かるもの。 */
function Static({ diff }: { diff: BehaviorDiff }) {
  const L = useL();
  const tokens = (v: number | null) => (v === null ? L('なし', 'none') : v.toLocaleString());
  const list = { deny: L('拒否', 'deny'), ask: L('確認', 'ask'), allow: L('許可', 'allow') };
  return (
    <>
      {diff.permissions.length > 0 && (
        <Section title="permissions">
          {diff.permissions.map((p) => (
            <Row key={`${p.list} ${p.rule} ${p.added}`} name={p.rule} path={diff.settings_path}>
              {/* 拒否・確認が減ることと、許可が増えることは、どちらも制限を緩める */}
              <span className={(p.list === 'allow') === p.added ? 'text-rose-300' : 'text-sky-300'}>
                {p.added ? L(`${list[p.list]}に追加`, `added to ${list[p.list]}`) : L(`${list[p.list]}から削除`, `removed from ${list[p.list]}`)}
              </span>
            </Row>
          ))}
        </Section>
      )}
      {diff.agents.length > 0 && (
        <Section title={L('サブエージェントのツール', 'Subagent tools')}>
          {diff.agents.map((a) => (
            <Row key={a.path} name={a.name} path={a.path}>
              <Tools t={a.before} other={a.after} />
              <ArrowRight className="h-3 w-3 shrink-0 text-slate-500" />
              <Tools t={a.after} other={a.before} after />
            </Row>
          ))}
        </Section>
      )}
      {diff.skills.length > 0 && (
        <Section title={L('Skill の選択条件', 'Skill triggers')}>
          {diff.skills.map((s) => (
            <Row key={s.path} name={s.name} path={s.path}>
              {!s.before || !s.after ? (
                <span className="text-slate-300">
                  {s.after ? L('追加', 'Added') : L('削除', 'Removed')}: {(s.after ?? s.before)?.description}
                </span>
              ) : (
                <span className="min-w-0 text-slate-300">
                  {s.before.auto !== s.after.auto && (
                    <span className="block text-amber-200">{s.after.auto ? L('自動で選ばれるようになります', 'Can now be chosen automatically') : L('自動では選ばれなくなります', 'No longer chosen automatically')}</span>
                  )}
                  {s.before.description !== s.after.description && (
                    <>
                      <span className="block text-slate-500">{s.before.description || L('説明なし', 'No description')}</span>
                      <span className="block">{s.after.description || L('説明なし', 'No description')}</span>
                    </>
                  )}
                  <button type="button" onClick={() => openSkillLab(s.path)} className="mt-0.5 text-indigo-300 hover:text-indigo-200">
                    {L('依頼文で試す', 'Try with requests')}
                  </button>
                </span>
              )}
            </Row>
          ))}
        </Section>
      )}
      {diff.contexts.length > 0 && (
        <Section title={L('読み込む指示書（推定トークン数）', 'Loaded instructions (estimated tokens)')}>
          {diff.contexts.map((c) => {
            const delta = c.after - c.before;
            return (
              <Row key={c.scopes.join()} name={c.scopes.length ? c.scopes.join(L('、', ', ')) : L('常に読み込む分', 'Always loaded')}>
                <span className="min-w-0">
                  <span className="tabular-nums text-slate-200">
                    {c.before.toLocaleString()} → {c.after.toLocaleString()}{' '}
                    {delta !== 0 && (
                      <span className={delta > 0 ? 'text-amber-300' : 'text-emerald-300'}>
                        ({delta > 0 ? '+' : '−'}
                        {Math.abs(delta).toLocaleString()})
                      </span>
                    )}
                  </span>
                  {c.layers.map((l) => (
                    <span key={l.path} className="block break-words text-[11px] tabular-nums text-slate-500">
                      {l.path} {tokens(l.before)} → {tokens(l.after)}
                    </span>
                  ))}
                </span>
              </Row>
            );
          })}
        </Section>
      )}
    </>
  );
}

function Tools({ t, other, after }: { t: AgentTools | null; other: AgentTools | null; after?: boolean }) {
  const L = useL();
  if (!t) return <span className="text-slate-400">{L('なし', 'none')}</span>;
  const mark = after ? 'text-amber-200' : 'text-slate-400';
  return (
    <span className="min-w-0 break-words text-slate-300">
      {t.tools === null ? (
        <span className={other && other.tools !== null ? mark : ''}>{L('制限なし', 'Unrestricted')}</span>
      ) : t.tools.length === 0 ? (
        L('ツールなし', 'No tools')
      ) : (
        t.tools.map((x, i) => (
          <span key={x}>
            {i > 0 && ', '}
            <span className={other?.tools && !other.tools.includes(x) ? mark : ''}>{x}</span>
          </span>
        ))
      )}
      {t.disallowed.length > 0 && <span className="text-slate-500"> {L(`（禁止: ${t.disallowed.join(', ')}）`, `(disallowed: ${t.disallowed.join(', ')})`)}</span>}
    </span>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-3">
      <h3 className="px-3 pb-1 text-[11px] font-medium text-slate-400">{title}</h3>
      {children}
    </section>
  );
}

function Row({ name, path, children }: { name: string; path?: string; children: ReactNode }) {
  return (
    <div className="flex items-start gap-3 px-3 py-1 text-xs hover:bg-hover/60">
      <span className="w-32 shrink-0 break-words text-slate-100 @2xl:w-56" title={path}>
        {name}
      </span>
      <span className="flex min-w-0 flex-1 items-center gap-2">{children}</span>
    </div>
  );
}
