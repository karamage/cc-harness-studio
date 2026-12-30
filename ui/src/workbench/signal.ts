import { useSyncExternalStore } from 'react';

/** 画面の離れた場所どうしで共有する、ごく小さな値。 */
export function createSignal<T>(initial: T) {
  let value = initial;
  const listeners = new Set<() => void>();
  return {
    get: () => value,
    set(next: T) {
      if (Object.is(value, next)) return;
      value = next;
      listeners.forEach((l) => l());
    },
    use: () =>
      useSyncExternalStore(
        (fn) => {
          listeners.add(fn);
          return () => listeners.delete(fn);
        },
        () => value,
      ),
  };
}

export interface CursorInfo {
  line: number;
  col: number;
  selected: number;
}

export const cursorSignal = createSignal<CursorInfo | null>(null);

/** いまエディタで選んでいる範囲（AI パネルに渡す）。 */
export const selectionSignal = createSignal<import('./types').Selection | null>(null);

export interface ComposerIntent {
  nonce: number;
  text?: string;
  files?: string[];
  selection?: import('./types').Selection;
  /** 入力欄に入れるだけでなく、すぐに送る */
  send?: boolean;
}

/** エディタにリファクタリングのメニューを開かせる（コマンドパレットから）。値は毎回変える。 */
export const refactorIntent = createSignal(0);

/** AI パネルへの依頼（「AI で直す」や選択範囲の追加）。 */
export const composerIntent = createSignal<ComposerIntent | null>(null);
