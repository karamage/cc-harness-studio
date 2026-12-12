// Spec Studio（meta-lang エディタ）用の API クライアント
import { request } from '../api';
import type { TransactionPlan } from '../types';
import type {
  ExportTarget,
  FileContract,
  GateRun,
  SpecAnalysis,
  SpecDiagnostic,
  SpecFileInfo,
  SpecTemplate,
} from './types';

const post = <T,>(url: string, body: unknown, signal?: AbortSignal) =>
  request<T>(url, { method: 'POST', body: JSON.stringify(body), signal });

export const specApi = {
  files: () => request<SpecFileInfo[]>('/api/spec/files'),
  read: (path: string) => post<{ path: string; text: string }>('/api/spec/read', { path }),
  analyze: (text: string, path: string | null, signal?: AbortSignal) =>
    post<SpecAnalysis>('/api/spec/analyze', { text, path }, signal),
  format: (text: string) =>
    post<{ ok: boolean; text?: string; diagnostics?: SpecDiagnostic[] }>('/api/spec/format', { text }),
  save: (path: string, text: string) => post<TransactionPlan>('/api/spec/save', { path, text }),
  gate: (path: string, text: string) => post<GateRun>('/api/spec/gate', { path, text }),
  contract: (path: string, text: string, file: string) =>
    post<FileContract>('/api/spec/contract', { path, text, file }),
  exportTargets: () => request<ExportTarget[]>('/api/spec/export-targets'),
  export: (path: string, text: string, target: string) =>
    post<{ target: string; text: string }>('/api/spec/export', { path, text, target }),
  templates: () => request<SpecTemplate[]>('/api/spec/templates'),
  installHooks: (path: string) => post<{ plan: TransactionPlan | null }>('/api/spec/hooks', { path }),
  sourceFiles: () => request<string[]>('/api/spec/source-files'),
};
