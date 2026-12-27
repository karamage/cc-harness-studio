import { useEffect } from 'react';
import { FileDiff, Loader2, SquarePen, Undo2 } from 'lucide-react';
import { useL } from '../i18n/useL';
import { useActions } from '../workbench/actions';
import { openInEditor } from '../workbench/open';
import { isDirty, useWorkbench, workbench } from '../workbench/store';
import { IconButton } from '../workbench/ui';
import { CodeEditor } from './CodeEditor';

/**
 * 他の画面に埋め込む小さなエディタ。内容はエディタ画面と同じ下書きなので、
 * 画面を移っても再スキャンが走っても、未保存の編集は消えない。
 */
export function DraftEditor({ path: raw, focusLine }: { path: string; focusLine?: number | null }) {
  const L = useL();
  const actions = useActions();
  const path = useWorkbench((s) => s.listing?.files.find((f) => f.path === raw)?.link_to ?? raw);
  const doc = useWorkbench((s) => s.docs[path]);
  const missing = !doc;
  useEffect(() => {
    if (missing) void workbench.load(path);
  }, [path, missing]);
  const dirty = isDirty(doc);
  const review = async () => {
    if (!isDirty(workbench.get().docs[path])) return;
    try {
      actions.stage(await workbench.planFor([path], L(`編集: ${path}`, `Edit ${path}`)));
    } catch (e) {
      actions.notify('err', e instanceof Error ? e.message : String(e));
    }
  };
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-9 shrink-0 items-center gap-1 border-b border-line pl-3 pr-1.5 text-[11.5px]">
        <span className="min-w-0 flex-1 truncate text-slate-300" title={path}>
          {path}
        </span>
        {dirty && (
          <>
            <IconButton title={L('変更を破棄', 'Discard changes')} onClick={() => workbench.revert(path)}>
              <Undo2 className="h-3.5 w-3.5" />
            </IconButton>
            <button type="button" onClick={() => void review()} className="flex h-6 shrink-0 items-center gap-1 rounded-md bg-indigo-600 px-2 font-medium text-white hover:bg-indigo-500">
              <FileDiff className="h-3 w-3" />
              {L('変更を確認', 'Review')}
            </button>
          </>
        )}
        <IconButton title={L('エディタで開く', 'Open in editor')} onClick={() => openInEditor(path)}>
          <SquarePen className="h-3.5 w-3.5" />
        </IconButton>
      </div>
      <div className="min-h-0 flex-1">
        {doc?.status === 'ready' ? (
          <CodeEditor
            // 別のファイルに切り替えたとき、元に戻す履歴を持ち越さない
            key={path}
            focusLine={focusLine}
            value={doc.content}
            language={doc.language}
            readOnly={!doc.writable}
            onChange={(v) => workbench.setContent(path, v)}
            onSave={() => void review()}
          />
        ) : doc?.status === 'error' ? (
          <p role="alert" className="p-4 text-xs text-slate-400">
            {doc.error}
          </p>
        ) : (
          <div className="grid h-full place-items-center">
            <Loader2 className="h-4 w-4 animate-spin text-slate-500" />
          </div>
        )}
      </div>
    </div>
  );
}
