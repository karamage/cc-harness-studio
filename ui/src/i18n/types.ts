export type Locale = 'ja' | 'en';

export interface LocaleOption {
  code: Locale;
  label: string;
  nativeLabel: string;
}

export const SUPPORTED_LOCALES: LocaleOption[] = [
  { code: 'en', label: 'EN', nativeLabel: 'English' },
  { code: 'ja', label: 'JA', nativeLabel: '日本語' },
];

export type MessageParams = Record<string, string | number>;
