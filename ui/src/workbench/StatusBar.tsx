import type { ReactNode } from 'react';
import { AlertTriangle, CheckCircle2, GitBranch, Loader2, PanelBottom, Sparkles, WifiOff, XCircle } from 'lucide-react';
import { useL } from '../i18n/useL';
import type { HarnessGraph } from '../types';
import { KEYS, label } from './keys';
import { cursorSignal } from './signal';
import { isDirty, useWorkbench } from './store';
import type { Problem } from './types';

export function StatusBar({
  graph,
  problems,
  busy,
  connected,
  inEditor,
  aiAvailable,
  score,
  onProblems,
  onChanges,
  onContext,
  onDoctor,
  onChat,
  onPanel,
}: {
  graph: HarnessGraph | null;
  problems: Problem[];
  busy: boolean;
  connected: boolean;
  inEditor: boolean;
  aiAvailable: boolean;
  score: number | null | undefined;
  onProblems: () => void;
  onChanges: () => void;
  onContext: () => void;
  onDoctor: () => void;
  onChat: () => void;
  onPanel: () => void;
}) {
  const L = useL();
  const cursor = cursorSignal.use();
  const dirty = useWorkbench((s) => Object.values(s.docs).filter(isDirty).length);
  const errors = problems.filter((p) => p.severity === 'error').length;
  const warnings = problems.filter((p) => p.severity === 'warning').length;
  const pct = graph ? Math.round((graph.always_on_tokens / Math.max(1, graph.token_budget)) * 100) : 0;
  return (
    <footer className="no-print flex h-6 shrink-0 select-none items-center border-t border-line bg-panel px-1 text-[11px] text-slate-400">
      {!connected && (
        <span className="flex items-center gap-1 px-2 text-amber-300" role="status" title={L('再接続しています。外部での変更はまだ反映されません', 'Reconnecting. Outside changes are not shown yet')}>
          <WifiOff className="h-3 w-3" />
          {L('切断', 'Offline')}
        </span>
      )}
      {graph?.git_branch && (
        <span className="flex max-w-52 items-center gap-1 px-2" title={graph.git_branch}>
          <GitBranch className="h-3 w-3 shrink-0" />
          <span className="truncate">{graph.git_branch}</span>
        </span>
      )}
      <Item onClick={onProblems} title={L('問題の一覧', 'Problems') + ` (${label(KEYS.problems)})`}>
        {errors + warnings === 0 ? (
          <>
            <CheckCircle2 className="h-3 w-3 text-emerald-400" />
            {L('問題なし', 'No problems')}
          </>
        ) : (
          <>
            <XCircle className={`h-3 w-3 ${errors ? 'text-rose-400' : ''}`} />
            <span className="tabular-nums">{errors}</span>
            <AlertTriangle className={`h-3 w-3 ${warnings ? 'text-amber-400' : ''}`} />
            <span className="tabular-nums">{warnings}</span>
          </>
        )}
      </Item>
      {dirty > 0 && (
        <Item onClick={onChanges} title={L('まだ書き込んでいない変更', 'Changes not written yet')}>
          <span className="h-1.5 w-1.5 rounded-full bg-indigo-400" />
          {L(`未適用 ${dirty} 件`, `${dirty} not applied`)}
        </Item>
      )}
      {busy && (
        <span className="flex items-center gap-1 px-2" role="status">
          <Loader2 className="h-3 w-3 animate-spin" />
          {L('調べています', 'Checking')}
        </span>
      )}
      <span className="flex-1" />
      {inEditor && cursor && (
        <span className="px-2 tabular-nums">
          {L(`${cursor.line} 行 ${cursor.col} 列`, `Ln ${cursor.line}, Col ${cursor.col}`)}
          {cursor.selected > 0 && L(` (${cursor.selected} 文字選択)`, ` (${cursor.selected} selected)`)}
        </span>
      )}
      {graph && (
        <Item onClick={onContext} title={L('毎回読み込まれる指示のトークン数と予算', 'Always-on context tokens and budget')}>
          <span className={`tabular-nums ${pct > 90 ? 'text-rose-300' : pct > 70 ? 'text-amber-300' : ''}`}>
            {L('常時', 'Always-on')} {graph.always_on_tokens.toLocaleString()} / {graph.token_budget.toLocaleString()} tokens
          </span>
        </Item>
      )}
      {typeof score === 'number' && (
        <Item onClick={onDoctor} title={L('Harness Doctor の評価', 'Harness Doctor score')}>
          <span className={`tabular-nums ${score >= 85 ? 'text-emerald-300' : ''}`}>Doctor {score}%</span>
        </Item>
      )}
      <Item onClick={onChat} title={`${L('AI パネル', 'AI panel')} (${label(KEYS.chat)})`}>
        <Sparkles className={`h-3 w-3 ${aiAvailable ? 'text-indigo-300' : ''}`} />
        {aiAvailable ? 'AI' : L('AI 未接続', 'AI unavailable')}
      </Item>
      <Item onClick={onPanel} title={`${L('下のパネル', 'Bottom panel')} (${label(KEYS.panel)})`}>
        <PanelBottom className="h-3 w-3" />
      </Item>
    </footer>
  );
}

function Item({ onClick, title, children }: { onClick: () => void; title: string; children: ReactNode }) {
  return (
    <button type="button" title={title} aria-label={title} onClick={onClick} className="flex h-full items-center gap-1 whitespace-nowrap px-2 hover:bg-hover hover:text-slate-100">
      {children}
    </button>
  );
}
