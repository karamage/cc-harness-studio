import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  AlertTriangle,
  BookOpen,
  ChevronDown,
  ChevronRight,
  CircleCheck,
  FileOutput,
  FilePlus2,
  FileText,
  GitCompareArrows,
  HeartPulse,
  LayoutList,
  ListChecks,
  Loader2,
  Lock,
  PanelBottom,
  Plus,
  Save,
  ShieldCheck,
  Sparkles,
  Table2,
  X,
} from "lucide-react";
import { ProseEditor, type ProseEditorHandle } from "../prose/ProseEditor";
import { proseApi } from "../prose/api";
import { copyText } from "../clipboard";
import {
  coverageMarksOf,
  proseSnippets,
  type CoverageMark,
} from "../prose/proseLanguage";
import { toCmDiagnostics } from "../prose/quickfix";
import type {
  FileHealth,
  OutlineNode,
  ProseAnalysis,
  ProseDiagnostic,
  ProseFileInfo,
  ProseOptions,
  ProseTemplate,
} from "../prose/types";
import { HealthPanel, SeverityIcon } from "../prose/panels/HealthPanel";
import { RequirementsPanel } from "../prose/panels/RequirementsPanel";
import { ModelsPanel } from "../prose/panels/ModelsPanel";
import { ScenariosPanel } from "../prose/panels/ScenariosPanel";
import { GatePanel } from "../prose/panels/GatePanel";
import { CompatPanel } from "../prose/panels/CompatPanel";
import { ExportPanel } from "../prose/panels/ExportPanel";
import { RulesPanel } from "../prose/panels/RulesPanel";
import { Badge, useTx } from "../spec/ui";
import type { TransactionPlan } from "../types";

type RightTab =
  | "health"
  | "reqs"
  | "models"
  | "scenarios"
  | "gate"
  | "compat"
  | "export"
  | "rules";
const RIGHT_TABS: RightTab[] = [
  "health",
  "reqs",
  "models",
  "scenarios",
  "gate",
  "compat",
  "export",
  "rules",
];

interface Props {
  active: boolean;
  repoRoot: string;
  focusTarget?: { path: string; line?: number | null; nonce: number } | null;
  onStagePlan: (plan: TransactionPlan) => void;
  notify: (kind: "ok" | "err", text: string) => void;
}

const lsKey = (repo: string) => `hc.prose.last:${repo}`;

const OUTLINE_ICON: Record<OutlineNode["kind"], { icon: string; cls: string }> =
  {
    section: { icon: "§", cls: "text-slate-500" },
    requirement: { icon: "R", cls: "text-indigo-300" },
    decision: { icon: "▦", cls: "text-amber-300" },
    machine: { icon: "⟳", cls: "text-orange-300" },
    scenario: { icon: "❖", cls: "text-cyan-300" },
  };

const STATUS_DOT: Record<string, string> = {
  proved: "bg-emerald-400",
  checked: "bg-sky-400",
  traced: "bg-violet-400",
  none: "bg-rose-400/80",
  failed: "bg-rose-400",
  bounded: "bg-amber-400",
  skipped: "bg-slate-600",
};

export function ProseStudioView({
  active,
  repoRoot,
  focusTarget,
  onStagePlan,
  notify,
}: Props) {
  const { tx, locale } = useTx();
  const ja = locale !== "en";
  const editorRef = useRef<ProseEditorHandle | null>(null);

  const [files, setFiles] = useState<ProseFileInfo[] | null>(null);
  const [health, setHealth] = useState<Record<string, FileHealth>>({});
  const [path, setPath] = useState<string | null>(null);
  const [text, setText] = useState("");
  /** ディスク上の内容（新規未保存ファイルは null） */
  const [savedText, setSavedText] = useState<string | null>(null);
  const [writable, setWritable] = useState(true);
  const [isNew, setIsNew] = useState(false);
  const [diskChanged, setDiskChanged] = useState(false);
  const [docGen, setDocGen] = useState(0);

  const [analysis, setAnalysis] = useState<ProseAnalysis | null>(null);
  const [analyzedText, setAnalyzedText] = useState<string | null>(null);
  const [analyzing, setAnalyzing] = useState(false);
  const [options, setOptions] = useState<ProseOptions>(() => {
    try {
      return JSON.parse(
        localStorage.getItem("hc.prose.options") ?? "{}",
      ) as ProseOptions;
    } catch {
      return {};
    }
  });
  const [showNotes, setShowNotes] = useState(
    () => localStorage.getItem("hc.prose.notes") === "1",
  );

  const [tab, setTab] = useState<RightTab>(() => {
    const p = new URLSearchParams(window.location.search).get("tab");
    return RIGHT_TABS.includes(p as RightTab) ? (p as RightTab) : "health";
  });
  const [focusModel, setFocusModel] = useState<{
    kind: "decision" | "machine";
    index: number;
  } | null>(null);
  const [focusRule, setFocusRule] = useState<string | null>(null);
  const [scene, setScene] = useState("meta");
  const [cursor, setCursor] = useState({ line: 1, col: 1, pos: 0 });
  const [problemsOpen, setProblemsOpen] = useState(false);
  const [templates, setTemplates] = useState<ProseTemplate[]>([]);
  const [newOpen, setNewOpen] = useState(false);
  const [insertOpen, setInsertOpen] = useState(false);
  const [rightWidth, setRightWidth] = useState(
    () =>
      Number(localStorage.getItem("hc.prose.rightWidth")) ||
      Math.round(Math.min(640, Math.max(440, window.innerWidth * 0.37))),
  );
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});

  const dirty = savedText == null ? text.length > 0 : text !== savedText;

  // ---------------------------------------------------------------------
  // ファイル一覧・健全性・読み込み
  // ---------------------------------------------------------------------
  const refreshFiles = useCallback(async () => {
    try {
      const list = await proseApi.files();
      setFiles(list);
      return list;
    } catch (e) {
      notify("err", String(e));
      return [];
    }
  }, [notify]);

  const refreshHealth = useCallback(async () => {
    try {
      const hs = await proseApi.health();
      setHealth(Object.fromEntries(hs.map((h) => [h.path, h])));
    } catch {
      // 健全性バッジは補助情報なので失敗しても黙る
    }
  }, []);

  const openFile = useCallback(
    async (p: string) => {
      try {
        const res = await proseApi.read(p);
        setPath(res.path);
        setText(res.text);
        setSavedText(res.text);
        setWritable(res.writable);
        setDocGen((g) => g + 1);
        setIsNew(false);
        setDiskChanged(false);
        setAnalysis(null);
        setFocusModel(null);
        localStorage.setItem(lsKey(repoRoot), res.path);
      } catch (e) {
        notify("err", String(e));
      }
    },
    [notify, repoRoot],
  );

  useEffect(() => {
    setPath(null);
    setText("");
    setSavedText(null);
    setAnalysis(null);
    void proseApi
      .templates()
      .then(setTemplates)
      .catch(() => {});
    void refreshHealth();
    void refreshFiles().then((list) => {
      const last = localStorage.getItem(lsKey(repoRoot));
      const pick = list.find((f) => f.path === last) ?? list[0];
      if (pick) void openFile(pick.path);
    });
  }, [repoRoot, refreshFiles, refreshHealth, openFile]);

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
      void refreshHealth();
      const cur = stateRef.current;
      if (!cur.path || !paths.includes(cur.path)) return;
      try {
        const res = await proseApi.read(cur.path);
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
    window.addEventListener("hc:prose-changed", onChanged);
    return () => window.removeEventListener("hc:prose-changed", onChanged);
  }, [refreshFiles, refreshHealth]);

  // ---------------------------------------------------------------------
  // ライブ解析（入力が落ち着いたら rubicon のパイプライン全体を通す）
  // ---------------------------------------------------------------------
  const seq = useRef(0);
  useEffect(() => {
    if (path == null && text === "") return;
    const my = ++seq.current;
    const ctrl = new AbortController();
    const id = window.setTimeout(async () => {
      setAnalyzing(true);
      try {
        const res = await proseApi.analyze(text, path, options, ctrl.signal);
        if (my !== seq.current) return;
        setAnalysis(res);
        setAnalyzedText(text);
      } catch (e) {
        if (
          !ctrl.signal.aborted &&
          my === seq.current &&
          !String(e).includes("superseded")
        )
          notify("err", String(e));
      } finally {
        if (my === seq.current) setAnalyzing(false);
      }
    }, 200);
    return () => {
      window.clearTimeout(id);
      ctrl.abort();
    };
  }, [text, path, options, notify]);

  useEffect(() => {
    localStorage.setItem("hc.prose.options", JSON.stringify(options));
  }, [options]);
  useEffect(() => {
    localStorage.setItem("hc.prose.notes", showNotes ? "1" : "0");
  }, [showNotes]);

  // ---------------------------------------------------------------------
  // 操作
  // ---------------------------------------------------------------------
  const jumpLine = useCallback(
    (line: number) => editorRef.current?.jumpToLine(line),
    [],
  );
  const jumpDiag = useCallback(
    (d: ProseDiagnostic) => editorRef.current?.jumpTo(d.range.from, d.range.to),
    [],
  );
  const openDecision = useCallback((index: number) => {
    setFocusModel({ kind: "decision", index });
    setTab("models");
  }, []);
  const openMachine = useCallback((index: number) => {
    setFocusModel({ kind: "machine", index });
    setTab("models");
  }, []);
  const openRule = useCallback((code: string) => {
    setFocusRule(code);
    setTab("rules");
  }, []);

  const save = useCallback(async () => {
    const cur = stateRef.current;
    if (!cur.path) {
      setNewOpen(true);
      return;
    }
    try {
      const plan = await proseApi.save(cur.path, cur.text);
      if (plan.changes.length === 0) {
        notify("ok", tx("変更はありません", "No changes"));
        return;
      }
      onStagePlan(plan);
    } catch (e) {
      notify("err", String(e));
    }
  }, [notify, onStagePlan, tx]);

  const copyAgentReport = useCallback(async () => {
    try {
      // クリック直後に書き込みを始めないと WebKit が NotAllowedError を返す
      await copyText(
        proseApi
          .scene(stateRef.current.text, stateRef.current.path, "agent", null, options)
          .then((out) => out.text),
      );
      notify(
        "ok",
        tx(
          "エージェント用の修正リストをコピーしました",
          "Copied the agent fix list",
        ),
      );
    } catch (e) {
      notify("err", String(e));
    }
  }, [notify, options, tx]);

  useEffect(() => {
    if (!dirty) return;
    const onBefore = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = "";
    };
    window.addEventListener("beforeunload", onBefore);
    return () => window.removeEventListener("beforeunload", onBefore);
  }, [dirty]);

  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        void save();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active, save]);

  // ---------------------------------------------------------------------
  // エディタ向けの派生データ
  // ---------------------------------------------------------------------
  const lintDiagnostics = useMemo(
    () =>
      analysis && analyzedText != null
        ? toCmDiagnostics(
            analysis,
            analyzedText,
            { ja, openDecision, openMachine, openRule },
            showNotes,
          )
        : [],
    [
      analysis,
      analyzedText,
      ja,
      openDecision,
      openMachine,
      openRule,
      showNotes,
    ],
  );
  const coverageMarks = useMemo(
    () => (analysis ? coverageMarksOf(analysis, ja) : []),
    [analysis, ja],
  );

  const onCoverageClick = useCallback(
    (m: CoverageMark) => {
      if (m.kind === "decision") {
        const i =
          analysis?.spec.decisions.findIndex((d) => d.name === m.name) ?? -1;
        if (i >= 0) openDecision(i);
      } else if (m.kind === "machine") {
        const i =
          analysis?.spec.machines.findIndex((x) => x.name === m.name) ?? -1;
        if (i >= 0) openMachine(i);
      } else {
        setTab("reqs");
      }
    },
    [analysis, openDecision, openMachine],
  );

  const createFromTemplate = (tpl: ProseTemplate, p: string) => {
    setPath(p);
    setText(tpl.text);
    setDocGen((g) => g + 1);
    setSavedText(null);
    setWritable(true);
    setIsNew(true);
    setDiskChanged(false);
    setAnalysis(null);
    setNewOpen(false);
    localStorage.setItem(lsKey(repoRoot), p);
  };

  // カーソルを含むアウトラインの経路（パンくず）とカーソル下の要件
  const breadcrumb = useMemo(() => {
    const out: OutlineNode[] = [];
    const walk = (nodes: OutlineNode[]) => {
      for (const n of nodes) {
        if (cursor.line >= n.line && cursor.line <= n.end_line) {
          out.push(n);
          if (n.children) walk(n.children);
          return;
        }
      }
    };
    if (analysis) walk(analysis.outline);
    return out;
  }, [analysis, cursor.line]);
  const cursorReq =
    breadcrumb.find((n) => n.kind === "requirement")?.name ?? null;

  const counts = analysis?.counts ?? { errors: 0, warnings: 0, notes: 0 };
  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = rightWidth;
    const onMove = (ev: MouseEvent) =>
      setRightWidth(
        Math.max(
          380,
          Math.min(window.innerWidth - 520, startW - (ev.clientX - startX)),
        ),
      );
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      setRightWidth((w) => {
        localStorage.setItem("hc.prose.rightWidth", String(w));
        return w;
      });
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  // ---------------------------------------------------------------------
  // 描画
  // ---------------------------------------------------------------------
  if (files && files.length === 0 && path == null) {
    return (
      <>
        <Welcome
          templates={templates}
          onPick={(t) => createFromTemplate(t, t.file_name)}
          onCustom={() => setNewOpen(true)}
        />
        {newOpen && (
          <NewSpecDialog
            templates={templates}
            existing={[]}
            onClose={() => setNewOpen(false)}
            onCreate={createFromTemplate}
          />
        )}
      </>
    );
  }

  const models =
    (analysis?.spec.decisions.length ?? 0) +
    (analysis?.spec.machines.length ?? 0);
  const modelsFailed =
    (analysis?.spec.decisions.filter((d) => d.verdict?.status === "failed")
      .length ?? 0) +
    (analysis?.spec.machines.filter((m) => m.verdict?.status === "failed")
      .length ?? 0);
  const tabs: Array<{
    id: RightTab;
    label: string;
    icon: React.ReactNode;
    badge?: React.ReactNode;
  }> = [
    {
      id: "health",
      label: tx("診断", "Health"),
      icon: <HeartPulse className="w-3.5 h-3.5" />,
      badge: analysis ? (
        <span
          className={`w-1.5 h-1.5 rounded-full ${analysis.ok ? "bg-emerald-400" : "bg-rose-400"}`}
        />
      ) : null,
    },
    {
      id: "reqs",
      label: tx("要件", "Requirements"),
      icon: <LayoutList className="w-3.5 h-3.5" />,
      badge: count(analysis?.spec.requirements.length),
    },
    {
      id: "models",
      label: tx("モデル", "Models"),
      icon: <Table2 className="w-3.5 h-3.5" />,
      badge:
        modelsFailed > 0 ? (
          <span className="w-1.5 h-1.5 rounded-full bg-rose-400" />
        ) : (
          count(models)
        ),
    },
    {
      id: "scenarios",
      label: tx("シナリオ", "Scenarios"),
      icon: <ListChecks className="w-3.5 h-3.5" />,
      badge: count(analysis?.spec.scenarios.length),
    },
    {
      id: "gate",
      label: "Gate",
      icon: <CircleCheck className="w-3.5 h-3.5" />,
    },
    {
      id: "compat",
      label: tx("互換性", "Compat"),
      icon: <GitCompareArrows className="w-3.5 h-3.5" />,
    },
    {
      id: "export",
      label: tx("出力", "Export"),
      icon: <FileOutput className="w-3.5 h-3.5" />,
    },
    {
      id: "rules",
      label: tx("ルール", "Rules"),
      icon: <BookOpen className="w-3.5 h-3.5" />,
    },
  ];

  const docLang = analysis?.lang ?? (ja ? "ja" : "en");

  return (
    <div className="h-full flex overflow-hidden">
      {/* 左: ファイル＆アウトライン */}
      <aside className="w-60 shrink-0 border-r border-[#192030] bg-[#0b0f17] flex flex-col min-h-0">
        <div className="px-3 pt-3 pb-2 flex items-center justify-between">
          <span className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
            {tx("仕様書", "Specs")}
          </span>
          <button
            onClick={() => setNewOpen(true)}
            className="p-1 rounded hover:bg-[#161e2e] text-slate-400 hover:text-slate-100"
            title={tx("新しい仕様書", "New spec")}
          >
            <FilePlus2 className="w-3.5 h-3.5" />
          </button>
        </div>
        <div className="px-1.5 max-h-[34%] overflow-auto">
          {isNew && path && (
            <FileRow
              path={path}
              active
              dirty
              badge={tx("新規", "new")}
              onClick={() => {}}
            />
          )}
          {files?.map((f) => (
            <FileRow
              key={f.path}
              path={f.path}
              active={f.path === path}
              dirty={f.path === path && dirty}
              readOnly={!f.writable}
              health={health[f.path]}
              onClick={() => {
                if (f.path === path) return;
                if (
                  dirty &&
                  !window.confirm(
                    tx(
                      "未保存の変更を破棄して開きますか？",
                      "Discard unsaved changes?",
                    ),
                  )
                )
                  return;
                void openFile(f.path);
              }}
            />
          ))}
        </div>
        <div className="px-3 pt-3 pb-1.5 border-t border-[#161d2b] mt-2 flex items-center justify-between">
          <span className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
            {tx("論理構造", "Structure")}
          </span>
          {analyzing && (
            <Loader2 className="w-3 h-3 animate-spin text-slate-500" />
          )}
        </div>
        <div className="flex-1 min-h-0 overflow-auto px-1.5 pb-3">
          {analysis?.outline.map((n, i) => (
            <OutlineItem
              key={`${n.kind}:${n.line}:${i}`}
              node={n}
              depth={0}
              cursorLine={cursor.line}
              collapsed={collapsed}
              onToggle={(k) => setCollapsed((c) => ({ ...c, [k]: !c[k] }))}
              onJump={jumpLine}
            />
          ))}
        </div>
      </aside>

      {/* 中央: エディタ */}
      <section className="flex-1 min-w-0 flex flex-col min-h-0">
        <div className="h-10 shrink-0 px-3 border-b border-[#192030] bg-[#0c1018] flex items-center gap-2">
          <FileText className="w-4 h-4 text-indigo-300 shrink-0" />
          <span
            className="font-mono text-[12.5px] text-slate-100 truncate shrink-0 max-w-[38%]"
            title={path ?? ""}
          >
            {path ?? tx("無題", "untitled")}
          </span>
          {dirty && (
            <span
              className="w-2 h-2 rounded-full bg-amber-400 shrink-0"
              title={tx("未保存", "Unsaved")}
            />
          )}
          {!writable && (
            <span
              title={tx(
                "規約外の場所のため保存できません（specs/ 配下か *.spec.md に移すと編集できます）",
                "Outside the spec conventions — move it under specs/ or name it *.spec.md to edit",
              )}
            >
              <Badge tone="amber">
                <Lock className="w-3 h-3" /> {tx("読み取り専用", "read-only")}
              </Badge>
            </span>
          )}
          {/* パンくずは深い側の 2 階層だけを出し、狭いときは丸ごと隠す（細切れの「割 > 割」を避ける） */}
          <span className="flex-1 min-w-0 hidden xl:flex items-center gap-1 text-[11px] text-slate-500 overflow-hidden whitespace-nowrap">
            {breadcrumb
              .filter((b, i, xs) => i === 0 || xs[i - 1].name !== b.name)
              .slice(-2)
              .map((b, i) => (
                <span
                  key={i}
                  className="flex items-center gap-1 min-w-0 max-w-[50%]"
                >
                  <ChevronRight className="w-3 h-3 shrink-0" />
                  <button
                    onClick={() => jumpLine(b.line)}
                    className={`hover:text-slate-200 truncate ${b.kind === "requirement" ? "font-mono" : ""}`}
                  >
                    {b.name}
                  </button>
                </span>
              ))}
          </span>
          <div className="flex-1 min-w-0 xl:hidden" />
          <div className="relative shrink-0">
            <button
              onClick={() => setInsertOpen((v) => !v)}
              disabled={!writable}
              title={tx(
                "ブロック挿入（行頭で / でも挿入できます）",
                "Insert block (or type / at the start of a line)",
              )}
              className="whitespace-nowrap px-2 py-1 rounded-md bg-[#121826] hover:bg-[#1a2235] border border-[#232e46] text-[11.5px] text-slate-200 inline-flex items-center gap-1 disabled:opacity-40"
            >
              <Plus className="w-3.5 h-3.5 text-indigo-300" />{" "}
              <span className="hidden xl:inline">{tx("挿入", "Insert")}</span>
              <ChevronDown className="w-3 h-3 text-slate-500" />
            </button>
            {insertOpen && (
              <>
                <div
                  className="fixed inset-0 z-30"
                  onClick={() => setInsertOpen(false)}
                />
                <div className="absolute right-0 top-8 z-40 w-72 rounded-lg border border-[#26324b] bg-[#0f1522] shadow-2xl py-1 max-h-96 overflow-auto">
                  {proseSnippets(docLang === "ja").map((s) => (
                    <button
                      key={s.id}
                      onClick={() => {
                        setInsertOpen(false);
                        editorRef.current?.insertSnippet(s.template);
                      }}
                      className="w-full text-left px-3 py-1.5 hover:bg-[#182238] flex items-center justify-between gap-2"
                    >
                      <span className="font-mono text-[12px] text-slate-100">
                        {s.label}
                      </span>
                      <span className="text-[10.5px] text-slate-500 truncate">
                        {s.detail}
                      </span>
                    </button>
                  ))}
                </div>
              </>
            )}
          </div>
          <select
            value={options.lang ?? ""}
            onChange={(e) =>
              setOptions((o) => ({
                ...o,
                lang: (e.target.value || undefined) as ProseOptions["lang"],
              }))
            }
            title={tx("診断メッセージの言語", "Language of the findings")}
            className="shrink-0 bg-[#121826] border border-[#232e46] rounded-md px-1.5 py-1 text-[11.5px] text-slate-200"
          >
            <option value="">{tx("言語: 自動", "Lang: auto")}</option>
            <option value="ja">日本語</option>
            <option value="en">English</option>
          </select>
          <button
            onClick={() => void save()}
            disabled={(!dirty && !isNew) || !writable}
            title={`${tx("保存", "Save")} (⌘S)`}
            className="shrink-0 whitespace-nowrap px-2.5 py-1 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:bg-[#1a2235] disabled:text-slate-500 text-white text-[11.5px] font-medium inline-flex items-center gap-1"
          >
            <Save className="w-3.5 h-3.5" /> {tx("保存…", "Save…")}
          </button>
        </div>

        {diskChanged && (
          <div className="px-3 py-1.5 bg-amber-500/10 border-b border-amber-500/30 text-[11.5px] text-amber-200 flex items-center gap-2">
            <AlertTriangle className="w-3.5 h-3.5" />
            {tx(
              "このファイルはディスク上で変更されました。",
              "This file changed on disk.",
            )}
            <button
              onClick={() => path && void openFile(path)}
              className="underline hover:text-amber-100"
            >
              {tx("ディスクの内容を読み込む", "Reload from disk")}
            </button>
            <button
              onClick={() => setDiskChanged(false)}
              className="ml-auto text-amber-300/70 hover:text-amber-100"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        )}

        <div className="flex-1 min-h-0">
          <ProseEditor
            handleRef={editorRef}
            docKey={`${path ?? ""}#${docGen}`}
            value={text}
            readOnly={!writable}
            onChange={setText}
            analysis={analysis}
            analyzedText={analyzedText}
            lintDiagnostics={lintDiagnostics}
            coverageMarks={coverageMarks}
            locale={locale}
            onSave={() => void save()}
            onCoverageClick={onCoverageClick}
            onCursor={(line, col, pos) => setCursor({ line, col, pos })}
          />
        </div>

        {problemsOpen && (
          <ProblemsPanel
            diagnostics={(analysis?.diagnostics ?? []).filter(
              (d) => showNotes || d.severity !== "note",
            )}
            onJump={jumpDiag}
            onClose={() => setProblemsOpen(false)}
          />
        )}

        {/* ステータスバー */}
        <div className="h-7 shrink-0 px-3 border-t border-[#192030] bg-[#0b0f17] flex items-center gap-3 text-[11px] text-slate-400 select-none whitespace-nowrap overflow-hidden [&>*]:shrink-0">
          <button
            onClick={() => setTab("health")}
            className={`inline-flex items-center gap-1.5 font-medium ${!analysis ? "text-slate-500" : analysis.ok ? "text-emerald-300" : "text-rose-300"}`}
          >
            {analyzing ? (
              <Loader2 className="w-3 h-3 animate-spin" />
            ) : analysis?.ok ? (
              <ShieldCheck className="w-3.5 h-3.5" />
            ) : (
              <AlertCircle className="w-3.5 h-3.5" />
            )}
            {!analysis
              ? tx("検査中…", "Checking…")
              : analysis.ok
                ? tx("論理エラーなし", "Logic OK")
                : tx("論理エラーあり", "Logic errors")}
          </button>
          <button
            onClick={() => setProblemsOpen((v) => !v)}
            className="inline-flex items-center gap-2 hover:text-slate-100"
          >
            <PanelBottom className="w-3.5 h-3.5" />
            <span className={counts.errors ? "text-rose-300" : ""}>
              ✕ {counts.errors}
            </span>
            <span className={counts.warnings ? "text-amber-300" : ""}>
              ⚠ {counts.warnings}
            </span>
          </button>
          <button
            onClick={() => setShowNotes((v) => !v)}
            className={`hidden md:inline hover:text-slate-100 ${showNotes ? "text-slate-200" : "text-slate-600"}`}
            title={tx(
              "注記（note）をエディタにも表示",
              "Show notes in the editor",
            )}
          >
            ⓘ {counts.notes}
          </button>
          {analysis && (
            <span
              className="hidden lg:inline font-mono"
              title={tx("形式化カバレッジ", "Formalization coverage")}
            >
              {tx("形式化", "formalized")} {analysis.spec.metrics.coverage}%
            </span>
          )}
          {analysis && models > 0 && (
            <span
              className={`hidden xl:inline font-mono ${modelsFailed ? "text-rose-300" : "text-emerald-300/80"}`}
            >
              {models - modelsFailed}/{models} {tx("証明", "proved")}
            </span>
          )}
          <div className="flex-1" />
          {analysis && (
            <span className="font-mono text-slate-500">
              {(analysis.stats.elapsed_us / 1000).toFixed(1)}ms
            </span>
          )}
          <span className="font-mono whitespace-nowrap">
            Ln {cursor.line}, Col {cursor.col}
          </span>
          <span className="text-slate-500 whitespace-nowrap hidden lg:inline">
            rubicon {analysis?.stats.rubicon_version ?? ""}
          </span>
        </div>
      </section>

      {/* 右: 検査パネル群 */}
      <div
        onMouseDown={startResize}
        className="w-1 shrink-0 cursor-col-resize bg-[#121826] hover:bg-indigo-500/50 transition"
      />
      <section
        style={{ width: rightWidth }}
        className="shrink-0 flex flex-col min-h-0 bg-[#0b0f17]"
      >
        <div className="h-10 shrink-0 px-1.5 border-b border-[#192030] flex items-center gap-0.5 overflow-x-auto">
          {tabs.map((t) => {
            const compact = rightWidth < 720 && tab !== t.id;
            return (
              <button
                key={t.id}
                onClick={() => setTab(t.id)}
                title={t.label}
                className={`px-2.5 py-1.5 rounded-md text-[11.5px] inline-flex items-center gap-1.5 whitespace-nowrap ${
                  tab === t.id
                    ? "bg-[#172036] text-slate-100"
                    : "text-slate-400 hover:text-slate-100 hover:bg-[#121a2a]"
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
          {tab === "health" && (
            <HealthPanel
              analysis={analysis}
              onJumpLine={jumpLine}
              onJumpDiag={jumpDiag}
              onOpenDecision={openDecision}
              onOpenMachine={openMachine}
              onCopyAgentReport={() => void copyAgentReport()}
            />
          )}
          {tab === "reqs" && (
            <RequirementsPanel
              analysis={analysis}
              focusRequirement={cursorReq}
              onJumpLine={jumpLine}
              onOpenDecision={openDecision}
              onOpenMachine={openMachine}
            />
          )}
          {tab === "models" && (
            <ModelsPanel
              analysis={analysis}
              focus={focusModel}
              onFocus={setFocusModel}
              onJumpLine={jumpLine}
              readOnly={!writable}
              onInsertRows={(after, rows) =>
                editorRef.current?.insertAfterLine(after, rows)
              }
            />
          )}
          {tab === "scenarios" && (
            <ScenariosPanel analysis={analysis} onJumpLine={jumpLine} />
          )}
          {tab === "gate" && (
            <GatePanel
              path={isNew ? null : path}
              text={text}
              ok={!!analysis?.ok}
              options={options}
              onJumpLine={jumpLine}
              onStagePlan={onStagePlan}
              onOpenScene={(s) => {
                setScene(s);
                setTab("export");
              }}
              notify={notify}
            />
          )}
          {tab === "compat" && (
            <CompatPanel
              path={isNew ? null : path}
              text={text}
              savedText={savedText}
              options={options}
              onJumpLine={jumpLine}
              notify={notify}
            />
          )}
          {tab === "export" && (
            <ExportPanel
              path={path}
              text={text}
              options={options}
              cursorLine={cursor.line}
              scene={scene}
              onSceneChange={setScene}
              onJumpLine={jumpLine}
              notify={notify}
            />
          )}
          {tab === "rules" && (
            <RulesPanel
              analysis={analysis}
              focusRule={focusRule}
              onFocusRule={setFocusRule}
              onJumpLine={jumpLine}
            />
          )}
        </div>
      </section>

      {newOpen && (
        <NewSpecDialog
          templates={templates}
          existing={files?.map((f) => f.path) ?? []}
          onClose={() => setNewOpen(false)}
          onCreate={(tpl, p) => {
            if (
              dirty &&
              !window.confirm(
                tx("未保存の変更を破棄しますか？", "Discard unsaved changes?"),
              )
            )
              return;
            createFromTemplate(tpl, p);
          }}
        />
      )}
    </div>
  );
}

function count(n: number | undefined) {
  if (!n) return null;
  return (
    <span className="text-[10px] px-1 rounded bg-[#1b2438] text-slate-300 font-mono">
      {n}
    </span>
  );
}

function FileRow({
  path,
  active,
  dirty,
  badge,
  readOnly,
  health,
  onClick,
}: {
  path: string;
  active: boolean;
  dirty?: boolean;
  badge?: string;
  readOnly?: boolean;
  health?: FileHealth;
  onClick: () => void;
}) {
  const name = path.split("/").pop();
  const dir = path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
  const dot = !health
    ? null
    : health.errors > 0
      ? "bg-rose-400"
      : health.warnings > 0
        ? "bg-amber-400"
        : "bg-emerald-400";
  return (
    <button
      onClick={onClick}
      title={
        health
          ? `${path}\n✕ ${health.errors} ⚠ ${health.warnings} · ${health.coverage}%`
          : path
      }
      className={`w-full text-left px-2 py-1 rounded-md flex items-center gap-1.5 ${active ? "bg-indigo-600/20 text-slate-100" : "text-slate-300 hover:bg-[#131a28]"}`}
    >
      {readOnly ? (
        <Lock className="w-3.5 h-3.5 shrink-0 text-slate-600" />
      ) : (
        <FileText
          className={`w-3.5 h-3.5 shrink-0 ${active ? "text-indigo-300" : "text-slate-500"}`}
        />
      )}
      <span className="font-mono text-[12px] truncate">{name}</span>
      {dir && (
        <span className="text-[10px] text-slate-600 truncate">{dir}</span>
      )}
      <span className="flex-1" />
      {badge && <Badge tone="indigo">{badge}</Badge>}
      {health && (
        <span className="text-[9.5px] font-mono text-slate-500">
          {health.coverage}%
        </span>
      )}
      {dot && <span className={`w-1.5 h-1.5 rounded-full shrink-0 ${dot}`} />}
      {dirty && (
        <span className="w-1.5 h-1.5 rounded-full bg-amber-400 shrink-0" />
      )}
    </button>
  );
}

function OutlineItem({
  node,
  depth,
  cursorLine,
  collapsed,
  onToggle,
  onJump,
}: {
  node: OutlineNode;
  depth: number;
  cursorLine: number;
  collapsed: Record<string, boolean>;
  onToggle: (key: string) => void;
  onJump: (line: number) => void;
}) {
  const key = `${node.kind}:${node.name}:${node.line}`;
  const st = OUTLINE_ICON[node.kind];
  const hasKids = (node.children?.length ?? 0) > 0;
  const isCollapsed = collapsed[key] ?? false;
  const inside = cursorLine >= node.line && cursorLine <= node.end_line;
  return (
    <div>
      <div
        className={`group flex items-center gap-1 rounded-md pr-1 ${inside && !hasKids ? "bg-[#141c2c]" : ""} hover:bg-[#131a28]`}
        style={{ paddingLeft: 4 + depth * 11 }}
      >
        <button
          onClick={() => hasKids && onToggle(key)}
          className={`w-3.5 h-5 flex items-center justify-center text-slate-600 ${hasKids ? "" : "invisible"}`}
        >
          {isCollapsed ? (
            <ChevronRight className="w-3 h-3" />
          ) : (
            <ChevronDown className="w-3 h-3" />
          )}
        </button>
        <button
          onClick={() => onJump(node.line)}
          className="flex-1 min-w-0 flex items-center gap-1.5 py-0.5 text-left"
          title={node.detail}
        >
          <span className={`w-3.5 text-center text-[11px] font-bold ${st.cls}`}>
            {st.icon}
          </span>
          <span
            className={`text-[11.5px] ${node.kind === "requirement" ? "font-mono shrink-0" : "truncate"} ${inside ? "text-slate-50" : node.kind === "section" ? "text-slate-300" : "text-slate-300"}`}
          >
            {node.name}
          </span>
          {node.kind === "requirement" && node.detail && (
            <span className="text-[10px] text-slate-600 truncate">
              {node.detail}
            </span>
          )}
          <span className="flex-1" />
          {node.errors > 0 ? (
            <span className="text-[9.5px] font-mono text-rose-300">
              {node.errors}
            </span>
          ) : node.warnings > 0 && node.kind !== "section" ? (
            <span className="text-[9.5px] font-mono text-amber-300/80">
              {node.warnings}
            </span>
          ) : null}
          {node.status && (
            <span
              className={`w-1.5 h-1.5 rounded-full shrink-0 ${STATUS_DOT[node.status] ?? "bg-slate-600"}`}
              title={node.status}
            />
          )}
        </button>
      </div>
      {hasKids && !isCollapsed && (
        <div>
          {node.children!.map((c, i) => (
            <OutlineItem
              key={`${c.kind}:${c.line}:${i}`}
              node={c}
              depth={depth + 1}
              cursorLine={cursorLine}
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

function ProblemsPanel({
  diagnostics,
  onJump,
  onClose,
}: {
  diagnostics: ProseDiagnostic[];
  onJump: (d: ProseDiagnostic) => void;
  onClose: () => void;
}) {
  const { tx } = useTx();
  return (
    <div className="h-44 shrink-0 border-t border-[#192030] bg-[#0a0e15] flex flex-col">
      <div className="h-7 px-3 flex items-center gap-2 border-b border-[#151c2a] text-[11px] text-slate-400">
        <span className="font-semibold uppercase tracking-wider">
          {tx("問題", "Problems")}
        </span>
        <span className="font-mono">{diagnostics.length}</span>
        <div className="flex-1" />
        <button onClick={onClose} className="hover:text-slate-100">
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
      <div className="flex-1 overflow-auto py-1">
        {diagnostics.length === 0 && (
          <div className="px-3 py-2 text-[11.5px] text-emerald-300/80 flex items-center gap-1.5">
            <Sparkles className="w-3.5 h-3.5" />{" "}
            {tx("問題はありません。", "No problems.")}
          </div>
        )}
        {diagnostics.map((d, i) => (
          <button
            key={i}
            onClick={() => onJump(d)}
            className="w-full text-left px-3 py-1 hover:bg-[#111827] flex items-start gap-2"
          >
            <SeverityIcon s={d.severity} className="w-3.5 h-3.5 mt-0.5" />
            <div className="min-w-0">
              <div className="text-[12px] text-slate-100">
                <span className="font-mono text-slate-500 mr-1.5">
                  {d.code}
                </span>
                {d.message}
                <span className="text-slate-600 font-mono ml-2">
                  L{d.range.line}
                </span>
              </div>
              {d.notes?.map((n) => (
                <div key={n} className="text-[11px] font-mono text-rose-200/80">
                  {n}
                </div>
              ))}
              {d.help && (
                <div className="text-[11px] text-indigo-200/80">
                  help: {d.help}
                </div>
              )}
            </div>
          </button>
        ))}
      </div>
    </div>
  );
}

function Welcome({
  templates,
  onPick,
  onCustom,
}: {
  templates: ProseTemplate[];
  onPick: (t: ProseTemplate) => void;
  onCustom: () => void;
}) {
  const { tx, locale } = useTx();
  const ja = locale !== "en";
  const sorted = [...templates].sort(
    (a, b) =>
      Number((b.lang === "ja") === ja) - Number((a.lang === "ja") === ja),
  );
  return (
    <div className="h-full overflow-auto">
      <div className="max-w-4xl mx-auto px-8 py-12">
        <div className="flex items-center gap-2 text-indigo-300 text-xs font-semibold uppercase tracking-wider">
          <FileText className="w-4 h-4" /> Prose Studio · rubicon
        </div>
        <h1 className="text-2xl font-semibold text-slate-50 mt-2">
          {tx(
            "日本語の仕様書を、論理で検査する。",
            "Lint the logic of the spec you already write.",
          )}
        </h1>
        <p className="text-sm text-slate-400 mt-2 leading-relaxed max-w-2xl">
          {tx(
            "普段どおりの Markdown で仕様書を書くだけで、要件 ID の重複・未定義参照・曖昧な語・矛盾する数値制約・判定表の抜け漏れと重なり・状態遷移の行き止まりを、入力するたびに見つけます。LLM もネットワークも使わない決定論的な検査です。",
            "Write ordinary Markdown. Every keystroke finds duplicate ids, dangling references, vague words, contradictory numbers, decision tables with gaps or overlaps, and state machines that get stuck — deterministically, with no LLM and no network.",
          )}
        </p>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3 mt-8">
          {sorted.map((t) => (
            <button
              key={t.id}
              onClick={() => onPick(t)}
              className="text-left rounded-xl border border-[#1f2a40] bg-[#0d121c] hover:border-indigo-500/60 hover:bg-[#101727] p-4 transition"
            >
              <div className="flex items-center gap-2">
                <span className="text-sm font-semibold text-slate-100">
                  {t.title}
                </span>
                <Badge tone={t.id.startsWith("broken") ? "rose" : "slate"}>
                  {t.lang}
                </Badge>
              </div>
              <div className="text-[11.5px] text-slate-500 mt-1">
                {t.description}
              </div>
              <div className="text-[11px] font-mono text-indigo-300/80 mt-2">
                {t.file_name}
              </div>
            </button>
          ))}
        </div>
        <button
          onClick={onCustom}
          className="mt-4 text-xs text-slate-400 hover:text-slate-100 underline underline-offset-2"
        >
          {tx("パスを指定して作成…", "Create at a custom path…")}
        </button>
      </div>
    </div>
  );
}

/** rubicon の規約（サンドボックスの書き込み許可）に合うパスか */
export function isSpecPath(p: string): boolean {
  const norm = p.replace(/^\.\//, "");
  if (
    !norm ||
    norm.startsWith("/") ||
    norm.split("/").includes("..") ||
    norm.startsWith(".git/")
  )
    return false;
  const name = (norm.split("/").pop() ?? "").toLowerCase();
  if (/secret|credential/.test(name)) return false;
  if (name === "spec.md") return true;
  if (/^.+\.(spec\.md|feature\.md|feature)$/.test(name)) return true;
  const dirs = norm
    .split("/")
    .slice(0, -1)
    .map((d) => d.toLowerCase());
  return (
    /\.(md|markdown)$/.test(name) &&
    name !== "readme.md" &&
    dirs.includes("specs")
  );
}

function NewSpecDialog({
  templates,
  existing,
  onClose,
  onCreate,
}: {
  templates: ProseTemplate[];
  existing: string[];
  onClose: () => void;
  onCreate: (t: ProseTemplate, path: string) => void;
}) {
  const { tx } = useTx();
  const [sel, setSel] = useState(templates[0]?.id ?? "");
  const tpl = templates.find((t) => t.id === sel) ?? templates[0];
  const [p, setP] = useState(tpl?.file_name ?? "specs/spec.md");
  useEffect(() => {
    if (tpl) setP(tpl.file_name);
  }, [tpl]);
  const valid = isSpecPath(p);
  const exists = existing.includes(p.replace(/^\.\//, ""));
  return (
    <div
      className="fixed inset-0 z-50 bg-black/60 flex items-center justify-center"
      onClick={onClose}
    >
      <div
        className="w-[660px] max-w-[92vw] rounded-xl border border-[#26324b] bg-[#0d121c] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-4 py-3 border-b border-[#1c2537] flex items-center">
          <FilePlus2 className="w-4 h-4 text-indigo-300 mr-2" />
          <span className="text-sm font-semibold text-slate-100">
            {tx("新しい仕様書", "New specification")}
          </span>
          <div className="flex-1" />
          <button
            onClick={onClose}
            className="text-slate-500 hover:text-slate-100"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
        <div className="p-4 grid grid-cols-2 gap-2 max-h-[50vh] overflow-auto">
          {templates.map((t) => (
            <button
              key={t.id}
              onClick={() => setSel(t.id)}
              className={`text-left rounded-lg border p-3 ${t.id === sel ? "border-indigo-500/70 bg-indigo-500/10" : "border-[#1f2a40] hover:border-[#33415f]"}`}
            >
              <div className="text-[12.5px] font-semibold text-slate-100">
                {t.title}
              </div>
              <div className="text-[11px] text-slate-500 mt-0.5">
                {t.description}
              </div>
            </button>
          ))}
        </div>
        <div className="px-4 pb-4">
          <label className="text-[11px] text-slate-400">
            {tx("保存先（リポジトリ相対）", "Path (relative to the repo)")}
          </label>
          <input
            value={p}
            onChange={(e) => setP(e.target.value)}
            className="mt-1 w-full bg-[#0a0e16] border border-[#25304a] rounded-md px-2.5 py-1.5 text-[12.5px] font-mono text-slate-100 outline-none focus:border-indigo-500"
          />
          {!valid && (
            <div className="text-[11px] text-rose-300 mt-1">
              {tx(
                "spec.md・*.spec.md・*.feature(.md)・specs/ 配下の .md のいずれかにしてください",
                "Use spec.md, *.spec.md, *.feature(.md), or a .md under specs/",
              )}
            </div>
          )}
          {exists && (
            <div className="text-[11px] text-amber-300 mt-1">
              {tx(
                "同名のファイルがあります（保存時に上書きの差分が表示されます）",
                "A file with this name exists (saving shows an overwrite diff)",
              )}
            </div>
          )}
          <div className="flex justify-end gap-2 mt-3">
            <button
              onClick={onClose}
              className="px-3 py-1.5 rounded-md text-xs text-slate-300 hover:bg-[#172036]"
            >
              {tx("キャンセル", "Cancel")}
            </button>
            <button
              disabled={!valid || !tpl}
              onClick={() => tpl && onCreate(tpl, p.replace(/^\.\//, ""))}
              className="px-3 py-1.5 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:opacity-40 text-xs text-white font-medium"
            >
              {tx("エディタで開く", "Open in editor")}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
