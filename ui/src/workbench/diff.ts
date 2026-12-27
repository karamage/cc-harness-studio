// 統一 Diff（サーバーの `unified_diff`）をハンク単位で扱う純粋関数。

export interface DiffLine {
  kind: 'add' | 'del' | 'ctx';
  text: string;
  oldNo: number | null;
  newNo: number | null;
}

export interface Hunk {
  oldStart: number;
  oldLen: number;
  newStart: number;
  newLen: number;
  lines: DiffLine[];
}

export function parseHunks(unified: string): Hunk[] {
  const hunks: Hunk[] = [];
  let cur: Hunk | null = null;
  let o = 0;
  let n = 0;
  for (const raw of unified.split('\n')) {
    const m = /^@@ -(\d+),(\d+) \+(\d+),(\d+) @@/.exec(raw);
    if (m && (!cur || isComplete(cur))) {
      cur = { oldStart: +m[1], oldLen: +m[2], newStart: +m[3], newLen: +m[4], lines: [] };
      hunks.push(cur);
      o = cur.oldStart;
      n = cur.newStart;
      continue;
    }
    if (!cur || isComplete(cur)) continue;
    const text = raw.slice(1);
    if (raw[0] === '+') cur.lines.push({ kind: 'add', text, oldNo: null, newNo: n++ });
    else if (raw[0] === '-') cur.lines.push({ kind: 'del', text, oldNo: o++, newNo: null });
    else cur.lines.push({ kind: 'ctx', text, oldNo: o++, newNo: n++ });
  }
  return hunks;
}

/** 見出しに書かれた行数を読み終えたか（本文に `@@` や `---` で始まる行があっても誤解釈しない）。 */
function isComplete(h: Hunk): boolean {
  let o = 0;
  let n = 0;
  for (const l of h.lines) {
    if (l.kind !== 'add') o++;
    if (l.kind !== 'del') n++;
  }
  return o >= h.oldLen && n >= h.newLen;
}

const splitKeep = (s: string): string[] => s.match(/[^\n]*\n|[^\n]+$/g) ?? [];

/** 選んだハンクだけを元の内容に当てた結果を返す。末尾の改行の有無も元のまま保つ。 */
export function applyHunks(oldText: string, newText: string, hunks: Hunk[], selected: boolean[]): string {
  const a = splitKeep(oldText);
  const b = splitKeep(newText);
  let out = '';
  let at = 0;
  hunks.forEach((h, i) => {
    const from = h.oldStart - 1;
    out += a.slice(at, from).join('');
    out += selected[i]
      ? b.slice(h.newStart - 1, h.newStart - 1 + h.newLen).join('')
      : a.slice(from, from + h.oldLen).join('');
    at = from + h.oldLen;
  });
  return out + a.slice(at).join('');
}

export function countChanges(hunks: Hunk[]): { add: number; del: number } {
  let add = 0;
  let del = 0;
  for (const h of hunks) for (const l of h.lines) l.kind === 'add' ? add++ : l.kind === 'del' ? del++ : 0;
  return { add, del };
}

/** 行の中で実際に変わった範囲（先頭と末尾の共通部分を除いた残り）。 */
export function inlineRange(a: string, b: string): { a: [number, number]; b: [number, number] } {
  let s = 0;
  while (s < a.length && s < b.length && a[s] === b[s]) s++;
  let e = 0;
  while (e < a.length - s && e < b.length - s && a[a.length - 1 - e] === b[b.length - 1 - e]) e++;
  return { a: [s, a.length - e], b: [s, b.length - e] };
}
