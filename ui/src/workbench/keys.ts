// ショートカットの判定と表示。画面に出す表記と実際の割り当てをここで一致させる。

import { isDesktopHost } from '../components/RepoSwitcher';

export const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/i.test(navigator.platform);

export interface Shortcut {
  code: string;
  mod?: boolean;
  shift?: boolean;
  alt?: boolean;
}

const NAMES: Record<string, string> = {
  Enter: '↵',
  Backspace: '⌫',
  Backquote: '`',
  BracketLeft: '[',
  BracketRight: ']',
  Slash: '/',
  Comma: ',',
  Period: '.',
  Escape: 'Esc',
};

export function label(s: Shortcut): string {
  const key = NAMES[s.code] ?? s.code.replace(/^(Key|Digit)/, '');
  return isMac
    ? `${s.alt ? '⌥' : ''}${s.shift ? '⇧' : ''}${s.mod ? '⌘' : ''}${key}`
    : [s.mod && 'Ctrl', s.alt && 'Alt', s.shift && 'Shift', key].filter(Boolean).join('+');
}

export function matches(e: KeyboardEvent, s: Shortcut): boolean {
  const mod = isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
  return (
    e.code === s.code &&
    mod === !!s.mod &&
    e.shiftKey === !!s.shift &&
    e.altKey === !!s.alt &&
    (!!s.mod || (!e.metaKey && !e.ctrlKey))
  );
}

const k = (code: string, o: Omit<Shortcut, 'code'> = { mod: true }): Shortcut => ({ code, ...o });

export const KEYS = {
  quickOpen: k('KeyP'),
  commands: k('KeyP', { mod: true, shift: true }),
  palette: k('KeyK'),
  chat: k('KeyL'),
  sidebar: k('KeyB'),
  panel: k('KeyJ'),
  problems: k('KeyM', { mod: true, shift: true }),
  search: k('KeyF', { mod: true, shift: true }),
  explorer: k('KeyE', { mod: true, shift: true }),
  save: k('KeyS'),
  apply: k('Enter'),
  reject: k('Backspace'),
  refactor: k('Period'),
  settings: k('Comma'),
  help: k('Slash'),
  // ブラウザでは ⌘W と ⌘⇧T がブラウザ自身のタブに使われる
  closeTab: isDesktopHost ? k('KeyW') : k('KeyW', { alt: true }),
  reopenTab: isDesktopHost ? k('KeyT', { mod: true, shift: true }) : k('KeyT', { alt: true, shift: true }),
  prevTab: k('BracketLeft', { mod: true, shift: true }),
  nextTab: k('BracketRight', { mod: true, shift: true }),
} satisfies Record<string, Shortcut>;

export function isTyping(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  return !!el?.closest?.('input, textarea, select, [contenteditable="true"]');
}
