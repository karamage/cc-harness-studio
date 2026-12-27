// エディタがその場で行うハーネス向けの解析（参照の解決・トークン数・構文の確認）。
// サーバーの `hc_core::scan` / `hc_core::tokens` と同じ規則に合わせる。

import type { HarnessRole } from './types';

/** `hc_core::tokens::estimate_tokens` と同じ推定。 */
export function estimateTokens(text: string): number {
  if (!text) return 0;
  let ascii = 0;
  let other = 0;
  for (const ch of text) ch.codePointAt(0)! < 128 ? ascii++ : other++;
  return Math.max(1, Math.ceil(ascii / 4) + Math.ceil((other * 10) / 13));
}

export interface Ref {
  from: number;
  to: number;
  /** 書かれているままの参照先 */
  raw: string;
  /** 見つかった参照先。なければ null */
  path: string | null;
  kind: 'import' | 'link' | 'code';
}

const IMPORT_RE = /(^|[\s(])@([A-Za-z0-9._-]+(?:\/[A-Za-z0-9._-]+)*\.(?:md|txt|yaml|yml|json))/g;
const LINK_RE = /(^|[^!])\[[^\]\n]*\]\(\s*<?([^)\s>#?]+\.(?:md|markdown|mdc))/g;
const CODE_RE = /`([^`\n]{2,120})`/g;

const dirOf = (p: string) => (p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '');

/** `./` と `..` を畳む。リポジトリの外へ出るなら null。 */
export function joinPath(dir: string, rel: string): string | null {
  const out: string[] = dir ? dir.split('/') : [];
  for (const seg of rel.split('/')) {
    if (!seg || seg === '.') continue;
    if (seg === '..') {
      if (!out.length) return null;
      out.pop();
    } else out.push(seg);
  }
  return out.join('/');
}

export function resolveRef(from: string, raw: string, exists: (p: string) => boolean): string | null {
  const root = joinPath('', raw);
  if (root && exists(root)) return root;
  const near = joinPath(dirOf(from), raw);
  return near && exists(near) ? near : null;
}

/** 本文の中の参照（`@path`、Markdown リンク、バッククォート内のパスやスキル名）を集める。 */
export function findRefs(
  text: string,
  from: string,
  exists: (p: string) => boolean,
  names?: Map<string, string>,
): Ref[] {
  const refs: Ref[] = [];
  for (const m of text.matchAll(IMPORT_RE)) {
    const start = m.index + m[1].length;
    refs.push({ from: start, to: start + m[2].length + 1, raw: m[2], path: resolveRef(from, m[2], exists), kind: 'import' });
  }
  for (const m of text.matchAll(LINK_RE)) {
    if (/^[a-z]+:/i.test(m[2])) continue;
    const start = m.index + m[0].length - m[2].length;
    refs.push({ from: start, to: start + m[2].length, raw: m[2], path: resolveRef(from, m[2], exists), kind: 'link' });
  }
  for (const m of text.matchAll(CODE_RE)) {
    const raw = m[1].replace(/\/$/, '');
    const path = names?.get(raw) ?? (raw.includes('/') || raw.includes('.') ? resolveRef(from, raw, exists) : null);
    // 参照のつもりで書かれたか分からないので、見つからなくても問題にはしない
    if (path) refs.push({ from: m.index + 1, to: m.index + m[0].length - 1, raw, path, kind: 'code' });
  }
  return refs.sort((a, b) => a.from - b.from);
}

export interface Frontmatter {
  /** 開始の `---` の次の行の先頭 */
  from: number;
  /** 終わりの `---` の行の先頭 */
  to: number;
  keys: Map<string, { value: string; from: number; to: number }>;
}

export function parseFrontmatter(text: string): Frontmatter | null {
  const open = /^---[ \t]*\r?\n/.exec(text);
  if (!open) return null;
  const from = open[0].length;
  const rest = text.slice(from);
  const close = /^---[ \t]*$/m.exec(rest);
  if (!close) return null;
  const keys = new Map<string, { value: string; from: number; to: number }>();
  for (const m of rest.slice(0, close.index).matchAll(/^([A-Za-z][\w-]*):[ \t]*(.*)$/gm)) {
    keys.set(m[1], { value: m[2].trim(), from: from + m.index, to: from + m.index + m[0].length });
  }
  return { from, to: from + close.index, keys };
}

export interface Finding {
  from: number;
  to: number;
  severity: 'error' | 'warning' | 'info';
  code: string;
  ja: string;
  en: string;
}

/** 入力中の内容だけで分かる問題を返す。 */
export function liveFindings(
  text: string,
  path: string,
  role: HarnessRole | null,
  exists: (p: string) => boolean,
): Finding[] {
  const out: Finding[] = [];
  if (/\.(md|mdc|markdown)$/i.test(path)) {
    for (const r of findRefs(text, path, exists)) {
      if (r.path || r.kind === 'code') continue;
      out.push({
        from: r.from,
        to: r.to,
        severity: r.kind === 'import' ? 'error' : 'warning',
        code: 'BROKEN_IMPORT',
        ja: `参照先の ${r.raw} が見つかりません。このままでは読み込まれません。`,
        en: `${r.raw} does not exist, so it will not be loaded.`,
      });
    }
    const isSkill = path.endsWith('SKILL.md');
    if (isSkill || role === 'agent') {
      const fm = parseFrontmatter(text);
      const firstLine = text.indexOf('\n') < 0 ? text.length : text.indexOf('\n');
      const at = { from: 0, to: firstLine };
      if (!fm) {
        out.push({
          ...at,
          severity: 'error',
          code: 'FRONTMATTER',
          ja: '先頭に name と description を書いた --- の枠が必要です。',
          en: 'A --- block with name and description is required at the top.',
        });
      } else {
        for (const key of ['name', 'description']) {
          if (fm.keys.get(key)?.value) continue;
          out.push({
            ...at,
            severity: 'error',
            code: 'FRONTMATTER',
            ja: `${key} がありません。Claude が${isSkill ? 'スキル' : 'サブエージェント'}を見つけて使うために必要です。`,
            en: `${key} is missing. Claude needs it to find this ${isSkill ? 'skill' : 'subagent'}.`,
          });
        }
      }
    }
  } else if (/\.json$/i.test(path) && text.trim()) {
    try {
      JSON.parse(text);
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      const pos = Math.min(text.length, jsonErrorPosition(text, msg));
      out.push({
        from: Math.max(0, pos - 1),
        to: Math.max(1, pos),
        severity: 'error',
        code: 'JSON',
        ja: `JSON として読めません: ${msg}`,
        en: `Invalid JSON: ${msg}`,
      });
    }
  }
  return out;
}

/** エンジンごとに違うエラーメッセージから位置を取り出す。分からなければ末尾。 */
function jsonErrorPosition(text: string, msg: string): number {
  const p = /position (\d+)/.exec(msg);
  if (p) return +p[1] + 1;
  const lc = /line (\d+) column (\d+)/.exec(msg);
  if (lc) {
    const lines = text.split('\n');
    return lines.slice(0, +lc[1] - 1).reduce((n, l) => n + l.length + 1, 0) + +lc[2];
  }
  return text.length;
}
