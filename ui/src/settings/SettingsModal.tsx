import { useEffect, useState } from 'react';
import { CheckCircle2, Loader2, Settings, X } from 'lucide-react';
import { SUPPORTED_LOCALES, useI18n } from '../i18n';
import { useSettings } from './SettingsContext';
import { ModelPicker } from './ModelPicker';
import type { ModelFeature } from './api';

const FEATURES: { id: ModelFeature; en: [string, string]; ja: [string, string] }[] = [
  {
    id: 'composer',
    en: ['Editor — AI panel & inline rewrite', 'Used by the AI chat and by rewriting a selection.'],
    ja: ['エディタ — AI パネルと選択範囲の書き換え', 'AI との会話と、選択範囲の書き換えで使います。'],
  },
  {
    id: 'skill_lab',
    en: ['Editor — Skill triggers', 'Initial value of the model selector in the Skill triggers panel.'],
    ja: ['エディタ — Skill の選択', '下のパネルで Skill の選択を評価するときの、モデル選択の初期値です。'],
  },
  {
    id: 'exec_lab',
    en: ['Execution Lab — AI task', 'Initial value of the per-run model selector.'],
    ja: ['Execution Lab — AI タスク', '実行ごとのモデル選択の初期値です。'],
  },
  {
    id: 'pr_review_scan',
    en: ['PR Review — AI scan & environment check', 'Used by the AI scan mode and the pre-scan AI environment check.'],
    ja: ['PR レビュー — AI 調査・環境チェック', 'PR 調査の AI モードと、診断前の AI 環境チェックで使います。'],
  },
  {
    id: 'pr_review_deep',
    en: ['PR Review — AI deep analysis', 'Used when analyzing collected PR review comments.'],
    ja: ['PR レビュー — AI 深掘り分析', '集めた PR レビューコメントを分析するときに使います。'],
  },
  {
    id: 'pr_review_plan',
    en: ['PR Review — AI fix plan', 'Used when drafting a fix for an improvement item.'],
    ja: ['PR レビュー — AI 修正案の生成', '改善項目の修正案を作るときに使います。'],
  },
  {
    id: 'doctor_fix',
    en: ['Harness Doctor — AI fix plan', 'Used when drafting a fix for a Doctor finding.'],
    ja: ['Harness Doctor — AI 修正案の生成', 'Doctor の指摘に対する修正案を作るときに使います。'],
  },
];

type SaveState = { kind: 'idle' } | { kind: 'saving' } | { kind: 'saved' } | { kind: 'error'; message: string };

export function SettingsModal({ onClose }: { onClose: () => void }) {
  const { locale, setLocale } = useI18n();
  const { settings, update } = useSettings();
  const [save, setSave] = useState<SaveState>({ kind: 'idle' });
  const en = locale === 'en';

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const setModel = async (feature: ModelFeature, value: string) => {
    setSave({ kind: 'saving' });
    try {
      await update((cur) => ({ ...cur, models: { ...cur.models, [feature]: value } }));
      setSave({ kind: 'saved' });
    } catch (e) {
      setSave({ kind: 'error', message: e instanceof Error ? e.message : String(e) });
    }
  };

  return (
    <div
      className="no-print fixed inset-0 z-50 bg-black/70 backdrop-blur-xs flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={en ? 'Settings' : '設定'}
        className="w-full max-w-xl max-h-[88vh] flex flex-col rounded-2xl border border-[#243047] bg-[#0d1320] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-4 py-3 border-b border-[#1c263a] flex items-center justify-between">
          <span className="text-sm font-bold text-white flex items-center gap-2">
            <Settings className="w-4 h-4 text-indigo-300" />
            {en ? 'Settings' : '設定'}
          </span>
          <div className="flex items-center gap-3">
            <SaveIndicator state={save} en={en} />
            <button
              type="button"
              onClick={onClose}
              className="text-slate-400 hover:text-slate-200"
              aria-label={en ? 'Close' : '閉じる'}
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-5">
          <section className="space-y-2">
            <h3 className="text-xs font-semibold text-slate-200">{en ? 'Language' : '表示言語'}</h3>
            <div className="flex items-center gap-2">
              {SUPPORTED_LOCALES.map((opt) => (
                <button
                  key={opt.code}
                  type="button"
                  onClick={() => setLocale(opt.code)}
                  className={`px-3 py-1.5 rounded-lg border text-xs font-medium transition ${
                    locale === opt.code
                      ? 'bg-indigo-600 border-indigo-500 text-white'
                      : 'bg-[#090d15] border-[#242f47] text-slate-300 hover:text-white'
                  }`}
                >
                  {opt.nativeLabel}
                </button>
              ))}
            </div>
            <p className="text-[11px] text-slate-500">
              {en
                ? 'Also applies to the native menu bar of the desktop app.'
                : 'デスクトップ版のメニューバーにも反映されます。'}
            </p>
          </section>

          <section className="space-y-3">
            <div>
              <h3 className="text-xs font-semibold text-slate-200">
                {en ? 'Models for claude -p' : 'claude -p のモデル'}
              </h3>
              <p className="text-[11px] text-slate-500 mt-0.5">
                {en
                  ? 'Default lets the claude CLI choose. Custom accepts a model ID such as claude-opus-5-5.'
                  : 'Default は claude CLI の既定に任せます。カスタムでは claude-opus-5-5 のようなモデル ID を指定できます。'}
              </p>
            </div>
            {!settings ? (
              <div className="flex items-center gap-2 text-xs text-slate-400">
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
                {en ? 'Loading settings…' : '設定を読み込んでいます…'}
              </div>
            ) : (
              FEATURES.map((f) => {
                const [label, desc] = en ? f.en : f.ja;
                return (
                  <div
                    key={f.id}
                    className="rounded-lg border border-[#1c263a] bg-[#0a101b] p-3 space-y-2"
                  >
                    <div>
                      <div className="text-xs font-medium text-slate-100">{label}</div>
                      <div className="text-[11px] text-slate-500">{desc}</div>
                    </div>
                    <ModelPicker
                      value={settings.models[f.id]}
                      onChange={(v) => void setModel(f.id, v)}
                      en={en}
                    />
                  </div>
                );
              })
            )}
          </section>
        </div>
      </div>
    </div>
  );
}

function SaveIndicator({ state, en }: { state: SaveState; en: boolean }) {
  switch (state.kind) {
    case 'saving':
      return (
        <span className="flex items-center gap-1 text-[11px] text-slate-400">
          <Loader2 className="w-3 h-3 animate-spin" />
          {en ? 'Saving…' : '保存中…'}
        </span>
      );
    case 'saved':
      return (
        <span className="flex items-center gap-1 text-[11px] text-emerald-300">
          <CheckCircle2 className="w-3 h-3" />
          {en ? 'Saved' : '保存しました'}
        </span>
      );
    case 'error':
      return (
        <span className="text-[11px] text-rose-300 max-w-[16rem] truncate" title={state.message}>
          {en ? 'Save failed: ' : '保存に失敗しました: '}
          {state.message}
        </span>
      );
    default:
      return null;
  }
}
