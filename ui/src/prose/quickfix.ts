// rubicon の診断を CodeMirror の lint 診断に変換し、決定論的に直せるものにはクイックフィックスを付ける。
// 修正はすべてエディタ上の編集として適用され、⌘Z で取り消せる。

import type { Action, Diagnostic as CmDiagnostic } from '@codemirror/lint';
import type { EditorView } from '@codemirror/view';
import type { DecisionInsight, ProseAnalysis, ProseDiagnostic } from './types';

export interface QuickFixHooks {
  ja: boolean;
  /** 診断の対象モデルを右パネルで開く */
  openDecision: (index: number) => void;
  openMachine: (index: number) => void;
  openRule: (code: string) => void;
}

/** メッセージ・ヘルプ内のバッククォートで囲まれた語を取り出す */
export function backticked(s: string | undefined): string[] {
  if (!s) return [];
  return [...s.matchAll(/`([^`]+)`/g)].map((m) => m[1]);
}

/** `b` の出現位置と重ならない `a` の出現位置（「ユーザ」と「ユーザー」のような包含関係を壊さない） */
export function standaloneOccurrences(text: string, a: string, b: string): number[] {
  const covered: Array<[number, number]> = [];
  if (b && b !== a) {
    for (let i = text.indexOf(b); i >= 0; i = text.indexOf(b, i + 1)) covered.push([i, i + b.length]);
  }
  const out: number[] = [];
  for (let i = text.indexOf(a); i >= 0; i = text.indexOf(a, i + 1)) {
    const end = i + a.length;
    if (!covered.some(([s, e]) => i < e && s < end)) out.push(i);
  }
  return out;
}

function replaceRange(view: EditorView, from: number, to: number, insert: string) {
  view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length } });
}

/** 診断の行が属する判定表（行範囲で判定） */
function decisionAt(a: ProseAnalysis, line: number): DecisionInsight | undefined {
  return a.decisions.find((d) => {
    const ir = a.spec.decisions[d.index];
    return ir && line >= ir.line && line <= Math.max(d.last_row_line, ir.line);
  });
}

function machineAt(a: ProseAnalysis, line: number): number | undefined {
  const i = a.spec.machines.findIndex((m) => {
    const end = Math.max(m.line, ...m.transitions.map((t) => t.line));
    return line >= m.line && line <= end;
  });
  return i >= 0 ? i : undefined;
}

export function fixesFor(d: ProseDiagnostic, a: ProseAnalysis, text: string, h: QuickFixHooks): Action[] {
  const { ja } = h;
  const actions: Action[] = [];
  const docJa = a.lang === 'ja';
  const words = backticked(d.message);
  const suggestions = backticked(d.help);

  switch (d.code) {
    case 'RB0206': {
      // 小文字の RFC 2119 キーワード → 大文字
      actions.push({
        name: ja ? '大文字にする' : 'Uppercase',
        apply: (view, from, to) => replaceRange(view, from, to, view.state.sliceDoc(from, to).toUpperCase()),
      });
      break;
    }
    case 'RB0202':
    case 'RB0103':
    case 'RB0104': {
      // 「もしかして `X`?」の提案で置き換える
      const s = suggestions[0];
      if (s && d.range.to > d.range.from) {
        const target = d.code === 'RB0103' ? s.replace(/^#/, '') : s;
        actions.push({
          name: ja ? `「${target}」に置換` : `Replace with ${target}`,
          apply: (view, from, to) => {
            const cur = view.state.sliceDoc(from, to);
            replaceRange(view, from, to, cur.startsWith('#') && !target.startsWith('#') ? `#${target}` : target);
          },
        });
      }
      break;
    }
    case 'RB0403': {
      // 表記ゆれ: `w` / `main` → 文書全体を `main` に統一
      const [w, main] = words;
      if (w && main && w !== main) {
        const n = standaloneOccurrences(text, w, main).length;
        if (n > 0) {
          actions.push({
            name: ja ? `「${main}」に統一（${n} 箇所）` : `Unify to “${main}” (${n})`,
            apply: (view) => {
              const doc = view.state.doc.toString();
              const at = standaloneOccurrences(doc, w, main);
              view.dispatch({ changes: at.map((i) => ({ from: i, to: i + w.length, insert: main })) });
            },
          });
        }
      }
      break;
    }
    case 'RB0501': {
      const dec = decisionAt(a, d.range.line);
      if (dec?.missing_rows_markdown?.length) {
        const rows = dec.missing_rows_markdown;
        actions.push({
          name: ja ? `欠けている ${rows.length} 行を追加` : `Add ${rows.length} missing row${rows.length > 1 ? 's' : ''}`,
          apply: (view) => {
            const l = view.state.doc.line(Math.min(dec.last_row_line, view.state.doc.lines));
            view.dispatch({ changes: { from: l.to, insert: `\n${rows.join('\n')}` }, selection: { anchor: l.to + 1 } });
          },
        });
      }
      if (dec) actions.push({ name: ja ? '判定表を開く' : 'Open table', apply: () => h.openDecision(dec.index) });
      break;
    }
    case 'RB0502': {
      const dec = decisionAt(a, d.range.line);
      if (dec) {
        const policy = docJa ? '評価順: 上から優先' : 'Policy: first match';
        actions.push({
          name: ja ? '上の行を優先（先勝ち）にする' : 'First matching row wins',
          apply: (view) => {
            // 表のヘッダ行（最初のデータ行の 2 行上）の直前に、独立した段落として宣言を置く
            const header = Math.max(1, dec.first_row_line - 2);
            const l = view.state.doc.line(Math.min(header, view.state.doc.lines));
            view.dispatch({ changes: { from: l.from, insert: `${policy}\n\n` } });
          },
        });
        actions.push({ name: ja ? '判定表を開く' : 'Open table', apply: () => h.openDecision(dec.index) });
      }
      break;
    }
    default: {
      if (d.family === 'RB05') {
        const dec = decisionAt(a, d.range.line);
        if (dec) actions.push({ name: ja ? '判定表を開く' : 'Open table', apply: () => h.openDecision(dec.index) });
      }
      if (d.family === 'RB06') {
        const mi = machineAt(a, d.range.line) ?? a.spec.machines.findIndex((m) => d.message.includes(m.name));
        if (mi != null && mi >= 0) actions.push({ name: ja ? '状態図で見る' : 'Show diagram', apply: () => h.openMachine(mi) });
      }
    }
  }

  // 表の行の中ではコメント行を挟むと表が壊れるので、抑制はそれ以外の行だけに出す
  const lineText = lineOf(text, d.range.line);
  if (!lineText.trimStart().startsWith('|')) {
    actions.push({
      name: ja ? 'この行で無視' : 'Ignore here',
      apply: (view) => {
        const l = view.state.doc.line(Math.min(d.range.line, view.state.doc.lines));
        const indent = /^\s*/.exec(l.text)?.[0] ?? '';
        view.dispatch({ changes: { from: l.from, insert: `${indent}<!-- rubicon-disable-next-line ${d.code} -->\n` } });
      },
    });
  }
  actions.push({ name: ja ? 'ルール説明' : 'Explain', apply: () => h.openRule(d.code) });
  return actions;
}

function lineOf(text: string, line: number): string {
  let start = 0;
  for (let i = 1; i < line; i++) {
    const n = text.indexOf('\n', start);
    if (n < 0) return '';
    start = n + 1;
  }
  const end = text.indexOf('\n', start);
  return text.slice(start, end < 0 ? text.length : end);
}

/** 診断の詳細（ラベル・反例ノート・関連行・ヘルプ）を CodeMirror のツールチップ用 DOM にする */
export function renderDiag(d: ProseDiagnostic): Node {
  const root = document.createElement('div');
  const head = document.createElement('div');
  head.style.fontWeight = '600';
  head.textContent = `${d.code}  ${d.message}`;
  root.appendChild(head);
  if (d.title) {
    const t = document.createElement('div');
    t.textContent = d.title;
    t.style.color = '#64748b';
    t.style.fontSize = '11px';
    root.appendChild(t);
  }
  const add = (text: string, color: string, mono = false) => {
    const e = document.createElement('div');
    e.textContent = text;
    e.style.color = color;
    e.style.marginTop = '2px';
    if (mono) e.style.fontFamily = 'ui-monospace, Menlo, monospace';
    root.appendChild(e);
  };
  if (d.label) add(`↳ ${d.label}`, '#cbd5e1');
  for (const n of d.notes ?? []) add(n, '#fda4af', true);
  for (const r of d.related ?? []) add(`L${r.line}: ${r.message}`, '#94a3b8');
  if (d.help) add(`help: ${d.help}`, '#a5b4fc');
  return root;
}

export function toCmDiagnostics(a: ProseAnalysis, analyzedText: string, h: QuickFixHooks, showNotes: boolean): CmDiagnostic[] {
  const len = analyzedText.length;
  return a.diagnostics
    .filter((d) => showNotes || d.severity !== 'note')
    .map((d) => {
      const from = Math.min(d.range.from, len);
      const to = Math.min(Math.max(d.range.to, from), len);
      return {
        from,
        to: to === from && to < len ? to + 1 : to,
        severity: d.severity === 'note' ? 'info' : d.severity,
        message: d.message,
        renderMessage: () => renderDiag(d),
        actions: fixesFor(d, a, analyzedText, h),
      } satisfies CmDiagnostic;
    });
}
