import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Action as CmAction, Diagnostic as CmDiagnostic } from '@codemirror/lint';
import {
  AlertCircle,
  AlertTriangle,
  Boxes,
  Braces,
  ChevronDown,
  ChevronRight,
  CircleCheck,
  FileCode2,
  FilePlus2,
  FileOutput,
  GitFork,
  Loader2,
  PanelBottom,
  Save,
  ShieldCheck,
  Sigma,
  Sparkles,
  Table2,
  WandSparkles,
  X,
} from 'lucide-react';
import { SpecEditor, type SpecEditorHandle } from '../spec/SpecEditor';
import { specApi } from '../spec/api';
import { BLOCK_SNIPPETS, proofMarksOf, type ProofMark } from '../spec/metaLanguage';
import { insertFirstMatch } from '../spec/tableModel';
import type {
  OutlineKind,
  OutlineNode,
  ProofView,
  SpecAnalysis,
  SpecDiagnostic,
  SpecFileInfo,
  SpecRange,
  SpecTemplate,
} from '../spec/types';
import { ProofPanel } from '../spec/panels/ProofPanel';
import { MachinePanel } from '../spec/panels/MachinePanel';
import { TablePanel } from '../spec/panels/TablePanel';
import { ArchitecturePanel } from '../spec/panels/ArchitecturePanel';
import { GatePanel } from '../spec/panels/GatePanel';
import { ExportPanel } from '../spec/panels/ExportPanel';
import { Badge, useTx } from '../spec/ui';
import type { TransactionPlan } from '../types';

type RightTab = 'proof' | 'machines' | 'tables' | 'arch' | 'gate' | 'export';
const RIGHT_TABS: RightTab[] = ['proof', 'machines', 'tables', 'arch', 'gate', 'export'];

interface Props {
  active: boolean;
  repoRoot: string;
  focusTarget?: { path: string; line?: number | null; nonce: number } | null;
  onStagePlan: (plan: TransactionPlan) => void;
  notify: (kind: 'ok' | 'err', text: string) => void;
}

const KIND_STYLE: Partial<Record<OutlineKind, { icon: string; cls: string }>> = {
  spec: { icon: '§', cls: 'text-indigo-300' },
  type: { icon: 'T', cls: 'text-teal-300' },
  fn: { icon: 'ƒ', cls: 'text-sky-300' },
  law: { icon: '∀', cls: 'text-cyan-300' },
  decision: { icon: '▦', cls: 'text-amber-300' },
  machine: { icon: '⟳', cls: 'text-orange-300' },
  field: { icon: '·', cls: 'text-slate-400' },
  invariant: { icon: '□', cls: 'text-emerald-300' },
  property: { icon: '◇', cls: 'text-violet-300' },
  reachable: { icon: '∃', cls: 'text-indigo-300' },
  transition: { icon: '→', cls: 'text-cyan-300' },
  action: { icon: '▸', cls: 'text-sky-300' },
  adr: { icon: '⚖', cls: 'text-violet-300' },
  component: { icon: '▣', cls: 'text-sky-300' },
  req: { icon: 'R', cls: 'text-emerald-300' },
  check: { icon: '✓', cls: 'text-slate-400' },
  waive: { icon: 'W', cls: 'text-amber-300' },
  let: { icon: '=', cls: 'text-slate-300' },
  include: { icon: '⇲', cls: 'text-slate-300' },
};

const lsKey = (repo: string) => `hc.spec.last:${repo}`;

export function SpecStudioView({ active, repoRoot, focusTarget, onStagePlan, notify }: Props) {
  const { tx, locale } = useTx();
  const ja = locale !== 'en';
  const editorRef = useRef<SpecEditorHandle | null>(null);

  const [files, setFiles] = useState<SpecFileInfo[] | null>(null);
  const [path, setPath] = useState<string | null>(null);
  const [text, setText] = useState('');
  /** ディスク上の内容（新規未保存ファイルは null） */
  const [savedText, setSavedText] = useState<string | null>(null);
  const [isNew, setIsNew] = useState(false);
  const [diskChanged, setDiskChanged] = useState(false);
  /** 文書の世代。開き直すたびに進め、エディタの Undo 履歴をリセットする */
  const [docGen, setDocGen] = useState(0);

  const [analysis, setAnalysis] = useState<SpecAnalysis | null>(null);
  const [analyzedText, setAnalyzedText] = useState<string | null>(null);
  const [lastProof, setLastProof] = useState<ProofView | null>(null);
  const [analyzing, setAnalyzing] = useState(false);

  // `?tab=machines` などで右パネルを直接開けるようにする（共有リンク・スクリーンショット用）
  const [tab, setTab] = useState<RightTab>(() => {
    const p = new URLSearchParams(window.location.search).get('tab');
    return RIGHT_TABS.includes(p as RightTab) ? (p as RightTab) : 'proof';
  });
  const [focusMachine, setFocusMachine] = useState<string | null>(null);
  const [focusTable, setFocusTable] = useState<string | null>(null);
  const [cursor, setCursor] = useState({ line: 1, col: 1, pos: 0 });
  const [problemsOpen, setProblemsOpen] = useState(false);
  const [templates, setTemplates] = useState<SpecTemplate[]>([]);
  const [newOpen, setNewOpen] = useState(false);
  const [insertOpen, setInsertOpen] = useState(false);
  const [rightWidth, setRightWidth] = useState(() => Number(localStorage.getItem('hc.spec.rightWidth')) || Math.round(Math.min(620, Math.max(420, window.innerWidth * 0.36))));
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});

  const dirty = savedText == null ? text.length > 0 : text !== savedText;

  // ---------------------------------------------------------------------
  // ファイル一覧と読み込み
  // ---------------------------------------------------------------------
  const refreshFiles = useCallback(async () => {
    try {
      const list = await specApi.files();
      setFiles(list);
      return list;
    } catch (e) {
      notify('err', String(e));
      return [];
    }
  }, [notify]);

  const openFile = useCallback(
    async (p: string) => {
      try {
        const res = await specApi.read(p);
        setPath(res.path);
        setText(res.text);
        setSavedText(res.text);
        setDocGen((g) => g + 1);
        setIsNew(false);
        setDiskChanged(false);
        setAnalysis(null);
        setLastProof(null);
        setFocusMachine(null);
        setFocusTable(null);
        localStorage.setItem(lsKey(repoRoot), res.path);
      } catch (e) {
        notify('err', String(e));
      }
    },
    [notify, repoRoot],
  );

  // リポジトリが変わったら初期化して開き直す
  useEffect(() => {
    setPath(null);
    setText('');
    setSavedText(null);
    setAnalysis(null);
    setLastProof(null);
    void specApi.templates().then(setTemplates).catch(() => {});
    void refreshFiles().then((list) => {
      const last = localStorage.getItem(lsKey(repoRoot));
      const pick = list.find((f) => f.path === last) ?? list[0];
      if (pick) void openFile(pick.path);
    });
  }, [repoRoot, refreshFiles, openFile]);

  const pendingJumpLine = useRef<number | null>(null);
  useEffect(() => {
    if (!focusTarget?.path) return;
    pendingJumpLine.current = focusTarget.line ?? null;
    if (path === focusTarget.path) {
      if (focusTarget.line) editorRef.current?.jumpToLine(focusTarget.line);
      pendingJumpLine.current = null;
    } else {
      void openFile(focusTarget.path);
    }
  }, [focusTarget, path, openFile]);

  useEffect(() => {
    if (pendingJumpLine.current && path === focusTarget?.path) {
      const targetLine = pendingJumpLine.current;
      pendingJumpLine.current = null;
      window.requestAnimationFrame(() => editorRef.current?.jumpToLine(targetLine));
    }
  }, [docGen, path, focusTarget]);

  // ディスク上の変更（保存の適用・外部エディタ・エージェントによる編集）を検知
  const stateRef = useRef({ path, text, savedText });
  stateRef.current = { path, text, savedText };
  useEffect(() => {
    const onChanged = async (ev: Event) => {
      const paths = ((ev as CustomEvent).detail?.paths ?? []) as string[];
      void refreshFiles();
      const cur = stateRef.current;
      if (!cur.path || !paths.includes(cur.path)) return;
      try {
        const res = await specApi.read(cur.path);
        if (res.text === cur.text) {
          setSavedText(res.text);
          setIsNew(false);
          setDiskChanged(false);
        } else if (cur.savedText != null && cur.text === cur.savedText) {
          setText(res.text);
          setSavedText(res.text);
          setDocGen((g) => g + 1);
        } else if (res.text !== cur.savedText) {
          setDiskChanged(true);
        }
      } catch {
        // 削除された場合などは無視
      }
    };
    window.addEventListener('hc:spec-changed', onChanged);
    return () => window.removeEventListener('hc:spec-changed', onChanged);
  }, [refreshFiles]);

  // ---------------------------------------------------------------------
  // ライブ解析（入力が落ち着いたら meta-lang の検証器全体を通す）
  // ---------------------------------------------------------------------
  const seq = useRef(0);
  useEffect(() => {
    if (path == null && text === '') return;
    const my = ++seq.current;
    const ctrl = new AbortController();
    const id = window.setTimeout(async () => {
      setAnalyzing(true);
      try {
        const res = await specApi.analyze(text, path, ctrl.signal);
        if (my !== seq.current) return;
        setAnalysis(res);
        setAnalyzedText(text);
        if (res.proof) setLastProof(res.proof);
      } catch (e) {
        // 新しい入力に追い越された解析（409）は黙って捨てる
        if (!ctrl.signal.aborted && my === seq.current && !String(e).includes('superseded')) notify('err', String(e));
      } finally {
        if (my === seq.current) setAnalyzing(false);
      }
    }, 220);
    return () => {
      window.clearTimeout(id);
      ctrl.abort();
    };
  }, [text, path, notify]);

  // ---------------------------------------------------------------------
  // 操作
  // ---------------------------------------------------------------------
  const jump = useCallback((r: SpecRange) => editorRef.current?.jumpTo(r.from, r.to), []);
  const jumpLine = useCallback((line: number) => editorRef.current?.jumpToLine(line), []);

  const save = useCallback(async () => {
    const cur = stateRef.current;
    if (!cur.path) {
      setNewOpen(true);
      return;
    }
    try {
      const plan = await specApi.save(cur.path, cur.text);
      if (plan.changes.length === 0) {
        notify('ok', tx('変更はありません', 'No changes'));
        return;
      }
      onStagePlan(plan);
    } catch (e) {
      notify('err', String(e));
    }
  }, [notify, onStagePlan, tx]);

  const format = useCallback(async () => {
    try {
      const res = await specApi.format(stateRef.current.text);
      if (res.ok && res.text != null) {
        setText(res.text);
        notify('ok', tx('meta fmt で整形しました', 'Formatted with meta fmt'));
      } else {
        notify('err', tx('構文エラーがあるため整形できません', 'Cannot format: the spec has syntax errors'));
      }
    } catch (e) {
      notify('err', String(e));
    }
  }, [notify, tx]);

  const installHooks = useCallback(async () => {
    if (!path) return;
    try {
      const res = await specApi.installHooks(path);
      if (res.plan) onStagePlan(res.plan);
      else notify('ok', tx('フックは既に配線済みです', 'Hooks are already wired'));
    } catch (e) {
      notify('err', String(e));
    }
  }, [path, onStagePlan, notify, tx]);

  // 未保存の編集があるときはタブを閉じる・再読み込みする前に確認する
  useEffect(() => {
    if (!dirty) return;
    const onBefore = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = '';
    };
    window.addEventListener('beforeunload', onBefore);
    return () => window.removeEventListener('beforeunload', onBefore);
  }, [dirty]);

  // ⌘S（エディタ外＝グリッド編集中など）
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        void save();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [active, save]);

  // ---------------------------------------------------------------------
  // エディタ向けの派生データ
  // ---------------------------------------------------------------------
  const lintDiagnostics: CmDiagnostic[] = useMemo(() => {
    if (!analysis) return [];
    const len = analyzedText?.length ?? 0;
    return analysis.diagnostics.map((d) => {
      const from = Math.min(d.range.from, len);
      const to = Math.min(Math.max(d.range.to, from), len);
      const actions: CmAction[] = [];
      if (d.code === 'E0510' || d.code === 'E0512') {
        actions.push({
          name: tx('グリッドで修正', 'Fix in grid'),
          apply: () => {
            const t = analysis.tables.find((x) => d.range.from >= x.range.from && d.range.from <= x.range.to);
            if (t) setFocusTable(t.name);
            setTab('tables');
          },
        });
      }
      if (d.code === 'E0511') {
        const t = analysis.tables.find((x) => d.range.from >= x.range.from && d.range.from <= x.range.to);
        if (t && t.policy !== 'first_match') {
          actions.push({
            name: 'policy first_match',
            apply: () => {
              const next = insertFirstMatch(stateRef.current.text, t.name);
              if (next) setText(next);
            },
          });
        }
      }
      actions.push({ name: 'docs', apply: () => window.open(d.doc_url, '_blank') });
      return {
        from,
        to: to === from && to < len ? to + 1 : to,
        severity: d.severity,
        source: d.code,
        message: d.message,
        renderMessage: () => renderDiag(d),
        actions,
      };
    });
  }, [analysis, analyzedText, tx]);

  const proofMarks = useMemo(() => (analysis ? proofMarksOf(analysis, ja) : []), [analysis, ja]);

  const onProofClick = useCallback((m: ProofMark) => {
    if (m.target.kind === 'machine') {
      setFocusMachine(m.target.name);
      setTab('machines');
    } else if (m.target.kind === 'decision') {
      setFocusTable(m.target.name);
      setTab('tables');
    } else {
      setTab('proof');
    }
  }, []);

  const createFromTemplate = (tpl: SpecTemplate, p: string) => {
    setPath(p);
    setText(tpl.text);
    setDocGen((g) => g + 1);
    setSavedText(null);
    setIsNew(true);
    setDiskChanged(false);
    setAnalysis(null);
    setLastProof(null);
    setNewOpen(false);
    localStorage.setItem(lsKey(repoRoot), p);
  };

  // カーソル位置を含むアウトラインノード（パンくず表示用）
  const breadcrumb = useMemo(() => {
    const out: OutlineNode[] = [];
    const walk = (nodes: OutlineNode[]) => {
      for (const n of nodes) {
        if (cursor.pos >= n.range.from && cursor.pos <= n.range.to) {
          out.push(n);
          if (n.children) walk(n.children);
          return;
        }
      }
    };
    if (analysis) walk(analysis.outline);
    return out;
  }, [analysis, cursor.pos]);

  const counts = analysis?.counts ?? { errors: 0, warnings: 0 };
  const proof = analysis?.proof ?? null;
  const canRun = !!analysis?.ok;

  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = rightWidth;
    const onMove = (ev: MouseEvent) => {
      const w = Math.max(360, Math.min(window.innerWidth - 520, startW - (ev.clientX - startX)));
      setRightWidth(w);
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
      setRightWidth((w) => {
        localStorage.setItem('hc.spec.rightWidth', String(w));
        return w;
      });
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  // ---------------------------------------------------------------------
  // 描画
  // ---------------------------------------------------------------------
  if (files && files.length === 0 && path == null) {
    return (
      <>
        <Welcome templates={templates} onPick={(t) => createFromTemplate(t, t.file_name)} onCustom={() => setNewOpen(true)} />
        {newOpen && (
          <NewSpecDialog templates={templates} existing={[]} onClose={() => setNewOpen(false)} onCreate={createFromTemplate} />
        )}
      </>
    );
  }

  const tabs: Array<{ id: RightTab; label: string; icon: React.ReactNode; badge?: React.ReactNode }> = [
    {
      id: 'proof',
      label: tx('証明', 'Proof'),
      icon: <ShieldCheck className="w-3.5 h-3.5" />,
      badge: counts.errors > 0 ? <span className="w-1.5 h-1.5 rounded-full bg-rose-400" /> : proof ? <span className="w-1.5 h-1.5 rounded-full bg-emerald-400" /> : null,
    },
    { id: 'machines', label: tx('状態機械', 'Machines'), icon: <GitFork className="w-3.5 h-3.5" />, badge: count((analysis?.proof ?? lastProof)?.machines.length) },
    { id: 'tables', label: tx('決定表', 'Tables'), icon: <Table2 className="w-3.5 h-3.5" />, badge: count(analysis?.tables.length) },
    { id: 'arch', label: tx('アーキテクチャ', 'Architecture'), icon: <Boxes className="w-3.5 h-3.5" /> },
    { id: 'gate', label: 'Gate', icon: <CircleCheck className="w-3.5 h-3.5" /> },
    { id: 'export', label: tx('出力', 'Export'), icon: <FileOutput className="w-3.5 h-3.5" /> },
  ];

  return (
    <div className="h-full flex overflow-hidden">
      {/* 左: ファイル＆アウトライン */}
      <aside className="w-60 shrink-0 border-r border-[#192030] bg-[#0b0f17] flex flex-col min-h-0">
        <div className="px-3 pt-3 pb-2 flex items-center justify-between">
          <span className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">{tx('仕様ファイル', 'Spec files')}</span>
          <button
            onClick={() => setNewOpen(true)}
            className="p-1 rounded hover:bg-[#161e2e] text-slate-400 hover:text-slate-100"
            title={tx('新しい仕様', 'New spec')}
          >
            <FilePlus2 className="w-3.5 h-3.5" />
          </button>
        </div>
        <div className="px-1.5 max-h-[34%] overflow-auto">
          {isNew && path && (
            <FileRow path={path} active dirty badge={tx('新規', 'new')} onClick={() => {}} />
          )}
          {files?.map((f) => (
            <FileRow
              key={f.path}
              path={f.path}
              active={f.path === path}
              dirty={f.path === path && dirty}
              onClick={() => {
                if (f.path === path) return;
                if (dirty && !window.confirm(tx('未保存の変更を破棄して開きますか？', 'Discard unsaved changes?'))) return;
                void openFile(f.path);
              }}
            />
          ))}
        </div>
        <div className="px-3 pt-3 pb-1.5 border-t border-[#161d2b] mt-2 flex items-center justify-between">
          <span className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">{tx('アウトライン', 'Outline')}</span>
          {analyzing && <Loader2 className="w-3 h-3 animate-spin text-slate-500" />}
        </div>
        <div className="flex-1 min-h-0 overflow-auto px-1.5 pb-3">
          {analysis?.outline.map((n, i) => (
            <OutlineItem
              key={`${n.kind}:${n.name}:${i}`}
              node={n}
              depth={0}
              cursor={cursor.pos}
              collapsed={collapsed}
              onToggle={(k) => setCollapsed((c) => ({ ...c, [k]: !c[k] }))}
              onJump={jump}
            />
          ))}
        </div>
      </aside>

      {/* 中央: エディタ */}
      <section className="flex-1 min-w-0 flex flex-col min-h-0">
        <div className="h-10 shrink-0 px-3 border-b border-[#192030] bg-[#0c1018] flex items-center gap-2">
          <FileCode2 className="w-4 h-4 text-indigo-300 shrink-0" />
          <span className="font-mono text-[12.5px] text-slate-100 truncate shrink-0 max-w-[40%]" title={path ?? ''}>
            {path ?? tx('無題', 'untitled')}
          </span>
          {dirty && <span className="w-2 h-2 rounded-full bg-amber-400" title={tx('未保存', 'Unsaved')} />}
          {breadcrumb.length > 0 && (
            <span className="hidden lg:flex items-center gap-1 text-[11px] text-slate-500 font-mono min-w-0 overflow-hidden whitespace-nowrap">
              {breadcrumb.map((b, i) => (
                <span key={i} className="flex items-center gap-1">
                  <ChevronRight className="w-3 h-3" />
                  <button onClick={() => jump(b.selection)} className="hover:text-slate-200">
                    {b.name}
                  </button>
                </span>
              ))}
            </span>
          )}
          <div className="flex-1 min-w-0" />
          <div className="relative shrink-0">
            <button
              onClick={() => setInsertOpen((v) => !v)}
              title={tx('ブロック挿入', 'Insert block')}
              className="whitespace-nowrap px-2 py-1 rounded-md bg-[#121826] hover:bg-[#1a2235] border border-[#232e46] text-[11.5px] text-slate-200 inline-flex items-center gap-1"
            >
              <Braces className="w-3.5 h-3.5 text-indigo-300" /> <span className="hidden xl:inline">{tx('ブロック挿入', 'Insert')}</span>
              <ChevronDown className="w-3 h-3 text-slate-500" />
            </button>
            {insertOpen && (
              <>
                <div className="fixed inset-0 z-30" onClick={() => setInsertOpen(false)} />
                <div className="absolute right-0 top-8 z-40 w-64 rounded-lg border border-[#26324b] bg-[#0f1522] shadow-2xl py-1 max-h-96 overflow-auto">
                  {BLOCK_SNIPPETS.map((s) => (
                    <button
                      key={s.id}
                      onClick={() => {
                        setInsertOpen(false);
                        editorRef.current?.insertSnippet(s.template);
                      }}
                      className="w-full text-left px-3 py-1.5 hover:bg-[#182238] flex items-center justify-between gap-2"
                    >
                      <span className="font-mono text-[12px] text-slate-100">{s.label}</span>
                      <span className="text-[10.5px] text-slate-500 truncate">{s.detail}</span>
                    </button>
                  ))}
                </div>
              </>
            )}
          </div>
          <button
            onClick={() => void format()}
            title={`${tx('整形', 'Format')} (Shift+Alt+F)`}
            className="shrink-0 whitespace-nowrap px-2 py-1 rounded-md bg-[#121826] hover:bg-[#1a2235] border border-[#232e46] text-[11.5px] text-slate-200 inline-flex items-center gap-1"
          >
            <WandSparkles className="w-3.5 h-3.5 text-violet-300" /> <span className="hidden xl:inline">{tx('整形', 'Format')}</span>
          </button>
          <button
            onClick={() => void save()}
            disabled={!dirty && !isNew}
            title={`${tx('保存', 'Save')} (⌘S)`}
            className="shrink-0 whitespace-nowrap px-2.5 py-1 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:bg-[#1a2235] disabled:text-slate-500 text-white text-[11.5px] font-medium inline-flex items-center gap-1"
          >
            <Save className="w-3.5 h-3.5" /> {tx('保存…', 'Save…')}
          </button>
        </div>

        {diskChanged && (
          <div className="px-3 py-1.5 bg-amber-500/10 border-b border-amber-500/30 text-[11.5px] text-amber-200 flex items-center gap-2">
            <AlertTriangle className="w-3.5 h-3.5" />
            {tx('このファイルはディスク上で変更されました。', 'This file changed on disk.')}
            <button onClick={() => path && void openFile(path)} className="underline hover:text-amber-100">
              {tx('ディスクの内容を読み込む', 'Reload from disk')}
            </button>
            <button onClick={() => setDiskChanged(false)} className="ml-auto text-amber-300/70 hover:text-amber-100">
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        )}

        <div className="flex-1 min-h-0">
          <SpecEditor
            handleRef={editorRef}
            docKey={`${path ?? ''}#${docGen}`}
            value={text}
            onChange={setText}
            analysis={analysis}
            analyzedText={analyzedText}
            lintDiagnostics={lintDiagnostics}
            proofMarks={proofMarks}
            locale={locale}
            onSave={() => void save()}
            onFormat={() => void format()}
            onProofClick={onProofClick}
            onCursor={(line, col, pos) => setCursor({ line, col, pos })}
          />
        </div>

        {problemsOpen && (
          <ProblemsPanel diagnostics={analysis?.diagnostics ?? []} onJump={jump} onClose={() => setProblemsOpen(false)} />
        )}

        {/* ステータスバー */}
        <div className="h-7 shrink-0 px-3 border-t border-[#192030] bg-[#0b0f17] flex items-center gap-3 text-[11px] text-slate-400 select-none">
          <button
            onClick={() => setTab('proof')}
            className={`inline-flex items-center gap-1.5 font-medium ${
              !analysis ? 'text-slate-500' : analysis.ok ? 'text-emerald-300' : 'text-rose-300'
            }`}
          >
            {analyzing ? (
              <Loader2 className="w-3 h-3 animate-spin" />
            ) : analysis?.ok ? (
              <ShieldCheck className="w-3.5 h-3.5" />
            ) : (
              <AlertCircle className="w-3.5 h-3.5" />
            )}
            {!analysis ? tx('検証中…', 'Verifying…') : analysis.ok ? tx('検証済み', 'Verified') : tx('未検証', 'Not verified')}
          </button>
          <button onClick={() => setProblemsOpen((v) => !v)} className="inline-flex items-center gap-2 hover:text-slate-100">
            <PanelBottom className="w-3.5 h-3.5" />
            <span className={counts.errors ? 'text-rose-300' : ''}>✕ {counts.errors}</span>
            <span className={counts.warnings ? 'text-amber-300' : ''}>⚠ {counts.warnings}</span>
          </button>
          {proof && <span className="hidden 2xl:inline truncate min-w-0 text-slate-500">{proof.summary}</span>}
          <div className="flex-1" />
          {analysis && <span className="font-mono text-slate-500">{(analysis.stats.elapsed_us / 1000).toFixed(1)}ms</span>}
          <span className="font-mono whitespace-nowrap">
            Ln {cursor.line}, Col {cursor.col}
          </span>
          <span className="text-slate-500 whitespace-nowrap hidden lg:inline">meta-lang {analysis?.stats.meta_lang_version ?? ''}</span>
        </div>
      </section>

      {/* 右: 検証パネル群 */}
      <div onMouseDown={startResize} className="w-1 shrink-0 cursor-col-resize bg-[#121826] hover:bg-indigo-500/50 transition" />
      <section style={{ width: rightWidth }} className="shrink-0 flex flex-col min-h-0 bg-[#0b0f17]">
        <div className="h-10 shrink-0 px-1.5 border-b border-[#192030] flex items-center gap-0.5 overflow-x-auto">
          {tabs.map((t) => {
            // 幅が狭いときは非選択タブをアイコンのみにしてタブ列のはみ出しを防ぐ
            const compact = rightWidth < 640 && tab !== t.id;
            return (
              <button
                key={t.id}
                onClick={() => setTab(t.id)}
                title={t.label}
                className={`px-2.5 py-1.5 rounded-md text-[11.5px] inline-flex items-center gap-1.5 whitespace-nowrap ${
                  tab === t.id ? 'bg-[#172036] text-slate-100' : 'text-slate-400 hover:text-slate-100 hover:bg-[#121a2a]'
                }`}
              >
                {t.icon}
                {!compact && t.label}
                {t.badge}
              </button>
            );
          })}
        </div>
        <div className="flex-1 min-h-0 overflow-auto">
          {tab === 'proof' && (
            <ProofPanel
              analysis={analysis}
              lastProof={lastProof}
              onJump={jump}
              onOpenMachine={(n) => {
                setFocusMachine(n);
                setTab('machines');
              }}
              onOpenTable={(n) => {
                setFocusTable(n);
                setTab('tables');
              }}
            />
          )}
          {tab === 'machines' && (
            <MachinePanel proof={analysis?.proof ?? lastProof} focusMachine={focusMachine} onFocusMachine={setFocusMachine} onJump={jump} />
          )}
          {tab === 'tables' && (
            <TablePanel
              text={text}
              analysis={analysis}
              lastProof={lastProof}
              focusTable={focusTable}
              onFocusTable={setFocusTable}
              onTextChange={setText}
              onJump={jump}
              onJumpLine={jumpLine}
            />
          )}
          {tab === 'arch' && <ArchitecturePanel arch={analysis?.architecture ?? null} onJumpLine={jumpLine} />}
          {tab === 'gate' && (
            <GatePanel path={path} text={text} canRun={canRun} onJumpLine={jumpLine} onInstallHooks={() => void installHooks()} notify={notify} />
          )}
          {tab === 'export' && <ExportPanel path={path} text={text} canRun={canRun} notify={notify} />}
        </div>
      </section>

      {newOpen && (
        <NewSpecDialog
          templates={templates}
          existing={files?.map((f) => f.path) ?? []}
          onClose={() => setNewOpen(false)}
          onCreate={(tpl, p) => {
            if (dirty && !window.confirm(tx('未保存の変更を破棄しますか？', 'Discard unsaved changes?'))) return;
            createFromTemplate(tpl, p);
          }}
        />
      )}
    </div>
  );
}

function count(n: number | undefined) {
  if (!n) return null;
  return <span className="text-[10px] px-1 rounded bg-[#1b2438] text-slate-300 font-mono">{n}</span>;
}

/** 診断の詳細（ラベル・反例ノート・ヘルプ）を CodeMirror のツールチップ用 DOM にする */
function renderDiag(d: SpecDiagnostic): Node {
  const root = document.createElement('div');
  const head = document.createElement('div');
  head.style.fontWeight = '600';
  head.textContent = `${d.code}  ${d.message}`;
  root.appendChild(head);
  const add = (text: string, color: string, mono = false) => {
    const e = document.createElement('div');
    e.textContent = text;
    e.style.color = color;
    e.style.marginTop = '2px';
    if (mono) e.style.fontFamily = 'ui-monospace, Menlo, monospace';
    root.appendChild(e);
  };
  if (d.label) add(`↳ ${d.label}`, '#cbd5e1');
  if (d.secondary) add(`↳ L${d.secondary[0].line}: ${d.secondary[1]}`, '#94a3b8');
  for (const n of d.notes ?? []) add(n, '#fda4af', true);
  if (d.help) add(`help: ${d.help}`, '#a5b4fc');
  return root;
}

function FileRow({
  path,
  active,
  dirty,
  badge,
  onClick,
}: {
  path: string;
  active: boolean;
  dirty?: boolean;
  badge?: string;
  onClick: () => void;
}) {
  const name = path.split('/').pop();
  const dir = path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '';
  return (
    <button
      onClick={onClick}
      title={path}
      className={`w-full text-left px-2 py-1 rounded-md flex items-center gap-1.5 ${
        active ? 'bg-indigo-600/20 text-slate-100' : 'text-slate-300 hover:bg-[#131a28]'
      }`}
    >
      <FileCode2 className={`w-3.5 h-3.5 shrink-0 ${active ? 'text-indigo-300' : 'text-slate-500'}`} />
      <span className="font-mono text-[12px] truncate">{name}</span>
      {dir && <span className="text-[10px] text-slate-600 truncate">{dir}</span>}
      <span className="flex-1" />
      {badge && <Badge tone="indigo">{badge}</Badge>}
      {dirty && <span className="w-1.5 h-1.5 rounded-full bg-amber-400 shrink-0" />}
    </button>
  );
}

function OutlineItem({
  node,
  depth,
  cursor,
  collapsed,
  onToggle,
  onJump,
}: {
  node: OutlineNode;
  depth: number;
  cursor: number;
  collapsed: Record<string, boolean>;
  onToggle: (key: string) => void;
  onJump: (r: SpecRange) => void;
}) {
  const key = `${node.kind}:${node.name}:${node.range.line}`;
  const st = KIND_STYLE[node.kind] ?? { icon: '•', cls: 'text-slate-400' };
  const hasKids = (node.children?.length ?? 0) > 0;
  const isCollapsed = collapsed[key] ?? (depth >= 1 && node.kind === 'machine' ? false : false);
  const inside = cursor >= node.range.from && cursor <= node.range.to;
  return (
    <div>
      <div
        className={`group flex items-center gap-1 rounded-md pr-1 ${inside && !hasKids ? 'bg-[#141c2c]' : ''} hover:bg-[#131a28]`}
        style={{ paddingLeft: 4 + depth * 12 }}
      >
        <button onClick={() => hasKids && onToggle(key)} className={`w-3.5 h-5 flex items-center justify-center text-slate-600 ${hasKids ? '' : 'invisible'}`}>
          {isCollapsed ? <ChevronRight className="w-3 h-3" /> : <ChevronDown className="w-3 h-3" />}
        </button>
        <button onClick={() => onJump(node.selection)} className="flex-1 min-w-0 flex items-center gap-1.5 py-0.5 text-left" title={node.detail}>
          <span className={`w-3.5 text-center text-[11px] font-bold ${st.cls}`}>{st.icon}</span>
          <span className={`font-mono text-[11.5px] truncate ${inside ? 'text-slate-50' : 'text-slate-300'}`}>{node.name}</span>
          {node.detail && depth > 0 && node.kind !== 'type' && (
            <span className="text-[10px] text-slate-600 truncate">{node.detail}</span>
          )}
        </button>
      </div>
      {hasKids && !isCollapsed && (
        <div>
          {node.children!.map((c, i) => (
            <OutlineItem
              key={`${c.kind}:${c.name}:${i}`}
              node={c}
              depth={depth + 1}
              cursor={cursor}
              collapsed={collapsed}
              onToggle={onToggle}
              onJump={onJump}
            />
          ))}
        </div>
      )}
    </div>
  );
}

function ProblemsPanel({ diagnostics, onJump, onClose }: { diagnostics: SpecDiagnostic[]; onJump: (r: SpecRange) => void; onClose: () => void }) {
  const { tx } = useTx();
  return (
    <div className="h-44 shrink-0 border-t border-[#192030] bg-[#0a0e15] flex flex-col">
      <div className="h-7 px-3 flex items-center gap-2 border-b border-[#151c2a] text-[11px] text-slate-400">
        <span className="font-semibold uppercase tracking-wider">{tx('問題', 'Problems')}</span>
        <span className="font-mono">{diagnostics.length}</span>
        <div className="flex-1" />
        <button onClick={onClose} className="hover:text-slate-100">
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
      <div className="flex-1 overflow-auto py-1">
        {diagnostics.length === 0 && (
          <div className="px-3 py-2 text-[11.5px] text-emerald-300/80 flex items-center gap-1.5">
            <Sparkles className="w-3.5 h-3.5" /> {tx('問題はありません。', 'No problems.')}
          </div>
        )}
        {diagnostics.map((d, i) => (
          <button key={i} onClick={() => onJump(d.range)} className="w-full text-left px-3 py-1 hover:bg-[#111827] flex items-start gap-2">
            {d.severity === 'error' ? (
              <AlertCircle className="w-3.5 h-3.5 text-rose-400 mt-0.5 shrink-0" />
            ) : (
              <AlertTriangle className="w-3.5 h-3.5 text-amber-400 mt-0.5 shrink-0" />
            )}
            <div className="min-w-0">
              <div className="text-[12px] text-slate-100">
                <span className="font-mono text-slate-500 mr-1.5">{d.code}</span>
                {d.message}
                <span className="text-slate-600 font-mono ml-2">
                  L{d.range.line}:{d.range.col}
                </span>
              </div>
              {d.notes?.map((n) => (
                <div key={n} className="text-[11px] font-mono text-rose-200/80">
                  {n}
                </div>
              ))}
              {d.help && <div className="text-[11px] text-indigo-200/80">help: {d.help}</div>}
            </div>
          </button>
        ))}
      </div>
    </div>
  );
}

function Welcome({ templates, onPick, onCustom }: { templates: SpecTemplate[]; onPick: (t: SpecTemplate) => void; onCustom: () => void }) {
  const { tx } = useTx();
  return (
    <div className="h-full overflow-auto">
      <div className="max-w-4xl mx-auto px-8 py-12">
        <div className="flex items-center gap-2 text-indigo-300 text-xs font-semibold uppercase tracking-wider">
          <Sigma className="w-4 h-4" /> Spec Studio · meta-lang
        </div>
        <h1 className="text-2xl font-semibold text-slate-50 mt-2">
          {tx('仕様を書くと、その場で証明される。', 'Write a spec. Watch it get proved.')}
        </h1>
        <p className="text-sm text-slate-400 mt-2 leading-relaxed max-w-2xl">
          {tx(
            'meta-lang は状態機械・決定表・アーキテクチャ境界・ADR を 1 つのファイルに書ける仕様形式言語です。入力するたびに全状態空間の探索・決定表の網羅性証明・依存境界の検査が走り、反例はエディタ上に直接表示されます。',
            'meta-lang puts state machines, decision tables, architecture boundaries and ADRs in one file. Every keystroke explores the full state space, proves tables complete and checks boundaries — counterexamples appear right in the editor.',
          )}
        </p>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3 mt-8">
          {templates.map((t) => (
            <button
              key={t.id}
              onClick={() => onPick(t)}
              className="text-left rounded-xl border border-[#1f2a40] bg-[#0d121c] hover:border-indigo-500/60 hover:bg-[#101727] p-4 transition"
            >
              <div className="text-sm font-semibold text-slate-100">{t.title}</div>
              <div className="text-[11.5px] text-slate-500 mt-1">{t.description}</div>
              <div className="text-[11px] font-mono text-indigo-300/80 mt-2">{t.file_name}</div>
            </button>
          ))}
        </div>
        <button onClick={onCustom} className="mt-4 text-xs text-slate-400 hover:text-slate-100 underline underline-offset-2">
          {tx('パスを指定して作成…', 'Create at a custom path…')}
        </button>
      </div>
    </div>
  );
}

function NewSpecDialog({
  templates,
  existing,
  onClose,
  onCreate,
}: {
  templates: SpecTemplate[];
  existing: string[];
  onClose: () => void;
  onCreate: (t: SpecTemplate, path: string) => void;
}) {
  const { tx } = useTx();
  const [sel, setSel] = useState(templates[0]?.id ?? '');
  const tpl = templates.find((t) => t.id === sel) ?? templates[0];
  const [p, setP] = useState(tpl?.file_name ?? 'gate.meta');
  useEffect(() => {
    if (tpl) setP(tpl.file_name);
  }, [tpl]);
  const valid = /^[\w./-]+\.meta$/.test(p) && !p.startsWith('/') && !p.split('/').includes('..');
  const exists = existing.includes(p.replace(/^\.\//, ''));
  return (
    <div className="fixed inset-0 z-50 bg-black/60 flex items-center justify-center" onClick={onClose}>
      <div className="w-[640px] max-w-[92vw] rounded-xl border border-[#26324b] bg-[#0d121c] shadow-2xl" onClick={(e) => e.stopPropagation()}>
        <div className="px-4 py-3 border-b border-[#1c2537] flex items-center">
          <FilePlus2 className="w-4 h-4 text-indigo-300 mr-2" />
          <span className="text-sm font-semibold text-slate-100">{tx('新しい仕様', 'New specification')}</span>
          <div className="flex-1" />
          <button onClick={onClose} className="text-slate-500 hover:text-slate-100">
            <X className="w-4 h-4" />
          </button>
        </div>
        <div className="p-4 grid grid-cols-2 gap-2 max-h-[50vh] overflow-auto">
          {templates.map((t) => (
            <button
              key={t.id}
              onClick={() => setSel(t.id)}
              className={`text-left rounded-lg border p-3 ${
                t.id === sel ? 'border-indigo-500/70 bg-indigo-500/10' : 'border-[#1f2a40] hover:border-[#33415f]'
              }`}
            >
              <div className="text-[12.5px] font-semibold text-slate-100">{t.title}</div>
              <div className="text-[11px] text-slate-500 mt-0.5">{t.description}</div>
            </button>
          ))}
        </div>
        <div className="px-4 pb-4">
          <label className="text-[11px] text-slate-400">{tx('保存先（リポジトリ相対）', 'Path (relative to the repo)')}</label>
          <input
            value={p}
            onChange={(e) => setP(e.target.value)}
            className="mt-1 w-full bg-[#0a0e16] border border-[#25304a] rounded-md px-2.5 py-1.5 text-[12.5px] font-mono text-slate-100 outline-none focus:border-indigo-500"
          />
          {!valid && <div className="text-[11px] text-rose-300 mt-1">{tx('拡張子 .meta の相対パスを指定してください', 'Use a relative path ending in .meta')}</div>}
          {exists && <div className="text-[11px] text-amber-300 mt-1">{tx('同名のファイルがあります（保存時に上書きの差分が表示されます）', 'A file with this name exists (saving shows an overwrite diff)')}</div>}
          <div className="flex justify-end gap-2 mt-3">
            <button onClick={onClose} className="px-3 py-1.5 rounded-md text-xs text-slate-300 hover:bg-[#172036]">
              {tx('キャンセル', 'Cancel')}
            </button>
            <button
              disabled={!valid || !tpl}
              onClick={() => tpl && onCreate(tpl, p.replace(/^\.\//, ''))}
              className="px-3 py-1.5 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:opacity-40 text-xs text-white font-medium"
            >
              {tx('エディタで開く', 'Open in editor')}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
