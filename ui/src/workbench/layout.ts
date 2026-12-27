import { useCallback, useEffect, useRef, useState } from 'react';
import { workbenchApi } from './api';
import type { StudioView } from '../types';
import type { SideTab } from './WorkbenchView';

export interface Layout {
  sideOpen: boolean;
  sideWidth: number;
  side: SideTab;
  /** エディタ画面で AI パネルを開いておくか */
  chatOpen: boolean;
  /** ほかの画面では作業領域を広く取るため、別に覚える */
  chatElsewhere: boolean;
  chatWidth: number;
  panelOpen: boolean;
  panelHeight: number;
  /** 前回最後に開いていた画面 */
  view?: StudioView;
}

const DEFAULT: Layout = {
  sideOpen: true,
  sideWidth: 256,
  side: 'files',
  chatOpen: true,
  chatElsewhere: false,
  chatWidth: 372,
  panelOpen: false,
  panelHeight: 280,
};

/** 領域の開閉と大きさ。デスクトップ版は起動ごとにポートが変わるため、サーバー側に保存する。 */
export function useLayout(onRestore: (l: Partial<Layout>) => void) {
  const [layout, setLayout] = useState<Layout>(DEFAULT);
  const loaded = useRef(false);
  const touched = useRef(false);
  useEffect(() => {
    workbenchApi
      .loadState<Partial<Layout>>()
      .then((saved) => {
        // 読み込みを待つ間に動かされた配置を、保存済みの値で戻さない
        if (!saved || touched.current) return;
        setLayout((cur) => ({ ...cur, ...saved, panelOpen: false }));
        onRestore(saved);
      })
      .catch(() => {})
      .finally(() => (loaded.current = true));
  }, []);
  useEffect(() => {
    if (!loaded.current || !touched.current) return;
    const timer = window.setTimeout(() => void workbenchApi.saveState(layout).catch(() => {}), 500);
    return () => window.clearTimeout(timer);
  }, [layout]);
  const patch = useCallback((p: Partial<Layout> | ((l: Layout) => Partial<Layout>)) => {
    touched.current = true;
    setLayout((cur) => ({ ...cur, ...(typeof p === 'function' ? p(cur) : p) }));
  }, []);
  return [layout, patch] as const;
}
