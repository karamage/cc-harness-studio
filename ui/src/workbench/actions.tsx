import { createContext, useContext } from 'react';
import type { TransactionPlan } from '../types';
import type { Problem } from './types';

/** 変更の確認で最初に見せる差分 */
export type PlanView = 'files' | 'behavior';

export interface WorkbenchActions {
  /** 書き込んで成否を返す。成功時は「元に戻す」付きの通知を出す */
  apply: (plan: TransactionPlan, paths: string[]) => Promise<boolean>;
  /** 下のパネルで差分を確認する。`open` を付けると、適用した後に新しく作ったファイルを開く */
  stage: (plan: TransactionPlan, view?: PlanView, open?: boolean) => void;
  createPr: (plan: TransactionPlan, paths: string[]) => void;
  openCreate: (kind?: string) => void;
  quickFix: (p: Problem) => void;
  notify: (kind: 'ok' | 'err', text: string) => void;
  applying: boolean;
  aiAvailable: boolean;
}

const Ctx = createContext<WorkbenchActions | null>(null);
export const WorkbenchActionsProvider = Ctx.Provider;

export function useActions(): WorkbenchActions {
  const v = useContext(Ctx);
  if (!v) throw new Error('WorkbenchActionsProvider が必要です');
  return v;
}
