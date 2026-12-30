import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../api';
import type { HarnessGraph } from '../types';
import { mergeListed, mergeRan, type TestReport } from './harnessTests';

export interface HarnessTests {
  report: TestReport | null;
  error: string;
  running: boolean;
  /** Hook のコマンドを実際に起動する。省略時は全件 */
  run: (ids?: string[]) => void;
}

/** 照合は再スキャンのたびに取り直し、コマンドの実行は `run` を呼んだときだけ行う。 */
export function useHarnessTests(graph: HarnessGraph | null, locale: string): HarnessTests {
  const [report, setReport] = useState<TestReport | null>(null);
  const [error, setError] = useState('');
  const [running, setRunning] = useState(false);
  const root = graph?.repo_root ?? null;
  const latest = useRef(root);
  latest.current = root;
  const shownLocale = useRef(locale);
  const seq = useRef(0);
  const busy = useRef(false);

  useEffect(() => {
    if (!root) {
      setReport(null);
      return;
    }
    const mine = ++seq.current;
    api
      .listHarnessTests()
      .then((next) => {
        // 待つ間に実行や切り替えがあれば、そちらの結果を優先する
        if (mine !== seq.current || latest.current !== next.repo_root) return;
        // 理由の文はサーバーで作るため、言語を変えたら前の結果は残さない
        const same = shownLocale.current === locale;
        shownLocale.current = locale;
        setReport((prev) => mergeListed(same ? prev : null, next));
        setError('');
      })
      .catch((e) => mine === seq.current && setError(e instanceof Error ? e.message : String(e)));
  }, [graph, root, locale]);

  const run = useCallback((ids?: string[]) => {
    const repo = latest.current;
    if (!repo || busy.current) return;
    busy.current = true;
    setRunning(true);
    seq.current++;
    api
      .runHarnessTests(repo, ids)
      .then((next) => {
        if (latest.current !== repo) return;
        setReport((prev) => mergeRan(prev, next, ids));
        setError('');
      })
      .catch((e) => latest.current === repo && setError(e instanceof Error ? e.message : String(e)))
      .finally(() => {
        busy.current = false;
        setRunning(false);
      });
  }, []);

  return { report, error, running, run };
}
