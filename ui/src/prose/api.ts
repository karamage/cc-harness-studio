// Prose Studio（rubicon による Markdown 仕様書エディタ）用の API クライアント
import { request } from '../api';
import type { TransactionPlan } from '../types';
import type {
  CompatReport,
  FileHealth,
  GateRun,
  ProseAnalysis,
  ProseFileInfo,
  ProseOptions,
  ProseTemplate,
  RuleInfo,
  SceneInfo,
  SceneOut,
} from './types';

const post = <T,>(url: string, body: unknown, signal?: AbortSignal) =>
  request<T>(url, { method: 'POST', body: JSON.stringify(body), signal });

export type CompatBase = { kind: 'text'; text: string; label?: string } | { kind: 'git'; rev: string };

export const proseApi = {
  files: () => request<ProseFileInfo[]>('/api/prose/files'),
  health: () => request<FileHealth[]>('/api/prose/health'),
  read: (path: string) => post<{ path: string; text: string; writable: boolean }>('/api/prose/read', { path }),
  analyze: (text: string, path: string | null, options: ProseOptions, signal?: AbortSignal) =>
    post<ProseAnalysis>('/api/prose/analyze', { text, path, options }, signal),
  save: (path: string, text: string) => post<TransactionPlan>('/api/prose/save', { path, text }),
  scenes: () => request<SceneInfo[]>('/api/prose/scenes'),
  scene: (text: string, path: string | null, scene: string, tags: string | null, options: ProseOptions) =>
    post<SceneOut>('/api/prose/scene', { text, path, scene, tags, options }),
  compat: (text: string, path: string, base: CompatBase, options: ProseOptions) =>
    post<CompatReport>('/api/prose/compat', { text, path, base, options }),
  gate: (text: string, path: string, options: ProseOptions) => post<GateRun>('/api/prose/gate', { text, path, options }),
  buildGate: (text: string, path: string, options: ProseOptions) =>
    post<TransactionPlan>('/api/prose/build-gate', { text, path, options }),
  templates: () => request<ProseTemplate[]>('/api/prose/templates'),
  rules: () => request<RuleInfo[]>('/api/prose/rules'),
  installHooks: (path: string) => post<{ plan: TransactionPlan | null }>('/api/prose/hooks', { path }),
};
