import { Fragment, memo, useState, type ReactNode } from 'react';
import { Check, Copy } from 'lucide-react';
import { copyText } from '../clipboard';
import { useL } from '../i18n/useL';

// AI の応答用の小さな Markdown 表示。HTML は解釈せず、すべて React の要素として描く。

type OnOpen = (path: string, line?: number) => void;

const PATH = /^((?:[\w.@-]+\/)*[\w.@-]+\.(?:md|mdc|json|sh|py|ya?ml|toml|meta|feature|tsx?|jsx?|rs))(?::(\d+))?(?:-\d+)?$/;

function inline(text: string, onOpen: OnOpen): ReactNode[] {
  const out: ReactNode[] = [];
  const re = /(`+)([\s\S]+?)\1|\*\*([^*]+)\*\*|(?<![\w*])\*([^*\s][^*]*)\*(?!\w)|\[([^\]]+)\]\(([^)\s]+)\)/g;
  let at = 0;
  for (const m of text.matchAll(re)) {
    if (m.index > at) out.push(text.slice(at, m.index));
    at = m.index + m[0].length;
    if (m[2] !== undefined) {
      const p = PATH.exec(m[2].trim());
      out.push(
        p ? (
          <button
            key={at}
            type="button"
            onClick={() => onOpen(p[1], p[2] ? +p[2] : undefined)}
            className="rounded bg-raise px-1 py-px font-mono text-[0.92em] text-indigo-200 underline decoration-indigo-400/40 underline-offset-2 hover:bg-hover"
          >
            {m[2]}
          </button>
        ) : (
          <code key={at} className="rounded bg-raise px-1 py-px text-[0.92em] text-amber-100">
            {m[2]}
          </code>
        ),
      );
    } else if (m[3] !== undefined) {
      out.push(
        <strong key={at} className="font-semibold text-slate-50">
          {inline(m[3], onOpen)}
        </strong>,
      );
    } else if (m[4] !== undefined) {
      out.push(<em key={at}>{m[4]}</em>);
    } else {
      const p = PATH.exec(m[6]);
      out.push(
        p ? (
          <button key={at} type="button" onClick={() => onOpen(p[1], p[2] ? +p[2] : undefined)} className="text-indigo-300 underline underline-offset-2">
            {m[5]}
          </button>
        ) : /^https?:\/\//.test(m[6]) ? (
          <a key={at} href={m[6]} target="_blank" rel="noreferrer" className="text-indigo-300 underline underline-offset-2">
            {m[5]}
          </a>
        ) : (
          m[5]
        ),
      );
    }
  }
  if (at < text.length) out.push(text.slice(at));
  return out;
}

function CodeBlock({ code, lang }: { code: string; lang: string }) {
  const L = useL();
  const [copied, setCopied] = useState(false);
  return (
    <div className="my-2 overflow-hidden rounded-md border border-line bg-base">
      <div className="flex items-center justify-between border-b border-line px-2.5 py-1 text-[10.5px] text-slate-500">
        <span>{lang}</span>
        <button
          type="button"
          onClick={() =>
            void copyText(code).then(() => {
              setCopied(true);
              window.setTimeout(() => setCopied(false), 1400);
            })
          }
          className="flex items-center gap-1 text-slate-400 hover:text-slate-100"
        >
          {copied ? <Check className="h-3 w-3 text-emerald-300" /> : <Copy className="h-3 w-3" />}
          {copied ? L('コピーしました', 'Copied') : L('コピー', 'Copy')}
        </button>
      </div>
      <pre className="overflow-x-auto p-2.5 text-[11.5px] leading-relaxed text-slate-200">{code}</pre>
    </div>
  );
}

export const Markdown = memo(function Markdown({ text, onOpen }: { text: string; onOpen: OnOpen }) {
  const blocks: ReactNode[] = [];
  const lines = text.split('\n');
  let i = 0;
  const isBlock = (l: string) => /^(\s*([-*+]|\d+[.)])\s|#{1,6}\s|```|>|\|)/.test(l) || /^\s*([-*_])\s*(\1\s*){2,}$/.test(l);
  while (i < lines.length) {
    const line = lines[i];
    const key = i;
    const fence = /^\s*(`{3,})(.*)$/.exec(line);
    if (fence) {
      const body: string[] = [];
      i++;
      while (i < lines.length && !lines[i].trimStart().startsWith(fence[1])) body.push(lines[i++]);
      i++;
      blocks.push(<CodeBlock key={key} code={body.join('\n')} lang={fence[2].trim()} />);
      continue;
    }
    if (!line.trim()) {
      i++;
      continue;
    }
    const h = /^(#{1,6})\s+(.*)$/.exec(line);
    if (h) {
      blocks.push(
        <div key={key} role="heading" aria-level={h[1].length + 1} className={`mb-1 mt-3 font-semibold text-slate-50 first:mt-0 ${h[1].length < 3 ? 'text-[14px]' : 'text-[13px]'}`}>
          {inline(h[2], onOpen)}
        </div>,
      );
      i++;
      continue;
    }
    if (/^\s*([-*_])\s*(\1\s*){2,}$/.test(line)) {
      blocks.push(<hr key={key} className="my-3 border-line" />);
      i++;
      continue;
    }
    if (/^\s*([-*+]|\d+[.)])\s/.test(line)) {
      const items: ReactNode[] = [];
      while (i < lines.length) {
        const m = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/.exec(lines[i]);
        if (!m) break;
        let body = m[3];
        const k = i++;
        // 字下げされた続きの行は、同じ項目の文章として扱う
        while (i < lines.length && /^\s{2,}\S/.test(lines[i]) && !isBlock(lines[i])) body += ' ' + lines[i++].trim();
        items.push(
          <div key={k} className="flex gap-2 py-px" style={{ paddingLeft: Math.min(3, Math.floor(m[1].length / 2)) * 14 }}>
            <span className="shrink-0 text-slate-500">{/\d/.test(m[2]) ? m[2] : '•'}</span>
            <span className="min-w-0">{inline(body, onOpen)}</span>
          </div>,
        );
      }
      blocks.push(
        <div key={key} className="my-1.5">
          {items}
        </div>,
      );
      continue;
    }
    if (line.startsWith('>')) {
      const body: string[] = [];
      while (i < lines.length && lines[i].startsWith('>')) body.push(lines[i++].replace(/^>\s?/, ''));
      blocks.push(
        <blockquote key={key} className="my-2 border-l-2 border-line-strong pl-3 text-slate-400">
          {inline(body.join('\n'), onOpen)}
        </blockquote>,
      );
      continue;
    }
    if (line.startsWith('|') && /^\|[\s:|-]+\|?\s*$/.test(lines[i + 1] ?? '')) {
      const cells = (l: string) => l.trim().replace(/^\||\|$/g, '').split('|').map((c) => c.trim());
      const head = cells(line);
      const body: string[][] = [];
      i += 2;
      while (i < lines.length && lines[i].startsWith('|')) body.push(cells(lines[i++]));
      blocks.push(
        <div key={key} className="my-2 overflow-x-auto">
          <table className="w-full border-collapse text-left text-[12px]">
            <thead>
              <tr>{head.map((c, n) => <th key={n} className="border-b border-line-strong px-2 py-1 font-semibold text-slate-100">{inline(c, onOpen)}</th>)}</tr>
            </thead>
            <tbody>
              {body.map((r, n) => (
                <tr key={n}>{r.map((c, k) => <td key={k} className="border-b border-line px-2 py-1 align-top">{inline(c, onOpen)}</td>)}</tr>
              ))}
            </tbody>
          </table>
        </div>,
      );
      continue;
    }
    const para = [line];
    i++;
    while (i < lines.length && lines[i].trim() && !isBlock(lines[i])) para.push(lines[i++]);
    blocks.push(
      <p key={key} className="my-1.5 first:mt-0 last:mb-0">
        {para.map((l, n) => (
          <Fragment key={n}>
            {n > 0 && <br />}
            {inline(l, onOpen)}
          </Fragment>
        ))}
      </p>,
    );
  }
  return <div className="break-words text-[13px] leading-[1.7] text-slate-300">{blocks}</div>;
});
