import { useEffect, useMemo, useRef, useState } from 'react';
import { ClipboardCopy, Download, Loader2, RefreshCw } from 'lucide-react';
import { proseApi } from '../api';
import type { ProseOptions, SceneInfo, SceneOut } from '../types';
import { useTx } from '../../spec/ui';

interface Props {
  path: string | null;
  text: string;
  options: ProseOptions;
  /** エディタのカーソル行（`meta` シーンで対応する生成行を強調する） */
  cursorLine: number;
  scene: string;
  onSceneChange: (scene: string) => void;
  onJumpLine: (line: number) => void;
  notify: (kind: 'ok' | 'err', text: string) => void;
}

const TAGGABLE = new Set(['gherkin', 'gherkin-synth', 'pickles']);

export function ExportPanel({ path, text, options, cursorLine, scene, onSceneChange, onJumpLine, notify }: Props) {
  const { tx } = useTx();
  const [scenes, setScenes] = useState<SceneInfo[]>([]);
  const [out, setOut] = useState<SceneOut | null>(null);
  const [busy, setBusy] = useState(false);
  const [tags, setTags] = useState('');
  const [stale, setStale] = useState(false);
  const lastText = useRef<string | null>(null);

  useEffect(() => {
    void proseApi.scenes().then(setScenes).catch(() => {});
  }, []);

  const generate = async () => {
    setBusy(true);
    try {
      const res = await proseApi.scene(text, path, scene, TAGGABLE.has(scene) && tags.trim() ? tags : null, options);
      setOut(res);
      lastText.current = text;
      setStale(false);
    } catch (e) {
      notify('err', String(e));
    } finally {
      setBusy(false);
    }
  };

  // シーンを切り替えたら生成し直す。本文の変更は「古い」表示にとどめ、入力中の再生成を避ける
  useEffect(() => {
    void generate();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scene]);
  useEffect(() => {
    if (lastText.current != null && lastText.current !== text) setStale(true);
  }, [text]);

  const info = scenes.find((s) => s.id === scene);
  const lines = useMemo(() => (out ? out.text.split('\n') : []), [out]);
  const map = out?.source_map ?? [];
  const activeRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    activeRef.current?.scrollIntoView({ block: 'nearest' });
  }, [cursorLine, out]);

  const fileName = () => {
    const base = (path ?? 'spec.md').split('/').pop()!.replace(/\.(feature\.md|md|markdown|feature)$/, '');
    if (scene === 'github-actions') return 'spec.yml';
    return `${base}${scene === 'gherkin-synth' ? '.generated' : ''}.${info?.ext ?? 'txt'}`;
  };

  let firstActive = true;
  return (
    <div className="h-full flex flex-col min-h-0">
      <div className="px-3 py-2 border-b border-[#161d2b] flex items-center gap-2 flex-wrap">
        <select
          value={scene}
          onChange={(e) => onSceneChange(e.target.value)}
          className="bg-[#0a0e16] border border-[#232e46] rounded-md px-1.5 py-1 text-[11.5px] text-slate-100"
        >
          {scenes.map((s) => (
            <option key={s.id} value={s.id}>
              {s.label}
            </option>
          ))}
        </select>
        {TAGGABLE.has(scene) && (
          <input
            value={tags}
            onChange={(e) => setTags(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && void generate()}
            placeholder="@smoke and not @wip"
            className="w-40 bg-[#0a0e16] border border-[#25304a] rounded-md px-2 py-1 text-[11px] font-mono text-slate-100 outline-none focus:border-indigo-500"
          />
        )}
        <button
          onClick={() => void generate()}
          className={`p-1.5 rounded-md border text-slate-300 hover:text-slate-100 ${stale ? 'border-amber-500/50 text-amber-200' : 'border-[#232e46]'}`}
          title={stale ? tx('本文が変わりました。再生成', 'The spec changed — regenerate') : tx('再生成', 'Regenerate')}
        >
          {busy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <RefreshCw className="w-3.5 h-3.5" />}
        </button>
        <div className="flex-1" />
        <button
          disabled={!out}
          onClick={() => {
            if (!out) return;
            void navigator.clipboard.writeText(out.text).then(() => notify('ok', tx('コピーしました', 'Copied')));
          }}
          className="p-1.5 rounded-md border border-[#232e46] text-slate-300 hover:text-slate-100 disabled:opacity-40"
          title={tx('コピー', 'Copy')}
        >
          <ClipboardCopy className="w-3.5 h-3.5" />
        </button>
        <button
          disabled={!out}
          onClick={() => {
            if (!out) return;
            const blob = new Blob([out.text], { type: 'text/plain;charset=utf-8' });
            const a = document.createElement('a');
            a.href = URL.createObjectURL(blob);
            a.download = fileName();
            a.click();
            URL.revokeObjectURL(a.href);
          }}
          className="p-1.5 rounded-md border border-[#232e46] text-slate-300 hover:text-slate-100 disabled:opacity-40"
          title={tx('ダウンロード', 'Download')}
        >
          <Download className="w-3.5 h-3.5" />
        </button>
      </div>
      {scene === 'meta' && (
        <div className="px-3 py-1.5 text-[10.5px] text-slate-500 border-b border-[#131a28]">
          {tx(
            '左端の数字は由来する Markdown の行です。クリックで仕様書へ戻り、エディタのカーソル行に対応する生成行が強調されます。',
            'The left numbers are the Markdown lines each line came from. Click to go back to the prose; lines generated from the cursor’s line are highlighted.',
          )}
        </div>
      )}
      <div className="flex-1 min-h-0 overflow-auto bg-[#090d14]">
        <pre className="text-[11.5px] leading-[1.55] font-mono py-2">
          {lines.map((l, i) => {
            const md = map[i] ?? 0;
            const active = md > 0 && md === cursorLine;
            const ref = active && firstActive ? activeRef : undefined;
            if (active) firstActive = false;
            return (
              <div
                key={i}
                ref={ref}
                onClick={() => md > 0 && onJumpLine(md)}
                className={`flex ${md > 0 ? 'cursor-pointer hover:bg-[#111a2b]' : ''} ${active ? 'bg-indigo-500/15' : ''}`}
              >
                {map.length > 0 && <span className="w-10 shrink-0 text-right pr-2 text-slate-600 select-none">{md > 0 ? md : ''}</span>}
                <span className="whitespace-pre text-slate-200 pl-2 pr-3">{l || ' '}</span>
              </div>
            );
          })}
        </pre>
      </div>
    </div>
  );
}
