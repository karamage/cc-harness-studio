import { useState } from 'react';
import { isModelAlias, isValidModelId, MODEL_ALIASES } from './api';

const CUSTOM = '__custom__';

const ALIAS_LABEL: Record<(typeof MODEL_ALIASES)[number], string> = {
  default: 'Default',
  sonnet: 'Sonnet',
  opus: 'Opus',
  haiku: 'Haiku',
};

interface ModelPickerProps {
  value: string;
  /** 確定した値（エイリアス、または検証済みのモデル ID）だけを通知する */
  onChange: (value: string) => void;
  en: boolean;
  disabled?: boolean;
  /** セレクトの各選択肢に付ける接頭辞（例: "Model: "） */
  optionPrefix?: string;
  className?: string;
}

/** Default / Sonnet / Opus / Haiku に加え、任意のモデル ID を入力できるセレクト。 */
export function ModelPicker({
  value,
  onChange,
  en,
  disabled,
  optionPrefix = '',
  className = '',
}: ModelPickerProps) {
  const [customMode, setCustomMode] = useState(() => !isModelAlias(value));
  const [draft, setDraft] = useState(() => (isModelAlias(value) ? '' : value));
  const [prevValue, setPrevValue] = useState(value);

  // 外から値が変わったら表示を合わせる（描画中に調整し、effect での二重描画を避ける）
  if (value !== prevValue) {
    setPrevValue(value);
    setCustomMode(!isModelAlias(value));
    setDraft(isModelAlias(value) ? '' : value);
  }

  const trimmed = draft.trim();
  const draftInvalid = trimmed !== '' && !isValidModelId(trimmed);

  const commitDraft = () => {
    if (trimmed === '' || draftInvalid || trimmed === value) return;
    onChange(trimmed);
  };

  const selectCls =
    'px-2.5 py-1.5 rounded-lg bg-[#090d15] border border-[#242f47] text-xs text-slate-200 disabled:opacity-50';

  return (
    <div className={`flex flex-col gap-1 ${className}`}>
      <div className="flex items-center gap-2">
        <select
          value={customMode ? CUSTOM : value}
          disabled={disabled}
          onChange={(e) => {
            const next = e.target.value;
            if (next === CUSTOM) {
              setCustomMode(true);
              return;
            }
            setCustomMode(false);
            setDraft('');
            onChange(next);
          }}
          className={selectCls}
        >
          {MODEL_ALIASES.map((alias) => (
            <option key={alias} value={alias}>
              {optionPrefix}
              {ALIAS_LABEL[alias]}
            </option>
          ))}
          <option value={CUSTOM}>
            {optionPrefix}
            {en ? 'Custom ID…' : 'カスタム ID…'}
          </option>
        </select>
        {customMode && (
          <input
            value={draft}
            disabled={disabled}
            autoFocus={trimmed === ''}
            spellCheck={false}
            placeholder="claude-opus-5-5"
            onChange={(e) => setDraft(e.target.value)}
            onBlur={commitDraft}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                commitDraft();
              }
            }}
            aria-invalid={draftInvalid}
            className={`min-w-0 flex-1 px-2.5 py-1.5 rounded-lg bg-[#090d15] border text-xs font-mono text-slate-100 disabled:opacity-50 ${
              draftInvalid ? 'border-rose-500/70' : 'border-[#242f47]'
            }`}
          />
        )}
      </div>
      {customMode && draftInvalid && (
        <span className="text-[11px] text-rose-300">
          {en
            ? 'Use 1–100 letters, digits, or . _ : [ ] - (not starting with -).'
            : '1〜100 文字の英数字と . _ : [ ] - で入力してください（先頭に - は使えません）。'}
        </span>
      )}
    </div>
  );
}
