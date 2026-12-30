import { useCallback, useEffect, useRef, useState } from 'react';
import { useI18n } from '../i18n';
import type { TransactionPlan } from '../types';
import { api } from '../api';
import { type BehaviorDiff, mergeCases } from './behavior';
import { useWorkbench } from './store';

export interface BehaviorState {
  diff: BehaviorDiff | null;
  /** 比べた変更案。`diff` と対になる */
  plan: TransactionPlan | null;
  error: string;
  /** 選び直しや編集の後で、まだ `diff` に反映していない */
  stale: boolean;
  running: boolean;
  /** Hook のコマンドを、リポジトリの写しの中で実際に起動する。省略時は全件 */
  run: (ids?: string[]) => void;
}

const DELAY = 300;

/**
 * 変更案を適用する前と後の挙動を比べる。照合は `key` が変わるたびに自動で行い、
 * コマンドの実行は `run` を呼んだときだけ行う。`load` は比べる変更案を返す（null なら比べない）。
 */
export function useBehaviorDiff(load: (() => TransactionPlan | Promise<TransactionPlan>) | null, key: string): BehaviorState {
  const { locale } = useI18n();
  // ディスクの内容が変わると一覧も取り直されるので、それに合わせて比べ直す
  const listing = useWorkbench((s) => s.listing);
  const repo = useWorkbench((s) => s.repoRoot);
  const [shown, setShown] = useState<{ diff: BehaviorDiff; plan: TransactionPlan } | null>(null);
  const [error, setError] = useState('');
  const [stale, setStale] = useState(true);
  const [running, setRunning] = useState(false);
  const seq = useRef(0);
  const loadRef = useRef(load);
  loadRef.current = load;
  const shownRef = useRef(shown);
  shownRef.current = shown;
  // 選び方を元に戻したら、そのときの実行結果をもう一度使う
  const ran = useRef(new Map<string, BehaviorDiff>());
  const enabled = !!load;

  useEffect(() => {
    const mine = ++seq.current;
    setStale(true);
    if (!enabled || !repo) {
      setShown(null);
      setError('');
      return;
    }
    const timer = window.setTimeout(async () => {
      try {
        const plan = await loadRef.current?.();
        if (!plan || mine !== seq.current) return;
        const next = await api.compareBehavior(repo, plan);
        if (mine !== seq.current) return;
        setShown({ plan, diff: ran.current.get(`${locale} ${next.fingerprint}`) ?? next });
        setError('');
        setStale(false);
      } catch (e) {
        if (mine !== seq.current) return;
        // 前の変更案の結果を、いまの変更案のものに見せない
        setShown(null);
        setError(e instanceof Error ? e.message : String(e));
        setStale(false);
      }
    }, DELAY);
    return () => {
      window.clearTimeout(timer);
      seq.current++;
    };
  }, [key, enabled, repo, listing, locale]);

  const run = useCallback(
    (ids?: string[]) => {
      const target = shownRef.current;
      if (!target || !repo) return;
      setRunning(true);
      api
        .compareBehavior(repo, target.plan, { run: true, ids })
        .then((next) => {
          const id = `${locale} ${next.fingerprint}`;
          const prev = ran.current.get(id) ?? target.diff;
          const diff = mergeCases(prev, next, ids);
          ran.current.set(id, diff);
          // 待つ間に選び直していたら、いまの表示には混ぜない（戻したときに使う）
          if (shownRef.current?.diff.fingerprint !== next.fingerprint) return;
          setShown({ plan: target.plan, diff });
          setError('');
        })
        .catch((e) => shownRef.current?.diff.fingerprint === target.diff.fingerprint && setError(e instanceof Error ? e.message : String(e)))
        .finally(() => setRunning(false));
    },
    [repo, locale],
  );

  return { diff: shown?.diff ?? null, plan: shown?.plan ?? null, error, stale, running, run };
}
