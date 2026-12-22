import { invoke, isTauri } from '@tauri-apps/api/core';

export type Page = 'library' | 'external' | 'issues' | 'market' | 'settings' | 'packs' | 'updates';
export type Pack = { name: string; skills: string[]; agents: string[]; claims: number };
export type UpstreamCheck = {
  state: 'available' | 'current' | 'modified' | 'error';
  message: string;
  checked: number;
};
export type Method = 'auto' | 'symlink' | 'copy';
export type Agent = { id: string; name: string; root: string; kind: string; detected: boolean };
export type Placement = {
  deployed: number;
  estimated: boolean;
  agent: string;
  path: string;
  target: string;
  mode: 'link' | 'copy' | 'folder';
  status: string;
};
export type Skill = {
  key: string;
  directory: string;
  name: string;
  nameZh: string;
  nameDigest: string;
  description: string;
  digest: string;
  zh: string;
  path: string;
  source: string;
  githubOwner?: string | null;
  managed: boolean;
  ignored: boolean;
  plugin: boolean;
  archive: boolean;
  installed: number;
  marketInstalls: number | null;
  githubStars: number | null;
  recentInstalls: number | null;
  recentGrowth: number | null;
  check: UpstreamCheck | null;
  updated: number;
  available: boolean;
  enabled: string[];
  locations: Placement[];
  issues: string[];
  group: string;
};
export type Snapshot = {
  skills: Skill[];
  packs: Pack[];
  agents: Agent[];
  library: string;
  stateDir: string;
  warnings: string[];
  blocked: string | null;
  mode: Method;
  ccsMode: Method;
  autosync: boolean;
  scanned: number;
};
export type Hit = { source: string; skillId: string; name: string; nameZh: string; installs: number };
export type Doc = { body: string; bodyDigest: string; bodyZh: string | null };
export type Action = {
  op:
    | 'enable'
    | 'disable'
    | 'import'
    | 'install'
    | 'sync'
    | 'pack-on'
    | 'pack-off'
    | 'update'
    | 'resync'
    | 'remove';
  keys: string[];
  agents?: string[];
  source?: string;
  mode?: Method;
};
export type Preview = {
  token: string;
  quick: boolean;
  items: { dir: string; agent: string; note: string; skip: boolean; dst: string }[];
};
export type Report = {
  done: number;
  failed: number;
  skipped: number;
  results: {
    dir: string;
    agent: string;
    detail?: { actual: string; backup: string };
    error?: string;
    skipped?: string;
  }[];
};
export const actions = {
  enable: '部署',
  disable: '停用',
  import: '导入',
  install: '安装',
  sync: '更新副本',
  'pack-on': '启用组合包',
  'pack-off': '撤回组合包',
  update: '更新技能',
  resync: '立即重新同步',
  remove: '移除技能',
};
export function deployment(s: Skill, agent = '') {
  return s.locations
    .filter((l) => l.status !== 'broken' && (!agent || l.agent === agent))
    .sort((a, b) => b.deployed - a.deployed)[0];
}
export function deploymentCount(s: Skill) {
  return s.locations.filter((l) => l.status !== 'broken').length;
}
export const methods = { auto: '自动', symlink: '仅链接', copy: '仅复制' };
export const desktop = isTauri();
export const agentName = (agents: Agent[], id: string) =>
  agents.find((a) => a.id === id)?.name ?? (id === 'library' ? '中央库' : id);
export const writable = (a: Agent) => a.detected && ['ccs', 'direct'].includes(a.kind);
export const deployed = (s: Skill) => s.locations.some((l) => l.status !== 'broken');
export const chinese = (s: Skill) => !!s.zh || /[\u4e00-\u9fff]/.test(s.description.slice(0, 12));
export const readable = (value: number) =>
  value > 0 ? new Date(value * 1000).toLocaleString('zh-CN', { hour12: false }) : '未记录';
export const compactDate = (value: number, now: number) => {
  if (value <= 0) return '未记录';
  const days = Math.floor((now - value) / 86400);
  if (days >= 0 && days < 7) {
    const minutes = Math.floor((now - value) / 60);
    return days
      ? `${days} 天前`
      : minutes >= 60
        ? `${Math.floor(minutes / 60)} 小时前`
        : minutes >= 1
          ? `${minutes} 分钟前`
          : '刚刚';
  }
  const d = new Date(value * 1000);
  return [d.getFullYear(), d.getMonth() + 1, d.getDate()].map((n) => String(n).padStart(2, '0')).join('/');
};

export async function api<T = unknown>(request: { op: string } & Record<string, unknown>): Promise<T> {
  if (desktop) return invoke<T>('execute', { request });
  if (import.meta.env.DEV && request.op === 'list') {
    const response = await fetch('/example.local');
    if (response.ok && response.headers.get('content-type')?.includes('text/html') !== true)
      return response.json();
  }
  throw new Error('请在 Skill Loom 桌面应用中操作。本地浏览器预览不能访问你的文件。');
}
