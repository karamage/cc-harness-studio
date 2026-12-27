import {
  Activity,
  ClipboardCheck,
  FileCheck2,
  Layers,
  LayoutDashboard,
  Network,
  PlugZap,
  ScrollText,
  Shield,
  SquarePen,
  Stethoscope,
  Workflow,
  type LucideIcon,
} from 'lucide-react';
import type { StudioView } from './types';
import type { MessageKey } from './i18n';

export const NAV_ITEMS: {
  id: StudioView;
  group: MessageKey;
  icon: LucideIcon;
  labelKey: MessageKey;
  shortKey: MessageKey;
}[] = [
  {
    id: 'console',
    group: 'nav.console.label',
    icon: LayoutDashboard,
    labelKey: 'nav.console.label',
    shortKey: 'nav.console.short',
  },
  {
    id: 'editor',
    group: 'nav.console.label',
    icon: SquarePen,
    labelKey: 'nav.editor.label',
    shortKey: 'nav.editor.short',
  },
  {
    id: 'topology',
    group: 'nav.inspect',
    icon: Network,
    labelKey: 'nav.topology.label',
    shortKey: 'nav.topology.short',
  },
  {
    id: 'doctor',
    group: 'nav.inspect',
    icon: Stethoscope,
    labelKey: 'nav.doctor.label',
    shortKey: 'nav.doctor.short',
  },
  {
    id: 'review',
    group: 'nav.inspect',
    icon: ClipboardCheck,
    labelKey: 'nav.review.label',
    shortKey: 'nav.review.short',
  },
  {
    id: 'context',
    group: 'nav.configure',
    icon: Layers,
    labelKey: 'nav.context.label',
    shortKey: 'nav.context.short',
  },
  { id: 'mcp', group: 'nav.configure', icon: PlugZap, labelKey: 'nav.mcp.label', shortKey: 'nav.mcp.short' },
  {
    id: 'guardrails',
    group: 'nav.configure',
    icon: Shield,
    labelKey: 'nav.guardrails.label',
    shortKey: 'nav.guardrails.short',
  },
  { id: 'loops', group: 'nav.design', icon: Workflow, labelKey: 'nav.loops.label', shortKey: 'nav.loops.short' },
  { id: 'spec', group: 'nav.design', icon: ScrollText, labelKey: 'nav.spec.label', shortKey: 'nav.spec.short' },
  { id: 'prose', group: 'nav.design', icon: FileCheck2, labelKey: 'nav.prose.label', shortKey: 'nav.prose.short' },
  { id: 'lab', group: 'nav.verify', icon: Activity, labelKey: 'nav.lab.label', shortKey: 'nav.lab.short' },
];

export function currentView(): StudioView {
  const view = new URLSearchParams(window.location.search).get('view');
  return NAV_ITEMS.find((item) => item.id === view)?.id ?? 'console';
}
