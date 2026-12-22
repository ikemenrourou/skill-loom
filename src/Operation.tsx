import { useEffect, useState } from 'react';
import { Check, CircleAlert, Info, LoaderCircle } from 'lucide-react';
import {
  actions,
  agentName,
  api,
  methods,
  writable,
  type Action,
  type Method,
  type Preview,
  type Report,
  type Snapshot,
} from './api';
import { AgentMark, Choice, Modal } from './Controls';

export default function Operation({
  initial,
  data,
  close,
  refresh,
}: {
  initial: Action;
  data: Snapshot;
  close: () => void;
  refresh: () => void;
}) {
  const [request, setRequest] = useState<Action>({ ...initial, mode: data.mode });
  const { op, keys, agents = [], mode } = request;
  const [preview, setPreview] = useState<Preview>();
  const [report, setReport] = useState<Report>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const choose = (op === 'enable' || op === 'disable') && !initial.agents;
  const enabled = preview?.items.filter((i) => !i.skip).length ?? 0;
  const title = actions[op];
  const runPreview = async () => {
    setBusy(true);
    setError('');
    try {
      setPreview(await api<Preview>(request));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  useEffect(() => {
    if (!choose) void runPreview();
  }, []);
  const apply = async () => {
    if (!preview || busy) return;
    setBusy(true);
    setError('');
    try {
      const result = await api<Report>({ ...request, token: preview.token, apply: true });
      setReport(result);
      refresh();
    } catch (e) {
      setError(String(e));
      setPreview(undefined);
    } finally {
      setBusy(false);
    }
  };
  const selected = data.skills.filter((s) => keys.includes(s.key));
  return (
    <Modal
      title={
        report
          ? `${title}结果`
          : preview
            ? `确认${title}`
            : op === 'resync'
              ? title
              : `${title}${op === 'install' ? '技能' : ` ${keys.length} 项`}`
      }
      onClose={close}
      busy={busy}
    >
      <div className="dialog-content">
        {report ? (
          <>
            <p className="lead">
              完成 {report.done} 项，跳过 {report.skipped} 项，失败 {report.failed} 项
            </p>
            {report.results.map((r, i) => (
              <div key={i} className="plan-row">
                <strong>
                  {r.dir} {r.agent && `· ${agentName(data.agents, r.agent)}`}
                </strong>
                <span className={r.error ? 'warning' : r.skipped ? 'muted' : 'ok'}>
                  {r.error ||
                    r.skipped ||
                    (
                      {
                        link: '已链接',
                        copy: '已复制',
                        installed: '已安装到中央库',
                        removed: '已移除，原文件已备份',
                        updated: '已备份并更新',
                        shared: '已共用已有部署',
                        preserved: '已解除关联，文件保留',
                        disabled: '已停用',
                      } as Record<string, string>
                    )[r.detail?.actual ?? '']}
                </span>
              </div>
            ))}
            {report.done > 0 && (
              <p className="note">
                {op === 'install'
                  ? '安装完成。回到技能库，选择 Agent 后再部署。'
                  : `变更记录及备份位于 ${data.stateDir}\\backups。部分 Agent 需重启才会刷新技能。`}
              </p>
            )}
          </>
        ) : preview ? (
          <>
            <p className="lead">
              将执行 {enabled} 项，跳过 {preview.items.length - enabled} 项
            </p>
            {op === 'remove' && (
              <p className="note caution">
                <CircleAlert size={16} />
                将移除主库记录和受管链接/副本，先移入备份目录，外部同名文件不动。此操作会改变 CCS 的技能库。
              </p>
            )}
            {op.startsWith('pack-') && (
              <p className="note">
                <Info size={16} />
                {request.source} · 原有部署保持不变。只有本包新增、未被改动且没有其他包使用的位置才会撤回。
              </p>
            )}
            {op === 'update' && (
              <p className="note caution">
                <CircleAlert size={16} />
                将替换技能文件。请确认信任上游内容，期间不要在 CC Switch 中操作同一技能。
              </p>
            )}
            {op === 'install' && (
              <p className="note caution">
                <CircleAlert size={16} />
                来源：{request.source}。第三方技能可能包含脚本，请确认信任该仓库。
              </p>
            )}
            {preview.items.map((p, i) => (
              <div className="plan-row" key={i}>
                <strong>
                  {p.dir}
                  {p.agent && ` · ${agentName(data.agents, p.agent)}`}
                </strong>
                <span className={p.skip ? 'warning' : ''}>
                  {p.skip ? '跳过：' : ''}
                  {p.note}
                </span>
                {!p.skip && <code>{p.dst}</code>}
              </div>
            ))}
            {preview.items.length === 0 && (
              <p className="muted">
                {op === 'resync' ? '所有受管位置的部署状态已经一致。' : '没有需要更新的受管副本。'}
              </p>
            )}
            {op === 'disable' && (
              <p className="note">
                <Info size={16} />
                只停用所选位置，共享目录或插件仍可能提供同名技能。
              </p>
            )}
          </>
        ) : choose ? (
          <>
            <p className="lead">{op === 'enable' ? '部署到哪些 Agent？' : '在哪些 Agent 中停用？'}</p>
            <div className="agent-grid">
              {data.agents.filter(writable).map((a) => {
                const checked = agents.includes(a.id);
                const disabled =
                  op === 'disable' &&
                  !selected.some((s) => s.enabled.includes(a.id) || s.locations.some((l) => l.agent === a.id));
                return (
                  <label key={a.id}>
                    <input
                      type="checkbox"
                      checked={checked}
                      disabled={disabled}
                      onChange={() =>
                        setRequest({
                          ...request,
                          agents: checked ? agents.filter((id) => id !== a.id) : [...agents, a.id],
                        })
                      }
                    />
                    <AgentMark id={a.id} />
                    {a.name}
                  </label>
                );
              })}
            </div>
            {op === 'enable' && (
              <div className="spread">
                <span>部署方式</span>
                <Choice
                  label="部署方式"
                  value={mode!}
                  onChange={(v) => setRequest({ ...request, mode: v as Method })}
                  options={Object.entries(methods)}
                />
              </div>
            )}
            <p className="note">本次只更改勾选的位置，其余位置保持原样。已有的外部同名目录会跳过。</p>
          </>
        ) : null}
        {error && (
          <p role="alert" className="warning">
            {error}
          </p>
        )}
        {busy && (
          <p className="note" role="status">
            <LoaderCircle size={16} className="spin" />
            {preview
              ? op === 'install'
                ? '正在下载并检查技能文件…'
                : '正在应用变更…'
              : '正在核对路径和文件内容…'}
          </p>
        )}
      </div>
      <div className="dialog-actions">
        {!report && choose && preview && (
          <button className="btn back" disabled={busy} onClick={() => setPreview(undefined)}>
            修改选择
          </button>
        )}
        {!report && (
          <button className="btn" disabled={busy} onClick={close}>
            取消
          </button>
        )}
        {report ? (
          <button className="btn primary" onClick={close}>
            <Check size={16} />
            完成
          </button>
        ) : preview ? (
          <button className="btn primary" onClick={apply} disabled={busy || !enabled}>
            确认{title}
            {enabled ? ` ${enabled} 项` : ''}
          </button>
        ) : (
          <button className="btn primary" disabled={busy || (choose && !agents.length)} onClick={runPreview}>
            {error ? '重新预览' : '预览变更'}
          </button>
        )}
      </div>
    </Modal>
  );
}
