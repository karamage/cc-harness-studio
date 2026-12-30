import { useEffect, useRef } from 'react';
import { X } from 'lucide-react';
import { useL } from '../i18n/useL';
import { isMac, KEYS, label } from './keys';
import { Kbd } from './ui';

export function ShortcutHelp({ onClose }: { onClose: () => void }) {
  const L = useL();
  const ref = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    ref.current?.focus();
    return () => before?.focus();
  }, []);
  const mod = isMac ? '⌘' : 'Ctrl+';
  const groups: [string, [string, string][]][] = [
    [
      L('移動', 'Navigate'),
      [
        [L('ファイルを開く', 'Open a file'), label(KEYS.quickOpen)],
        [L('コマンドを実行', 'Run a command'), label(KEYS.commands)],
        [L('全体を検索', 'Search everything'), label(KEYS.search)],
        [L('ファイル一覧', 'File list'), label(KEYS.explorer)],
        [L('問題の一覧', 'Problems'), label(KEYS.problems)],
        [L('参照先を開く', 'Open the referenced file'), `F12 / ${mod}${L('クリック', 'click')}`],
        [L('前後のタブ', 'Previous / next tab'), `${label(KEYS.prevTab)} ${label(KEYS.nextTab)}`],
        [L('タブを閉じる', 'Close tab'), label(KEYS.closeTab)],
        [L('閉じたタブを開き直す', 'Reopen closed tab'), label(KEYS.reopenTab)],
      ],
    ],
    [
      L('編集と適用', 'Edit and apply'),
      [
        [L('変更を確認。もう一度で適用', 'Review changes; press again to apply'), label(KEYS.save)],
        [L('適用', 'Apply'), label(KEYS.apply)],
        [L('AI の提案を却下', 'Reject AI suggestion'), label(KEYS.reject)],
        [L('次の変更へ', 'Next change'), 'Alt+F5'],
        [L('リファクタリング（切り出し・移動・名前の変更）', 'Refactor (extract, move, rename)'), label(KEYS.refactor)],
        [L('補完を出す', 'Show completions'), 'Ctrl+Space'],
        [L('ファイル内を検索', 'Find in file'), `${mod}F`],
      ],
    ],
    [
      'AI',
      [
        [L('選択範囲を書き換える', 'Rewrite selection'), label(KEYS.palette)],
        [L('AI パネル（選択範囲を渡す）', 'AI panel (adds selection)'), label(KEYS.chat)],
        [L('送信 / 改行', 'Send / new line'), 'Enter / Shift+Enter'],
      ],
    ],
    [
      L('画面', 'Layout'),
      [
        [L('サイドバー', 'Sidebar'), label(KEYS.sidebar)],
        [L('下のパネル', 'Bottom panel'), label(KEYS.panel)],
        [L('設定', 'Settings'), label(KEYS.settings)],
        [L('この一覧', 'This list'), label(KEYS.help)],
      ],
    ],
  ];
  return (
    <div className="no-print fixed inset-0 z-50 grid place-items-center bg-black/60 p-4" onClick={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={L('キーボードショートカット', 'Keyboard shortcuts')}
        className="max-h-[86vh] w-full max-w-3xl overflow-y-auto rounded-xl border border-line-strong bg-float p-5 shadow-2xl shadow-black/60"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === 'Escape') onClose();
          if (e.key === 'Tab') e.preventDefault();
        }}
      >
        <div className="mb-4 flex items-center justify-between">
          <h2 className="text-sm font-semibold text-slate-50">{L('キーボードショートカット', 'Keyboard shortcuts')}</h2>
          <button ref={ref} type="button" onClick={onClose} aria-label={L('閉じる', 'Close')} className="rounded p-1 text-slate-400 hover:bg-hover hover:text-slate-100">
            <X className="h-4 w-4" />
          </button>
        </div>
        <div className="gap-10 sm:columns-2">
          {groups.map(([name, rows]) => (
            <section key={name} className="mb-5 break-inside-avoid">
              <h3 className="mb-1.5 text-xs font-semibold text-slate-300">{name}</h3>
              {rows.map(([what, key]) => (
                <div key={what} className="flex items-center justify-between gap-4 py-1 text-xs text-slate-400">
                  {what}
                  <span className="shrink-0">
                    <Kbd>{key}</Kbd>
                  </span>
                </div>
              ))}
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}
