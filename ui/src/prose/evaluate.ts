// 判定表のクライアント側評価器（rubicon `contract::eval_decision` と同じ規則）
// 入力値を選ぶたびに即座に「どの行が当てはまるか」を示すために使う。

import type { Decision, DomainView, Pattern } from './types';

export type InputValue =
  | { kind: 'enum'; label: string }
  | { kind: 'int'; value: number }
  | { kind: 'bool'; value: boolean }
  | { kind: 'str'; value: string };

/** 比較用の正規化（rubicon の `norm` 相当: 全角半角・大小文字・空白・区切りを無視） */
export function norm(s: string): string {
  return s.normalize('NFKC').trim().toLowerCase().replace(/[\s_-]/g, '');
}

export function matches(v: InputValue, p: Pattern): boolean {
  switch (p.kind) {
    case 'any':
      return true;
    case 'int':
      return v.kind === 'int' && v.value === p.value;
    case 'bool':
      return v.kind === 'bool' && v.value === p.value;
    case 'enum':
      return v.kind === 'enum' && (norm(v.label) === norm(p.label) || norm(v.label) === norm(p.ident));
    case 'str':
      return v.kind === 'str' && v.value === p.value;
    case 'range':
      return v.kind === 'int' && (p.min == null || v.value >= p.min) && (p.max == null || v.value <= p.max);
    case 'alt':
      return p.of.some((q) => matches(v, q));
    case 'expr':
      return false;
  }
}

export type EvalResult =
  | { kind: 'matched'; rows: number[]; outputs: string[] }
  | { kind: 'uncovered' }
  | { kind: 'ambiguous'; rows: number[] };

export function evaluate(d: Decision, inputs: InputValue[]): EvalResult {
  const hits: number[] = [];
  d.rows.forEach((r, i) => {
    if (r.inputs.length === inputs.length && inputs.every((v, c) => matches(v, r.inputs[c]))) hits.push(i);
  });
  if (hits.length === 0) return { kind: 'uncovered' };
  if (d.policy === 'first_match') return { kind: 'matched', rows: [hits[0]], outputs: d.rows[hits[0]].outputs.map((c) => c.raw) };
  const outs = hits.map((i) => d.rows[i].outputs.map((c) => c.raw.trim()).join('|'));
  if (outs.every((o) => o === outs[0])) return { kind: 'matched', rows: hits, outputs: d.rows[hits[0]].outputs.map((c) => c.raw) };
  return { kind: 'ambiguous', rows: hits };
}

/** 定義域から初期値を選ぶ */
export function defaultValue(dom: DomainView): InputValue {
  switch (dom.kind) {
    case 'enum':
      return { kind: 'enum', label: dom.values?.[0] ?? '' };
    case 'bool':
      return { kind: 'bool', value: true };
    case 'str':
      return { kind: 'str', value: dom.values?.[0] ?? '' };
    case 'int':
      return { kind: 'int', value: dom.min ?? 0 };
  }
}

/** 欠落ケースのセル文字列（`Team` / `10..=19` / `>= 51` / `-`）から代表値を作る（評価器へ流し込む用） */
export function valueFromCell(cell: string, dom: DomainView): InputValue {
  const c = cell.trim();
  if (dom.kind === 'int') {
    const range = /^(-?\d+)\.\.=(-?\d+)$/.exec(c);
    if (range) return { kind: 'int', value: Number(range[1]) };
    const ge = /^>=\s*(-?\d+)$/.exec(c);
    if (ge) return { kind: 'int', value: Number(ge[1]) };
    const le = /^<=\s*(-?\d+)$/.exec(c);
    if (le) return { kind: 'int', value: Number(le[1]) };
    if (/^-?\d+$/.test(c)) return { kind: 'int', value: Number(c) };
    return { kind: 'int', value: dom.min ?? 0 };
  }
  if (dom.kind === 'bool') return { kind: 'bool', value: c !== 'false' };
  if (c === '-' || c.includes('|')) return defaultValue(dom);
  return dom.kind === 'enum' ? { kind: 'enum', label: c } : { kind: 'str', value: c };
}
