import { useEffect, useState } from 'react';
import { Check, Copy, Download, Loader2, FileOutput } from 'lucide-react';
import { specApi } from '../api';
import type { ExportTarget } from '../types';
import { CodeEditor } from '../../components/CodeEditor';
import { EmptyState, useTx } from '../ui';

interface Props {
  path: string | null;
  text: string;
  canRun: boolean;
  notify: (kind: 'ok' | 'err', text: string) => void;
}

const LANG: Record<string, string> = { md: 'markdown', json: 'json', yml: 'yaml', py: 'python' };

export function ExportPanel({ path, text, canRun, notify }: Props) {
  const { tx } = useTx();
  const [targets, setTargets] = useState<ExportTarget[]>([]);
  const [target, setTarget] = useState('markdown');
  const [out, setOut] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    void specApi.exportTargets().then(setTargets).catch(() => {});
  }, []);

  // 仕様の変更に追従して再生成（入力が落ち着いてから）
  useEffect(() => {
    if (!canRun || !path) return;
    const id = window.setTimeout(async () => {
      setLoading(true);
      try {
        const res = await specApi.export(path, text, target);
        setOut(res.text);
      } catch (e) {
        setOut(null);
        notify('err', String(e));
      } finally {
        setLoading(false);
      }
    }, 450);
    return () => window.clearTimeout(id);
  }, [target, text, path, canRun, notify]);

  const t = targets.find((x) => x.id === target);
  const baseName = (path ?? 'spec.meta').split('/').pop()!.replace(/\.meta$/, '');

  const download = () => {
    if (out == null || !t) return;
    const blob = new Blob([out], { type: target === 'html' ? 'text/html' : 'text/plain' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = `${baseName}.${t.ext}`;
    a.click();
    URL.revokeObjectURL(a.href);
  };

  if (!canRun) {
    return <EmptyState icon={<FileOutput className="w-8 h-8" />} title={tx('エラーを解消するとエクスポートできます', 'Fix the errors to export')} />;
  }

  return (
    <div className="h-full flex flex-col">
      <div className="px-3 py-2 border-b border-[#182032] flex items-center gap-1.5 flex-wrap">
        {targets.map((x) => (
          <button
            key={x.id}
            onClick={() => setTarget(x.id)}
            className={`px-2 py-0.5 rounded-md text-[11px] border ${
              target === x.id
                ? 'bg-indigo-600/25 border-indigo-500/60 text-indigo-100'
                : 'bg-[#101624] border-[#222c42] text-slate-400 hover:text-slate-100'
            }`}
          >
            {x.label}
          </button>
        ))}
      </div>
      <div className="px-3 py-1.5 border-b border-[#182032] flex items-center gap-2 text-[11px] text-slate-500">
        {loading && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
        <span className="font-mono">
          {baseName}.{t?.ext}
        </span>
        <div className="flex-1" />
        <button
          onClick={async () => {
            if (out == null) return;
            await navigator.clipboard.writeText(out);
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1200);
          }}
          className="inline-flex items-center gap-1 px-2 py-0.5 rounded border border-[#25304a] hover:bg-[#182236] text-slate-200"
        >
          {copied ? <Check className="w-3 h-3 text-emerald-400" /> : <Copy className="w-3 h-3" />} {tx('コピー', 'Copy')}
        </button>
        <button onClick={download} className="inline-flex items-center gap-1 px-2 py-0.5 rounded border border-[#25304a] hover:bg-[#182236] text-slate-200">
          <Download className="w-3 h-3" /> {tx('ダウンロード', 'Download')}
        </button>
      </div>
      <div className="flex-1 min-h-0 p-2">
        {out == null ? null : target === 'html' ? (
          <iframe title="explorer" srcDoc={out} sandbox="allow-scripts" className="w-full h-full rounded-lg border border-[#1e2638] bg-white" />
        ) : (
          <CodeEditor value={out} readOnly language={LANG[t?.ext ?? ''] ?? 'markdown'} />
        )}
      </div>
    </div>
  );
}
