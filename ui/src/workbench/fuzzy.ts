// ⌘P の曖昧検索。文字が順番どおりに現れるものを、まとまりの良さで並べる。

export interface FuzzyMatch {
  score: number;
  /** 一致した文字の位置 */
  at: number[];
}

const isBoundary = (s: string, i: number) =>
  i === 0 || /[\s/._\-:]/.test(s[i - 1]) || (/[a-z]/.test(s[i - 1]) && /[A-Z]/.test(s[i]));

function matchWord(query: string, text: string): FuzzyMatch | null {
  const q = query.toLowerCase();
  const t = text.toLowerCase();
  // toLowerCase で長さが変わる文字があると位置がずれるため、その場合は元の文字列で比べる
  const hay = t.length === text.length ? t : text;
  // 続けて一致する箇所があれば最優先。単語の先頭にあるものを選ぶ
  let best = -1;
  for (let i = hay.indexOf(q); i >= 0; i = hay.indexOf(q, i + 1)) {
    if (best < 0 || (!isBoundary(text, best) && isBoundary(text, i))) best = i;
  }
  if (best >= 0) {
    return {
      score: 100 + q.length * 4 + (isBoundary(text, best) ? 40 : 0) - Math.min(30, (text.length - q.length) / 4),
      at: Array.from({ length: q.length }, (_, k) => best + k),
    };
  }
  const at: number[] = [];
  let score = 0;
  let i = 0;
  for (const ch of q) {
    const from = i;
    while (i < hay.length && hay[i] !== ch) i++;
    if (i >= hay.length) return null;
    score += isBoundary(text, i) ? 10 : i === from && at.length ? 6 : 1;
    at.push(i++);
  }
  // 1 文字ずつばらばらに一致しただけのものは候補にしない
  if (score < q.length * 3) return null;
  return { score: score - Math.min(20, text.length / 6), at };
}

/** 空白区切りの語をすべて含むものだけを返す。 */
export function fuzzy(query: string, text: string): FuzzyMatch | null {
  const words = query.trim().split(/\s+/).filter(Boolean);
  if (!words.length) return { score: 0, at: [] };
  let score = 0;
  const at = new Set<number>();
  for (const w of words) {
    const m = matchWord(w, text);
    if (!m) return null;
    score += m.score;
    m.at.forEach((i) => at.add(i));
  }
  return { score, at: [...at].sort((x, y) => x - y) };
}
