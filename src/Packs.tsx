import { useState } from 'react';
import { Boxes, Check, PencilLine, Play, Plus, Search, Trash2, Undo2 } from 'lucide-react';
import { api, writable, agentName, type Action, type Pack, type Snapshot } from './api';
import { AgentMark, Modal, SmallButton } from './Controls';

export function PackEditor({
  data,
  initial,
  close,
  saved,
}: {
  data: Snapshot;
  initial: Pack;
  close: () => void;
  saved: () => void;
}) {
  const [name, setName] = useState(initial.name);
  const [query, setQuery] = useState('');
  const [agents, setAgents] = useState(
    initial.agents.filter((id) => data.agents.some((a) => a.id === id && writable(a))),
  );
  const eligible = data.skills.filter((s) => s.managed && s.available);
  const [keys, setKeys] = useState(initial.skills.filter((key) => eligible.some((s) => s.key === key)));
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    setError('');
    try {
      await api({ op: 'pack-save', source: name.trim(), scope: initial.name ? 'edit' : '', keys, agents });
      saved();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  const toggle = (values: string[], id: string) =>
    values.includes(id) ? values.filter((v) => v !== id) : [...values, id];
  const visible = eligible.filter((s) =>
    [s.name, s.directory, s.nameZh, s.zh, s.source].some((val) =>
      val.toLowerCase().includes(query.trim().toLowerCase()),
    ),
  );
  return (
    <Modal title={initial.name ? '编辑组合包' : '新建组合包'} wide busy={busy} onClose={close}>
      <div className="dialog-content pack-edit">
        <label className="edit-label">
          组合包名称
          <input
            autoFocus
            className="name-input"
            value={name}
            disabled={!!initial.name}
            maxLength={64}
            placeholder="例如：Web 游戏开发"
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <h3>启用到哪些 Agent？</h3>
        <div className="agent-grid">
          {data.agents.filter(writable).map((a) => (
            <label key={a.id}>
              <input
                type="checkbox"
                checked={agents.includes(a.id)}
                onChange={() => setAgents(toggle(agents, a.id))}
              />
              <AgentMark id={a.id} />
              {a.name}
            </label>
          ))}
        </div>
        <div className="spread">
          <h3>已选 {keys.length} 个技能</h3>
          <label className="search">
            <Search size={15} />
            <input
              type="search"
              aria-label="搜索包内可选技能"
              placeholder="按名称或说明查找"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </label>
        </div>
        {initial.skills.some((id) => !eligible.some((s) => s.key === id)) && (
          <p className="warning">已跳过不可用的技能，保存后将从清单中移除。</p>
        )}
        <div className="pack-choices">
          {visible.map((s) => (
            <label key={s.key} className="pick-row">
              <input
                type="checkbox"
                checked={keys.includes(s.key)}
                onChange={() => setKeys(toggle(keys, s.key))}
              />
              <div>
                {s.name}
                {s.nameZh && <small className="zh-name">{s.nameZh}</small>}
              </div>
            </label>
          ))}
          {!visible.length && <p>没有可用的匹配项。</p>}
        </div>
        {error && (
          <p className="warning" role="alert">
            {error}
          </p>
        )}
      </div>
      <div className="dialog-actions">
        <span className="back muted">只保存清单，不复制文件或启用技能</span>
        <button className="btn" disabled={busy} onClick={close}>
          取消
        </button>
        <button
          className="btn primary"
          disabled={busy || !name.trim() || !agents.length || !keys.length}
          onClick={save}
        >
          <Check size={15} />
          保存组合包
        </button>
      </div>
    </Modal>
  );
}

export function Packs({
  data,
  edit,
  start,
  refresh,
  notify,
}: {
  data: Snapshot;
  edit: (pack: Pack) => void;
  start: (action: Action) => void;
  refresh: () => void;
  notify: (s: string) => void;
}) {
  const [remove, setRemove] = useState<Pack>();
  const create = () => edit({ name: '', skills: [], agents: [], claims: 0 });
  async function del() {
    if (!remove) return;
    try {
      await api({ op: 'pack-delete', source: remove.name });
      refresh();
      notify('组合包清单已删除');
    } catch (e) {
      notify(String(e));
    } finally {
      setRemove(undefined);
    }
  }
  return (
    <section className="subpage library-packs">
      <div className="view-heading">
        <h1>组合包</h1>
        <button className="btn primary" onClick={create}>
          <Plus size={16} />
          新建组合包
        </button>
      </div>
      <p className="muted">
        按任务保存技能和目标应用。撤回时，只移除由本包新增、未被改动且没有其他组合包使用的部署。
      </p>
      {!data.packs.length && (
        <div className="empty pack-empty">
          <Boxes />
          <h2>把常用技能存成一组</h2>
          <p>例如，把网页游戏开发、前端设计、浏览器测试放在一起。也可以先去技能库多选，再存为组合包。</p>
          <button className="btn" onClick={create}>
            选择技能与 Agent
          </button>
        </div>
      )}
      {data.packs.map((p) => {
        const members = p.skills.map((key) => data.skills.find((s) => s.key === key));
        const total = p.skills.length * p.agents.length;
        const active = members.reduce(
          (sum, s) =>
            sum + (s?.locations.filter((l) => p.agents.includes(l.agent) && l.status !== 'broken').length ?? 0),
          0,
        );
        return (
          <article className="pack-block" key={p.name}>
            <div className="spread">
              <h2>{p.name}</h2>
              <div className="row-actions">
                <SmallButton
                  label={p.claims ? '撤回后可编辑' : '编辑 ' + p.name}
                  disabled={p.claims > 0}
                  icon={PencilLine}
                  onClick={() => edit(p)}
                />
                <SmallButton
                  label={p.claims ? '撤回后可删除' : '删除 ' + p.name}
                  disabled={p.claims > 0}
                  icon={Trash2}
                  onClick={() => setRemove(p)}
                />
              </div>
            </div>
            <div className="pack-agents">
              {p.agents.map((id) => (
                <span key={id}>
                  <AgentMark id={id} />
                  {agentName(data.agents, id)}
                </span>
              ))}
            </div>
            <div className="pack-list">
              {members.map((s, i) => (
                <span key={p.skills[i]} title={s?.name} className={!s?.available ? 'warning' : ''}>
                  {s?.name ?? p.skills[i]} {s?.nameZh && <small className="zh-name">{s.nameZh}</small>}
                  {!s?.available ? ' · 不可用' : ''}
                </span>
              ))}
            </div>
            <div className="spread pack-foot">
              <span>
                {p.skills.length} 个技能 · 已部署 {active}/{total} 个位置
                {p.claims ? ` · 本包关联 ${p.claims} 个` : ''}
              </span>
              <div className="row-actions">
                {p.claims > 0 && (
                  <button
                    className="btn"
                    onClick={() => start({ op: 'pack-off', source: p.name, keys: p.skills })}
                  >
                    <Undo2 size={15} />
                    撤回本包
                  </button>
                )}
                {active < total && (
                  <button
                    className="btn primary"
                    onClick={() => start({ op: 'pack-on', source: p.name, keys: p.skills })}
                  >
                    <Play size={14} />
                    {p.claims ? '补齐部署' : '启用组合包'}
                  </button>
                )}
                {active === total && !p.claims && (
                  <button
                    className="btn"
                    onClick={() => start({ op: 'pack-on', source: p.name, keys: p.skills })}
                  >
                    已部署 · 查看关联
                  </button>
                )}
              </div>
            </div>
          </article>
        );
      })}
      {remove && (
        <Modal title={'删除「' + remove.name + '」？'} onClose={() => setRemove(undefined)}>
          <div className="dialog-content">只删除组合包清单，不删除技能或修改现有部署。</div>
          <div className="dialog-actions">
            <button className="btn" onClick={() => setRemove(undefined)}>
              取消
            </button>
            <button className="btn primary" onClick={del}>
              确认删除
            </button>
          </div>
        </Modal>
      )}
    </section>
  );
}
