import { writable, type Agent, type Skill, type Snapshot } from './api';

export type Layout = { order: string[]; hidden: string[] };
export type Slot = {
  kind: 'on' | 'off' | 'external' | 'shared' | 'blocked' | 'sync' | 'repair';
  label: string;
  actual: boolean;
  action?: 'enable' | 'disable' | 'sync';
  related?: string;
};
export function readLayout(): Layout | null {
  try {
    const stored = JSON.parse(localStorage.getItem('agent-layout') || 'null');
    if (Array.isArray(stored?.order) && Array.isArray(stored.hidden)) return stored as Layout;
  } catch {
    /* Invalid preferences must not prevent the inventory from opening. */
  }
  return null;
}
export function defaults(data: Snapshot): Layout {
  const used = new Set(
    data.skills.filter((s) => s.managed).flatMap((s) => [...s.locations.map((l) => l.agent), ...s.enabled]),
  );
  const ids = data.agents.filter(writable).map((a) => a.id);
  const chosen = ids.filter((id) => used.has(id) || ['claude', 'codex', 'pi'].includes(id));
  const rest = ids.filter((id) => !chosen.includes(id));
  return { order: [...chosen, ...rest], hidden: chosen.length ? rest : [] };
}
export function orderedAgents(data: Snapshot, layout: Layout) {
  const supported = data.agents.filter(writable);
  const ids = new Set([...layout.order, ...supported.map((a) => a.id)]);
  return [...ids].map((id) => supported.find((a) => a.id === id)).filter((a): a is Agent => !!a);
}

// Directory names alone are not identities. Index occupied paths by agent;
// never equate a shared or same-name external skill with a managed deployment.
export function indexExternal(skills: Skill[]) {
  const map = new Map<string, Skill>();
  for (const s of skills)
    if (!s.managed) {
      for (const loc of s.locations) {
        const name = loc.path.split(/[\\/]/).pop() || s.directory;
        map.set(loc.agent + ':' + name.toLowerCase(), s);
      }
    }
  return map;
}
const sharedReaders = new Set(['codex', 'pi', 'opencode', 'gemini', 'kimi', 'omp']);
export function slotFor(s: Skill, a: Agent, external: Map<string, Skill>): Slot {
  const loc = s.locations.find((l) => l.agent === a.id);
  const actual = !!loc && loc.status !== 'broken';
  const dir = s.directory.toLowerCase();
  const other = external.get(a.id + ':' + dir);
  const shared = sharedReaders.has(a.id) ? external.get('agents:' + dir) : undefined;
  if (!s.available) return { kind: 'blocked', label: '中央副本不可用，查看详情', actual };
  if (other)
    return {
      kind: 'external',
      label: `同名位置由${other.source}提供，保留原文件。点击查看来源`,
      actual: false,
      related: other.key,
    };
  if (loc) {
    if (loc.status === 'untracked' && loc.mode === 'link')
      return { kind: 'repair', action: 'enable', label: '已有中央库链接，点击预览登记 CCS 开关', actual };
    if (loc.status === 'outdated')
      return { kind: 'sync', action: 'sync', label: '受管副本可更新，点击预览', actual };
    if (['untracked', 'modified', 'broken'].includes(loc.status))
      return { kind: 'blocked', label: '位置异常或用户已修改，查看详情', actual };
    const how = loc.mode === 'copy' ? (loc.status === 'verified' ? '已验证副本' : '复制') : '链接';
    const hint = shared ? '；共享目录仍有同名项' : '';
    return { kind: 'on', action: 'disable', label: `${how} · 点击停用${hint}`, actual };
  }
  if (s.enabled.includes(a.id))
    return {
      kind: 'repair',
      action: 'enable',
      label: 'CCS 已启用，但本机没有对应文件。预览重新部署',
      actual: false,
    };
  if (shared?.available)
    return {
      kind: 'shared',
      action: 'enable',
      related: shared.key,
      label: '共享目录另有同名技能，不代表已独立部署。点击预览独立部署',
      actual: false,
    };
  return { kind: 'off', action: 'enable', label: '点击部署', actual: false };
}
