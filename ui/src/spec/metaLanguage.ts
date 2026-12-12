// meta-lang 仕様形式言語の CodeMirror 6 言語サポート
// （シンタックスハイライト・補完・スニペット・ホバー・折りたたみ・証明ガター）

import {
  StreamLanguage,
  HighlightStyle,
  syntaxHighlighting,
  foldService,
  type StringStream,
} from '@codemirror/language';
import { tags as t } from '@lezer/highlight';
import {
  type Completion,
  type CompletionContext,
  type CompletionResult,
  snippetCompletion,
} from '@codemirror/autocomplete';
import { hoverTooltip, gutter, GutterMarker, EditorView } from '@codemirror/view';
import { StateEffect, StateField, RangeSet, type Extension } from '@codemirror/state';
import type { SpecAnalysis, OutlineNode } from './types';

// ---------------------------------------------------------------------------
// 字句定義
// ---------------------------------------------------------------------------

export const DECL_KEYWORDS = [
  'spec', 'req', 'let', 'type', 'fn', 'law', 'decision', 'machine', 'adr', 'component',
  'waive', 'invariant', 'property', 'reachable', 'transition', 'action', 'include',
];

export const CONTROL_KEYWORDS = [
  'tier', 'base', 'protect', 'doc', 'trace', 'file', 'files', 'added', 'lines', 'each', 'requires',
  'run', 'cases', 'forall', 'runs', 'seed', 'expect', 'hint', 'advisory', 'layers', 'json', 'state',
  'init', 'terminal', 'require', 'step', 'ensure', 'verify', 'bind', 'policy', 'traces', 'steps',
  'depth', 'max_states', 'deadlocks', 'reachability', 'threads', 'crashes', 'var', 'await', 'choose',
  'fair', 'strong', 'fault', 'unfair', 'assume', 'always', 'eventually', 'leads_to', 'until',
  'unless', 'possibly', 'symmetric', 'ephemeral', 'weight', 'cost', 'prob', 'if', 'then', 'else',
  'match', 'with', 'statement', 'rationale', 'reject', 'governs', 'status', 'parent', 'external',
  'owns', 'packages', 'uses', 'forbids', 'per', 'reason', 'lock', 'symbol', 'label', 'verified_by',
  'expires',
];

export const OPERATOR_WORDS = [
  'must', 'not', 'and', 'or', 'implies', 'iff', 'contain', 'contains', 'matches', 'equals', 'import',
  'imports', 'acyclic', 'have', 'at', 'most', 'in', 'except', 'exists', 'absent', 'has_key', 'is',
  'empty', 'timeout', 'env', 'stdin', 'where', 'cwd',
];

export const CONSTANTS = [
  'prototype', 'standard', 'critical', 'exit', 'nonzero', 'stdout', 'stderr', 'true', 'false', 'None',
  'self', 'old', 'cli', 'disjoint', 'first_match', '_',
];

export const BUILTIN_TYPES = ['Int', 'Bool', 'Str', 'List', 'Set', 'Map', 'Option'];

const declSet = new Set(DECL_KEYWORDS);
const controlSet = new Set(CONTROL_KEYWORDS);
const opSet = new Set(OPERATOR_WORDS);
const constSet = new Set(CONSTANTS);
const typeSet = new Set(BUILTIN_TYPES);

interface MetaState {
  inTriple: boolean;
  expectName: boolean;
  /** 直前の有意トークンが「値」で終わったか（正規表現リテラルと除算の判別用） */
  afterValue: boolean;
}

const metaStream = {
  name: 'meta-lang',
  startState: (): MetaState => ({ inTriple: false, expectName: false, afterValue: false }),
  copyState: (s: MetaState): MetaState => ({ ...s }),
  token(stream: StringStream, state: MetaState): string | null {
    if (state.inTriple) {
      if (stream.skipTo('"""')) {
        stream.pos += 3;
        state.inTriple = false;
      } else {
        stream.skipToEnd();
      }
      return 'string';
    }
    if (stream.eatSpace()) return null;

    if (stream.match('//')) {
      stream.skipToEnd();
      return 'comment';
    }
    if (stream.match('"""')) {
      state.inTriple = true;
      state.afterValue = true;
      if (stream.skipTo('"""')) {
        stream.pos += 3;
        state.inTriple = false;
      } else {
        stream.skipToEnd();
      }
      return 'string';
    }
    if (stream.peek() === '"') {
      stream.next();
      let escaped = false;
      let ch: string | void;
      while ((ch = stream.next()) != null) {
        if (ch === '"' && !escaped) break;
        escaped = !escaped && ch === '\\';
      }
      state.afterValue = true;
      state.expectName = false;
      return 'string';
    }
    // 正規表現リテラル /.../flags
    if (stream.peek() === '/' && !state.afterValue) {
      const m = stream.match(/^\/(?![\/*\s])(?:\\.|\[(?:\\.|[^\]])*\]|[^/\\\n])+\/[imsxU]*/);
      if (m) {
        state.afterValue = true;
        return 'regexp';
      }
    }
    if (stream.match(/^\d[\d_]*(ms|s|m|h)\b/)) {
      state.afterValue = true;
      return 'unit';
    }
    if (stream.match(/^\d[\d_]*(\.\d+)?/)) {
      state.afterValue = true;
      return 'number';
    }
    if (stream.match('|')) {
      state.afterValue = false;
      return 'tableSep';
    }
    if (stream.match(/^(=>|<=>|->|\.\.=|\.\.|==|!=|<=|>=)/)) {
      state.afterValue = false;
      return 'operator';
    }
    const word = stream.match(/^[A-Za-z_][A-Za-z0-9_-]*/) as RegExpMatchArray | null;
    if (word) {
      let w = word[0];
      // 末尾のハイフンは識別子に含めない（`a-` のような途中入力対策）
      if (w.endsWith('-')) {
        stream.backUp(1);
        w = w.slice(0, -1);
      }
      if (state.expectName) {
        state.expectName = false;
        state.afterValue = true;
        return 'definition';
      }
      if (declSet.has(w)) {
        state.expectName = w !== 'include';
        state.afterValue = false;
        return 'declKeyword';
      }
      state.afterValue = true;
      if (controlSet.has(w)) {
        state.afterValue = false;
        return 'keyword';
      }
      if (opSet.has(w)) {
        state.afterValue = false;
        return 'operatorKeyword';
      }
      if (constSet.has(w)) return 'atom';
      if (typeSet.has(w)) return 'builtinType';
      if (/^[A-Z]/.test(w)) return 'typeName';
      return 'variable';
    }
    const ch = stream.next();
    state.expectName = false;
    state.afterValue = ch === ')' || ch === ']';
    if (ch === '{' || ch === '}' || ch === '(' || ch === ')' || ch === '[' || ch === ']') return 'bracket';
    return 'punctuation';
  },
  languageData: {
    commentTokens: { line: '//' },
    closeBrackets: { brackets: ['(', '[', '{', '"'] },
    indentOnInput: /^\s*\}$/,
  },
  tokenTable: {
    declKeyword: t.definitionKeyword,
    keyword: t.keyword,
    operatorKeyword: t.operatorKeyword,
    definition: t.definition(t.variableName),
    atom: t.atom,
    builtinType: t.standard(t.typeName),
    typeName: t.typeName,
    variable: t.variableName,
    string: t.string,
    regexp: t.regexp,
    number: t.number,
    unit: t.unit,
    comment: t.lineComment,
    operator: t.operator,
    tableSep: t.separator,
    bracket: t.bracket,
    punctuation: t.punctuation,
  },
};

export const metaLanguage = StreamLanguage.define<MetaState>(metaStream);

export const metaHighlight = HighlightStyle.define([
  { tag: t.definitionKeyword, color: '#c792ea', fontWeight: '600' },
  { tag: t.keyword, color: '#82aaff' },
  { tag: t.operatorKeyword, color: '#89ddff' },
  { tag: t.definition(t.variableName), color: '#ffcb6b', fontWeight: '600' },
  { tag: t.atom, color: '#f78c6c' },
  { tag: t.standard(t.typeName), color: '#4fd6be' },
  { tag: t.typeName, color: '#7fdbca' },
  { tag: t.variableName, color: '#d6deeb' },
  { tag: t.string, color: '#c3e88d' },
  { tag: t.regexp, color: '#f07178' },
  { tag: t.number, color: '#f78c6c' },
  { tag: t.unit, color: '#f78c6c' },
  { tag: t.lineComment, color: '#637777' },
  { tag: t.operator, color: '#89ddff' },
  { tag: t.separator, color: '#5c6f99', fontWeight: '700' },
  { tag: t.bracket, color: '#8b9ab8' },
  { tag: t.punctuation, color: '#8b9ab8' },
]);

// ---------------------------------------------------------------------------
// キーワード辞書（ホバー＆補完の説明）
// ---------------------------------------------------------------------------

type Doc = { ja: string; en: string };

export const KEYWORD_DOCS: Record<string, Doc> = {
  spec: { ja: '仕様ブロック。Quality Gate 1 つにコンパイルされる。', en: 'A specification block; compiles into one Quality Gate.' },
  tier: { ja: '厳格度。prototype / standard / critical。到達不能アクションをエラーにするかなどが変わる。', en: 'Strictness: prototype / standard / critical. Controls e.g. whether unreachable actions are errors.' },
  req: { ja: '要件。ID・タイトル・形式モデルやチェックを束ね、ADR に紐付けられる。', en: 'A requirement grouping formal models and checks; can cite ADRs with `per`.' },
  type: { ja: '型宣言。列挙型 `A | B`、篩型 `Int where self in 0..=9` など。', en: 'Type declaration: enums `A | B`, refinements `Int where self in 0..=9`, records.' },
  fn: { ja: '純粋関数。法則・ガード・決定表から呼べる。', en: 'A pure function callable from laws, guards and tables.' },
  law: { ja: '代数法則。全域を列挙／境界分割して証明する。', en: 'An algebraic law, proved by enumeration or boundary partitioning.' },
  decision: { ja: '決定表。網羅性（E0510）・無矛盾性（E0511）・死に行なし（E0512）・出力の型安全（E0513）が証明される。', en: 'Decision table. Proved complete (E0510), consistent (E0511), dead-row free (E0512) and well-typed (E0513).' },
  policy: { ja: '決定表の解釈。disjoint（既定・重なり禁止）か first_match（上から優先）。', en: 'Table semantics: disjoint (default, no overlaps) or first_match (top-down priority).' },
  machine: { ja: '状態機械。到達可能な全状態を探索し、不変条件・LTL 性質・デッドロック・競合を検査する。', en: 'State machine. Explores every reachable state to check invariants, LTL properties, deadlocks and races.' },
  state: { ja: '状態機械の状態変数。', en: 'State variables of a machine.' },
  init: { ja: '初期状態。', en: 'Initial state.' },
  terminal: { ja: '終端状態の条件。終端以外で遷移がないとデッドロックとして報告される。', en: 'Terminal condition. A non-terminal state without transitions is reported as a deadlock.' },
  invariant: { ja: '不変条件。到達可能な全状態で成り立つことを証明する。違反時は最短反例トレースを出す。', en: 'Invariant that must hold in every reachable state; violations come with a shortest counterexample.' },
  property: { ja: '時相論理（LTL）性質。always / eventually / leads_to / until など。', en: 'Temporal (LTL) property: always / eventually / leads_to / until …' },
  reachable: { ja: '到達可能性ゴール。いずれかの到達状態で成り立つこと（最短の証人トレースを示す）。', en: 'Reachability goal: some reachable state satisfies it (with a shortest witness).' },
  transition: { ja: '遷移規則。`old.f` で遷移前の値を参照し、全ステップで成り立つことを検査する。', en: 'Transition rule using `old.f`; checked on every step.' },
  action: { ja: 'アクション（遷移）。require でガード、step で更新。複数 step は並行スレッドとして交互実行される。', en: 'An action: `require` guards it, `step` updates. Multiple steps run as an interleaving thread.' },
  require: { ja: 'アクションのガード条件。', en: 'Guard of an action.' },
  step: { ja: '状態更新ブロック。', en: 'State update block.' },
  ensure: { ja: '事後条件（関係的アクション）。', en: 'Post-condition (relational action).' },
  fair: { ja: '弱公平性。継続的に有効なアクションはいずれ実行される。', en: 'Weak fairness: a continuously enabled action eventually runs.' },
  strong: { ja: '強公平性。', en: 'Strong fairness.' },
  leads_to: { ja: '`p leads_to q`: p が成り立てばいずれ q が成り立つ。', en: '`p leads_to q`: whenever p holds, q eventually holds.' },
  always: { ja: '常に成り立つ（□）。', en: 'Always (□).' },
  eventually: { ja: 'いずれ成り立つ（◇）。', en: 'Eventually (◇).' },
  possibly: { ja: 'CTL の EF。ある経路で成り立ちうる。', en: 'CTL EF: possibly holds on some path.' },
  symmetric: { ja: '対称型。N! の対称性縮約で状態爆発を抑える。', en: 'Symmetric type: enables N! symmetry reduction.' },
  ephemeral: { ja: 'クラッシュ時に初期値へ戻る揮発状態。', en: 'Volatile field: resets to its init value on a crash.' },
  weight: { ja: 'マルコフ遷移の重み（確率解析用）。', en: 'Markov transition weight (probability analysis).' },
  cost: { ja: 'コストカウンタ。p50 / p95 / p99 のテールレイテンシ SLA を計算する。', en: 'Cost counter; computes p50/p95/p99 tail-latency SLAs.' },
  prob: { ja: '終端に到達する確率。`expect prob(...) >= 0.99`。', en: 'Probability of reaching a terminal: `expect prob(...) >= 0.99`.' },
  bind: { ja: '実装への束縛。証明から合成した適合性テストを実コードに流す。', en: 'Bind to an implementation; synthesized conformance tests run against real code.' },
  verify: { ja: '探索上限（depth / max_states / threads / crashes）の設定。', en: 'Search bounds (depth / max_states / threads / crashes).' },
  adr: { ja: 'アーキテクチャ決定記録。statement / rationale / reject（却下案）/ governs。エージェントに却下案の再提案を禁じる。', en: 'Architecture Decision Record: statement / rationale / reject / governs. Stops agents from re-proposing rejected ideas.' },
  statement: { ja: 'ADR の決定内容。', en: 'What the ADR decides.' },
  rationale: { ja: 'ADR の根拠。', en: 'Why the ADR decided it.' },
  reject: { ja: '却下した代替案と理由。', en: 'A rejected alternative and why.' },
  governs: { ja: 'この ADR が統治するコンポーネント・要件。', en: 'Components / requirements governed by this ADR.' },
  component: { ja: 'コンポーネント。owns でファイルに束縛し、uses / forbids で依存境界を宣言する。', en: 'Component bound to files with `owns`; declares boundaries with `uses` / `forbids`.' },
  owns: { ja: 'コンポーネントが所有するファイル glob。', en: 'File globs owned by the component.' },
  uses: { ja: '許可された依存先コンポーネント。', en: 'Allowed dependencies.' },
  forbids: { ja: '禁止された依存先。違反時に ADR の根拠と却下案をエージェントへ提示する。', en: 'Forbidden dependency; violations quote the ADR rationale and rejected alternatives.' },
  per: { ja: '根拠となる ADR の参照。', en: 'Cites the governing ADR.' },
  lock: { ja: 'シグネチャ／ラベル区間を meta.lock に SHA-256 で固定する。', en: 'Pin a signature / labelled section to meta.lock with SHA-256.' },
  layers: { ja: 'レイヤ順序。下位から上位への import を禁止する。', en: 'Layer order; forbids imports from lower to upper layers.' },
  waive: { ja: '一時的な違反免除（理由と期限付き）。', en: 'Temporary waiver with reason and expiry.' },
  protect: { ja: 'エージェントが変更してはならないファイル（テストの物差しを改ざんから守る）。', en: 'Files agents must not change (tamper-proof test ruler).' },
  run: { ja: 'コマンドを実行して結果を検査する。', en: 'Run a command and check its result.' },
  cases: { ja: '例示テーブルによるテスト。', en: 'Example-table tests.' },
  forall: { ja: 'プロパティテスト。', en: 'Property tests.' },
  where: { ja: '篩型の条件。`Int where self >= 0`。', en: 'Refinement predicate: `Int where self >= 0`.' },
  implies: { ja: '含意（→）。', en: 'Implication (→).' },
  iff: { ja: '同値（↔）。', en: 'If and only if (↔).' },
  old: { ja: '遷移前の状態を参照する（transition 内）。', en: 'The pre-state (inside `transition`).' },
};

export function keywordDoc(word: string, locale: string): string | null {
  const d = KEYWORD_DOCS[word];
  if (!d) return null;
  return locale === 'en' ? d.en : d.ja;
}

// ---------------------------------------------------------------------------
// スニペット
// ---------------------------------------------------------------------------

export interface BlockSnippet {
  id: string;
  label: string;
  detail: string;
  template: string;
}

export const BLOCK_SNIPPETS: BlockSnippet[] = [
  {
    id: 'spec',
    label: 'spec',
    detail: 'spec block',
    template: 'spec ${name} {\n  tier ${standard}\n\n  ${}\n}',
  },
  {
    id: 'type-enum',
    label: 'type (enum)',
    detail: 'type X = A | B',
    template: 'type ${Status} = ${Open} | ${Closed}',
  },
  {
    id: 'type-refined',
    label: 'type (refined)',
    detail: 'type X = Int where …',
    template: 'type ${Amount} = Int where self >= ${0} and self <= ${10_000}',
  },
  {
    id: 'req',
    label: 'req',
    detail: 'requirement',
    template: 'req ${ID} "${title}" {\n  doc "${description}"\n  ${}\n}',
  },
  {
    id: 'decision',
    label: 'decision',
    detail: 'decision table',
    template:
      'decision ${name}(${input}: ${Type}) -> ${Bool} {\n  | ${input} | -> | ${out} |\n  | ${_} | -> | ${false} |\n}',
  },
  {
    id: 'machine',
    label: 'machine',
    detail: 'state machine',
    template:
      'machine ${Name} {\n  state { status: ${Status} }\n  init  { status: ${Open} }\n  terminal { status == ${Closed} }\n\n  invariant ${Safe} { ${true} }\n\n  action ${close}() {\n    require status == ${Open}\n    step { status = ${Closed} }\n  }\n}',
  },
  {
    id: 'action',
    label: 'action',
    detail: 'machine action',
    template: 'action ${name}() {\n  require ${guard}\n  step { ${field} = ${value} }\n}',
  },
  {
    id: 'invariant',
    label: 'invariant',
    detail: 'machine invariant',
    template: 'invariant ${Name} { ${predicate} }',
  },
  {
    id: 'property',
    label: 'property',
    detail: 'LTL property',
    template: 'property ${Name} { ${p} leads_to ${q} }',
  },
  {
    id: 'law',
    label: 'law',
    detail: 'algebraic law',
    template: 'law ${name} "${title}" {\n  forall ${x}: ${Int} where self in 0..=100 => ${x} == ${x}\n}',
  },
  {
    id: 'adr',
    label: 'adr',
    detail: 'architecture decision',
    template:
      'adr ${ADR_ID} "${title}" {\n  statement "${what was decided}"\n  rationale "${why}"\n  reject ${alternative} "${why it was rejected}"\n  governs ${component}\n}',
  },
  {
    id: 'component',
    label: 'component',
    detail: 'architecture component',
    template:
      'component ${id} "${Title}" {\n  owns "${src/module/**}"\n  uses ${dependency}\n  forbids ${other} per ${ADR_ID} reason "${why}"\n}',
  },
  {
    id: 'check-file',
    label: 'file … exists',
    detail: 'static check',
    template: 'file "${README.md}" exists',
  },
  {
    id: 'check-not-contain',
    label: 'files … must not contain',
    detail: 'static check',
    template: 'files "${src/**/*.ts}" must not contain /${console\\.log}/',
  },
  {
    id: 'check-not-import',
    label: 'files … must not import',
    detail: 'boundary check',
    template: 'files "${src/domain/**}" must not import "${src/infra/**}"',
  },
];

// ---------------------------------------------------------------------------
// 補完
// ---------------------------------------------------------------------------

const SYMBOL_TYPE: Record<string, Completion['type']> = {
  type: 'type',
  variant: 'enum',
  function: 'function',
  component: 'class',
  adr: 'namespace',
  req: 'constant',
  machine: 'class',
  field: 'property',
};

export function metaCompletion(getAnalysis: () => SpecAnalysis | null, getLocale: () => string) {
  return (context: CompletionContext): CompletionResult | null => {
    const word = context.matchBefore(/[A-Za-z_][\w-]*/);
    if (!word && !context.explicit) return null;
    // 文字列・コメント内では補完しない
    const line = context.state.doc.lineAt(context.pos);
    const before = line.text.slice(0, context.pos - line.from);
    if (before.includes('//')) return null;
    if ((before.match(/"/g)?.length ?? 0) % 2 === 1) return null;

    const locale = getLocale();
    const options: Completion[] = [];
    for (const s of BLOCK_SNIPPETS) {
      options.push(
        snippetCompletion(s.template, {
          label: s.label,
          detail: s.detail,
          type: 'text',
          boost: 2,
        }),
      );
    }
    const addKw = (list: string[], type: Completion['type'], boost = 0) => {
      for (const k of list) {
        options.push({ label: k, type, boost, info: keywordDoc(k, locale) ?? undefined });
      }
    };
    addKw(DECL_KEYWORDS, 'keyword', 1);
    addKw(CONTROL_KEYWORDS, 'keyword');
    addKw(OPERATOR_WORDS, 'keyword', -1);
    addKw(CONSTANTS, 'constant', -1);
    addKw(BUILTIN_TYPES, 'type');
    const analysis = getAnalysis();
    if (analysis) {
      for (const sym of analysis.symbols) {
        options.push({
          label: sym.name,
          type: SYMBOL_TYPE[sym.kind] ?? 'variable',
          detail: sym.detail ? `${sym.kind} · ${sym.detail}` : sym.kind,
          boost: 3,
        });
      }
    }
    return {
      from: word ? word.from : context.pos,
      options,
      validFor: /^[\w-]*$/,
    };
  };
}

// ---------------------------------------------------------------------------
// ホバー（証明サマリー・型・キーワード辞書）
// ---------------------------------------------------------------------------

function findNodeAt(nodes: OutlineNode[], pos: number): OutlineNode | null {
  for (const n of nodes) {
    if (pos >= n.selection.from && pos <= n.selection.to) return n;
    if (n.children && pos >= n.range.from && pos <= n.range.to) {
      const c = findNodeAt(n.children, pos);
      if (c) return c;
    }
  }
  return null;
}

function el(tag: string, cls: string, text?: string): HTMLElement {
  const e = document.createElement(tag);
  e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}

export function metaHover(getAnalysis: () => SpecAnalysis | null, getLocale: () => string) {
  return hoverTooltip((view, pos) => {
    const word = view.state.wordAt(pos);
    if (!word) return null;
    const text = view.state.sliceDoc(word.from, word.to);
    const analysis = getAnalysis();
    const locale = getLocale();
    const ja = locale !== 'en';

    const build = (title: string, badge: string | null, lines: string[]) => ({
      pos: word.from,
      end: word.to,
      above: true,
      create: () => {
        const dom = el('div', 'meta-hover');
        const head = el('div', 'meta-hover-head');
        head.appendChild(el('span', 'meta-hover-title', title));
        if (badge) head.appendChild(el('span', 'meta-hover-badge', badge));
        dom.appendChild(head);
        for (const l of lines) dom.appendChild(el('div', 'meta-hover-line', l));
        return { dom };
      },
    });

    if (analysis) {
      const node = findNodeAt(analysis.outline, pos);
      if (node && node.name === text) {
        if (node.kind === 'machine' && analysis.proof) {
          const m = analysis.proof.machines.find((x) => x.name === node.name);
          if (m) {
            return build(`machine ${m.name}`, m.exhaustive ? (ja ? '証明済み' : 'proved') : ja ? '有界検査' : 'bounded', [
              m.verdict,
              `${ja ? '到達状態' : 'Reachable states'}: ${m.reachable_states.toLocaleString()} · ${ja ? '遷移' : 'transitions'}: ${m.transitions_explored.toLocaleString()}`,
              m.invariants.length ? `${ja ? '不変条件' : 'Invariants'}: ${m.invariants.join(', ')}` : '',
              m.liveness.length ? `${ja ? '活性' : 'Liveness'}: ${m.liveness.join(', ')}` : '',
              `${ja ? '適合性トレース' : 'Conformance traces'}: ${m.traces.length}`,
            ].filter(Boolean));
          }
        }
        if (node.kind === 'decision' && analysis.proof) {
          const d = analysis.proof.decisions.find((x) => x.name === node.name);
          if (d) {
            return build(`decision ${d.name} → ${d.ret_ty}`, ja ? '証明済み' : 'proved', [
              d.verdict,
              `policy ${d.policy} · ${d.row_count} rows · ${d.combinations_proved} ${ja ? '分割を証明' : 'partitions proved'}`,
              `${ja ? '合成テストベクトル' : 'Synthesized test vectors'}: ${d.vectors.length}`,
            ]);
          }
        }
        if (node.kind === 'law' && analysis.proof) {
          const l = analysis.proof.laws.find((x) => x.name === node.name);
          if (l) {
            return build(`law ${l.name}`, l.exhaustive ? (ja ? '証明済み' : 'proved') : ja ? '境界検査' : 'boundary-checked', [
              `${l.instances_checked.toLocaleString()} ${ja ? 'インスタンスを検査' : 'instances checked'}`,
            ]);
          }
        }
        return build(`${node.kind} ${node.name}`, null, node.detail ? [node.detail] : []);
      }
      const sym = analysis.symbols.find((s) => s.name === text);
      if (sym) {
        return build(sym.name, sym.kind, sym.detail ? [sym.detail] : []);
      }
    }
    const doc = keywordDoc(text, locale);
    if (doc) return build(text, 'keyword', [doc]);
    return null;
  });
}

// ---------------------------------------------------------------------------
// 折りたたみ（波括弧の対応）
// ---------------------------------------------------------------------------

export const metaFolding = foldService.of((state, lineStart, lineEnd) => {
  const line = state.doc.sliceString(lineStart, lineEnd);
  const code = line.replace(/\/\/.*$/, '').trimEnd();
  if (!code.endsWith('{')) return null;
  let depth = 0;
  let inStr = false;
  const start = lineStart + code.length;
  const docLen = state.doc.length;
  const chunk = state.doc.sliceString(start - 1, Math.min(docLen, start + 200_000));
  for (let i = 0; i < chunk.length; i++) {
    const ch = chunk[i];
    if (inStr) {
      if (ch === '"' && chunk[i - 1] !== '\\') inStr = false;
      continue;
    }
    if (ch === '"') inStr = true;
    else if (ch === '/' && chunk[i + 1] === '/') {
      const nl = chunk.indexOf('\n', i);
      if (nl < 0) break;
      i = nl;
    } else if (ch === '{') depth++;
    else if (ch === '}') {
      depth--;
      if (depth === 0) {
        const closePos = start - 1 + i;
        if (state.doc.lineAt(closePos).number === state.doc.lineAt(lineStart).number) return null;
        return { from: start, to: closePos };
      }
    }
  }
  return null;
});

// ---------------------------------------------------------------------------
// 証明ガター（各形式モデルの宣言行に ✓ / ✗ / ◐ を表示）
// ---------------------------------------------------------------------------

export type ProofMarkKind = 'proved' | 'bounded' | 'failed';

export interface ProofMark {
  pos: number;
  kind: ProofMarkKind;
  title: string;
  target: { kind: 'machine' | 'decision' | 'law'; name: string };
}

class ProofMarker extends GutterMarker {
  constructor(readonly mark: ProofMark) {
    super();
  }
  eq(other: ProofMarker) {
    return other.mark.kind === this.mark.kind && other.mark.title === this.mark.title;
  }
  toDOM() {
    const e = document.createElement('span');
    e.className = `meta-proof-mark meta-proof-${this.mark.kind}`;
    e.textContent = this.mark.kind === 'proved' ? '✓' : this.mark.kind === 'bounded' ? '◐' : '✗';
    e.title = this.mark.title;
    return e;
  }
}

export const setProofMarks = StateEffect.define<ProofMark[]>();

const proofMarkField = StateField.define<RangeSet<ProofMarker>>({
  create: () => RangeSet.empty,
  update(value, tr) {
    let v = value.map(tr.changes);
    for (const e of tr.effects) {
      if (e.is(setProofMarks)) {
        const docLen = tr.state.doc.length;
        const marks = e.value
          .filter((m) => m.pos <= docLen)
          .map((m) => new ProofMarker(m).range(tr.state.doc.lineAt(m.pos).from))
          .sort((a, b) => a.from - b.from);
        v = RangeSet.of(marks, true);
      }
    }
    return v;
  },
});

export function proofGutter(onClick: (mark: ProofMark) => void): Extension {
  return [
    proofMarkField,
    gutter({
      class: 'meta-proof-gutter',
      markers: (view) => view.state.field(proofMarkField),
      domEventHandlers: {
        mousedown(view, line) {
          let found: ProofMark | null = null;
          view.state.field(proofMarkField).between(line.from, line.from, (_f, _t, m) => {
            found = m.mark;
          });
          if (found) {
            onClick(found);
            return true;
          }
          return false;
        },
      },
    }),
  ];
}

/** 解析結果から証明ガターのマークを作る。宣言範囲内にエラーがあれば ✗ にする。 */
export function proofMarksOf(analysis: SpecAnalysis, ja: boolean): ProofMark[] {
  const marks: ProofMark[] = [];
  const errors = analysis.diagnostics.filter((d) => d.severity === 'error');
  const hasErrorIn = (from: number, to: number) => errors.some((d) => d.range.from >= from && d.range.from <= to);
  const walk = (nodes: OutlineNode[]) => {
    for (const n of nodes) {
      if (n.kind === 'machine' || n.kind === 'decision' || n.kind === 'law') {
        const failed = hasErrorIn(n.range.from, n.range.to);
        let kind: ProofMarkKind = failed ? 'failed' : 'proved';
        let title = failed ? (ja ? '検証失敗 — 診断を確認' : 'Verification failed — see diagnostics') : '';
        if (!failed && analysis.proof) {
          if (n.kind === 'machine') {
            const m = analysis.proof.machines.find((x) => x.name === n.name);
            if (m) {
              kind = m.exhaustive ? 'proved' : 'bounded';
              title = m.verdict;
            }
          } else if (n.kind === 'decision') {
            const d = analysis.proof.decisions.find((x) => x.name === n.name);
            if (d) title = d.verdict;
          } else {
            const l = analysis.proof.laws.find((x) => x.name === n.name);
            if (l) {
              kind = l.exhaustive ? 'proved' : 'bounded';
              title = `${l.instances_checked} instances`;
            }
          }
        }
        if (!failed && !analysis.proof) continue;
        marks.push({ pos: n.selection.from, kind, title, target: { kind: n.kind, name: n.name } });
      }
      if (n.children) walk(n.children);
    }
  };
  walk(analysis.outline);
  return marks;
}

export const metaEditorTheme = EditorView.theme(
  {
    '&': { height: '100%', fontSize: '13px', backgroundColor: '#0a0e16' },
    '.cm-content': { fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', padding: '8px 0' },
    '.cm-gutters': { backgroundColor: '#0a0e16', borderRight: '1px solid #161d2c', color: '#3d4a63' },
    '.cm-activeLineGutter': { backgroundColor: '#111827', color: '#8b9ab8' },
    '.cm-activeLine': { backgroundColor: '#0f1522' },
    '.meta-proof-gutter': { width: '18px' },
    '.meta-proof-gutter .cm-gutterElement': { cursor: 'pointer', textAlign: 'center' },
    '.meta-proof-mark': { fontSize: '11px', fontWeight: '700' },
    '.meta-proof-proved': { color: '#34d399' },
    '.meta-proof-bounded': { color: '#fbbf24' },
    '.meta-proof-failed': { color: '#fb7185' },
    '.cm-tooltip': { backgroundColor: '#0f1522', border: '1px solid #26324b', borderRadius: '8px', color: '#dbe3f4' },
    '.cm-tooltip-autocomplete > ul > li[aria-selected]': { backgroundColor: '#3730a3', color: '#fff' },
    '.cm-tooltip.cm-completionInfo': { maxWidth: '360px', fontSize: '12px', padding: '6px 9px' },
    '.cm-diagnostic': { fontSize: '12px', padding: '4px 8px', whiteSpace: 'pre-wrap', maxWidth: '520px' },
    '.cm-lintRange-error': { backgroundImage: 'none', textDecoration: 'underline wavy #fb7185', textUnderlineOffset: '3px' },
    '.cm-lintRange-warning': { backgroundImage: 'none', textDecoration: 'underline wavy #fbbf24', textUnderlineOffset: '3px' },
    '.cm-foldGutter .cm-gutterElement': { color: '#3d4a63', cursor: 'pointer' },
    '.cm-foldPlaceholder': { backgroundColor: '#1a2235', border: '1px solid #2a3650', color: '#8b9ab8' },
    '.cm-selectionMatch': { backgroundColor: '#1e2a44' },
    '.cm-searchMatch': { backgroundColor: '#3b2f0b', outline: '1px solid #a16207' },
    '.cm-panels': { backgroundColor: '#0f1522', color: '#dbe3f4', borderColor: '#1f293e' },
    '.cm-flash-line': { backgroundColor: 'rgba(99, 102, 241, 0.22)', transition: 'background-color 0.8s' },
    '.meta-hover': { padding: '8px 10px', maxWidth: '440px', fontSize: '12px', lineHeight: '1.5' },
    '.meta-hover-head': { display: 'flex', alignItems: 'center', gap: '8px', marginBottom: '4px' },
    '.meta-hover-title': { fontFamily: 'ui-monospace, Menlo, monospace', fontWeight: '700', color: '#ffcb6b' },
    '.meta-hover-badge': {
      fontSize: '10px',
      padding: '1px 6px',
      borderRadius: '999px',
      backgroundColor: '#1e293b',
      color: '#a5b4fc',
      border: '1px solid #334155',
    },
    '.meta-hover-line': { color: '#b6c2d9' },
  },
  { dark: true },
);

export const metaLanguageSupport = (): Extension => [metaLanguage, syntaxHighlighting(metaHighlight), metaFolding];
