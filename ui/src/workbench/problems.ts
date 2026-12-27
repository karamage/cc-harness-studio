import type { useI18n } from '../i18n';
import type { Diagnostic, Improvement, Overview } from '../types';
import type { Problem } from './types';

type T = ReturnType<typeof useI18n>['t'];
type Rule = NonNullable<Overview['doctor']>['results'][number];

/** 改善一覧の 1 件を、表示用の見出しと説明にする（ホームと問題一覧で共用）。 */
export function describeImprovement(item: Improvement, d: Diagnostic | undefined, rule: Rule | undefined, t: T, locale: string) {
  const ref = d?.broken_import;
  return {
    title: ref
      ? t('home.reference', { path: item.path })
      : (d?.title ?? (locale === 'ja' ? rule?.title_ja : rule?.title_en) ?? item.title ?? item.code ?? item.path),
    detail: ref
      ? t('home.missing', { ref: ref.raw_ref })
      : (d?.detail ?? (locale === 'ja' ? rule?.message : rule?.message_en) ?? item.detail ?? ''),
  };
}

const SEVERITY = { critical: 'error', warning: 'warning', improvement: 'info', unknown: 'info' } as const;

export function buildProblems(overview: Overview | null, t: T, locale: string): Problem[] {
  if (!overview) return [];
  const diagnostics = new Map(overview.graph.diagnostics.map((d) => [d.id, d]));
  const rules = new Map(overview.doctor?.results.map((r) => [r.id, r]));
  return overview.items
    .filter((i) => !i.sample && i.priority !== 'unknown')
    .map((item) => {
      const rule = rules.get(item.rule_id ?? '');
      const d = diagnostics.get(item.diagnostic_id ?? '');
      return {
        key: item.key,
        path: item.path,
        line: item.line,
        severity: SEVERITY[item.priority],
        ...describeImprovement(item, d, rule, t, locale),
        code: rule?.id ?? d?.code ?? item.code ?? '',
        fixable: item.preview,
      };
    });
}
