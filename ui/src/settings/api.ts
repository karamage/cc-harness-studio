import { request } from '../api';
import type { Locale } from '../i18n/types';

/** `claude -p` を使う機能。サーバーの `ModelSettings` のキーと一致させる。 */
export type ModelFeature = 'composer' | 'exec_lab' | 'pr_review_scan' | 'pr_review_deep' | 'pr_review_plan' | 'doctor_fix' | 'skill_lab';

export interface StudioSettings {
  version: number;
  /** null は未保存（OS／ブラウザの言語に従う） */
  locale: Locale | null;
  /** "default" | "sonnet" | "opus" | "haiku" または任意のモデル ID */
  models: Record<ModelFeature, string>;
}

export const MODEL_ALIASES = ['default', 'sonnet', 'opus', 'haiku'] as const;

export function isModelAlias(value: string): boolean {
  return (MODEL_ALIASES as readonly string[]).includes(value);
}

/** サーバーの `ModelChoice::parse` と同じ規則（1〜100 文字、先頭 `-` 禁止、英数字と . _ : [ ] -）。 */
export function isValidModelId(value: string): boolean {
  if (isModelAlias(value)) return true;
  return /^[A-Za-z0-9._:[\]][A-Za-z0-9._:[\]-]{0,99}$/.test(value);
}

export const settingsApi = {
  get: () => request<StudioSettings>('/api/settings'),
  put: (settings: StudioSettings) =>
    request<StudioSettings>('/api/settings', {
      method: 'PUT',
      body: JSON.stringify(settings),
    }),
};
