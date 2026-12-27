// ハーネスのファイルに特化した CodeMirror 拡張（補完・参照リンク・その場の診断）。

import { autocompletion, type Completion, type CompletionContext, type CompletionResult } from '@codemirror/autocomplete';
import { markdown } from '@codemirror/lang-markdown';
import { json } from '@codemirror/lang-json';
import { python } from '@codemirror/lang-python';
import { yaml, yamlFrontmatter } from '@codemirror/lang-yaml';
import { StreamLanguage } from '@codemirror/language';
import { shell } from '@codemirror/legacy-modes/mode/shell';
import { toml } from '@codemirror/legacy-modes/mode/toml';
import { type Diagnostic, linter, lintGutter } from '@codemirror/lint';
import type { Extension } from '@codemirror/state';
import { Decoration, type DecorationSet, EditorView, hoverTooltip, ViewPlugin, type ViewUpdate } from '@codemirror/view';
import { HOOK_STAGES } from '../types';
import { workbenchApi } from './api';
import { estimateTokens, findRefs, liveFindings, parseFrontmatter, type Ref } from './harness';
import type { FileListing, HarnessRole, Problem } from './types';

export interface HarnessContext {
  path: string;
  role: HarnessRole | null;
  listing: FileListing | null;
  ja: boolean;
  /** 診断の対象になった内容（= ディスクの内容）と一致するときだけ、サーバーの指摘を重ねる */
  base: string | null;
  problems: Problem[];
  openFile: (path: string, line?: number) => void;
  createFile: (path: string) => void;
  quickFix: (p: Problem) => void;
  askAi: (text: string) => void;
}

type Ctx = () => HarnessContext;

export function languageExtension(language: string): Extension {
  switch (language) {
    case 'json':
      return json();
    case 'python':
      return python();
    case 'yaml':
      return yaml();
    case 'shell':
      return StreamLanguage.define(shell);
    case 'toml':
      return StreamLanguage.define(toml);
    case 'markdown':
      return yamlFrontmatter({ content: markdown() });
    default:
      return [];
  }
}

// 一覧が変わるまで使い回す索引
let indexed: { listing: FileListing | null; paths: Set<string>; names: Map<string, string> } = {
  listing: null,
  paths: new Set(),
  names: new Map(),
};

export function fileIndex(listing: FileListing | null) {
  if (indexed.listing !== listing) {
    const names = new Map<string, string>();
    for (const f of listing?.files ?? []) {
      if (f.role === 'skill' && f.path.endsWith('/SKILL.md') && f.bundle) names.set(f.bundle.split('/').pop()!, f.path);
      const stem = f.path.split('/').pop()!.replace(/\.md$/, '');
      if (f.role === 'agent') names.set(stem, f.path);
      if (f.role === 'command') names.set(`/${stem}`, f.path);
    }
    indexed = {
      listing,
      paths: new Set([...(listing?.files.map((f) => f.path) ?? []), ...(listing?.others ?? [])]),
      names,
    };
  }
  return indexed;
}

// ── 補完 ──

const TOOLS = ['Read', 'Grep', 'Glob', 'Edit', 'Write', 'Bash', 'WebFetch', 'WebSearch', 'Task', 'TodoWrite', 'NotebookEdit'];
const MODELS = ['inherit', 'sonnet', 'opus', 'haiku'];

const KEYS: Partial<Record<HarnessRole, [string, string, string][]>> = {
  skill: [
    ['name', 'スキルの名前', 'Skill name'],
    ['description', 'いつ使うか。Claude はこれを読んで選びます', 'When to use it. Claude reads this to decide'],
    ['allowed-tools', '確認なしで使えるツール', 'Tools allowed without asking'],
    ['disable-model-invocation', 'true なら人が呼んだときだけ使う', 'true: only when a person invokes it'],
    ['model', '使うモデル', 'Model to use'],
  ],
  agent: [
    ['name', 'サブエージェントの名前', 'Subagent name'],
    ['description', 'いつ任せるか', 'When to delegate to it'],
    ['tools', '使えるツール（省略すると全部）', 'Allowed tools (all if omitted)'],
    ['disallowedTools', '使わせないツール', 'Disallowed tools'],
    ['model', '使うモデル', 'Model to use'],
  ],
  command: [
    ['description', 'コマンドの説明', 'Command description'],
    ['argument-hint', '引数の書き方', 'Argument hint'],
    ['allowed-tools', '確認なしで使えるツール', 'Tools allowed without asking'],
    ['model', '使うモデル', 'Model to use'],
  ],
  rule: [
    ['paths', 'このルールを読み込む対象のパス', 'Paths this rule applies to'],
    ['description', 'ルールの説明', 'Rule description'],
  ],
};

const SETTINGS_KEYS = ['hooks', 'permissions', 'allow', 'deny', 'ask', 'defaultMode', 'env', 'model', 'matcher', 'type', 'command', 'timeout'];

function completions(ctx: Ctx) {
  return (cc: CompletionContext): CompletionResult | null => {
    const c = ctx();
    const at = cc.matchBefore(/(?:^|[\s(])@[\w./-]*/);
    if (at && c.path.match(/\.(md|mdc|markdown)$/i)) {
      const from = at.from + at.text.indexOf('@') + 1;
      const options: Completion[] = [];
      for (const f of c.listing?.files ?? []) {
        if (f.path !== c.path && /\.(md|txt|ya?ml|json)$/.test(f.path)) {
          options.push({ label: f.path, detail: `${f.tokens} tok`, boost: 10 });
        }
      }
      for (const p of c.listing?.others ?? []) if (/\.(md|txt|ya?ml|json)$/.test(p)) options.push({ label: p });
      return { from, options, validFor: /^[\w./-]*$/ };
    }
    const text = cc.state.doc.toString();
    const fm = parseFrontmatter(text);
    if (fm && c.role && KEYS[c.role] && cc.pos >= fm.from && cc.pos <= fm.to) {
      const line = cc.state.doc.lineAt(cc.pos);
      const before = line.text.slice(0, cc.pos - line.from);
      const value = /^(model|tools|allowed-tools|disallowedTools)\s*:\s*(?:.*,\s*)?([\w-]*)$/.exec(before);
      if (value) {
        const list = value[1] === 'model' ? MODELS : TOOLS;
        return { from: cc.pos - value[2].length, options: list.map((label) => ({ label })), validFor: /^[\w-]*$/ };
      }
      const key = /^[\w-]*$/.exec(before);
      if (key && (key[0] || cc.explicit)) {
        return {
          from: line.from,
          options: KEYS[c.role]!.filter(([k]) => !fm.keys.has(k) || k === key[0]).map(([label, ja, en]) => ({
            label,
            detail: c.ja ? ja : en,
            apply: `${label}: `,
          })),
          validFor: /^[\w-]*$/,
        };
      }
      return null;
    }
    if (c.path.endsWith('.claude/settings.json')) {
      const q = cc.matchBefore(/"[\w(:* ]*/);
      if (!q) return null;
      const options: Completion[] = [
        ...HOOK_STAGES.map((label) => ({ label, detail: c.ja ? 'フック' : 'hook', boost: 5 })),
        ...SETTINGS_KEYS.map((label) => ({ label })),
        ...['Bash(npm run test:*)', 'Bash(git push:*)', 'Read(./.env)', 'Read(./secrets/**)'].map((label) => ({
          label,
          detail: c.ja ? '権限' : 'permission',
        })),
      ];
      return { from: q.from + 1, options };
    }
    return null;
  };
}

// ── 参照リンク ──

const refMark = Decoration.mark({ class: 'cm-ref' });

function refsIn(text: string, c: HarnessContext): Ref[] {
  if (!/\.(md|mdc|markdown)$/i.test(c.path)) return [];
  const { paths, names } = fileIndex(c.listing);
  return findRefs(text, c.path, (p) => paths.has(p), names).filter((r) => r.path && r.path !== c.path);
}

export function refAt(view: EditorView, pos: number, c: HarnessContext): Ref | null {
  const line = view.state.doc.lineAt(pos);
  const hit = refsIn(line.text, c).find((r) => pos >= line.from + r.from && pos <= line.from + r.to);
  return hit ? { ...hit, from: line.from + hit.from, to: line.from + hit.to } : null;
}

function refLinks(ctx: Ctx): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      listing: FileListing | null;
      constructor(view: EditorView) {
        this.listing = ctx().listing;
        this.decorations = this.build(view);
      }
      update(u: ViewUpdate) {
        if (u.docChanged || u.viewportChanged || this.listing !== ctx().listing) {
          this.listing = ctx().listing;
          this.decorations = this.build(u.view);
        }
      }
      build(view: EditorView): DecorationSet {
        const c = ctx();
        const ranges = [];
        for (const { from, to } of view.visibleRanges) {
          const start = view.state.doc.lineAt(from).from;
          let last = -1;
          for (const r of refsIn(view.state.sliceDoc(start, to), c)) {
            if (start + r.from < last) continue;
            last = start + r.to;
            ranges.push(refMark.range(start + r.from, last));
          }
        }
        return Decoration.set(ranges, true);
      }
    },
    { decorations: (v) => v.decorations },
  );
  const mod = (e: KeyboardEvent | MouseEvent) => e.metaKey || e.ctrlKey;
  return [
    plugin,
    EditorView.domEventHandlers({
      mousemove(e, view) {
        view.dom.classList.toggle('cm-mod-down', mod(e));
      },
      mouseleave(_, view) {
        view.dom.classList.remove('cm-mod-down');
      },
      keydown(e, view) {
        view.dom.classList.toggle('cm-mod-down', e.key === 'Meta' || e.key === 'Control');
      },
      keyup(_, view) {
        view.dom.classList.remove('cm-mod-down');
      },
      mousedown(e, view) {
        if (!mod(e) || e.button !== 0) return false;
        const pos = view.posAtCoords({ x: e.clientX, y: e.clientY });
        const ref = pos === null ? null : refAt(view, pos, ctx());
        if (!ref?.path) return false;
        e.preventDefault();
        ctx().openFile(ref.path);
        return true;
      },
    }),
    hoverTooltip(async (view, pos) => {
      const c = ctx();
      const ref = refAt(view, pos, c);
      if (!ref?.path) return null;
      const target = ref.path;
      const body = await workbenchApi.read(target).catch(() => null);
      if (!body) return null;
      return {
        pos: ref.from,
        end: ref.to,
        above: true,
        create() {
          const dom = document.createElement('div');
          dom.className = 'wb-ref-tip';
          const head = document.createElement('div');
          head.className = 'wb-ref-tip-head';
          head.textContent = `${target} · ${estimateTokens(body.content).toLocaleString()} tokens`;
          const pre = document.createElement('pre');
          const lines = body.content.split('\n');
          pre.textContent = lines.slice(0, 12).join('\n') + (lines.length > 12 ? '\n…' : '');
          const foot = document.createElement('div');
          foot.className = 'wb-ref-tip-foot';
          foot.textContent = c.ja ? '⌘ / Ctrl + クリックで開く' : '⌘ / Ctrl + click to open';
          dom.append(head, pre, foot);
          return { dom };
        },
      };
    }),
  ];
}

// ── その場の診断 ──

/** 同じことを指すサーバー側の指摘は、入力に追従する方だけを出す。 */
const LIVE_CODES = /BROKEN_IMPORT|CTX-002/;

export function collectDiagnostics(view: EditorView, c: HarnessContext): Diagnostic[] {
  const text = view.state.doc.toString();
  const { paths } = fileIndex(c.listing);
  const out: Diagnostic[] = [];
  const ai = (title: string, line: number) => ({
    name: c.ja ? 'AI で直す' : 'Fix with AI',
    apply: () => c.askAi(c.ja ? `${c.path}:${line} の指摘を直して: ${title}` : `Fix this finding at ${c.path}:${line}: ${title}`),
  });
  if (c.listing) {
    for (const f of liveFindings(text, c.path, c.role, (p) => paths.has(p))) {
      const line = view.state.doc.lineAt(Math.min(f.from, text.length)).number;
      const message = c.ja ? f.ja : f.en;
      const actions = [ai(message, line)];
      if (f.code === 'BROKEN_IMPORT') {
        const raw = text.slice(f.from, f.to).replace(/^@/, '');
        actions.unshift({ name: c.ja ? 'ファイルを作る' : 'Create file', apply: () => c.createFile(raw) });
      }
      out.push({ from: f.from, to: Math.min(f.to, text.length), severity: f.severity, message, source: f.code, actions });
    }
  }
  if (text === (c.base ?? '')) {
    for (const p of c.problems) {
      if (!p.line || p.line > view.state.doc.lines || (LIVE_CODES.test(p.code) && c.path.match(/\.(md|mdc|markdown)$/i))) continue;
      const line = view.state.doc.line(p.line);
      const indent = line.text.length - line.text.trimStart().length;
      const actions = [ai(p.title, p.line)];
      if (p.fixable) actions.unshift({ name: c.ja ? '修正差分を見る' : 'Preview fix', apply: () => c.quickFix(p) });
      out.push({
        from: line.from + indent,
        to: line.to,
        severity: p.severity,
        message: p.detail ? `${p.title}\n${p.detail}` : p.title,
        source: p.code,
        actions,
      });
    }
  }
  return out;
}

export function harnessExtensions(ctx: Ctx): Extension {
  return [
    autocompletion({ override: [completions(ctx)], icons: false }),
    refLinks(ctx),
    lintGutter(),
    linter(
      (view) => {
        const d = collectDiagnostics(view, ctx());
        return d;
      },
      { delay: 250 },
    ),
  ];
}
