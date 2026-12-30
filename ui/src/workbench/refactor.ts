// リファクタリングの型と、画面側の判断。`hc_core::refactor` と対になる。

import type { TransactionPlan } from '../types';

/** 行番号は 1 始まりで、両端を含む。`cursor` は、範囲を選ばずカーソルを置いただけのとき。 */
export interface RefactorTarget {
  path: string;
  content: string;
  from_line: number;
  to_line: number;
  cursor: boolean;
}

export type AgentAccess = 'read' | 'run' | 'all';

export type RefactorAction =
  | { kind: 'extract_skill'; name: string; description: string }
  | { kind: 'extract_agent'; name: string; description: string; access: AgentAccess }
  | { kind: 'move_to_rule'; name: string; paths: string[] }
  | { kind: 'rename_skill'; name: string }
  | { kind: 'add_guard'; line: number }
  | { kind: 'add_tests'; line: number };

/** 入力欄のある操作 */
export type FormKind = 'extract_skill' | 'extract_agent' | 'move_to_rule' | 'rename_skill';

export interface Refactoring {
  plan: TransactionPlan;
  before_tokens: number;
  after_tokens: number;
  notes: string[];
}

export interface Extractable {
  from_line: number;
  to_line: number;
  title: string;
  name: string;
  description: string;
  paths: string[];
  to_rule: boolean;
}

export interface RuleOption {
  line: number;
  text: string;
  kind: 'forbid_edit_path' | 'forbid_read_secret' | 'require_command_before_stop' | 'convention';
  enforced_by: string | null;
  can_guard: boolean;
  can_test: boolean;
  ci_command: string | null;
}

export interface RefactorOptions {
  extract: Extractable | null;
  rules: RuleOption[];
  skill: string | null;
}

export interface RefactorForm {
  name: string;
  description: string;
  paths: string;
  access: AgentAccess;
}

export const NAME_RE = /^[a-z0-9]+(-[a-z0-9]+)*$/;

export const splitPaths = (text: string): string[] => {
  // `{ts,tsx}` の中のカンマでは区切らない
  return text
    .split(/[\n,](?![^{}\n]*\})/)
    .map((p) => p.trim())
    .filter(Boolean);
};

/** 必要な項目が揃っていれば、サーバーに送る操作を返す。 */
export function toAction(kind: FormKind, form: RefactorForm): RefactorAction | null {
  const name = form.name.trim();
  const description = form.description.trim();
  if (!NAME_RE.test(name)) return null;
  switch (kind) {
    case 'rename_skill':
      return { kind, name };
    case 'move_to_rule': {
      const paths = splitPaths(form.paths);
      return paths.length ? { kind, name, paths } : null;
    }
    case 'extract_skill':
      return description ? { kind, name, description } : null;
    case 'extract_agent':
      return description ? { kind, name, description, access: form.access } : null;
  }
}

/** AI が返した `name:` と `description:` を読む。形式が違えば null。 */
export function parseNaming(text: string): { name: string; description: string } | null {
  const pick = (key: string) =>
    new RegExp(`^\\W*${key}\\W*?:[ \\t]*(.+)$`, 'mi')
      .exec(text)?.[1]
      .trim()
      .replace(/^(["'`])(.*)\1$/, '$2');
  const name = pick('name');
  const description = pick('description');
  return name && description && NAME_RE.test(name) ? { name, description } : null;
}

/** GitHub Actions に貼り付けるステップ。 */
export function ciStep(command: string): string {
  // コロンや # を含んでも YAML として壊れないよう、ブロックで書く
  return `- name: Verify\n  run: |\n${command
    .split(' && ')
    .map((c) => `    ${c}`)
    .join('\n')}\n`;
}
