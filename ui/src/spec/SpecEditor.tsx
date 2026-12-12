import { useEffect, useImperativeHandle, useRef, type Ref } from 'react';
import { EditorState, StateEffect, StateField, type Extension } from '@codemirror/state';
import {
  EditorView,
  Decoration,
  type DecorationSet,
  keymap,
  lineNumbers,
  highlightActiveLine,
  highlightActiveLineGutter,
  drawSelection,
  dropCursor,
  rectangularSelection,
  crosshairCursor,
  highlightSpecialChars,
} from '@codemirror/view';
import { defaultKeymap, history, historyKeymap, indentWithTab, toggleComment } from '@codemirror/commands';
import { bracketMatching, foldGutter, foldKeymap, indentOnInput } from '@codemirror/language';
import { autocompletion, closeBrackets, closeBracketsKeymap, completionKeymap, snippet } from '@codemirror/autocomplete';
import { lintGutter, setDiagnostics, lintKeymap, type Diagnostic } from '@codemirror/lint';
import { search, searchKeymap, highlightSelectionMatches } from '@codemirror/search';
import {
  metaLanguageSupport,
  metaCompletion,
  metaHover,
  metaEditorTheme,
  proofGutter,
  setProofMarks,
  type ProofMark,
} from './metaLanguage';
import type { SpecAnalysis } from './types';

export interface SpecEditorHandle {
  /** 指定範囲を選択して中央にスクロールし、行を一瞬ハイライトする */
  jumpTo: (from: number, to?: number) => void;
  /** 1 始まりの行へジャンプする */
  jumpToLine: (line: number) => void;
  /** カーソル位置にスニペット（`${placeholder}` 記法）を挿入する */
  insertSnippet: (template: string) => void;
  focus: () => void;
}

interface SpecEditorProps {
  value: string;
  /** 文書の識別子（ファイルパス）。変わるとエディタ状態（Undo 履歴を含む）を作り直す */
  docKey: string;
  onChange: (next: string) => void;
  /** 直近の解析結果と、その解析に使ったテキスト（不一致なら診断を適用しない） */
  analysis: SpecAnalysis | null;
  analyzedText: string | null;
  lintDiagnostics: Diagnostic[];
  proofMarks: ProofMark[];
  locale: string;
  onSave: () => void;
  onFormat: () => void;
  onProofClick: (mark: ProofMark) => void;
  onCursor?: (line: number, col: number, pos: number) => void;
  handleRef?: Ref<SpecEditorHandle>;
}

const flashEffect = StateEffect.define<{ from: number; to: number } | null>();
const flashField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(deco, tr) {
    deco = deco.map(tr.changes);
    for (const e of tr.effects) {
      if (e.is(flashEffect)) {
        if (!e.value) return Decoration.none;
        const { from, to } = e.value;
        const doc = tr.state.doc;
        const startLine = doc.lineAt(Math.min(from, doc.length)).number;
        const endLine = doc.lineAt(Math.min(to, doc.length)).number;
        const ranges = [];
        for (let l = startLine; l <= Math.min(endLine, startLine + 40); l++) {
          ranges.push(Decoration.line({ class: 'cm-flash-line' }).range(doc.line(l).from));
        }
        return Decoration.set(ranges);
      }
    }
    return deco;
  },
  provide: (f) => EditorView.decorations.from(f),
});

export function SpecEditor({
  value,
  docKey,
  onChange,
  analysis,
  analyzedText,
  lintDiagnostics,
  proofMarks,
  locale,
  onSave,
  onFormat,
  onProofClick,
  onCursor,
  handleRef,
}: SpecEditorProps) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const viewRef = useRef<EditorView | null>(null);
  const extensionsRef = useRef<Extension[]>([]);
  const docKeyRef = useRef(docKey);
  const analysisRef = useRef(analysis);
  const localeRef = useRef(locale);
  const cbRef = useRef({ onChange, onSave, onFormat, onProofClick, onCursor });
  analysisRef.current = analysis;
  localeRef.current = locale;
  cbRef.current = { onChange, onSave, onFormat, onProofClick, onCursor };

  useEffect(() => {
    const parent = hostRef.current;
    if (!parent) return;
    const extensions: Extension[] = [
      lineNumbers(),
      foldGutter({ openText: '▾', closedText: '▸' }),
      proofGutter((m) => cbRef.current.onProofClick(m)),
      lintGutter(),
      highlightActiveLineGutter(),
      highlightSpecialChars(),
      history(),
      drawSelection(),
      dropCursor(),
      EditorState.allowMultipleSelections.of(true),
      indentOnInput(),
      bracketMatching(),
      closeBrackets(),
      rectangularSelection(),
      crosshairCursor(),
      highlightActiveLine(),
      highlightSelectionMatches(),
      search({ top: true }),
      metaLanguageSupport(),
      autocompletion({
        override: [metaCompletion(() => analysisRef.current, () => localeRef.current)],
        icons: true,
      }),
      metaHover(() => analysisRef.current, () => localeRef.current),
      metaEditorTheme,
      flashField,
      EditorState.tabSize.of(2),
      keymap.of([
        {
          key: 'Mod-s',
          preventDefault: true,
          run: () => {
            cbRef.current.onSave();
            return true;
          },
        },
        {
          key: 'Shift-Alt-f',
          preventDefault: true,
          run: () => {
            cbRef.current.onFormat();
            return true;
          },
        },
        { key: 'Mod-/', run: toggleComment },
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
        if (u.docChanged) cbRef.current.onChange(u.state.doc.toString());
        if (u.selectionSet || u.docChanged) {
          const pos = u.state.selection.main.head;
          const line = u.state.doc.lineAt(pos);
          cbRef.current.onCursor?.(line.number, pos - line.from + 1, pos);
        }
      }),
    ];
    extensionsRef.current = extensions;
    const view = new EditorView({
      state: EditorState.create({ doc: value, extensions }),
      parent,
    });
    viewRef.current = view;
    return () => {
      view.destroy();
      viewRef.current = null;
    };
    // エディタは一度だけ生成し、以降は差分ディスパッチで同期する
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // 外部からのテキスト更新（ファイル切替・整形・グリッド編集）を同期
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    // 別ファイルを開いたときは Undo 履歴ごと作り直す（読み込み自体を Undo で取り消せないように）
    if (docKeyRef.current !== docKey) {
      docKeyRef.current = docKey;
      view.setState(EditorState.create({ doc: value, extensions: extensionsRef.current }));
      return;
    }
    const current = view.state.doc.toString();
    if (current === value) return;
    // 共通の前後部分を除いた最小差分だけを置換し、カーソルと履歴を保つ
    let start = 0;
    const minLen = Math.min(current.length, value.length);
    while (start < minLen && current.charCodeAt(start) === value.charCodeAt(start)) start++;
    let endCur = current.length;
    let endNew = value.length;
    while (endCur > start && endNew > start && current.charCodeAt(endCur - 1) === value.charCodeAt(endNew - 1)) {
      endCur--;
      endNew--;
    }
    view.dispatch({ changes: { from: start, to: endCur, insert: value.slice(start, endNew) } });
  }, [value, docKey]);

  // 解析結果（診断・証明ガター）を適用。解析時のテキストと現在の文書が一致する場合のみ。
  useEffect(() => {
    const view = viewRef.current;
    if (!view || analyzedText == null) return;
    if (view.state.doc.toString() !== analyzedText) return;
    view.dispatch(setDiagnostics(view.state, lintDiagnostics), { effects: setProofMarks.of(proofMarks) });
  }, [lintDiagnostics, proofMarks, analyzedText, docKey]);

  useImperativeHandle(
    handleRef,
    () => ({
      jumpTo: (from, to) => {
        const view = viewRef.current;
        if (!view) return;
        const len = view.state.doc.length;
        const a = Math.max(0, Math.min(from, len));
        const b = Math.max(a, Math.min(to ?? from, len));
        view.dispatch({
          selection: { anchor: a, head: b },
          effects: [EditorView.scrollIntoView(a, { y: 'center' }), flashEffect.of({ from: a, to: b })],
        });
        view.focus();
        window.setTimeout(() => view.dispatch({ effects: flashEffect.of(null) }), 900);
      },
      jumpToLine: (line) => {
        const view = viewRef.current;
        if (!view) return;
        const l = view.state.doc.line(Math.max(1, Math.min(line, view.state.doc.lines)));
        view.dispatch({
          selection: { anchor: l.from },
          effects: [EditorView.scrollIntoView(l.from, { y: 'center' }), flashEffect.of({ from: l.from, to: l.to })],
        });
        view.focus();
        window.setTimeout(() => view.dispatch({ effects: flashEffect.of(null) }), 900);
      },
      insertSnippet: (template) => {
        const view = viewRef.current;
        if (!view) return;
        const sel = view.state.selection.main;
        const line = view.state.doc.lineAt(sel.from);
        const indent = /^\s*/.exec(line.text)?.[0] ?? '';
        // 空行でなければ次の行へ挿入し、現在行のインデントに揃える
        const atEmpty = line.text.trim() === '';
        const indented = template.replace(/\n/g, `\n${indent}`);
        const from = atEmpty ? line.from + indent.length : line.to;
        const prefix = atEmpty ? '' : `\n${indent}`;
        view.focus();
        if (prefix) {
          view.dispatch({ changes: { from, insert: prefix }, selection: { anchor: from + prefix.length } });
        }
        const at = from + prefix.length;
        snippet(indented)(view, { label: '' }, at, atEmpty ? line.to : at);
      },
      focus: () => viewRef.current?.focus(),
    }),
    [],
  );

  return <div ref={hostRef} className="h-full w-full overflow-hidden" />;
}
