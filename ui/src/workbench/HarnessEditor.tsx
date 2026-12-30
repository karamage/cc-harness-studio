import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { closeBrackets, closeBracketsKeymap, completionKeymap } from '@codemirror/autocomplete';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { bracketMatching, foldGutter, foldKeymap, indentOnInput } from '@codemirror/language';
import { forceLinting, lintKeymap } from '@codemirror/lint';
import { getChunks, getOriginalDoc, goToNextChunk, goToPreviousChunk, unifiedMergeView } from '@codemirror/merge';
import { highlightSelectionMatches, search, searchKeymap } from '@codemirror/search';
import { Compartment, EditorState, Prec, StateEffect, StateField, type StateEffect as Effect } from '@codemirror/state';
import {
  crosshairCursor,
  Decoration,
  type DecorationSet,
  drawSelection,
  dropCursor,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
  rectangularSelection,
} from '@codemirror/view';
import { ArrowUp, Loader2, MessageSquarePlus, Scissors, Sparkles, X } from 'lucide-react';
import { useL } from '../i18n/useL';
import { useActions } from './actions';
import { runComposer } from './api';
import { harnessExtensions, languageExtension, refAt, type HarnessContext } from './extensions';
import { KEYS, label } from './keys';
import type { RefactorTarget } from './refactor';
import { RefactorMenu } from './RefactorMenu';
import { composerIntent, cursorSignal, refactorIntent, selectionSignal } from './signal';
import { type Doc, type Reveal, workbench } from './store';
import { studioTheme } from './theme';
import type { Selection } from './types';

const JA_PHRASES: Record<string, string> = {
  Find: '検索',
  Replace: '置換後',
  next: '次へ',
  previous: '前へ',
  all: 'すべて選択',
  'match case': '大文字小文字を区別',
  regexp: '正規表現',
  'by word': '単語単位',
  replace: '置換',
  'replace all': 'すべて置換',
  close: '閉じる',
  'current match': '現在の一致',
  'replaced $ matches': '$ 件を置換しました',
  'replaced match on line $': '$ 行目を置換しました',
  'on line': '行',
  'Go to line': '行へ移動',
  go: '移動',
  'No diagnostics': '指摘はありません',
  Diagnostics: '指摘',
  '$ unchanged lines': '変更のない $ 行',
  'Control character': '制御文字',
  'Fold line': '折りたたむ',
  'Unfold line': '開く',
};

const flash = StateEffect.define<number | null>();
const flashField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(v, tr) {
    for (const e of tr.effects) {
      if (e.is(flash)) {
        return e.value === null ? Decoration.none : Decoration.set(Decoration.line({ class: 'wb-flash' }).range(e.value));
      }
    }
    return v.map(tr.changes);
  },
  provide: (f) => EditorView.decorations.from(f),
});

/** 共通の前後を残して差し替える。カーソル位置と元に戻す履歴を壊さない。 */
function replaceDoc(view: EditorView, next: string, effects?: Effect<unknown>[]) {
  const cur = view.state.doc.toString();
  if (cur === next) {
    if (effects?.length) view.dispatch({ effects });
    return;
  }
  let s = 0;
  while (s < cur.length && s < next.length && cur[s] === next[s]) s++;
  let e = 0;
  while (e < cur.length - s && e < next.length - s && cur[cur.length - 1 - e] === next[next.length - 1 - e]) e++;
  view.dispatch({ changes: { from: s, to: cur.length - e, insert: next.slice(s, next.length - e) }, effects });
}

interface Props {
  doc: Doc;
  ctx: HarnessContext;
  reveal: Reveal | null;
  aiAvailable: boolean;
  onSave: () => void;
}

interface Anchor {
  top: number;
  left: number;
  below: number;
}

export function HarnessEditor({ doc, ctx, reveal, aiAvailable, onSave }: Props) {
  const L = useL();
  const actions = useActions();
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const states = useRef(new Map<string, { state: EditorState; scroll: Effect<unknown> }>());
  const shown = useRef<string | null>(null);
  const merge = useRef(new Compartment());
  const readOnly = useRef(new Compartment());
  const phrases = useRef(new Compartment());
  const reviewKind = useRef<string | null>(null);
  const [anchor, setAnchor] = useState<Anchor | null>(null);
  const [inline, setInline] = useState<{ sel: Selection; content: string } | null>(null);
  const [refactor, setRefactor] = useState<{ target: RefactorTarget; at: Anchor } | null>(null);

  // CodeMirror 側の関数から常に最新の props を読む
  const live = useRef({ ctx, onSave, aiAvailable, ja: ctx.ja });
  live.current = { ctx, onSave, aiAvailable, ja: ctx.ja };

  const place = (v: EditorView): Anchor | null => {
    const { main } = v.state.selection;
    const at = v.coordsAtPos(main.from);
    const end = v.coordsAtPos(main.to, -1);
    const box = v.dom.getBoundingClientRect();
    if (!at || !end || end.bottom < box.top || at.top > box.bottom) return null;
    return { top: at.top - box.top, below: end.bottom - box.top, left: Math.max(8, at.left - box.left) };
  };

  const readSelection = (v: EditorView): Selection | null => {
    const { main } = v.state.selection;
    if (main.empty) return null;
    const a = v.state.doc.lineAt(main.from);
    const b = v.state.doc.lineAt(main.to > main.from && v.state.doc.lineAt(main.to).from === main.to ? main.to - 1 : main.to);
    return { path: live.current.ctx.path, from_line: a.number, to_line: b.number, text: v.state.sliceDoc(a.from, b.to) };
  };

  const openInline = (v: EditorView): boolean => {
    if (!live.current.aiAvailable || v.state.readOnly) return false;
    const line = v.state.doc.lineAt(v.state.selection.main.head);
    // 何も選んでいなければ、カーソルのある行を対象にする
    if (v.state.selection.main.empty) v.dispatch({ selection: { anchor: line.from, head: line.to } });
    const sel = readSelection(v) ?? { path: live.current.ctx.path, from_line: line.number, to_line: line.number, text: line.text };
    setAnchor(place(v) ?? { top: 40, below: 60, left: 8 });
    setInline({ sel, content: v.state.doc.toString() });
    return true;
  };

  const openRefactor = (v: EditorView): boolean => {
    if (v.state.readOnly) return false;
    const sel = readSelection(v);
    const line = v.state.doc.lineAt(v.state.selection.main.head).number;
    setInline(null);
    setRefactor({
      target: {
        path: live.current.ctx.path,
        content: v.state.doc.toString(),
        from_line: sel?.from_line ?? line,
        to_line: sel?.to_line ?? line,
        cursor: !sel,
      },
      at: place(v) ?? { top: 40, below: 60, left: 8 },
    });
    return true;
  };

  const makeState = (d: Doc) =>
    EditorState.create({
      doc: d.content,
      extensions: [
        lineNumbers(),
        foldGutter(),
        highlightActiveLine(),
        highlightActiveLineGutter(),
        highlightSpecialChars(),
        drawSelection(),
        dropCursor(),
        rectangularSelection(),
        crosshairCursor(),
        EditorState.allowMultipleSelections.of(true),
        history(),
        indentOnInput(),
        bracketMatching(),
        closeBrackets(),
        search({ top: true }),
        highlightSelectionMatches(),
        languageExtension(d.language),
        studioTheme,
        flashField,
        EditorView.lineWrapping,
        // 下に浮かぶ確認バーに、カーソルや変更箇所が隠れないようにする
        EditorView.scrollMargins.of(() => ({ bottom: 64 })),
        EditorView.contentAttributes.of({ style: 'padding-bottom: 72px' }),
        EditorView.contentAttributes.of({ 'aria-label': d.path }),
        phrases.current.of(EditorState.phrases.of(live.current.ja ? JA_PHRASES : {})),
        readOnly.current.of(EditorState.readOnly.of(!d.writable)),
        merge.current.of([]),
        harnessExtensions(() => live.current.ctx),
        Prec.high(
          keymap.of([
            { key: 'Mod-s', preventDefault: true, run: () => (live.current.onSave(), true) },
            { key: 'Mod-k', preventDefault: true, run: openInline },
            { key: 'Mod-.', preventDefault: true, run: openRefactor },
            {
              key: 'F12',
              run: (v) => {
                const ref = refAt(v, v.state.selection.main.head, live.current.ctx);
                if (ref?.path) live.current.ctx.openFile(ref.path);
                return !!ref;
              },
            },
            { key: 'Alt-F5', run: goToNextChunk, shift: goToPreviousChunk },
          ]),
        ),
        keymap.of([
          ...closeBracketsKeymap,
          ...defaultKeymap,
          ...searchKeymap,
          ...historyKeymap,
          ...foldKeymap,
          ...completionKeymap,
          ...lintKeymap,
          indentWithTab,
        ]),
        EditorView.updateListener.of((u) => {
          const path = live.current.ctx.path;
          if (shown.current !== path) return;
          if (u.docChanged) workbench.setContent(path, u.state.doc.toString());
          if (reviewKind.current) workbench.setReviewOriginal(path, getOriginalDoc(u.state).toString());
          if (u.selectionSet || u.docChanged || u.geometryChanged) {
            const { main } = u.state.selection;
            const line = u.state.doc.lineAt(main.head);
            cursorSignal.set({ line: line.number, col: main.head - line.from + 1, selected: main.to - main.from });
            const sel = readSelection(u.view);
            selectionSignal.set(sel);
            // 選択中に毎回測ると重いので、描画後にまとめて 1 回だけ測る
            u.view.requestMeasure({
              key: 'wb-anchor',
              read: (v) => (sel ? place(v) : null),
              write: (a) => setAnchor(a),
            });
          }
        }),
        EditorView.domEventHandlers({
          scroll: (_, v) => {
            v.requestMeasure({
              key: 'wb-anchor',
              read: (x) => (x.state.selection.main.empty ? null : place(x)),
              write: (a) => setAnchor(a),
            });
          },
        }),
      ],
    });

  // 下の useLayoutEffect が最初の描画から使うので、先に作っておく
  useLayoutEffect(() => {
    const v = new EditorView({ parent: host.current! });
    view.current = v;
    return () => {
      v.destroy();
      view.current = null;
      shown.current = null;
      cursorSignal.set(null);
      selectionSignal.set(null);
    };
  }, []);

  // 文書の切り替え。元に戻す履歴・カーソル・スクロール位置は文書ごとに保つ
  useLayoutEffect(() => {
    const v = view.current;
    if (!v || shown.current === doc.path) return;
    if (shown.current) states.current.set(shown.current, { state: v.state, scroll: v.scrollSnapshot() });
    const saved = states.current.get(doc.path);
    // 切り替えの途中で届く更新を、別の文書の編集として扱わない
    shown.current = null;
    reviewKind.current = null;
    v.setState(saved?.state ?? makeState(doc));
    if (saved) v.dispatch({ effects: [merge.current.reconfigure([]), saved.scroll] });
    shown.current = doc.path;
    setInline(null);
    setRefactor(null);
    setAnchor(null);
    v.focus();
  }, [doc.path]);

  // コマンドパレットから開かれたとき。前回の値では開かない
  const intent = refactorIntent.use();
  const handled = useRef(intent);
  useEffect(() => {
    if (intent === handled.current) return;
    handled.current = intent;
    if (view.current && !openRefactor(view.current)) actions.notify('err', L('このファイルは変更できません', 'This file cannot be changed'));
  }, [intent]);

  // 閉じたタブの状態を手放す
  useEffect(() => {
    const open = new Set(Object.keys(workbench.get().docs));
    for (const p of states.current.keys()) if (!open.has(p)) states.current.delete(p);
  }, [doc.path]);

  // 外からの内容の変更（AI の提案・元に戻す・ディスクの変更）と、差分表示の切り替え
  useLayoutEffect(() => {
    const v = view.current;
    if (!v || shown.current !== doc.path) return;
    replaceDoc(v, doc.content);
    const kind = doc.review ? doc.review.source : null;
    const same = kind === reviewKind.current && (!doc.review || getOriginalDoc(v.state).toString() === doc.review.original);
    if (same) return;
    reviewKind.current = null;
    const ext = doc.review
      ? unifiedMergeView({
          original: doc.review.original,
          gutter: true,
          mergeControls: (type, action) => chunkButton(type, action, doc.review!.source, live.current.ja),
        })
      : [];
    v.dispatch({ effects: merge.current.reconfigure(ext) });
    reviewKind.current = kind;
    const first = doc.review && getChunks(v.state)?.chunks[0];
    if (first) v.dispatch({ effects: EditorView.scrollIntoView(first.fromB, { y: 'start', yMargin: 48 }) });
  }, [doc.path, doc.content, doc.review, ctx.ja]);

  useEffect(() => {
    view.current?.dispatch({
      effects: [
        readOnly.current.reconfigure(EditorState.readOnly.of(!doc.writable)),
        phrases.current.reconfigure(EditorState.phrases.of(ctx.ja ? JA_PHRASES : {})),
      ],
    });
  }, [doc.path, doc.writable, ctx.ja]);

  useEffect(() => {
    const v = view.current;
    if (!v || !reveal || reveal.path !== doc.path) return;
    const line = v.state.doc.line(Math.min(Math.max(1, reveal.line), v.state.doc.lines));
    v.dispatch({
      selection: { anchor: line.from },
      effects: [EditorView.scrollIntoView(line.from, { y: 'center' }), flash.of(line.from)],
    });
    v.focus();
    const timer = window.setTimeout(() => view.current?.dispatch({ effects: flash.of(null) }), 1500);
    return () => window.clearTimeout(timer);
  }, [reveal?.nonce, doc.path]);

  // 一覧や指摘が更新されたら、入力を待たずに診断し直す
  useEffect(() => {
    if (view.current) {
      // forceLinting は未実行の予約があるときだけ働くため、空の更新で予約させる
      view.current.dispatch({ effects: flash.of(null) });
      forceLinting(view.current);
    }
  }, [ctx.listing, ctx.problems, ctx.base, ctx.ja, doc.path]);

  const showTools = anchor && !inline && !refactor && !doc.review && !!selectionSignal.get();

  return (
    <div className="relative h-full min-h-0">
      <div ref={host} className="h-full" />
      {showTools && (
        <div
          className="absolute z-30 flex overflow-hidden rounded-md border border-line-strong bg-float text-[11.5px] shadow-lg shadow-black/50"
          style={{ top: anchor.top > 40 ? anchor.top - 34 : anchor.below + 6, left: Math.min(anchor.left, 480) }}
          onMouseDown={(e) => e.preventDefault()}
        >
          {doc.writable && aiAvailable && (
            <button
              type="button"
              onClick={() => view.current && openInline(view.current)}
              className="flex items-center gap-1.5 px-2.5 py-1.5 text-slate-200 hover:bg-hover"
            >
              <Sparkles className="h-3 w-3 text-indigo-300" />
              {L('書き換える', 'Rewrite')}
              <span className="text-slate-500">{label(KEYS.palette)}</span>
            </button>
          )}
          {doc.writable && (
            <button
              type="button"
              onClick={() => view.current && openRefactor(view.current)}
              className="flex items-center gap-1.5 border-l border-line px-2.5 py-1.5 text-slate-200 hover:bg-hover"
            >
              <Scissors className="h-3 w-3 text-indigo-300" />
              {L('切り出す', 'Refactor')}
              <span className="text-slate-500">{label(KEYS.refactor)}</span>
            </button>
          )}
          <button
            type="button"
            onClick={() => composerIntent.set({ nonce: Date.now(), selection: selectionSignal.get()! })}
            className="flex items-center gap-1.5 border-l border-line px-2.5 py-1.5 text-slate-200 hover:bg-hover"
          >
            <MessageSquarePlus className="h-3 w-3 text-indigo-300" />
            {L('AI に聞く', 'Ask AI')}
            <span className="text-slate-500">{label(KEYS.chat)}</span>
          </button>
        </div>
      )}
      {refactor && (
        <RefactorMenu
          target={refactor.target}
          style={{
            top: Math.max(8, Math.min(refactor.at.below + 6, (host.current?.clientHeight ?? 400) - 260)),
            left: Math.max(8, Math.min(refactor.at.left, (host.current?.clientWidth ?? 700) - 336)),
          }}
          onClose={() => {
            setRefactor(null);
            view.current?.focus();
          }}
        />
      )}
      {inline && anchor && (
        <InlineEdit
          sel={inline.sel}
          content={inline.content}
          top={Math.min(anchor.below + 8, Math.max(60, (host.current?.clientHeight ?? 400) - 130))}
          onClose={() => {
            setInline(null);
            view.current?.focus();
          }}
        />
      )}
    </div>
  );
}

function chunkButton(type: 'accept' | 'reject', action: (e: MouseEvent) => void, source: 'ai' | 'save', ja: boolean) {
  const b = document.createElement('button');
  b.type = 'button';
  b.className = 'wb-chunk-btn';
  b.dataset.kind = type;
  // 自分の変更の確認では「採用」に意味がないので、元に戻すボタンだけを出す
  if (type === 'accept' && source === 'save') b.hidden = true;
  b.textContent = type === 'accept' ? (ja ? '採用' : 'Accept') : source === 'ai' ? (ja ? '却下' : 'Reject') : ja ? '元に戻す' : 'Revert';
  b.onmousedown = (e) => {
    e.preventDefault();
    action(e);
  };
  return b;
}

/** 選んだ行を、その場の指示で書き換える。 */
function InlineEdit({ sel, content, top, onClose }: { sel: Selection; content: string; top: number; onClose: () => void }) {
  const L = useL();
  const [text, setText] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const abort = useRef<AbortController | null>(null);
  useEffect(() => () => abort.current?.abort(), []);

  const run = async () => {
    if (!text.trim() || busy) return;
    setBusy(true);
    setError('');
    const ac = new AbortController();
    abort.current = ac;
    let replacement: string | null = null;
    let failed = '';
    try {
      await runComposer(
        { mode: 'inline', prompt: text, selection: sel, files: [{ path: sel.path, content }] },
        (ev) => {
          if (ev.type === 'replacement') replacement = ev.text;
          if (ev.type === 'error') failed = ev.message;
        },
        ac.signal,
      );
    } catch (e) {
      if (ac.signal.aborted) return;
      failed = e instanceof Error ? e.message : String(e);
    }
    setBusy(false);
    if (failed || replacement === null) return setError(failed || L('応答がありませんでした', 'No response'));
    const lines = content.split('\n');
    const next = [...lines.slice(0, sel.from_line - 1), replacement, ...lines.slice(sel.to_line)].join('\n');
    if (next === content) return setError(L('変更はありませんでした', 'No changes were suggested'));
    if (await workbench.propose(sel.path, content, next, true)) onClose();
    else setError(L('待っている間に内容が変わりました。もう一度実行してください', 'The text changed while waiting. Try again'));
  };

  return (
    <div
      className="absolute left-14 right-6 z-40 max-w-xl rounded-lg border border-indigo-400/50 bg-float p-2 shadow-2xl shadow-black/60"
      style={{ top }}
      onKeyDown={(e) => {
        if (e.key === 'Escape') {
          e.stopPropagation();
          onClose();
        }
      }}
    >
      <div className="flex items-start gap-2">
        <Sparkles className="mt-1.5 h-3.5 w-3.5 shrink-0 text-indigo-300" />
        <textarea
          autoFocus
          rows={Math.min(5, text.split('\n').length)}
          value={text}
          disabled={busy}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing && e.keyCode !== 229) {
              e.preventDefault();
              void run();
            }
          }}
          placeholder={L('どう書き換えますか？ 例: 短く、命令形で', 'How should this change? e.g. shorter, imperative')}
          className="min-h-7 flex-1 resize-none bg-transparent py-1 text-[12.5px] text-slate-100 outline-none placeholder:text-slate-500"
        />
        <button
          type="button"
          onClick={() => (busy ? onClose() : void run())}
          disabled={!busy && !text.trim()}
          aria-label={busy ? L('停止', 'Stop') : L('書き換える', 'Rewrite')}
          className="grid h-7 w-7 place-items-center rounded-md bg-indigo-600 text-white hover:bg-indigo-500 disabled:opacity-40"
        >
          {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <ArrowUp className="h-3.5 w-3.5" />}
        </button>
        <button type="button" onClick={onClose} aria-label={L('閉じる', 'Close')} className="grid h-7 w-6 place-items-center text-slate-400 hover:text-slate-100">
          <X className="h-3.5 w-3.5" />
        </button>
      </div>
      <div className="mt-1 pl-6 text-[11px] text-slate-400">
        {error ? (
          <span role="alert" className="text-rose-300">
            {error}
          </span>
        ) : busy ? (
          L('書き換え案を作っています… Esc で中止', 'Writing a suggestion… Esc to cancel')
        ) : (
          `${sel.path}:${sel.from_line}${sel.to_line > sel.from_line ? `-${sel.to_line}` : ''}`
        )}
      </div>
    </div>
  );
}

