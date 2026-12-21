import { useEffect, useRef, useState } from 'react';
import { RefreshCw, Download, ShieldCheck } from 'lucide-react';
import {
  api,
  desktop,
  readable,
  type Action,
  type Preview,
  type Report,
  type Skill,
  type Snapshot,
} from './api';
import { Publisher } from './Identity';
import { Modal } from './Controls';

type Policy = { enabled: boolean; trusted: string[] };
function readPolicy(): Policy {
  try {
    const stored = JSON.parse(localStorage.getItem('upstream-policy') ?? 'null');
    if (stored && typeof stored.enabled === 'boolean' && Array.isArray(stored.trusted)) return stored;
  } catch {
    /* Fail closed */
  }
  return { enabled: false, trusted: [] };
}
const identity = (s: Skill) => JSON.stringify([s.key, s.source, s.directory]);
const labels = { current: '已是最新', available: '可更新', modified: '保留本地修改', error: '检查失败' };
export function useUpstream(loaded: boolean, refresh: () => Promise<void>, notify: (msg: string) => void) {
  const [policy, setPolicy] = useState(readPolicy);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const lock = useRef(false);
  function change(next: Policy) {
    try {
      localStorage.setItem('upstream-policy', JSON.stringify(next));
      setPolicy(next);
    } catch {
      notify('未保存策略，请检查本机存储。');
    }
  }
  async function run(scheduled = false) {
    if (lock.current) return;
    if (
      scheduled &&
      (!desktop || !readPolicy().enabled || document.hidden || document.querySelector('dialog[open]'))
    )
      return;
    lock.current = true;
    setBusy(true);
    setError('');
    try {
      const result = await api<{ checked: number; items: { key: string; state: string }[] }>({
        op: 'check-updates',
        scope: scheduled ? 'due' : '',
      });
      if (scheduled && result.checked) {
        const available = new Set(result.items.filter((i) => i.state === 'available').map((i) => i.key));
        if (available.size) {
          const fresh = await api<Snapshot>({ op: 'list' });
          let done = 0;
          for (const s of fresh.skills) {
            if (!available.has(s.key) || s.issues.length || !readPolicy().trusted.includes(identity(s)))
              continue;
            const request = { op: 'update', keys: [s.key] };
            try {
              const plan = await api<Preview>(request);
              const current = readPolicy();
              if (
                !current.enabled ||
                !current.trusted.includes(identity(s)) ||
                document.querySelector('dialog[open]')
              )
                continue;
              const report = await api<Report>({ ...request, apply: true, token: plan.token });
              done += report.done;
              if (report.failed) setError(report.results.find((r) => r.error)?.error ?? '部分自动更新失败');
            } catch (e) {
              setError(String(e));
            }
          }
          notify(`发现 ${available.size} 项上游更新，已自动更新 ${done} 项`);
        }
      } else if (!scheduled) {
        notify(
          `已检查 ${result.checked} 个 GitHub 技能，${result.items.filter((i) => i.state === 'available').length} 个有更新`,
        );
      }
    } catch (e) {
      setError(String(e));
    } finally {
      await refresh();
      lock.current = false;
      setBusy(false);
    }
  }
  useEffect(() => {
    if (!loaded || !policy.enabled || !desktop) return;
    const start = window.setTimeout(() => void run(true), 6000);
    const interval = window.setInterval(() => void run(true), 30 * 60 * 1000);
    return () => {
      clearTimeout(start);
      clearInterval(interval);
    };
  }, [loaded, policy.enabled]);
  return { policy, change, run, busy, error };
}

export function Updates({
  data,
  start,
  updater,
}: {
  data: Snapshot;
  start: (r: Action) => void;
  updater: ReturnType<typeof useUpstream>;
}) {
  const { policy, change, run, busy, error } = updater;
  const [permit, setPermit] = useState<Skill>();
  const [only, setOnly] = useState(false);
  const all = data.skills.filter((s) => s.managed && s.githubOwner);
  const available = all.filter((s) => s.check?.state === 'available' && !s.issues.length);
  const rows = only
    ? available
    : all
        .slice()
        .sort((a, b) => Number(b.check?.state === 'available') - Number(a.check?.state === 'available'));
  return (
    <section className="subpage upstream">
      <div className="view-heading">
        <h1>技能更新</h1>
        <div className="row-actions">
          <button className="btn" disabled={busy || !all.length} onClick={() => run()}>
            <RefreshCw className={busy ? 'spin' : ''} size={15} />
            {busy ? '正在检查…' : '检查 GitHub 更新'}
          </button>
          <button
            className="btn primary"
            disabled={busy || !available.length}
            onClick={() => start({ op: 'update', keys: available.map((s) => s.key) })}
          >
            <Download size={15} />
            预览全部更新 ({available.length})
          </button>
        </div>
      </div>
      <div className="spread update-option">
        <label>
          <input
            type="checkbox"
            checked={policy.enabled}
            onChange={() => change({ ...policy, enabled: !policy.enabled })}
          />
          每 12 小时自动检查
        </label>
        <label>
          <input type="checkbox" checked={only} onChange={() => setOnly(!only)} />
          仅看可更新
        </label>
      </div>
      <p className="note">
        <ShieldCheck size={17} />
        仅检查 {all.length} 个有 GitHub
        来源的技能。应用运行时检查，默认不自动替换文件。仅主动授权的技能随定时检查自动更新；手动检查只报告结果。
      </p>
      {error && (
        <p className="banner" role="alert">
          {error}
        </p>
      )}
      {!rows.length && <p className="empty">{only ? '暂无可更新的技能' : '没有已登记 GitHub 来源的技能'}</p>}
      {rows.map((s) => {
        const c = s.check;
        const key = identity(s);
        const trusted = policy.trusted.includes(key);
        return (
          <article className="update-entry" key={s.key}>
            <Publisher owner={s.githubOwner} />
            <div className="hit-title">
              <strong>{s.name}</strong>
              {s.nameZh && <span className="zh-name">{s.nameZh}</span>}
              <small>{s.source}</small>
            </div>
            <div className="update-state">
              <span className={c?.state === 'available' ? 'ok' : c && c.state !== 'current' ? 'warning' : ''}>
                {c ? labels[c.state] : '未检查'}
              </span>
              {c && (
                <small title={'检查于 ' + readable(c.checked)}>
                  {s.issues.length
                    ? '部署异常，请先查看状态检查'
                    : c.state === 'current'
                      ? readable(c.checked)
                      : c.message}
                </small>
              )}
            </div>
            <label title="单独授权此技能，默认关闭">
              <input
                type="checkbox"
                checked={trusted}
                disabled={busy}
                onChange={() =>
                  trusted
                    ? change({ ...policy, trusted: policy.trusted.filter((v) => v !== key) })
                    : setPermit(s)
                }
              />
              自动更新{!policy.enabled && trusted ? '（暂停）' : ''}
            </label>
            <button
              className="btn"
              disabled={busy || c?.state !== 'available' || !!s.issues.length}
              onClick={() => start({ op: 'update', keys: [s.key] })}
            >
              更新
            </button>
          </article>
        );
      })}
      {permit && (
        <Modal title="允许自动更新这个技能？" onClose={() => setPermit(undefined)}>
          <div className="dialog-content">
            <p>
              <strong>{permit.name}</strong> · {permit.source}
            </p>
            <p>
              将开启定时检查。发现此技能有新版本时，无需再次确认就会替换中央库和内容一致的受管副本，链接会看到新版本。上游可能修改指令或脚本，只对你信任的仓库授权。
            </p>
            <p className="note">更新前备份。无法核实本地内容、存在手动修改或来源不一致时会停止。</p>
          </div>
          <div className="dialog-actions">
            <button className="btn" onClick={() => setPermit(undefined)}>
              取消
            </button>
            <button
              className="btn primary"
              onClick={() => {
                change({ enabled: true, trusted: [...policy.trusted, identity(permit)] });
                setPermit(undefined);
              }}
            >
              允许此技能自动更新
            </button>
          </div>
        </Modal>
      )}
    </section>
  );
}
