import { useEffect, useRef } from 'react';
import { EditorState, RangeSetBuilder, StateEffect, StateField } from '@codemirror/state';
import {
  Decoration,
  type DecorationSet,
  EditorView,
  drawSelection,
  highlightActiveLine,
  keymap,
  lineNumbers,
} from '@codemirror/view';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { markdown } from '@codemirror/lang-markdown';
import { json } from '@codemirror/lang-json';
import { python } from '@codemirror/lang-python';
import { yaml } from '@codemirror/lang-yaml';
import { StreamLanguage } from '@codemirror/language';
import { shell } from '@codemirror/legacy-modes/mode/shell';
import { toml } from '@codemirror/legacy-modes/mode/toml';
import { oneDark } from '@codemirror/theme-one-dark';

export interface DoctorLineMarker {
  line: number;
  severity: 'critical' | 'warning' | 'info' | 'unknown';
  ruleId: string;
}

interface DoctorCodeEditorProps {
  value: string;
  language: string;
  readOnly: boolean;
  focusLine: number | null;
  markers: DoctorLineMarker[];
  onChange?: (next: string) => void;
  onSave?: () => void;
}

const setHighlightsEffect = StateEffect.define<{
  focusLine: number | null;
  markers: DoctorLineMarker[];
}>();

const focusLineDeco = Decoration.line({ class: 'cm-doctor-focus-line' });
const criticalLineDeco = Decoration.line({ class: 'cm-doctor-critical-line' });
const warningLineDeco = Decoration.line({ class: 'cm-doctor-warning-line' });
const unknownLineDeco = Decoration.line({ class: 'cm-doctor-unknown-line' });

const doctorHighlightField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(decos, tr) {
    for (const eff of tr.effects) {
      if (eff.is(setHighlightsEffect)) {
        const builder = new RangeSetBuilder<Decoration>();
        const doc = tr.state.doc;
        const lineClasses = new Map<number, Decoration>();

        for (const m of eff.value.markers) {
          if (m.line >= 1 && m.line <= doc.lines) {
            const deco =
              m.severity === 'critical'
                ? criticalLineDeco
                : m.severity === 'unknown'
                ? unknownLineDeco
                : warningLineDeco;
            // critical を最優先で残す
            if (!lineClasses.has(m.line) || m.severity === 'critical') {
              lineClasses.set(m.line, deco);
            }
          }
        }
        if (eff.value.focusLine && eff.value.focusLine >= 1 && eff.value.focusLine <= doc.lines) {
          lineClasses.set(eff.value.focusLine, focusLineDeco);
        }

        const sortedLines = Array.from(lineClasses.keys()).sort((a, b) => a - b);
        for (const lineNo of sortedLines) {
          const line = doc.line(lineNo);
          const deco = lineClasses.get(lineNo);
          if (deco) {
            builder.add(line.from, line.from, deco);
          }
        }
        return builder.finish();
      }
    }
    return decos.map(tr.changes);
  },
  provide: (f) => EditorView.decorations.from(f),
});

const doctorEditorTheme = EditorView.baseTheme({
  '.cm-doctor-focus-line': {
    backgroundColor: 'rgba(99, 102, 241, 0.22) !important',
    boxShadow: 'inset 3px 0 0 #818cf8',
  },
  '.cm-doctor-critical-line': {
    backgroundColor: 'rgba(244, 63, 94, 0.14)',
    boxShadow: 'inset 3px 0 0 #f43f5e',
  },
  '.cm-doctor-warning-line': {
    backgroundColor: 'rgba(245, 158, 11, 0.11)',
    boxShadow: 'inset 3px 0 0 #f59e0b',
  },
  '.cm-doctor-unknown-line': {
    backgroundColor: 'rgba(56, 189, 248, 0.11)',
    boxShadow: 'inset 3px 0 0 #38bdf8',
  },
});

function getLangExtension(language: string) {
  switch (language.toLowerCase()) {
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
      return StreamLanguage.define(shell);
    case 'toml':
      return StreamLanguage.define(toml);
    case 'markdown':
      return markdown();
    default:
      return [];
  }
}

export function DoctorCodeEditor({
  value,
  language,
  readOnly,
  focusLine,
  markers,
  onChange,
  onSave,
}: DoctorCodeEditorProps) {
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
      doctorEditorTheme,
      doctorHighlightField,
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

    const state = EditorState.create({ doc: value, extensions });
    const view = new EditorView({ state, parent });
    viewRef.current = view;

    return () => {
      view.destroy();
      viewRef.current = null;
    };
  }, [language, readOnly]);

  // 外部からのファイル切替・更新を同期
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

  // 対象行のハイライトとスクロール追従
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const doc = view.state.doc;
    const clampedLine =
      focusLine && focusLine >= 1 ? Math.min(focusLine, doc.lines) : null;

    if (clampedLine) {
      const line = doc.line(clampedLine);
      view.dispatch({
        effects: [
          setHighlightsEffect.of({ focusLine: clampedLine, markers }),
          EditorView.scrollIntoView(line.from, { y: 'center' }),
        ],
      });
    } else {
      view.dispatch({
        effects: setHighlightsEffect.of({ focusLine: null, markers }),
      });
    }
  }, [focusLine, markers, value]);

  return (
    <div
      ref={hostRef}
      className="h-full w-full overflow-hidden bg-[#0c1018]"
    />
  );
}
