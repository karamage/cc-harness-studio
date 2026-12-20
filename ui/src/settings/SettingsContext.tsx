import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { I18nProvider, type Locale } from '../i18n';
import { settingsApi, type StudioSettings } from './api';

interface SettingsContextValue {
  /** 読み込み前・読み込み失敗時は null */
  settings: StudioSettings | null;
  /** 現在値をもとに次の設定を作って保存する。保存後の値を返す。 */
  update: (fn: (cur: StudioSettings) => StudioSettings) => Promise<StudioSettings>;
}

const SettingsContext = createContext<SettingsContextValue | null>(null);

export function SettingsProvider({ children }: { children: React.ReactNode }) {
  const [settings, setSettings] = useState<StudioSettings | null>(null);
  const latest = useRef<StudioSettings | null>(null);
  const loading = useRef<Promise<StudioSettings | null> | null>(null);
  // 連続した変更が前後しないよう、保存は直列に行う
  const queue = useRef<Promise<unknown>>(Promise.resolve());

  const apply = useCallback((next: StudioSettings) => {
    latest.current = next;
    setSettings(next);
  }, []);

  useEffect(() => {
    loading.current = settingsApi
      .get()
      .then((s) => {
        apply(s);
        return s;
      })
      .catch((e) => {
        console.warn('設定の読み込みに失敗しました', e);
        return null;
      });
    // 別ウィンドウやネイティブメニュー経由の変更を WebSocket から受け取る
    const onRemote = (e: Event) => {
      const next = (e as CustomEvent<{ settings?: StudioSettings }>).detail?.settings;
      if (next) apply(next);
    };
    window.addEventListener('hc:settings-changed', onRemote);
    return () => window.removeEventListener('hc:settings-changed', onRemote);
  }, [apply]);

  const update = useCallback(
    (fn: (cur: StudioSettings) => StudioSettings) => {
      const run = async () => {
        const cur = latest.current ?? (await loading.current);
        if (!cur) throw new Error('settings are not loaded');
        const saved = await settingsApi.put(fn(cur));
        apply(saved);
        return saved;
      };
      const p = queue.current.then(run, run);
      queue.current = p.catch(() => {});
      return p;
    },
    [apply],
  );

  const value = useMemo(() => ({ settings, update }), [settings, update]);
  return <SettingsContext.Provider value={value}>{children}</SettingsContext.Provider>;
}

export function useSettings(): SettingsContextValue {
  const ctx = useContext(SettingsContext);
  if (!ctx) {
    throw new Error('useSettings must be used within SettingsProvider');
  }
  return ctx;
}

/** 保存済みの言語設定を I18nProvider に渡し、言語の切り替えを設定へ保存する。 */
export function SettingsAwareI18nProvider({ children }: { children: React.ReactNode }) {
  const { settings, update } = useSettings();
  const onLocaleChange = useCallback(
    (next: Locale) => {
      void update((cur) => ({ ...cur, locale: next })).catch((e) =>
        console.warn('言語設定の保存に失敗しました', e),
      );
    },
    [update],
  );
  return (
    <I18nProvider persistedLocale={settings?.locale ?? null} onLocaleChange={onLocaleChange}>
      {children}
    </I18nProvider>
  );
}
