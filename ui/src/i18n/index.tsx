import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { en } from './locales/en';
import { ja, type MessageKey, type Messages } from './locales/ja';
import { SUPPORTED_LOCALES, type Locale, type MessageParams } from './types';

export { SUPPORTED_LOCALES };
export type { Locale, MessageKey, MessageParams };

const STORAGE_KEY = 'hc_studio_locale';

const CATALOGS: Record<Locale, Messages> = {
  ja,
  en,
};

function parseLocale(raw: string | null | undefined): Locale | null {
  if (!raw) return null;
  const lower = raw.trim().toLowerCase();
  if (lower.startsWith('ja')) return 'ja';
  if (lower.startsWith('en')) return 'en';
  return null;
}

function queryLocale(): Locale | null {
  if (typeof window === 'undefined') return null;
  return parseLocale(new URLSearchParams(window.location.search).get('lang'));
}

export function detectInitialLocale(): Locale {
  if (typeof window !== 'undefined') {
    const queryLang = queryLocale();
    if (queryLang) return queryLang;

    try {
      const saved = parseLocale(window.localStorage.getItem(STORAGE_KEY));
      if (saved) return saved;
    } catch {
      // localStorage が無効な環境では無視
    }

    const browserLang = parseLocale(window.navigator.language);
    if (browserLang) return browserLang;
  }
  return 'en';
}

let activeLocale: Locale = detectInitialLocale();

export function getCurrentLocale(): Locale {
  return activeLocale;
}

export function translate(locale: Locale, key: MessageKey, params?: MessageParams): string {
  const catalog = CATALOGS[locale] ?? CATALOGS.en;
  let text = catalog[key] ?? CATALOGS.en[key] ?? key;
  if (params) {
    for (const [k, v] of Object.entries(params)) {
      text = text.replaceAll(`{${k}}`, String(v));
    }
  }
  return text;
}

interface I18nContextValue {
  locale: Locale;
  setLocale: (next: Locale) => void;
  t: (key: MessageKey, params?: MessageParams) => string;
}

const I18nContext = createContext<I18nContextValue | null>(null);

interface I18nProviderProps {
  children: React.ReactNode;
  /** サーバー側に保存された言語（未保存・未読み込みは null）。localStorage より優先する。 */
  persistedLocale?: Locale | null;
  /** ユーザーが言語を切り替えたときに呼ばれる（設定への保存用） */
  onLocaleChange?: (next: Locale) => void;
}

export function I18nProvider({ children, persistedLocale = null, onLocaleChange }: I18nProviderProps) {
  const [locale, setLocaleState] = useState<Locale>(() => detectInitialLocale());

  const applyLocale = useCallback((next: Locale) => {
    activeLocale = next;
    setLocaleState(next);
    // デスクトップ版はポートが毎回変わり localStorage が引き継がれないが、初回描画のちらつき防止に書いておく
    try {
      window.localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // ignore
    }
  }, []);

  // 保存済みの言語を反映する。`?lang=` 指定で開いた直後だけはクエリを優先する。
  const lastPersisted = useRef<Locale | null>(null);
  useEffect(() => {
    if (!persistedLocale || persistedLocale === lastPersisted.current) return;
    const isFirst = lastPersisted.current === null;
    lastPersisted.current = persistedLocale;
    if (isFirst && queryLocale()) return;
    applyLocale(persistedLocale);
  }, [persistedLocale, applyLocale]);

  const setLocale = useCallback(
    (next: Locale) => {
      applyLocale(next);
      onLocaleChange?.(next);
    },
    [applyLocale, onLocaleChange],
  );

  useEffect(() => {
    activeLocale = locale;
    document.documentElement.lang = locale;
  }, [locale]);

  const t = useCallback(
    (key: MessageKey, params?: MessageParams) => translate(locale, key, params),
    [locale],
  );

  const value = useMemo(() => ({ locale, setLocale, t }), [locale, setLocale, t]);

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext);
  if (!ctx) {
    throw new Error('useI18n must be used within I18nProvider');
  }
  return ctx;
}
