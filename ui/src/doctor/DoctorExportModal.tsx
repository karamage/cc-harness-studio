import { useEffect, useState } from 'react';
import { Check, Copy, Download, FileCode2, Sparkles, Terminal, X } from 'lucide-react';
import { useI18n } from '../i18n';
import { doctorApi } from './api';
import type { DoctorDiagnoseRequest, DoctorExportFormat, DoctorExportOutput } from './types';

interface DoctorExportModalProps {
  open: boolean;
  onClose: () => void;
  diagnoseReq: DoctorDiagnoseRequest;
  initialTab?: DoctorExportFormat | 'ci';
}

type ModalTab = DoctorExportFormat | 'ci';

export function DoctorExportModal({
  open,
  onClose,
  diagnoseReq,
  initialTab = 'prompt',
}: DoctorExportModalProps) {
  const { locale } = useI18n();
  const tr = (en: string, ja: string) => (locale === 'ja' ? ja : en);

  const [tab, setTab] = useState<ModalTab>(initialTab);
  const [output, setOutput] = useState<DoctorExportOutput | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (open) {
      setTab(initialTab);
    }
  }, [open, initialTab]);

  useEffect(() => {
    if (!open || tab === 'ci') return;
    let alive = true;
    setLoading(true);
    setError('');
    doctorApi
      .exportReport(tab, diagnoseReq)
      .then((res) => {
        if (!alive) return;
        setOutput(res);
      })
      .catch((e) => {
        if (!alive) return;
        setError(String(e));
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [open, tab, diagnoseReq]);

  if (!open) return null;

  const scopeArgs =
    diagnoseReq.scope && diagnoseReq.scope.length > 0
      ? ` --scope ${diagnoseReq.scope.join(',')}`
      : '';
  const skipArgs =
    diagnoseReq.skip && diagnoseReq.skip.length > 0
      ? ` --skip ${diagnoseReq.skip.join(',')}`
      : '';
  const baselineArg = diagnoseReq.use_baseline
    ? ' --baseline .harness/doctor-baseline.json'
    : '';

  const cliCmd = `cc-harness-studio doctor . --fail-on critical${scopeArgs}${skipArgs}${baselineArg}`;
  const actionYaml = `name: Harness Doctor

on:
  pull_request:
  push:
    branches: [main]

permissions:
  contents: read
  security-events: write

jobs:
  harness-doctor:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: karamage/harness-doctor@v0.2.0
        with:
          fail-on: critical${
            diagnoseReq.scope && diagnoseReq.scope.length > 0
              ? `\n          scope: ${diagnoseReq.scope.join(',')}`
              : ''
          }${
            diagnoseReq.skip && diagnoseReq.skip.length > 0
              ? `\n          skip: ${diagnoseReq.skip.join(',')}`
              : ''
          }${
            diagnoseReq.use_baseline
              ? `\n          baseline: .harness/doctor-baseline.json`
              : ''
          }
          sarif: harness-doctor.sarif
      - uses: github/codeql-action/upload-sarif@v3
        if: always()
        with:
          sarif_file: harness-doctor.sarif
`;

  const displayContent = tab === 'ci' ? actionYaml : output?.content ?? '';

  const handleCopy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      setError(tr('Failed to copy to clipboard.', 'クリップボードへのコピーに失敗しました。'));
    }
  };

  const handleDownload = () => {
    const filename =
      tab === 'ci' ? 'harness-doctor.yml' : output?.filename ?? `harness-doctor.${tab}.txt`;
    const blob = new Blob([displayContent], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.click();
    URL.revokeObjectURL(url);
  };

  const tabs: Array<{ id: ModalTab; label: string; hint: string }> = [
    {
      id: 'prompt',
      label: tr('AI Fix Prompt', 'AI 修正プロンプト'),
      hint: tr('Paste straight into Claude Code, Codex, or Cursor', 'Claude Code / Codex へそのまま貼れる修正指示文'),
    },
    {
      id: 'sarif',
      label: 'SARIF 2.1.0',
      hint: tr('GitHub Code Scanning / Security tab format', 'GitHub Code Scanning 向け SARIF 形式'),
    },
    {
      id: 'json',
      label: 'JSON v1',
      hint: tr('Deterministic harness-doctor/v1 schema for CI diffing & baselines', 'CI 比較・ベースライン用の決定論的 JSON v1'),
    },
    {
      id: 'markdown',
      label: 'Markdown',
      hint: tr('PR comment & GitHub Job Summary report', 'PR コメント・ジョブサマリー向け Markdown'),
    },
    {
      id: 'github',
      label: 'GH Annotations',
      hint: tr('Inline ::error / ::warning workflow annotations', 'PR 差分行の ::error / ::warning 注釈'),
    },
    {
      id: 'ci',
      label: tr('CI & CLI Setup', 'CI / CLI 設定'),
      hint: tr('GitHub Action workflow & headless CLI command', 'GitHub Actions 定義とヘッドレス CLI コマンド'),
    },
  ];

  const activeMeta = tabs.find((t) => t.id === tab);

  return (
    <div
      className="fixed inset-0 z-50 bg-black/70 backdrop-blur-[2px] flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-4xl h-[80vh] rounded-xl bg-[#0e131f] border border-[#26324b] shadow-2xl flex flex-col overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        {/* ヘッダー */}
        <div className="px-4 py-3 border-b border-[#1d263a] flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <FileCode2 className="w-4 h-4 text-indigo-400" />
            <h2 className="text-sm font-semibold text-slate-100">
              {tr('Export & CI Integration', 'エクスポート ＆ CI 連携')}
            </h2>
            {diagnoseReq.use_baseline && (
              <span className="px-2 py-0.5 rounded bg-indigo-500/15 border border-indigo-400/35 text-[10px] font-mono text-indigo-200">
                {tr('baseline-aware', 'ベースライン反映中')}
              </span>
            )}
          </div>
          <button
            onClick={onClose}
            className="p-1 rounded-md text-slate-400 hover:text-white hover:bg-[#192235]"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* 形式タブ */}
        <div className="px-4 py-2 border-b border-[#1a2235] bg-[#0b0f19] flex flex-wrap items-center gap-1.5">
          {tabs.map((item) => (
            <button
              key={item.id}
              onClick={() => setTab(item.id)}
              className={`px-2.5 py-1.5 rounded-md text-xs font-medium transition flex items-center gap-1.5 ${
                tab === item.id
                  ? 'bg-indigo-600/25 text-indigo-200 ring-1 ring-inset ring-indigo-400/45'
                  : 'text-slate-400 hover:text-slate-200 hover:bg-[#141c2d]'
              }`}
            >
              {item.id === 'prompt' && <Sparkles className="w-3 h-3 text-emerald-400" />}
              {item.id === 'ci' && <Terminal className="w-3 h-3 text-sky-400" />}
              {item.label}
            </button>
          ))}
        </div>

        {/* 説明 + アクションバー */}
        <div className="px-4 py-2 border-b border-[#192032] bg-[#0d121d] flex flex-wrap items-center justify-between gap-2">
          <p className="text-xs text-slate-400">{activeMeta?.hint}</p>
          <div className="flex items-center gap-2">
            <button
              onClick={() => void handleCopy(displayContent)}
              disabled={!displayContent || loading}
              className="px-3 py-1.5 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:opacity-40 text-xs font-medium text-white flex items-center gap-1.5"
            >
              {copied ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
              {copied ? tr('Copied!', 'コピーしました') : tr('Copy', 'コピー')}
            </button>
            <button
              onClick={handleDownload}
              disabled={!displayContent || loading}
              className="px-3 py-1.5 rounded-md bg-[#161e30] hover:bg-[#1e2940] border border-[#293652] disabled:opacity-40 text-xs font-medium text-slate-200 flex items-center gap-1.5"
            >
              <Download className="w-3.5 h-3.5" />
              {tr('Download', '保存')}
            </button>
          </div>
        </div>

        {/* 本文エリア */}
        <div className="flex-1 min-h-0 overflow-auto p-4 bg-[#090c13]">
          {error && (
            <div className="mb-3 rounded-lg border border-rose-500/40 bg-rose-950/30 p-3 text-xs text-rose-200">
              {error}
            </div>
          )}
          {tab === 'ci' ? (
            <div className="space-y-4">
              <div>
                <div className="flex items-center justify-between mb-1.5">
                  <span className="text-xs font-medium text-slate-300">
                    {tr('Headless CLI (CC Harness Studio)', 'ヘッドレス CLI（CC Harness Studio）')}
                  </span>
                  <button
                    onClick={() => void handleCopy(cliCmd)}
                    className="text-[11px] text-indigo-300 hover:text-indigo-200 flex items-center gap-1"
                  >
                    <Copy className="w-3 h-3" />
                    {tr('Copy command', 'コマンドをコピー')}
                  </button>
                </div>
                <pre className="p-3 rounded-lg bg-[#0d121d] border border-[#1f293f] text-xs font-mono text-emerald-300 overflow-x-auto">
                  {cliCmd}
                </pre>
              </div>

              <div>
                <div className="text-xs font-medium text-slate-300 mb-1.5">
                  {tr(
                    'GitHub Actions Workflow (.github/workflows/harness-doctor.yml)',
                    'GitHub Actions ワークフロー（.github/workflows/harness-doctor.yml）',
                  )}
                </div>
                <pre className="p-3 rounded-lg bg-[#0d121d] border border-[#1f293f] text-xs font-mono text-slate-200 overflow-x-auto leading-relaxed">
                  {actionYaml}
                </pre>
              </div>
            </div>
          ) : loading ? (
            <div className="h-full flex items-center justify-center text-xs text-slate-400">
              {tr('Rendering report…', 'レポートを生成中…')}
            </div>
          ) : (
            <pre className="p-3.5 rounded-lg bg-[#0d121d] border border-[#1e273c] text-xs font-mono text-slate-200 whitespace-pre-wrap break-words leading-relaxed">
              {displayContent}
            </pre>
          )}
        </div>
      </div>
    </div>
  );
}
