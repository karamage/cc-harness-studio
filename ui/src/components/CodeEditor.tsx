import { useEffect, useRef } from 'react';
import { EditorState } from '@codemirror/state';
import { EditorView, keymap, lineNumbers, highlightActiveLine, drawSelection } from '@codemirror/view';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { markdown } from '@codemirror/lang-markdown';
import { json } from '@codemirror/lang-json';
import { python } from '@codemirror/lang-python';
import { yaml } from '@codemirror/lang-yaml';
import { StreamLanguage } from '@codemirror/language';
import { shell } from '@codemirror/legacy-modes/mode/shell';
import { oneDark } from '@codemirror/theme-one-dark';

interface CodeEditorProps {
  value: string;
  language?: string;
  onChange?: (next: string) => void;
  onSave?: () => void;
  readOnly?: boolean;
  className?: string;
  focusLine?: number | null;
}

function getLangExtension(language?: string) {
  switch ((language || 'markdown').toLowerCase()) {
    case 'json':
      return json();
    case 'python':
    case 'py':
      return python();
    case 'yaml':
    case 'yml':
      return yaml();
    case 'shell':
    case 'sh':
    case 'bash':
      return StreamLanguage.define(shell);
    default:
      return markdown();
  }
}

export function CodeEditor({
  value,
  language = 'markdown',
  onChange,
  onSave,
  readOnly = false,
  className = '',
  focusLine,
}: CodeEditorProps) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const viewRef = useRef<EditorView | null>(null);
  const onChangeRef = useRef(onChange);
  const onSaveRef = useRef(onSave);
  onChangeRef.current = onChange;
  onSaveRef.current = onSave;

  useEffect(() => {
    const parent = hostRef.current;
    if (!parent) return;

    const extensions = [
      lineNumbers(),
      highlightActiveLine(),
      drawSelection(),
      history(),
      oneDark,
      getLangExtension(language),
      EditorView.lineWrapping,
      EditorState.readOnly.of(readOnly),
      keymap.of([
        ...defaultKeymap,
        ...historyKeymap,
        indentWithTab,
        {
          key: 'Mod-s',
          run: () => {
            onSaveRef.current?.();
            return true;
          },
        },
      ]),
      EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          onChangeRef.current?.(update.state.doc.toString());
        }
      }),
    ];

    const state = EditorState.create({
      doc: value,
      extensions,
    });

    const view = new EditorView({ state, parent });
    viewRef.current = view;

    return () => {
      view.destroy();
      viewRef.current = null;
    };
    // 言語または readOnly が変わったときのみ再マウント
  }, [language, readOnly]);

  // 外部からの value 更新を同期（カーソル位置を壊さないよう差分時のみ）
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const current = view.state.doc.toString();
    if (current !== value) {
      view.dispatch({
        changes: { from: 0, to: current.length, insert: value },
      });
    }
  }, [value]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view || !focusLine || focusLine < 1 || focusLine > view.state.doc.lines) return;
    const line = view.state.doc.line(focusLine);
    view.dispatch({ selection: { anchor: line.from }, effects: EditorView.scrollIntoView(line.from, { y: 'center' }) });
  }, [focusLine, language, readOnly]);

  return (
    <div
      ref={hostRef}
      className={`h-full w-full overflow-hidden rounded-lg border border-[#1e2638] bg-[#0c1018] ${className}`}
    />
  );
}
