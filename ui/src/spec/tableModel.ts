// 決定表のテキスト ⇄ グリッドの相互変換。
// グリッドは常に「現在のエディタテキスト」から直接パースするため、テキストとの食い違いが起きない。

export interface TableGrid {
  /** 置換対象範囲（ヘッダ行の先頭〜最終行の末尾、UTF-16 オフセット） */
  from: number;
  to: number;
  indent: string;
  header: string[];
  outHeader: string;
  rows: Array<{ inputs: string[]; output: string; comment: string }>;
}

/** `| a | (B | C) | -> | out |  // note` を分割する（括弧・文字列内の `|` は区切りとみなさない） */
export function splitRow(line: string): { cells: string[]; comment: string } {
  let body = line.trim();
  let comment = '';
  // 行末コメントの抽出（文字列外の // のみ）
  let inStr = false;
  for (let i = 0; i < body.length - 1; i++) {
    const ch = body[i];
    if (ch === '"' && body[i - 1] !== '\\') inStr = !inStr;
    if (!inStr && ch === '/' && body[i + 1] === '/') {
      comment = body.slice(i).trim();
      body = body.slice(0, i).trimEnd();
      break;
    }
  }
  const cells: string[] = [];
  let cur = '';
  let depth = 0;
  inStr = false;
  for (let i = 0; i < body.length; i++) {
    const ch = body[i];
    if (inStr) {
      cur += ch;
      if (ch === '"' && body[i - 1] !== '\\') inStr = false;
      continue;
    }
    if (ch === '"') {
      inStr = true;
      cur += ch;
    } else if (ch === '(' || ch === '[' || ch === '{') {
      depth++;
      cur += ch;
    } else if (ch === ')' || ch === ']' || ch === '}') {
      depth--;
      cur += ch;
    } else if (ch === '|' && depth <= 0) {
      cells.push(cur.trim());
      cur = '';
    } else {
      cur += ch;
    }
  }
  if (cur.trim()) cells.push(cur.trim());
  if (cells.length && cells[0] === '') cells.shift();
  return { cells, comment };
}

function splitCells(cells: string[]): { inputs: string[]; output: string } {
  const arrow = cells.indexOf('->');
  if (arrow < 0) return { inputs: cells, output: '' };
  return { inputs: cells.slice(0, arrow), output: cells.slice(arrow + 1).join(' | ') };
}

/** テキスト中の `decision NAME(` を探し、その直後の表を読み取る */
export function locateTable(text: string, name: string): TableGrid | null {
  const re = new RegExp(`\\bdecision\\s+${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*\\(`, 'g');
  const m = re.exec(text);
  if (!m) return null;
  let pos = m.index;
  // 宣言ヘッダ行の終わりまで進める
  const lines: Array<{ from: number; to: number; text: string }> = [];
  while (pos < text.length) {
    const nl = text.indexOf('\n', pos);
    const end = nl < 0 ? text.length : nl;
    lines.push({ from: pos, to: end, text: text.slice(pos, end) });
    if (nl < 0) break;
    pos = nl + 1;
    if (lines.length > 4000) break;
  }
  let headerIdx = -1;
  for (let i = 1; i < lines.length; i++) {
    const tr = lines[i].text.trim();
    if (tr.startsWith('|')) {
      headerIdx = i;
      break;
    }
    if (tr.startsWith('}')) return null;
  }
  if (headerIdx < 0) return null;
  let last = headerIdx;
  for (let i = headerIdx + 1; i < lines.length; i++) {
    const tr = lines[i].text.trim();
    if (tr.startsWith('|')) last = i;
    else break;
  }
  const headerLine = lines[headerIdx];
  const indent = /^\s*/.exec(headerLine.text)?.[0] ?? '';
  const head = splitCells(splitRow(headerLine.text).cells);
  const rows = lines.slice(headerIdx + 1, last + 1).map((l) => {
    const { cells, comment } = splitRow(l.text);
    const { inputs, output } = splitCells(cells);
    return { inputs, output, comment };
  });
  return {
    from: headerLine.from,
    to: lines[last].to,
    indent,
    header: head.inputs,
    outHeader: head.output,
    rows,
  };
}

/** 列幅を揃えて表テキストを生成する */
export function renderTable(grid: Omit<TableGrid, 'from' | 'to'>): string {
  const n = grid.header.length;
  const all = [
    { inputs: grid.header, output: grid.outHeader, comment: '' },
    ...grid.rows.map((r) => ({
      inputs: Array.from({ length: n }, (_, i) => (r.inputs[i] ?? '').trim() || '_'),
      output: r.output.trim() || '_',
      comment: r.comment,
    })),
  ];
  const widths = Array.from({ length: n }, (_, i) => Math.max(...all.map((r) => (r.inputs[i] ?? '').length), 1));
  const outW = Math.max(...all.map((r) => r.output.length), 1);
  return all
    .map((r) => {
      const ins = r.inputs.map((c, i) => c.padEnd(widths[i])).join(' | ');
      const line = `${grid.indent}| ${ins} | -> | ${r.output.padEnd(outW)} |`;
      return r.comment ? `${line}  ${r.comment}` : line;
    })
    .join('\n');
}

/** 表範囲を新しい表テキストで置き換えた全文を返す */
export function replaceTable(text: string, grid: TableGrid): string {
  return text.slice(0, grid.from) + renderTable(grid) + text.slice(grid.to);
}

/** 診断ノート `uncovered input: (r: Admin, n: 0)` から入力値を抜き出す */
export function parseWitness(notes: string[] | undefined): Record<string, string> | null {
  if (!notes) return null;
  for (const n of notes) {
    const m = /\(([^)]*)\)\s*$/.exec(n);
    if (!m) continue;
    const out: Record<string, string> = {};
    for (const part of m[1].split(/,\s*(?=[A-Za-z_][\w]*\s*:)/)) {
      const idx = part.indexOf(':');
      if (idx < 0) continue;
      out[part.slice(0, idx).trim()] = part.slice(idx + 1).trim();
    }
    if (Object.keys(out).length) return out;
  }
  return null;
}

/** 決定表に `policy first_match` を挿入した全文を返す（既にあれば null） */
export function insertFirstMatch(text: string, name: string): string | null {
  const re = new RegExp(`\\bdecision\\s+${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*\\(`);
  const m = re.exec(text);
  if (!m) return null;
  const brace = text.indexOf('{', m.index);
  if (brace < 0) return null;
  const grid = locateTable(text, name);
  if (!grid) return null;
  const between = text.slice(brace, grid.from);
  if (/\bpolicy\b/.test(between)) {
    const replaced = between.replace(/\bpolicy\s+\w+/, 'policy first_match');
    return text.slice(0, brace) + replaced + text.slice(grid.from);
  }
  return text.slice(0, grid.from) + `${grid.indent}policy first_match\n` + text.slice(grid.from);
}

type Interval = [number, number];

/** セルのパターンを整数区間に変換する（整数パターン以外は null。`_` は全域） */
function patternInterval(cell: string, lo: number, hi: number): Interval | null {
  const c = cell.trim().replace(/_(?=\d)/g, '');
  if (c === '_') return [lo, hi];
  let m: RegExpExecArray | null;
  if ((m = /^(-?\d+)\.\.=(-?\d+)$/.exec(c))) return [Number(m[1]), Number(m[2])];
  if ((m = /^(-?\d+)\.\.(-?\d+)$/.exec(c))) return [Number(m[1]), Number(m[2]) - 1];
  if ((m = /^(-?\d+)$/.exec(c))) return [Number(m[1]), Number(m[1])];
  if ((m = /^>=\s*(-?\d+)$/.exec(c))) return [Number(m[1]), hi];
  if ((m = /^>\s*(-?\d+)$/.exec(c))) return [Number(m[1]) + 1, hi];
  if ((m = /^<=\s*(-?\d+)$/.exec(c))) return [lo, Number(m[1])];
  if ((m = /^<\s*(-?\d+)$/.exec(c))) return [lo, Number(m[1]) - 1];
  return null;
}

/** 型表記（`Int where self >= 0 and self <= 200` / `self in 0..=9`）から整数の上下限を推定する */
export function intBounds(ty: string): Interval | null {
  const t = ty.replace(/_(?=\d)/g, '');
  let m = /self\s+in\s+(-?\d+)\.\.=(-?\d+)/.exec(t);
  if (m) return [Number(m[1]), Number(m[2])];
  m = /self\s+in\s+(-?\d+)\.\.(-?\d+)/.exec(t);
  if (m) return [Number(m[1]), Number(m[2]) - 1];
  const lo = /self\s*>=\s*(-?\d+)/.exec(t) ?? /self\s*>\s*(-?\d+)/.exec(t);
  const hi = /self\s*<=\s*(-?\d+)/.exec(t) ?? /self\s*<\s*(-?\d+)/.exec(t);
  if (lo && hi) {
    const l = Number(lo[1]) + (lo[0].includes('>=') ? 0 : 1);
    const h = Number(hi[1]) - (hi[0].includes('<=') ? 0 : 1);
    return [l, h];
  }
  return null;
}

/**
 * 反例を含む「まだどの行にも覆われていない最大の整数区間」を求め、反例行のセルを区間パターンに広げる。
 * 1 件ずつ反例を潰す手間を省くため（例: `used: 120` → `120..=129`）。
 */
export function widenWitness(
  grid: TableGrid,
  witness: Record<string, string>,
  typeOf: (col: string) => string,
): string[] {
  const cells = grid.header.map((h) => witness[h] ?? '_');
  grid.header.forEach((h, col) => {
    const w = Number(cells[col].replace(/_/g, ''));
    if (!/^-?[\d_]+$/.test(cells[col]) || Number.isNaN(w)) return;
    const bounds = intBounds(typeOf(h)) ?? [Number.MIN_SAFE_INTEGER, Number.MAX_SAFE_INTEGER];
    // 他の列が反例と両立する行だけを対象にする
    const competing = grid.rows.filter((r) =>
      grid.header.every((_, k) => {
        if (k === col) return true;
        const p = (r.inputs[k] ?? '_').trim();
        if (p === '_') return true;
        const iv = patternInterval(p, Number.MIN_SAFE_INTEGER, Number.MAX_SAFE_INTEGER);
        const wk = Number(cells[k]);
        if (iv && !Number.isNaN(wk)) return wk >= iv[0] && wk <= iv[1];
        return p.split(/\s*[,|]\s*/).map((x) => x.replace(/[()]/g, '').trim()).includes(cells[k]);
      }),
    );
    let lo = bounds[0];
    let hi = bounds[1];
    for (const r of competing) {
      const iv = patternInterval(r.inputs[col] ?? '_', bounds[0], bounds[1]);
      if (!iv) return; // 整数以外のパターンがあれば広げない
      if (iv[1] < w) lo = Math.max(lo, iv[1] + 1);
      if (iv[0] > w) hi = Math.min(hi, iv[0] - 1);
    }
    const unbounded = (x: number) => Math.abs(x) >= Number.MAX_SAFE_INTEGER;
    if (lo === hi) cells[col] = String(lo);
    else if (!unbounded(lo) && !unbounded(hi)) cells[col] = `${lo}..=${hi}`;
    else if (!unbounded(lo)) cells[col] = `>= ${lo}`;
    else if (!unbounded(hi)) cells[col] = `<= ${hi}`;
  });
  return cells;
}
