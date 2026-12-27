import { useCallback } from 'react';
import { useI18n } from './index';

/** 1 か所でしか使わない文言を、その場に日英で書くための短縮形。 */
export function useL() {
  const { locale } = useI18n();
  return useCallback((ja: string, en: string) => (locale === 'ja' ? ja : en), [locale]);
}
