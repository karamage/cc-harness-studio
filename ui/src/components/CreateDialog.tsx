import { useEffect, useState } from 'react';
import { Bot, FileCode2, GitBranch, Layers, Package, Plug, Shield, Terminal, X } from 'lucide-react';
import type { HookStage } from '../types';
import { useI18n } from '../i18n';
import { useL } from '../i18n/useL';

export interface CreatePayload {
  kind: string;
  name: string;
  description: string;
  template_id?: string;
  stage?: HookStage;
  matcher?: string;
}

/** ハーネス資産の新規作成。結果は変更案として下のパネルに出る。 */
export function CreateDialog({
  initialKind = 'skill',
  onClose,
  onCreate,
}: {
  initialKind?: string;
  onClose: () => void;
  onCreate: (payload: CreatePayload) => Promise<boolean>;
}) {
  const { t } = useI18n();
  const L = useL();
  const [kind, setKind] = useState(initialKind);
  const [name, setName] = useState('');
  const [description, setDescription] = useState('');
  const [templateId, setTemplateId] = useState('feature-tdd-loop');
  const [stage, setStage] = useState<HookStage>('PreToolUse');
  const [matcher, setMatcher] = useState('Edit|Write');
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    return () => before?.focus();
  }, []);

  const submitCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim() || busy) return;
    setBusy(true);
    const ok = await onCreate({
      kind,
      name: name.trim(),
      description: description.trim(),
      template_id: kind === 'workflow' ? templateId : undefined,
      stage: kind === 'hook' ? stage : undefined,
      matcher: kind === 'hook' ? matcher : undefined,
    });
    // 失敗したときは入力を残して直せるようにする
    if (ok) onClose();
    else setBusy(false);
  };

  return (
    <div className="no-print fixed inset-0 z-50 flex items-start justify-center bg-black/60 px-4 pt-24" onMouseDown={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={L('新しく作る', 'Create')}
        className="w-full max-w-xl overflow-hidden rounded-xl border border-line-strong bg-float shadow-2xl shadow-black/60"
        onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === 'Escape') onClose();
        }}
      >
        <div className="flex items-center justify-between px-5 pt-4">
          <h2 className="text-sm font-semibold text-slate-50">{L('新しく作る', 'Create')}</h2>
          <button type="button" onClick={onClose} aria-label={L('閉じる', 'Close')} className="rounded p-1 text-slate-400 hover:bg-hover hover:text-slate-100">
            <X className="h-4 w-4" />
          </button>
        </div>
      <form onSubmit={submitCreate} className="space-y-4 p-5">
        <div className="grid grid-cols-4 gap-1.5">
          {[
            { id: 'skill', label: L('スキル', 'Skill'), icon: Package },
            { id: 'workflow', label: L('ループ', 'Loop'), icon: GitBranch },
            { id: 'agent', label: L('サブエージェント', 'Subagent'), icon: Bot },
            { id: 'hook', label: L('フック', 'Hook'), icon: Shield },
            { id: 'context', label: L('ルール', 'Rule'), icon: Layers },
            { id: 'command', label: L('コマンド', 'Command'), icon: Terminal },
            { id: 'mcp', label: L('MCP サーバー', 'MCP server'), icon: Plug },
          ].map((opt) => {
            const Icon = opt.icon;
            return (
              <button
                type="button"
                key={opt.id}
                onClick={() => setKind(opt.id)}
                className={`px-2 py-2 rounded-lg border text-xs flex flex-col items-center gap-1 transition ${
                  kind === opt.id
                    ? 'bg-indigo-500/20 border-indigo-400/70 text-indigo-100'
                    : 'bg-raise border-line text-slate-400 hover:text-slate-200'
                }`}
              >
                <Icon className="w-4 h-4" />
                <span className="text-[11px]">{opt.label}</span>
              </button>
            );
          })}
        </div>

        <div>
          <label className="block text-[11px] text-slate-400 mb-1">{t('palette.field.name')}</label>
          <input
            autoFocus
            required
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={
              kind === 'skill'
                ? 'e.g. api-contract-check'
                : kind === 'workflow'
                ? 'e.g. security-fix-loop'
                : 'e.g. security-auditor'
            }
            className="w-full px-3 py-2 rounded-lg bg-base border border-line-strong text-xs font-mono text-slate-100 outline-none focus:border-indigo-500"
          />
        </div>

        <div>
          <label className="block text-[11px] text-slate-400 mb-1">{t('palette.field.description')}</label>
          <input
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            placeholder={t('palette.field.descriptionPlaceholder')}
            className="w-full px-3 py-2 rounded-lg bg-base border border-line-strong text-xs text-slate-100 outline-none focus:border-indigo-500"
          />
        </div>

        {kind === 'workflow' && (
          <div>
            <label className="block text-[11px] text-slate-400 mb-1">{t('palette.field.template')}</label>
            <select
              value={templateId}
              onChange={(e) => setTemplateId(e.target.value)}
              className="w-full px-3 py-2 rounded-lg bg-base border border-line-strong text-xs text-slate-100"
            >
              <option value="feature-tdd-loop">{t('palette.template.featureTdd')}</option>
              <option value="ci-auto-repair">{t('palette.template.ciRepair')}</option>
              <option value="safe-db-migration">{t('palette.template.dbMigration')}</option>
              <option value="multi-agent-spec-to-pr">{t('palette.template.specToPr')}</option>
            </select>
          </div>
        )}

        {kind === 'hook' && (
          <div className="grid grid-cols-2 gap-2">
            <div>
              <label className="block text-[11px] text-slate-400 mb-1">{t('palette.field.stage')}</label>
              <select
                value={stage}
                onChange={(e) => setStage(e.target.value as HookStage)}
                className="w-full px-3 py-2 rounded-lg bg-base border border-line-strong text-xs text-slate-100"
              >
                <option value="PreToolUse">{t('palette.stage.preToolUse')}</option>
                <option value="PostToolUse">{t('palette.stage.postToolUse')}</option>
                <option value="Stop">{t('palette.stage.stop')}</option>
                <option value="SubagentStop">SubagentStop</option>
                <option value="UserPromptSubmit">UserPromptSubmit</option>
                <option value="SessionStart">SessionStart</option>
              </select>
            </div>
            <div>
              <label className="block text-[11px] text-slate-400 mb-1">{t('palette.field.matcher')}</label>
              <input
                value={matcher}
                onChange={(e) => setMatcher(e.target.value)}
                placeholder="Edit|Write|Bash"
                className="w-full px-3 py-2 rounded-lg bg-base border border-line-strong text-xs font-mono text-slate-100"
              />
            </div>
          </div>
        )}

        <div className="flex items-center justify-end gap-2 pt-2">
          <button
            type="button"
            onClick={onClose}
            className="px-3 py-1.5 rounded-lg text-xs text-slate-400 hover:text-slate-200"
          >
            {t('palette.cancel')}
          </button>
          <button
            type="submit"
            disabled={busy || !name.trim()}
            className="px-4 py-1.5 rounded-md text-xs font-medium bg-indigo-600 hover:bg-indigo-500 disabled:opacity-40 text-white flex items-center gap-1.5"
          >
            <FileCode2 className="w-3.5 h-3.5" />
            {busy ? t('palette.generating') : t('palette.generateDiff')}
          </button>
        </div>
      </form>
      </div>
    </div>
  );
}
