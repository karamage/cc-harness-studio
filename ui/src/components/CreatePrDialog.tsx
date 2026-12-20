import { useEffect, useMemo, useState } from 'react';
import { AlertTriangle, CheckCircle2, ClipboardCopy, ExternalLink, GitPullRequest, Loader2, X } from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import type { PrReviewPreflight } from '../pr-review/types';
import type { CreatePrResult, TransactionPlan } from '../types';

interface CreatePrDialogProps {
  plan: TransactionPlan;
  selectedPaths: string[];
  onClose: () => void;
  /** PR 作成に成功したとき（保留中の Diff を片付けるため）。 */
  onCreated: (result: CreatePrResult) => void;
  notify: (kind: 'ok' | 'err', text: string) => void;
}

/** タイトルからブランチ名の既定値を作る（英数字が残らなければ `update`）。 */
function defaultBranchName(title: string): string {
  const slug = title
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 32)
    .replace(/-+$/g, '');
  const d = new Date();
  const ymd = `${d.getFullYear()}${String(d.getMonth() + 1).padStart(2, '0')}${String(d.getDate()).padStart(2, '0')}`;
  const rand = Math.random().toString(16).slice(2, 6);
  return `cc-harness/${slug || 'update'}-${ymd}-${rand}`;
}

function defaultBody(plan: TransactionPlan, paths: string[], en: boolean): string {
  const files = paths.map((p) => `- \`${p}\``).join('\n');
  return en
    ? `${plan.description}\n\n## Changed files\n${files}\n\n---\nCreated from the CC Harness Studio diff preview.`
    : `${plan.description}\n\n## 変更ファイル\n${files}\n\n---\nCC Harness Studio の Diff プレビューから作成しました。`;
}

/** Diff プレビューの変更案を、ローカルに適用せず PR として出すダイアログ。 */
export function CreatePrDialog({ plan, selectedPaths, onClose, onCreated, notify }: CreatePrDialogProps) {
  const { locale } = useI18n();
  const en = locale === 'en';
  const [preflight, setPreflight] = useState<PrReviewPreflight | null>(null);
  const [preflightError, setPreflightError] = useState('');
  const [branch, setBranch] = useState(() => defaultBranchName(plan.title));
  const [base, setBase] = useState('');
  const [title, setTitle] = useState(plan.title);
  const [body, setBody] = useState(() => defaultBody(plan, selectedPaths, en));
  const [draft, setDraft] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState('');
  const [result, setResult] = useState<CreatePrResult | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .prPreflight()
      .then((pf) => {
        if (!alive) return;
        setPreflight(pf);
        setBase((cur) => cur || pf.default_branch || 'main');
      })
      .catch((e) => alive && setPreflightError(String(e)));
    return () => {
      alive = false;
    };
  }, []);

  // PR を作れない理由（gh 未導入・未ログイン・remote なし）
  const blocker = useMemo(() => {
    if (preflightError) return preflightError;
    if (!preflight) return '';
    if (!preflight.git_available) return en ? 'git was not found.' : 'git が見つかりません。';
    if (!preflight.gh_available)
      return en ? 'GitHub CLI (gh) was not found.' : 'GitHub CLI（gh）が見つかりません。';
    if (!preflight.gh_authenticated)
      return en
        ? 'gh is not logged in. Run `gh auth login` first.'
        : 'gh にログインしていません。先に `gh auth login` を実行してください。';
    if (!preflight.detected_repo)
      return en
        ? 'No GitHub remote named origin was found.'
        : 'GitHub の remote（origin）が見つかりません。';
    return '';
  }, [preflight, preflightError, en]);

  const canSubmit =
    !!preflight && !blocker && !submitting && !result && branch.trim() && base.trim() && title.trim();

  const handleSubmit = async () => {
    setSubmitting(true);
    setError('');
    try {
      const res = await api.createPr({
        plan,
        selected_paths: selectedPaths,
        branch: branch.trim(),
        base: base.trim(),
        title: title.trim(),
        body,
        draft,
      });
      setResult(res);
      onCreated(res);
      notify('ok', en ? `Created PR: ${res.url}` : `PR を作成しました: ${res.url}`);
    } catch (e) {
      setError(String(e));
    } finally {
      setSubmitting(false);
    }
  };

  const copyUrl = async (url: string) => {
    try {
      await navigator.clipboard.writeText(url);
      notify('ok', en ? 'Copied PR URL' : 'PR の URL をコピーしました');
    } catch (e) {
      notify('err', String(e));
    }
  };

  const inputCls =
    'w-full rounded-md border border-slate-700 bg-[#090d16] px-2.5 py-1.5 text-xs text-slate-100 disabled:opacity-60';

  return (
    <div
      className="fixed inset-0 z-50 bg-black/70 backdrop-blur-xs flex items-center justify-center p-4"
      onClick={() => !submitting && onClose()}
    >
      <div
        className="w-full max-w-2xl max-h-[88vh] flex flex-col rounded-2xl border border-[#243047] bg-[#0d1320] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-4 py-3 border-b border-[#1c263a] flex items-center justify-between">
          <span className="text-sm font-bold text-white flex items-center gap-2">
            <GitPullRequest className="w-4 h-4 text-violet-300" />
            {en ? 'Create pull request' : 'PR を作成'}
            {preflight?.detected_repo && (
              <span className="font-mono text-[11px] font-normal text-slate-400">
                {preflight.detected_repo}
              </span>
            )}
          </span>
          <button
            type="button"
            disabled={submitting}
            onClick={onClose}
            className="text-slate-400 hover:text-slate-200 disabled:opacity-40"
            aria-label={en ? 'Close' : '閉じる'}
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-3">
          {result ? (
            <div className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 p-3 space-y-2">
              <div className="flex items-center gap-1.5 text-sm font-semibold text-emerald-200">
                <CheckCircle2 className="w-4 h-4" />
                {en ? 'Pull request created' : 'PR を作成しました'}
              </div>
              <div className="flex items-center gap-2">
                <a
                  href={result.url}
                  target="_blank"
                  rel="noreferrer"
                  className="font-mono text-xs text-indigo-300 hover:text-indigo-200 break-all inline-flex items-center gap-1"
                >
                  {result.url}
                  <ExternalLink className="w-3 h-3 shrink-0" />
                </a>
                <button
                  type="button"
                  onClick={() => void copyUrl(result.url)}
                  className="text-indigo-300 hover:text-indigo-200"
                  aria-label={en ? 'Copy URL' : 'URL をコピー'}
                >
                  <ClipboardCopy className="w-3.5 h-3.5" />
                </button>
              </div>
              <div className="text-[11px] text-slate-400">
                {result.branch} → {result.base}（{result.committed_files.length}{' '}
                {en ? 'files' : 'ファイル'}）
              </div>
            </div>
          ) : (
            <>
              <p className="text-[11px] leading-relaxed text-slate-400">
                {en
                  ? 'Creates a temporary worktree from the base branch, commits only the selected files, pushes a new branch and opens a PR. Your working tree and current branch are not touched, and no snapshot is taken.'
                  : 'ベースブランチから一時的な worktree を作り、選んだファイルだけをコミットして新しいブランチを push し、PR を作ります。今の作業ツリーとブランチには触れず、スナップショットも作りません。'}
              </p>

              {!preflight && !preflightError && (
                <div className="flex items-center gap-2 text-xs text-slate-400">
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  {en ? 'Checking git / gh…' : 'git / gh を確認しています…'}
                </div>
              )}
              {blocker && (
                <div className="rounded-md border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-200 flex items-start gap-1.5">
                  <AlertTriangle className="w-3.5 h-3.5 mt-0.5 shrink-0" />
                  {blocker}
                </div>
              )}

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <label className="space-y-1">
                  <span className="text-[11px] font-semibold text-slate-400">
                    {en ? 'New branch' : '新しいブランチ'}
                  </span>
                  <input
                    value={branch}
                    onChange={(e) => setBranch(e.target.value)}
                    disabled={submitting}
                    className={`${inputCls} font-mono`}
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-[11px] font-semibold text-slate-400">
                    {en ? 'Base branch' : 'ベースブランチ'}
                  </span>
                  <input
                    value={base}
                    onChange={(e) => setBase(e.target.value)}
                    disabled={submitting}
                    className={`${inputCls} font-mono`}
                  />
                </label>
              </div>

              <label className="block space-y-1">
                <span className="text-[11px] font-semibold text-slate-400">
                  {en ? 'Title (also used as the commit message)' : 'タイトル（コミットメッセージにも使います）'}
                </span>
                <input
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                  disabled={submitting}
                  className={inputCls}
                />
              </label>

              <label className="block space-y-1">
                <span className="text-[11px] font-semibold text-slate-400">{en ? 'Description' : '説明'}</span>
                <textarea
                  rows={8}
                  value={body}
                  onChange={(e) => setBody(e.target.value)}
                  disabled={submitting}
                  className={`${inputCls} font-mono leading-relaxed`}
                />
              </label>

              <label className="flex items-center gap-2 text-xs text-slate-200">
                <input
                  type="checkbox"
                  checked={draft}
                  onChange={(e) => setDraft(e.target.checked)}
                  disabled={submitting}
                />
                {en ? 'Create as draft' : 'Draft として作成する'}
              </label>

              <div className="space-y-1">
                <div className="text-[11px] font-semibold text-slate-400">
                  {en ? `Files to commit (${selectedPaths.length})` : `コミットするファイル（${selectedPaths.length} 件）`}
                </div>
                <ul className="rounded-md border border-[#1d273b] bg-[#0b101b] p-2 space-y-0.5">
                  {selectedPaths.map((p) => (
                    <li key={p} className="font-mono text-[11px] text-slate-300">
                      {p}
                    </li>
                  ))}
                </ul>
              </div>

              {error && (
                <div className="rounded-md border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-200 whitespace-pre-wrap break-words">
                  {error}
                </div>
              )}
            </>
          )}
        </div>

        <div className="px-4 py-3 border-t border-[#1c263a] flex items-center justify-end gap-2">
          <button
            type="button"
            disabled={submitting}
            onClick={onClose}
            className="px-3 py-1.5 rounded-md text-xs text-slate-300 hover:bg-[#1e2638] disabled:opacity-40"
          >
            {result ? (en ? 'Close' : '閉じる') : en ? 'Cancel' : 'キャンセル'}
          </button>
          {!result && (
            <button
              type="button"
              disabled={!canSubmit}
              onClick={() => void handleSubmit()}
              className="px-3 py-1.5 rounded-md text-xs font-semibold bg-violet-600 hover:bg-violet-500 disabled:opacity-40 text-white inline-flex items-center gap-1.5"
            >
              {submitting ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <GitPullRequest className="w-3.5 h-3.5" />
              )}
              {submitting
                ? en
                  ? 'Creating…'
                  : '作成中…'
                : draft
                  ? en
                    ? 'Push and create draft PR'
                    : 'push して Draft PR を作成'
                  : en
                    ? 'Push and create PR'
                    : 'push して PR を作成'}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
