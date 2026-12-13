// Markdown 仕様書のための CodeMirror 6 拡張
// - GFM Markdown のハイライト（斜体は使わず色で強調する）
// - rubicon の解析結果に基づく意味ハイライト（規範語の強さ・要件 ID・参照）
// - 検証ガター（要件ごとの検証レベル、判定表・状態機械の証明結果）
// - ホバー（要件カード・規範語・用語集）、補完（要件 ID・用語・節キーワード・スラッシュコマンド）
// - Mod+クリック / F12 で要件の定義へ移動

import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
import { yamlFrontmatter } from '@codemirror/lang-yaml';
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { tags as t } from '@lezer/highlight';
import {
  type Completion,
  type CompletionContext,
  type CompletionResult,
  snippetCompletion,
} from '@codemirror/autocomplete';
import {
  Decoration,
  type DecorationSet,
  EditorView,
  GutterMarker,
  gutter,
  hoverTooltip,
  keymap,
} from '@codemirror/view';
import { RangeSet, RangeSetBuilder, StateEffect, StateField, type Extension } from '@codemirror/state';
import type { ProseAnalysis, Requirement, Token } from './types';

// ---------------------------------------------------------------------------
// Markdown ハイライト
// ---------------------------------------------------------------------------

const proseHighlight = HighlightStyle.define([
  { tag: t.heading1, color: '#f0f4ff', fontWeight: '700', fontSize: '1.18em' },
  { tag: t.heading2, color: '#e3e9f8', fontWeight: '700', fontSize: '1.08em' },
  { tag: [t.heading3, t.heading4, t.heading5, t.heading6], color: '#d5dcef', fontWeight: '700' },
  { tag: t.strong, color: '#f8fafc', fontWeight: '700' },
  // 斜体は読みにくいので使わず、色だけで強調する
  { tag: t.emphasis, color: '#c4b5fd' },
  { tag: t.strikethrough, textDecoration: 'line-through', color: '#64748b' },
  { tag: t.link, color: '#7dd3fc', textDecoration: 'underline', textUnderlineOffset: '2px' },
  { tag: t.url, color: '#7dd3fc' },
  { tag: t.monospace, color: '#fcd34d' },
  { tag: t.quote, color: '#94a3b8' },
  { tag: [t.processingInstruction, t.meta], color: '#5b6b8c' },
  { tag: t.list, color: '#818cf8' },
  { tag: t.contentSeparator, color: '#475569' },
  { tag: t.comment, color: '#4b5b78' },
  { tag: [t.keyword, t.atom], color: '#c792ea' },
  { tag: t.string, color: '#c3e88d' },
  { tag: t.number, color: '#f78c6c' },
]);

export const proseLanguageSupport = (): Extension => [
  // 先頭の `---` で囲まれた front matter は YAML として扱う（Setext 見出しと誤認しないように）
  yamlFrontmatter({ content: markdown({ base: markdownLanguage, addKeymap: true }) }),
  syntaxHighlighting(proseHighlight),
];

// ---------------------------------------------------------------------------
// 意味ハイライト（解析結果のトークン）
// ---------------------------------------------------------------------------

export const setProseTokens = StateEffect.define<Token[]>();

const modalClass: Record<string, string> = {
  must: 'cm-pm-must',
  must_not: 'cm-pm-mustnot',
  should: 'cm-pm-should',
  should_not: 'cm-pm-should',
  may: 'cm-pm-may',
};

function buildTokenDecorations(tokens: Token[], docLen: number): DecorationSet {
  const b = new RangeSetBuilder<Decoration>();
  const sorted = [...tokens].filter((tk) => tk.to <= docLen && tk.from < tk.to).sort((a, c) => a.from - c.from || a.to - c.to);
  let last = -1;
  for (const tk of sorted) {
    if (tk.from < last) continue;
    let cls = '';
    if (tk.kind === 'modal') cls = `cm-pm ${modalClass[tk.value] ?? ''}`;
    else if (tk.kind === 'req') cls = 'cm-pr-req';
    else cls = tk.flag ? 'cm-pr-ref' : 'cm-pr-ref cm-pr-ref-broken';
    b.add(tk.from, tk.to, Decoration.mark({ class: cls, attributes: tk.kind === 'modal' ? {} : { 'data-req': tk.value } }));
    last = tk.to;
  }
  return b.finish();
}

const tokenField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(deco, tr) {
    deco = deco.map(tr.changes);
    for (const e of tr.effects) if (e.is(setProseTokens)) deco = buildTokenDecorations(e.value, tr.state.doc.length);
    return deco;
  },
  provide: (f) => EditorView.decorations.from(f),
});

// ---------------------------------------------------------------------------
// 検証ガター
// ---------------------------------------------------------------------------

export interface CoverageMark {
  line: number;
  /** 要件の検証レベル、またはモデルの証明結果 */
  status: 'proved' | 'checked' | 'traced' | 'none' | 'failed' | 'bounded' | 'skipped';
  kind: 'requirement' | 'decision' | 'machine';
  name: string;
  title: string;
}

export const setCoverageMarks = StateEffect.define<CoverageMark[]>();

const GLYPH: Record<CoverageMark['status'], string> = {
  proved: '◆',
  checked: '●',
  traced: '◐',
  none: '○',
  failed: '✕',
  bounded: '◇',
  skipped: '·',
};

class CoverageMarker extends GutterMarker {
  constructor(readonly mark: CoverageMark) {
    super();
  }
  eq(other: CoverageMarker) {
    return other.mark.status === this.mark.status && other.mark.name === this.mark.name && other.mark.kind === this.mark.kind;
  }
  toDOM() {
    const el = document.createElement('span');
    el.className = `cm-cov cm-cov-${this.mark.status} cm-cov-${this.mark.kind}`;
    el.textContent = GLYPH[this.mark.status];
    el.title = this.mark.title;
    return el;
  }
}

const coverageField = StateField.define<RangeSet<CoverageMarker>>({
  create: () => RangeSet.empty,
  update(set, tr) {
    set = set.map(tr.changes);
    for (const e of tr.effects) {
      if (!e.is(setCoverageMarks)) continue;
      const doc = tr.state.doc;
      const marks = [...e.value].filter((m) => m.line >= 1 && m.line <= doc.lines).sort((a, b) => a.line - b.line);
      const seen = new Set<number>();
      const ranges = [];
      for (const m of marks) {
        if (seen.has(m.line)) continue;
        seen.add(m.line);
        ranges.push(new CoverageMarker(m).range(doc.line(m.line).from));
      }
      set = RangeSet.of(ranges);
    }
    return set;
  },
});

export function coverageGutter(onClick: (m: CoverageMark) => void): Extension {
  return [
    coverageField,
    gutter({
      class: 'cm-cov-gutter',
      markers: (v) => v.state.field(coverageField),
      initialSpacer: () => new CoverageMarker({ line: 0, status: 'proved', kind: 'requirement', name: '', title: '' }),
      domEventHandlers: {
        mousedown(view, block) {
          const set = view.state.field(coverageField);
          let found: CoverageMark | null = null;
          set.between(block.from, block.from, (_f, _t, m) => {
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

/** 解析結果から検証ガターの印を作る */
export function coverageMarksOf(a: ProseAnalysis, ja: boolean): CoverageMark[] {
  const vLabel: Record<string, string> = ja
    ? { proved: '形式証明済み', checked: 'ゲートで検査', traced: 'テストへ追跡', none: '決定論的な検査なし' }
    : { proved: 'formally proved', checked: 'checked by the gate', traced: 'traced to tests', none: 'no deterministic check' };
  const out: CoverageMark[] = a.spec.requirements.map((r) => ({
    line: r.line,
    status: r.verification,
    kind: 'requirement',
    name: r.id,
    title: `${r.id} · ${vLabel[r.verification]}`,
  }));
  a.spec.decisions.forEach((d) => {
    const st = d.verdict?.status ?? 'skipped';
    out.push({ line: d.line, status: st, kind: 'decision', name: d.name, title: `${ja ? '判定表' : 'Decision table'} ${d.name}: ${d.verdict?.detail ?? st}` });
  });
  a.spec.machines.forEach((m) => {
    const st = m.verdict?.status ?? 'skipped';
    out.push({ line: m.line, status: st, kind: 'machine', name: m.name, title: `${ja ? '状態機械' : 'State machine'} ${m.name}: ${m.verdict?.detail ?? st}` });
  });
  return out;
}

// ---------------------------------------------------------------------------
// ホバー
// ---------------------------------------------------------------------------

const STRENGTH_TEXT: Record<string, [string, string]> = {
  must: ['MUST — 絶対的な義務。破ればゲートが落ちるべき要件です。', 'MUST — an absolute requirement; breaking it should fail the gate.'],
  must_not: ['MUST NOT — 絶対的な禁止。', 'MUST NOT — an absolute prohibition.'],
  should: ['SHOULD — 推奨。外す場合は理由を説明できる必要があります。', 'SHOULD — recommended; deviations need a reason.'],
  should_not: ['SHOULD NOT — 非推奨。', 'SHOULD NOT — not recommended.'],
  may: ['MAY — 任意。', 'MAY — truly optional.'],
};

function el(tag: string, cls: string, text?: string) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}

function requirementCard(r: Requirement, a: ProseAnalysis, ja: boolean): HTMLElement {
  const root = el('div', 'pr-hover');
  const head = el('div', 'pr-hover-head');
  head.appendChild(el('span', 'pr-hover-id', r.id));
  if (r.keyword) head.appendChild(el('span', `pr-hover-badge pr-s-${r.strength ?? 'none'}`, r.keyword));
  head.appendChild(el('span', `pr-hover-badge pr-v-${r.verification}`, r.verification));
  root.appendChild(head);
  if (r.title) root.appendChild(el('div', 'pr-hover-title', r.title));
  root.appendChild(el('div', 'pr-hover-text', r.text));
  const links: string[] = [];
  r.decisions?.forEach((i) => a.spec.decisions[i] && links.push(`▦ ${a.spec.decisions[i].name}`));
  r.machines?.forEach((i) => a.spec.machines[i] && links.push(`⟳ ${a.spec.machines[i].name}`));
  if (r.checks?.length) links.push(`✓ ${r.checks.length} ${ja ? '件の検査' : 'check(s)'}`);
  if (r.traces?.length) links.push(`⇢ ${r.traces.join(', ')}`);
  if (r.depends?.length) links.push(`↳ ${r.depends.join(', ')}`);
  if (links.length) root.appendChild(el('div', 'pr-hover-links', links.join('   ')));
  const iss = a.requirement_issues[r.id];
  if (iss && (iss[0] || iss[1])) {
    root.appendChild(el('div', 'pr-hover-issues', `✕ ${iss[0]}  ⚠ ${iss[1]}`));
  }
  root.appendChild(el('div', 'pr-hover-foot', `L${r.line} · ${ja ? '⌘+クリックで定義へ' : '⌘-click to go to definition'}`));
  return root;
}

export function proseHover(getAnalysis: () => ProseAnalysis | null, getLocale: () => string): Extension {
  return hoverTooltip((view, pos) => {
    const a = getAnalysis();
    if (!a) return null;
    const ja = getLocale() !== 'en';
    const tk = a.tokens.find((x) => pos >= x.from && pos <= x.to);
    if (tk && (tk.kind === 'req' || tk.kind === 'ref')) {
      const r = a.spec.requirements.find((x) => x.id === tk.value);
      return {
        pos: tk.from,
        end: tk.to,
        above: true,
        create: () => {
          if (r) return { dom: requirementCard(r, a, ja) };
          const d = el('div', 'pr-hover');
          d.appendChild(el('div', 'pr-hover-id pr-broken', tk.value));
          d.appendChild(el('div', 'pr-hover-text', ja ? 'この ID の要件は定義されていません (RB0202)。' : 'No requirement has this id (RB0202).'));
          return { dom: d };
        },
      };
    }
    if (tk && tk.kind === 'modal') {
      const [jaT, enT] = STRENGTH_TEXT[tk.value] ?? ['', ''];
      return {
        pos: tk.from,
        end: tk.to,
        above: true,
        create: () => {
          const d = el('div', 'pr-hover');
          d.appendChild(el('div', 'pr-hover-text', ja ? jaT : enT));
          if (!tk.flag && /^[a-z]/.test(view.state.sliceDoc(tk.from, tk.to))) {
            d.appendChild(el('div', 'pr-hover-foot', ja ? 'RFC 8174: 規範的な意味を持たせるなら大文字で書きます' : 'RFC 8174: write it in UPPERCASE to make it normative'));
          }
          return { dom: d };
        },
      };
    }
    // 用語集の語
    const line = view.state.doc.lineAt(pos);
    const col = pos - line.from;
    for (const term of a.spec.glossary) {
      for (const word of [term.term, ...(term.aliases ?? [])]) {
        if (!word) continue;
        let i = line.text.indexOf(word);
        while (i >= 0) {
          if (col >= i && col <= i + word.length) {
            return {
              pos: line.from + i,
              end: line.from + i + word.length,
              above: true,
              create: () => {
                const d = el('div', 'pr-hover');
                const head = el('div', 'pr-hover-head');
                head.appendChild(el('span', 'pr-hover-term', term.term));
                head.appendChild(el('span', 'pr-hover-badge', ja ? '用語' : 'term'));
                d.appendChild(head);
                d.appendChild(el('div', 'pr-hover-text', term.definition));
                if (term.aliases?.length) d.appendChild(el('div', 'pr-hover-foot', `${ja ? '別名' : 'aliases'}: ${term.aliases.join(', ')}`));
                return { dom: d };
              },
            };
          }
          i = line.text.indexOf(word, i + 1);
        }
      }
    }
    return null;
  });
}

// ---------------------------------------------------------------------------
// 定義へ移動（Mod+クリック / F12）
// ---------------------------------------------------------------------------

export function proseNavigation(getAnalysis: () => ProseAnalysis | null, jumpToLine: (line: number) => void): Extension {
  const reqAt = (pos: number) => {
    const a = getAnalysis();
    if (!a) return null;
    const tk = a.tokens.find((x) => (x.kind === 'ref' || x.kind === 'req') && pos >= x.from && pos <= x.to);
    return tk ? a.spec.requirements.find((r) => r.id === tk.value) ?? null : null;
  };
  return [
    EditorView.domEventHandlers({
      mousedown(e, view) {
        if (!(e.metaKey || e.ctrlKey)) return false;
        const pos = view.posAtCoords({ x: e.clientX, y: e.clientY });
        if (pos == null) return false;
        const r = reqAt(pos);
        if (!r) return false;
        e.preventDefault();
        jumpToLine(r.line);
        return true;
      },
    }),
    keymap.of([
      {
        key: 'F12',
        run: (view) => {
          const r = reqAt(view.state.selection.main.head);
          if (!r) return false;
          jumpToLine(r.line);
          return true;
        },
      },
    ]),
  ];
}

// ---------------------------------------------------------------------------
// スニペット（スラッシュコマンド・ブロック挿入メニュー共用）
// ---------------------------------------------------------------------------

export interface ProseSnippet {
  id: string;
  label: string;
  detail: string;
  template: string;
}

export function proseSnippets(ja: boolean): ProseSnippet[] {
  if (ja) {
    return [
      { id: 'req', label: '/要件', detail: 'ID 付きの要件', template: '- **${1:PAY-001}** ${2:主語}は${3:条件}でなければならない。\n  - 根拠: ${4:理由}\n  - 検証: `${5:files "src/**/*.ts" must not contain /TODO/}`' },
      { id: 'decision', label: '/判定表', detail: '網羅性・重複を証明', template: '判定表: ${1:手数料} (${2:fee})\n\n| ${3:プラン} | ${4:金額} | → | ${5:手数料} |\n|---|---|---|---|\n| ${6:無料} | ${7:0〜999} | → | ${8:0} |\n| ${9:無料} | ${10:1,000以上} | → | ${11:50} |' },
      { id: 'machine', label: '/遷移表', detail: '到達可能性・行き止まりを証明', template: '初期状態: ${1:下書き}\n終了状態: ${2:完了}\n\n| 現在の状態 | イベント | 次の状態 |\n|---|---|---|\n| ${1:下書き} | ${3:確定} | ${4:審査中} |\n| ${4:審査中} | ${5:承認} | ${2:完了} |' },
      { id: 'mermaid', label: '/mermaid', detail: 'stateDiagram-v2 の状態機械', template: '```mermaid\nstateDiagram-v2\n    [*] --> ${1:Draft}\n    ${1:Draft} --> ${2:Review} : ${3:submit}\n    ${2:Review} --> ${4:Done} : ${5:approve}\n    ${4:Done} --> [*]\n```' },
      { id: 'scenario', label: '/受け入れ条件', detail: '前提・もし・ならば', template: '  - 受け入れ条件: ${1:シナリオ名}\n    - 前提: ${2:前提条件}\n    - もし: ${3:操作}\n    - ならば: ${4:期待結果}' },
      { id: 'glossary', label: '/用語', detail: '用語集の表', template: '## 用語\n\n| 用語 | 定義 |\n|---|---|\n| ${1:用語} | ${2:定義} |' },
      { id: 'types', label: '/型', detail: '列挙型・数値範囲', template: '## 型\n\n- ${1:プラン} (${2:Plan}): ${3:無料 (Free) | プロ (Pro)}\n- ${4:金額} (${5:amount}): ${6:0〜1,000,000}' },
      { id: 'front', label: '/front matter', detail: 'spec 名・tier・カバレッジ下限', template: '---\nspec: ${1:checkout}\ntitle: ${2:決済仕様}\ntier: ${3:standard}\ncoverage: ${4:80}\n---\n' },
      { id: 'verify', label: '/検証', detail: '要件にゲートの検査を付ける', template: '  - 検証: `${1:files "src/**/*.ts" must not contain /parseFloat/}`' },
      { id: 'trace', label: '/テスト', detail: '要件をテストへ追跡', template: '  - テスト: `${1:tests/**}`' },
      { id: 'meta', label: '/meta', detail: 'meta-lang を直接書く', template: '```meta\n${1:law total: forall x: Int. x + 0 == x}\n```' },
    ];
  }
  return [
    { id: 'req', label: '/req', detail: 'requirement with an id', template: '- **${1:PAY-001}** ${2:The subject} MUST ${3:do something measurable}.\n  - Rationale: ${4:why}\n  - Verify: `${5:files "src/**/*.ts" must not contain /TODO/}`' },
    { id: 'decision', label: '/decision', detail: 'proved complete & disjoint', template: 'Decision table: ${1:fee}\n\n| ${2:plan} | ${3:amount} | → | ${4:fee} |\n|---|---|---|---|\n| ${5:Free} | ${6:0..=999} | → | ${7:0} |\n| ${8:Free} | ${9:>= 1000} | → | ${10:50} |' },
    { id: 'machine', label: '/machine', detail: 'proved reachable & deadlock-free', template: 'Initial: ${1:Draft}\nTerminal: ${2:Done}\n\n| From | Event | To |\n|---|---|---|\n| ${1:Draft} | ${3:submit} | ${4:Review} |\n| ${4:Review} | ${5:approve} | ${2:Done} |' },
    { id: 'mermaid', label: '/mermaid', detail: 'stateDiagram-v2 state machine', template: '```mermaid\nstateDiagram-v2\n    [*] --> ${1:Draft}\n    ${1:Draft} --> ${2:Review} : ${3:submit}\n    ${2:Review} --> ${4:Done} : ${5:approve}\n    ${4:Done} --> [*]\n```' },
    { id: 'scenario', label: '/scenario', detail: 'Given / When / Then', template: '  - Acceptance: ${1:scenario name}\n    - Given ${2:a precondition}\n    - When ${3:an action}\n    - Then ${4:an observable outcome}' },
    { id: 'glossary', label: '/glossary', detail: 'term table', template: '## Glossary\n\n| Term | Definition |\n|---|---|\n| ${1:Term} | ${2:Definition} |' },
    { id: 'types', label: '/types', detail: 'enums and numeric ranges', template: '## Types\n\n- ${1:Plan}: ${2:Free | Pro | Team}\n- ${3:amount}: ${4:0..=1000000}' },
    { id: 'front', label: '/front-matter', detail: 'spec name · tier · min coverage', template: '---\nspec: ${1:checkout}\ntitle: ${2:Checkout}\ntier: ${3:standard}\ncoverage: ${4:80}\n---\n' },
    { id: 'verify', label: '/verify', detail: 'attach a gate check', template: '  - Verify: `${1:files "src/**/*.ts" must not contain /parseFloat/}`' },
    { id: 'trace', label: '/trace', detail: 'trace the requirement to tests', template: '  - Trace: `${1:tests/**}`' },
    { id: 'meta', label: '/meta', detail: 'raw meta-lang', template: '```meta\n${1:law total: forall x: Int. x + 0 == x}\n```' },
  ];
}

// ---------------------------------------------------------------------------
// 補完
// ---------------------------------------------------------------------------

const CLAUSES_JA = ['根拠', '検証', 'テスト', 'ヒント', '依存', '優先度', '照合', '備考', '受け入れ条件', '前提', 'もし', 'ならば', 'かつ', '初期状態', '終了状態', '評価順'];
const CLAUSES_EN = ['Rationale', 'Verify', 'Trace', 'Hint', 'Depends', 'Priority', 'Bind', 'Note', 'Acceptance', 'Given', 'When', 'Then', 'And', 'Initial', 'Terminal', 'Policy'];
const MODALS_EN = ['MUST', 'MUST NOT', 'SHOULD', 'SHOULD NOT', 'MAY'];
const MODALS_JA = ['しなければならない', 'してはならない', 'すべきである', 'すべきでない', 'してもよい'];

/** 同じ接頭辞の要件 ID から、次の番号を提案する（PAY-001, PAY-002 → PAY-003） */
export function nextIds(reqs: Requirement[]): Map<string, string> {
  const by = new Map<string, { width: number; max: number; sep: string }>();
  for (const r of reqs) {
    const m = /^([A-Za-z][A-Za-z0-9]*)([-_.]?)(\d+)$/.exec(r.id);
    if (!m) continue;
    const [, prefix, sep, num] = m;
    const cur = by.get(prefix) ?? { width: num.length, max: 0, sep };
    cur.max = Math.max(cur.max, Number(num));
    cur.width = Math.max(cur.width, num.length);
    by.set(prefix, cur);
  }
  const out = new Map<string, string>();
  for (const [p, v] of by) out.set(p, `${p}${v.sep}${String(v.max + 1).padStart(v.width, '0')}`);
  return out;
}

export function proseCompletion(getAnalysis: () => ProseAnalysis | null, getLocale: () => string) {
  return (ctx: CompletionContext): CompletionResult | null => {
    const ja = getLocale() !== 'en';
    const line = ctx.state.doc.lineAt(ctx.pos);
    const before = line.text.slice(0, ctx.pos - line.from);

    // スラッシュコマンド（行頭の `/`）
    const slash = /^(\s*)\/([\p{L}\p{N}_-]*)$/u.exec(before);
    if (slash) {
      const a = getAnalysis();
      const docJa = a ? a.lang === 'ja' : ja;
      const from = line.from + slash[1].length;
      return {
        from,
        options: proseSnippets(docJa).map((s) => snippetCompletion(s.template, { label: s.label, detail: s.detail, type: 'keyword' })),
        validFor: /^\/[\p{L}\p{N}_-]*$/u,
      };
    }

    const a = getAnalysis();
    const docJa = a ? a.lang === 'ja' : ja;

    // 箇条書きの先頭なら節キーワード（根拠: / Verify: など）
    const clause = /^(\s*[-*+]\s+)([\p{L} ]*)$/u.exec(before);
    if (clause && (clause[2].length > 0 || ctx.explicit) && !/^\*\*/.test(clause[2])) {
      const from = ctx.pos - clause[2].length;
      const labels = docJa ? CLAUSES_JA : CLAUSES_EN;
      const opts: Completion[] = labels.map((l) => ({
        label: `${l}${docJa ? ': ' : ': '}`,
        displayLabel: l,
        type: 'property',
        detail: docJa ? '節' : 'clause',
        boost: 1,
      }));
      if (a) {
        const next = nextIds(a.spec.requirements);
        for (const id of next.values()) {
          opts.push({ label: `**${id}** `, displayLabel: id, type: 'class', detail: docJa ? '新しい要件 ID' : 'next requirement id', boost: 2 });
        }
      }
      return { from, options: opts, validFor: /^[\p{L} ]*$/u };
    }

    // 単語（要件 ID・用語・列挙値・規範語）
    const word = ctx.matchBefore(/[\p{L}\p{N}_-]+/u);
    if (!word || (word.from === word.to && !ctx.explicit)) return null;
    if (word.to - word.from < 2 && !ctx.explicit) return null;
    const opts: Completion[] = [];
    if (a) {
      for (const r of a.spec.requirements) {
        opts.push({ label: r.id, type: 'class', detail: r.keyword ?? '', info: r.title ?? r.text, boost: 3 });
      }
      for (const id of nextIds(a.spec.requirements).values()) {
        opts.push({ label: id, type: 'class', detail: docJa ? '新しい ID' : 'new id' });
      }
      for (const term of a.spec.glossary) {
        opts.push({ label: term.term, type: 'text', detail: docJa ? '用語' : 'term', info: term.definition, boost: 2 });
      }
      for (const ty of a.spec.types) {
        for (const v of ty.variants ?? []) opts.push({ label: v.label, type: 'enum', detail: ty.name });
      }
      for (const m of a.spec.machines) {
        for (const s of m.states) opts.push({ label: s.label, type: 'enum', detail: m.name });
      }
    }
    for (const m of docJa ? MODALS_JA : MODALS_EN) opts.push({ label: m, type: 'keyword', detail: docJa ? '規範語' : 'normative' });
    const seen = new Set<string>();
    return {
      from: word.from,
      options: opts.filter((o) => (seen.has(o.label) ? false : (seen.add(o.label), true))),
      validFor: /^[\p{L}\p{N}_-]*$/u,
    };
  };
}

// ---------------------------------------------------------------------------
// テーマ
// ---------------------------------------------------------------------------

export const proseEditorTheme = EditorView.theme(
  {
    '&': { height: '100%', fontSize: '13.5px', backgroundColor: '#0a0e16' },
    '.cm-content': {
      fontFamily: 'ui-monospace, SFMono-Regular, Menlo, "Hiragino Sans", "Noto Sans JP", monospace',
      padding: '10px 0 40vh',
      lineHeight: '1.65',
    },
    '.cm-gutters': { backgroundColor: '#0a0e16', borderRight: '1px solid #161d2c', color: '#3d4a63' },
    '.cm-activeLineGutter': { backgroundColor: '#111827', color: '#8b9ab8' },
    '.cm-activeLine': { backgroundColor: '#0f1522' },
    '.cm-cov-gutter': { width: '16px' },
    '.cm-cov-gutter .cm-gutterElement': { cursor: 'pointer', textAlign: 'center' },
    '.cm-cov': { fontSize: '10px' },
    '.cm-cov-proved': { color: '#34d399' },
    '.cm-cov-checked': { color: '#38bdf8' },
    '.cm-cov-traced': { color: '#a78bfa' },
    '.cm-cov-none': { color: '#fb7185' },
    '.cm-cov-failed': { color: '#fb7185', fontWeight: '700' },
    '.cm-cov-bounded': { color: '#fbbf24' },
    '.cm-cov-skipped': { color: '#64748b' },
    // 規範語: 強さごとに色を変え、下線で区別する（色覚に依存しないよう太さも変える）
    '.cm-pm': { borderRadius: '3px', padding: '0 1px' },
    '.cm-pm-must': { color: '#fda4af', fontWeight: '700', backgroundColor: 'rgba(244, 63, 94, 0.10)' },
    '.cm-pm-mustnot': { color: '#fda4af', fontWeight: '700', backgroundColor: 'rgba(244, 63, 94, 0.16)', textDecoration: 'underline', textUnderlineOffset: '3px' },
    '.cm-pm-should': { color: '#fcd34d', fontWeight: '600', backgroundColor: 'rgba(245, 158, 11, 0.10)' },
    '.cm-pm-may': { color: '#6ee7b7', backgroundColor: 'rgba(16, 185, 129, 0.10)' },
    '.cm-pr-req': {
      color: '#c7d2fe',
      backgroundColor: 'rgba(99, 102, 241, 0.18)',
      border: '1px solid rgba(129, 140, 248, 0.35)',
      borderRadius: '4px',
      padding: '0 3px',
    },
    '.cm-pr-ref': { color: '#a5b4fc', textDecoration: 'underline dotted', textUnderlineOffset: '3px', cursor: 'pointer' },
    '.cm-pr-ref-broken': { color: '#fb7185', textDecoration: 'underline wavy #fb7185' },
    '.cm-tooltip': { backgroundColor: '#0f1522', border: '1px solid #26324b', borderRadius: '8px', color: '#dbe3f4' },
    '.cm-tooltip-autocomplete > ul > li[aria-selected]': { backgroundColor: '#3730a3', color: '#fff' },
    '.cm-tooltip.cm-completionInfo': { maxWidth: '360px', fontSize: '12px', padding: '6px 9px' },
    '.cm-diagnostic': { fontSize: '12px', padding: '4px 8px', whiteSpace: 'pre-wrap', maxWidth: '560px' },
    '.cm-diagnosticAction': { backgroundColor: '#3730a3', borderRadius: '4px', padding: '1px 8px', marginTop: '4px' },
    '.cm-lintRange-error': { backgroundImage: 'none', textDecoration: 'underline wavy #fb7185', textUnderlineOffset: '4px' },
    '.cm-lintRange-warning': { backgroundImage: 'none', textDecoration: 'underline wavy #fbbf24', textUnderlineOffset: '4px' },
    '.cm-lintRange-info': { backgroundImage: 'none', textDecoration: 'underline dotted #64748b', textUnderlineOffset: '4px' },
    '.cm-foldGutter .cm-gutterElement': { color: '#3d4a63', cursor: 'pointer' },
    '.cm-foldPlaceholder': { backgroundColor: '#1a2235', border: '1px solid #2a3650', color: '#8b9ab8' },
    '.cm-selectionMatch': { backgroundColor: '#1e2a44' },
    '.cm-searchMatch': { backgroundColor: '#3b2f0b', outline: '1px solid #a16207' },
    '.cm-panels': { backgroundColor: '#0f1522', color: '#dbe3f4', borderColor: '#1f293e' },
    '.cm-flash-line': { backgroundColor: 'rgba(99, 102, 241, 0.22)', transition: 'background-color 0.8s' },
    '.cm-focus-line': { backgroundColor: 'rgba(56, 189, 248, 0.08)' },
    '.pr-hover': { padding: '8px 10px', maxWidth: '460px', fontSize: '12px', lineHeight: '1.55' },
    '.pr-hover-head': { display: 'flex', alignItems: 'center', gap: '6px', marginBottom: '4px', flexWrap: 'wrap' },
    '.pr-hover-id': { fontFamily: 'ui-monospace, Menlo, monospace', fontWeight: '700', color: '#c7d2fe' },
    '.pr-hover-term': { fontWeight: '700', color: '#e2e8f0' },
    '.pr-broken': { color: '#fb7185' },
    '.pr-hover-title': { fontWeight: '600', color: '#e2e8f0' },
    '.pr-hover-text': { color: '#cbd5e1' },
    '.pr-hover-links': { color: '#93c5fd', marginTop: '4px', fontFamily: 'ui-monospace, Menlo, monospace', fontSize: '11px' },
    '.pr-hover-issues': { color: '#fca5a5', marginTop: '3px', fontSize: '11px' },
    '.pr-hover-foot': { color: '#64748b', marginTop: '5px', fontSize: '10.5px' },
    '.pr-hover-badge': { fontSize: '10px', padding: '0 6px', borderRadius: '999px', backgroundColor: '#1e293b', color: '#a5b4fc', border: '1px solid #334155' },
    '.pr-s-must, .pr-s-must_not': { color: '#fda4af', borderColor: 'rgba(244,63,94,0.4)' },
    '.pr-s-should, .pr-s-should_not': { color: '#fcd34d', borderColor: 'rgba(245,158,11,0.4)' },
    '.pr-s-may': { color: '#6ee7b7', borderColor: 'rgba(16,185,129,0.4)' },
    '.pr-v-proved': { color: '#6ee7b7' },
    '.pr-v-checked': { color: '#7dd3fc' },
    '.pr-v-traced': { color: '#c4b5fd' },
    '.pr-v-none': { color: '#fda4af' },
  },
  { dark: true },
);

export const proseSemanticExtensions = (): Extension => [tokenField];
