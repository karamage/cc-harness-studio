import { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';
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

export function detectInitialLocale(): Locale {
  if (typeof window !== 'undefined') {
    const queryLang = parseLocale(new URLSearchParams(window.location.search).get('lang'));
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

export function I18nProvider({ children }: { children: React.ReactNode }) {
  const [locale, setLocaleState] = useState<Locale>(() => detectInitialLocale());

  const setLocale = useCallback((next: Locale) => {
    activeLocale = next;
    setLocaleState(next);
    try {
      window.localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // ignore
    }
  }, []);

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
