import { useEffect, useState } from 'react';
import {
  ArrowUpRight,
  ChevronRight,
  FileText,
  FolderInput,
  Languages,
  Link2,
  PencilLine,
  Plus,
  Trash2,
  X,
} from 'lucide-react';
import { agentName, api, readable, writable, type Action, type Doc, type Skill, type Snapshot } from './api';
import { AgentMark, Modal, PathLine, SmallButton } from './Controls';
import { Publisher } from './Identity';

export type Ignore = (keys: string[], source?: boolean, restore?: boolean) => void;
const statuses: Record<string, string> = {
  broken: '失效',
  modified: '已手改，保留',
  outdated: '待更新',
  untracked: '开关不一致',
  verified: '与中央库一致',
  external: '外部',
  linked: '指向中央库',
  managed: '受管',
};
type TranslationField = 'name' | 'description' | 'body';
type RepoHealth = {
  source: string;
  stars: number;
  forks: number;
  created: number;
  pushed: number;
  archived: boolean;
  velocity: number;
  ageDays: number;
  warning?: string;
};
function Translation({
  skill,
  field,
  doc,
  close,
  saved,
}: {
  skill: Skill;
  field: TranslationField;
  doc?: Doc;
  close: () => void;
  saved: () => void;
}) {
  const naming = field === 'name';
  const [draft, setDraft] = useState(naming ? skill.nameZh : doc ? (doc.bodyZh ?? '') : skill.zh);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      await api({
        op: 'translate',
        keys: [skill.key],
        field,
        digest: naming ? skill.nameDigest : doc ? doc.bodyDigest : skill.digest,
        text: draft,
      });
      saved();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  return (
    <Modal
      title={naming ? '编辑技能中文名' : doc ? '编辑正文译文' : '编辑中文说明'}
      onClose={close}
      wide={!!doc}
      busy={busy}
    >
      <div className="dialog-content">
        {naming ? (
          <>
            <p className="muted">技能原名：{skill.name}</p>
            <label className="edit-label">
              中文短名
              <input
                type="text"
                className="name-input"
                autoFocus
                maxLength={48}
                value={draft}
                onChange={(e) => setDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && !e.nativeEvent.isComposing && draft.trim() && !busy) void save();
                }}
              />
            </label>
            <p className="note">仅在本机辅助显示，不会重命名文件夹、修改原名或改变 Agent 的调用方式。</p>
          </>
        ) : (
          <>
            <div className="muted">{skill.name} · 原文</div>
            <pre className="original">{doc?.body ?? skill.description}</pre>
            <label className="edit-label">
              中文{doc ? '正文' : '说明'}
              <textarea
                autoFocus
                rows={doc ? 12 : 5}
                value={draft}
                onChange={(e) => setDraft(e.target.value)}
              />
            </label>
            <p className="note">译文仅保存在本机，原文变化后自动失效。不会改动 SKILL.md 或 CCS 描述。</p>
          </>
        )}
        {error && (
          <p role="alert" className="warning">
            {error}
          </p>
        )}
      </div>
      <div className="dialog-actions">
        <button className="btn" disabled={busy} onClick={close}>
          取消
        </button>
        <button className="btn primary" disabled={busy || !draft.trim()} onClick={save}>
          保存译文
        </button>
      </div>
    </Modal>
  );
}
export function Inspector({
  skill: s,
  data,
  close,
  start,
  ignore,
  saved,
  control,
}: {
  skill: Skill;
  data: Snapshot;
  close: () => void;
  start: (r: Action) => void;
  ignore: Ignore;
  saved: () => void;
  control: (id: string) => React.ReactNode;
}) {
  const [editor, setEditor] = useState<TranslationField>();
  const [original, setOriginal] = useState(false);
  const [doc, setDoc] = useState<Doc>();
  const [error, setError] = useState('');
  const [docZh, setDocZh] = useState(true);
  const [loading, setLoading] = useState(false);
  const [all, setAll] = useState(false);
  const [gh, setGh] = useState<RepoHealth>();
  const [ghError, setGhError] = useState('');
  const getDoc = async () => {
    setLoading(true);
    setError('');
    try {
      setDoc(await api<Doc>({ op: 'show', keys: [s.key] }));
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => {
    const keydown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !document.querySelector('dialog[open]')) close();
    };
    window.addEventListener('keydown', keydown);
    return () => window.removeEventListener('keydown', keydown);
  }, [close]);
  useEffect(() => {
    let alive = true;
    setGh(undefined);
    setGhError('');
    if (!s.githubOwner || !s.source.includes('/')) return;
    api<RepoHealth>({ op: 'github-repo', source: s.source })
      .then((result) => {
        if (alive) setGh(result);
      })
      .catch((e) => {
        if (alive) setGhError(String(e));
      });
    return () => {
      alive = false;
    };
  }, [s.key, s.source, s.githubOwner]);
  const related = data.skills.filter(
    (other) => other.key !== s.key && other.directory.toLowerCase() === s.directory.toLowerCase(),
  );
  const hidden = data.agents.filter((a) => writable(a) && !s.locations.some((l) => l.agent === a.id));
  return (
    <aside className="inspector" aria-label="技能详情">
      <div className="inspector-top">
        <div className="caption">{s.managed ? '中央库' : s.plugin ? '插件自带' : '外部技能'}</div>
        <SmallButton label="关闭详情" icon={X} onClick={close} />
      </div>
      <div className="inspector-inner">
        <div className="inspector-title">
          <Publisher owner={s.githubOwner} plugin={s.plugin} />
          <div>
            <div className="inspect-name">
              <h2>{s.name}</h2>
              {s.nameZh && (
                <span className="zh-name" lang="zh-CN">
                  {s.nameZh}
                </span>
              )}
              <SmallButton
                icon={PencilLine}
                label={s.nameZh ? '编辑技能中文名' : '添加技能中文名'}
                onClick={() => setEditor('name')}
              />
            </div>
            <small>{s.source}</small>
          </div>
        </div>
        {s.issues.map((msg) => (
          <p className="note caution" key={msg}>
            {msg}
          </p>
        ))}
        <div className="section-heading">
          <h3>技能说明</h3>
          <div className="row-actions">
            {s.zh && (
              <button className="text-btn" onClick={() => setOriginal((v) => !v)}>
                <Languages size={14} />
                {original ? '中文' : '原文'}
              </button>
            )}
            {s.description && (
              <SmallButton icon={PencilLine} label="编辑中文说明" onClick={() => setEditor('description')} />
            )}
          </div>
        </div>
        <p className="description">{(!original && s.zh) || s.description || '没有可用说明'}</p>
        {s.available && (
          <button className="doc-open" disabled={loading} onClick={getDoc}>
            <FileText size={16} />
            {loading ? '正在读取…' : '查看 SKILL.md'}
            <ArrowUpRight size={14} />
          </button>
        )}
        {error && (
          <p role="alert" className="warning">
            {error}
          </p>
        )}
        <hr />
        <div className="section-heading">
          <h3>{s.managed ? 'Agent 部署' : '发现位置'}</h3>
          {s.managed && s.available && (
            <button className="text-btn" onClick={() => start({ op: 'enable', keys: [s.key] })}>
              <Plus size={14} />
              部署
            </button>
          )}
        </div>
        {s.locations.map((l) => (
          <div key={l.path} className="location">
            <div className="spread">
              <span className="inline-agent">
                <AgentMark id={l.agent} />
                {agentName(data.agents, l.agent)}
              </span>
              {s.managed && s.available && control(l.agent)}
            </div>
            <small title={l.path}>
              {l.mode === 'link' ? <Link2 size={13} /> : null}
              {{ link: '链接', folder: '独立目录', copy: '复制' }[l.mode]} · {statuses[l.status]}
            </small>
            {s.managed && (
              <small
                title={l.estimated ? '来自当前链接或副本的创建时间，并非首次部署时间' : '本工具记录的部署时间'}
              >
                {l.estimated ? '位置创建于（估算）' : '部署于'} {readable(l.deployed)}
              </small>
            )}
            {!s.managed && <code>{l.path}</code>}
          </div>
        ))}
        {!s.locations.length && <p className="muted">未部署到独立 Agent 目录</p>}
        {s.managed && s.available && hidden.length > 0 && (
          <>
            <button className="disclosure" aria-expanded={all} onClick={() => setAll(!all)}>
              <ChevronRight size={14} />
              {all ? '收起' : '显示'}其余 {hidden.length} 个 Agent
            </button>
            {all &&
              hidden.map((a) => (
                <div key={a.id} className="location spread">
                  <span className="inline-agent">
                    <AgentMark id={a.id} />
                    {a.name}
                  </span>
                  {control(a.id)}
                </div>
              ))}
          </>
        )}
        {!s.managed && (
          <div className="external-actions">
            {s.ignored ? (
              <button className="btn" onClick={() => ignore([s.key], false, true)}>
                恢复显示
              </button>
            ) : (
              <>
                {!s.plugin && s.available && (
                  <button className="btn primary" onClick={() => start({ op: 'import', keys: [s.key] })}>
                    <FolderInput size={15} />
                    导入中央库
                  </button>
                )}
                <button className="btn" onClick={() => ignore([s.key])}>
                  忽略此项
                </button>
                <button className="text-btn" onClick={() => ignore([s.key], true)}>
                  忽略整个来源目录
                </button>
              </>
            )}
          </div>
        )}
        <hr />
        {s.managed && (
          <>
            <div className="spread detail-time">
              <span>安装时间</span>
              {readable(s.installed)}
            </div>
            <div className="spread detail-time">
              <span>更新时间</span>
              {readable(s.updated)}
            </div>
          </>
        )}
        {s.githubOwner && s.source.includes('/') && (
          <>
            <h3>GitHub 仓库</h3>
            {gh ? (
              <>
                <div className="spread detail-time">
                  <span>Star / Fork</span>
                  <span>
                    ★ {gh.stars.toLocaleString()} · {gh.forks.toLocaleString()}
                  </span>
                </div>
                <div className="spread detail-time">
                  <span>最近推送</span>
                  {readable(gh.pushed)}
                </div>
                {gh.archived && <p className="note">仓库已归档，可能不再维护。</p>}
                {s.marketInstalls != null &&
                  s.marketInstalls >= 10000 &&
                  s.marketInstalls > Math.max(1, gh.stars) * 200 && (
                    <p className="note">安装量相对 GitHub Star 异常偏高，建议核实来源。</p>
                  )}
                {gh.warning && <p className="note">{gh.warning}</p>}
              </>
            ) : ghError ? (
              <p className="note muted">无法读取 GitHub 仓库信息：{ghError}</p>
            ) : (
              <p className="note muted">正在读取 GitHub 仓库信息…</p>
            )}
          </>
        )}
        <h3>{s.managed ? '中央库路径' : '实际来源'}</h3>
        <PathLine value={s.path} />
        {s.managed && (
          <div className="external-actions">
            <button className="btn danger" onClick={() => start({ op: 'remove', keys: [s.key] })}>
              <Trash2 size={15} />
              从技能库移除
            </button>
          </div>
        )}
        {!!related.length && (
          <details>
            <summary>另有 {related.length} 个同名位置</summary>
            {related.map((r) => (
              <div key={r.key}>
                <small>{r.managed ? '中央库' : r.source}</small>
                <PathLine value={r.path} />
              </div>
            ))}
          </details>
        )}
      </div>
      {doc && !editor && (
        <Modal title={s.name} onClose={() => setDoc(undefined)} wide>
          <div className="dialog-content">
            <div className="spread">
              <span className="muted">{docZh && doc.bodyZh ? '本地译文' : 'SKILL.md 原文'}</span>
              <div className="row-actions">
                {doc.bodyZh && (
                  <button className="text-btn" onClick={() => setDocZh(!docZh)}>
                    {docZh ? '查看原文' : '查看中文'}
                  </button>
                )}
                <button className="text-btn" onClick={() => setEditor('body')}>
                  <PencilLine size={14} />
                  编辑正文译文
                </button>
              </div>
            </div>
            <pre className="md">{(docZh && doc.bodyZh) || doc.body}</pre>
          </div>
        </Modal>
      )}
      {editor && (
        <Translation
          field={editor}
          skill={s}
          doc={editor === 'body' ? doc : undefined}
          close={() => setEditor(undefined)}
          saved={() => {
            if (editor === 'body') void getDoc();
            setEditor(undefined);
            setOriginal(false);
            saved();
          }}
        />
      )}
    </aside>
  );
}
