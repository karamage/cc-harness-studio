import { request } from '../api';
import type { TransactionPlan } from '../types';
import type {
  DoctorAiFixResult,
  DoctorDiagnoseRequest,
  DoctorEvidenceFile,
  DoctorExportFormat,
  DoctorExportOutput,
  DoctorReport,
  DoctorRuleExplanation,
} from './types';

export const doctorApi = {
  diagnose: (req: DoctorDiagnoseRequest = {}) =>
    request<DoctorReport>('/api/doctor/diagnose', {
      method: 'POST',
      body: JSON.stringify(req),
    }),

  explain: (id: string) =>
    request<DoctorRuleExplanation>(`/api/doctor/explain/${encodeURIComponent(id)}`),

  exportReport: (format: DoctorExportFormat, diagnose: DoctorDiagnoseRequest = {}) =>
    request<DoctorExportOutput>('/api/doctor/export', {
      method: 'POST',
      body: JSON.stringify({ format, diagnose }),
    }),

  rulePrompt: (rule_id: string) =>
    request<{ rule_id: string; prompt: string }>('/api/doctor/prompt', {
      method: 'POST',
      body: JSON.stringify({ rule_id }),
    }),

  readFile: (path: string, field?: string | null) =>
    request<DoctorEvidenceFile>('/api/doctor/file', {
      method: 'POST',
      body: JSON.stringify({ path, field: field ?? null }),
    }),

  quickFix: (rule_id: string, diagnose: DoctorDiagnoseRequest = {}) =>
    request<TransactionPlan>('/api/doctor/quickfix', {
      method: 'POST',
      body: JSON.stringify({ rule_id, diagnose }),
    }),

  quickFixAll: (diagnose: DoctorDiagnoseRequest = {}) =>
    request<TransactionPlan>('/api/doctor/quickfix-all', {
      method: 'POST',
      body: JSON.stringify(diagnose),
    }),

  aiFix: (rule_id: string, diagnose: DoctorDiagnoseRequest = {}) =>
    request<DoctorAiFixResult>('/api/doctor/ai-fix', {
      method: 'POST',
      body: JSON.stringify({ rule_id, diagnose }),
    }),

  saveBaseline: (diagnose: DoctorDiagnoseRequest = {}) =>
    request<TransactionPlan>('/api/doctor/baseline/save', {
      method: 'POST',
      body: JSON.stringify(diagnose),
    }),
};
