import { useRef, useState, type ReactNode } from 'react';
import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronDown,
  ChevronUp,
  CircleAlert,
  Ellipsis,
  GripVertical,
  GitFork,
  HardDrive,
  Link2,
  LoaderCircle,
  LockKeyhole,
  RefreshCw,
  TriangleAlert,
} from 'lucide-react';
import {
  agentName,
  compactDate,
  readable,
  deployment,
  deploymentCount,
  type Agent,
  type Skill,
  type Snapshot,
} from './api';
import { AgentMark, Publisher } from './Identity';
import { Modal, SmallButton } from './Controls';
import { defaults, orderedAgents, slotFor, type Layout, type Slot } from './deploymentModel';

export const sortTitles = {
  name: '技能名称',
  source: '来源',
  locations: '部署数量',
  installed: '安装时间',
  deployed: '部署时间',
  recentHeat: '近期热度',
  githubStars: 'GitHub Star',
  marketInstalls: '市场安装量',
  updated: '更新时间',
  translation: '翻译状态',
};
export type Sort = keyof typeof sortTitles;
export type Metric = Exclude<Sort, 'name'>;
const compactCount = new Intl.NumberFormat('zh-CN', { notation: 'compact', maximumFractionDigits: 1 });

export function ColumnSettings({
  data,
  layout,
  save,
  close,
}: {
  data: Snapshot;
  layout: Layout;
  save: (l: Layout) => void;
  close: () => void;
}) {
  const [draft, setDraft] = useState(layout);
  const [drag, setDrag] = useState('');
  const agents = orderedAgents(data, draft);
  const move = (id: string, to: number) => {
    const order = agents.map((a) => a.id);
    const from = order.indexOf(id);
    if (from < 0 || from === to || to < 0 || to >= agents.length) return;
    order.splice(from, 1);
    order.splice(to, 0, id);
    setDraft({ ...draft, order });
  };
  return (
    <Modal title="自定义 Agent 列" onClose={close}>
      <div className="dialog-content columns-dialog">
        <p className="muted">勾选要显示的应用，拖动或用箭头排序。隐藏列不会停用技能。</p>
        <div className="spread">
          <button className="text-btn" onClick={() => setDraft(defaults(data))}>
            恢复常用列
          </button>
          <button className="text-btn" onClick={() => setDraft({ ...draft, hidden: [] })}>
            显示全部
          </button>
        </div>
        {agents.map((a, i) => (
          <div
            key={a.id}
            className={'col-config' + (drag === a.id ? ' dragging' : '')}
            onDragOver={(e) => {
              if (drag) e.preventDefault();
            }}
            onDrop={(e) => {
              e.preventDefault();
              move(drag, i);
              setDrag('');
            }}
          >
            <span
              draggable
              className="grip"
              title="拖动排序"
              onDragStart={(e) => {
                e.dataTransfer.setData('text/plain', a.id);
                setDrag(a.id);
              }}
              onDragEnd={() => setDrag('')}
            >
              <GripVertical size={16} />
            </span>
            <label>
              <input
                type="checkbox"
                checked={!draft.hidden.includes(a.id)}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    hidden: e.target.checked
                      ? draft.hidden.filter((id) => id !== a.id)
                      : [...draft.hidden, a.id],
                  })
                }
              />
              <AgentMark id={a.id} />
              {a.name}
            </label>
            <SmallButton
              label={'上移 ' + a.name}
              icon={ChevronUp}
              disabled={!i}
              onClick={() => move(a.id, i - 1)}
            />
            <SmallButton
              label={'下移 ' + a.name}
              icon={ChevronDown}
              disabled={i === agents.length - 1}
              onClick={() => move(a.id, i + 1)}
            />
          </div>
        ))}
      </div>
      <div className="dialog-actions">
        <button className="btn" onClick={close}>
          取消
        </button>
        <button
          className="btn primary"
          disabled={agents.every((a) => draft.hidden.includes(a.id))}
          onClick={() => save(draft)}
        >
          保存列设置
        </button>
      </div>
    </Modal>
  );
}

function AgentCell({
  s,
  a,
  slot,
  busy,
  toggle,
}: {
  s: Skill;
  a: Agent;
  slot: Slot;
  busy: boolean;
  toggle: () => void;
}) {
  const name = `${s.name} · ${a.name}`;
  const hint = `${a.name} · ${slot.label}`;
  const Icon = {
    blocked: TriangleAlert,
    external: LockKeyhole,
    shared: Link2,
    repair: CircleAlert,
    sync: RefreshCw,
    on: Check,
    off: Check,
  }[slot.kind];
  return (
    <td className={'cell ' + slot.kind} onClick={(e) => e.stopPropagation()}>
      {busy ? (
        <span className="cell-hit" role="status" aria-label={name + ' 操作中'}>
          <LoaderCircle size={16} className="spin" />
        </span>
      ) : slot.kind === 'on' || slot.kind === 'off' ? (
        <label className="cell-hit" title={hint}>
          <input
            type="checkbox"
            aria-label={name}
            aria-description={slot.label}
            checked={slot.actual}
            onChange={toggle}
          />
          <Check aria-hidden size={13} />
        </label>
      ) : (
        <button className="cell-hit" title={hint} aria-label={name + ' · ' + slot.label} onClick={toggle}>
          <Icon size={16} />
        </button>
      )}
    </td>
  );
}

type Props = {
  data: Snapshot;
  rows: Skill[];
  library: boolean;
  issues: boolean;
  columns: Agent[];
  agent: string;
  setAgent: (id: string) => void;
  external: Map<string, Skill>;
  selected: string[];
  select: (ids: string[]) => void;
  inspect: (s: Skill) => void;
  open: string;
  busy: string;
  toggle: (s: Skill, a: Agent, slot: Slot) => void;
  sort: Sort;
  dir: number;
  secondary: Metric;
  sortBy: (key: Sort) => void;
  chooseMetric: (slot: 'primary' | 'secondary', metric: Metric) => void;
  toggleDir: () => void;
  source: (s: Skill) => void;
  menu: (s: Skill) => void;
  empty: ReactNode;
};
export function Matrix({
  data,
  rows,
  library,
  issues,
  columns,
  agent,
  setAgent,
  external,
  selected,
  select,
  inspect,
  open,
  busy,
  toggle,
  sort,
  dir,
  secondary,
  sortBy,
  chooseMetric,
  toggleDir,
  source,
  menu,
  empty,
}: Props) {
  const [hover, setHover] = useState('');
  const [scrolled, setScrolled] = useState(false);
  const anchor = useRef('');
  const all = rows.length > 0 && selected.length === rows.length;
  const range = (s: Skill, index: number, extend: boolean) => {
    const from = rows.findIndex((row) => row.key === anchor.current);
    const keys = new Set(selected);
    const on = !keys.has(s.key);
    const group = extend && from !== -1 ? rows.slice(Math.min(index, from), Math.max(index, from) + 1) : [s];
    for (const row of group) {
      if (on) keys.add(row.key);
      else keys.delete(row.key);
    }
    anchor.current = s.key;
    select(Array.from(keys));
  };
  const header = (id: Sort, caption: string, css: string) => (
    <th
      className={css}
      scope="col"
      aria-sort={sort === id ? (dir === 1 ? 'ascending' : 'descending') : undefined}
    >
      <button aria-description="可排序" onClick={() => sortBy(id)}>
        {caption}
        {sort === id && (dir === 1 ? <ArrowUp size={13} /> : <ArrowDown size={13} />)}
      </button>
    </th>
  );
  const colIds = new Set(columns.map((c) => c.id));
  const metric = (sort === 'name' ? 'installed' : sort) as Metric;
  const metricOptions = (Object.entries(sortTitles) as [Sort, string][]).filter(
    ([id]) => id !== 'name',
  ) as [Metric, string][];
  const metricInfo = (s: Skill, m: Metric) => {
    const event = deployment(s, agent);
    const value = m === 'deployed' ? (event?.deployed ?? 0) : m === 'updated' ? s.updated : s.installed;
    const stamp = compactDate(value, data.scanned);
    const num = (n: number) => compactCount.format(n);
    const missing = (unknown: string) =>
      s.githubOwner ? unknown : s.source === '本地导入' ? '本地' : '—';
    if (m === 'recentHeat')
      return {
        title:
          s.recentInstalls != null
            ? `最近 4 周新增安装量 ${s.recentInstalls.toLocaleString()}` +
              (s.recentGrowth != null
                ? `，本周较前 4 周平均 ${s.recentGrowth >= 0 ? '+' : ''}${Math.round(s.recentGrowth * 100)}%`
                : '')
            : s.githubOwner
              ? '不在 skills.sh 总榜内，无法计算最近 4 周新增量'
              : s.source === '本地导入'
                ? '本地导入，没有市场来源'
                : '不属于 skills.sh 市场来源',
        content:
          s.recentInstalls != null ? num(s.recentInstalls) : missing('未上榜'),
      };
    if (m === 'githubStars')
      return {
        title:
          s.githubStars != null
            ? `来源仓库 GitHub Star ${s.githubStars.toLocaleString()}（仓库级累计值，不代表最近热度）`
            : s.githubOwner
              ? '尚未读取该仓库的 GitHub Star'
              : s.source === '本地导入'
                ? '本地导入，没有市场来源'
                : '不属于 GitHub 来源',
        content: s.githubStars != null ? `★ ${num(s.githubStars)}` : missing('未查到'),
      };
    if (m === 'marketInstalls')
      return {
        title:
          s.marketInstalls != null
            ? `skills.sh 安装量 ${s.marketInstalls.toLocaleString()}`
            : s.githubOwner
              ? 'skills.sh 搜索未返回该来源的技能，不代表安装量为 0'
              : s.source === '本地导入'
                ? '本地导入，没有市场来源'
                : '不属于 skills.sh 市场来源',
        content: s.marketInstalls != null ? num(s.marketInstalls) : missing('未查到'),
      };
    if (m === 'source') return { title: s.source, content: s.source };
    if (m === 'locations')
      return { title: '实际独立部署的 Agent 数量', content: deploymentCount(s) + ' 个' };
    if (m === 'translation')
      return {
        title: '中文说明',
        content: s.zh
          ? '已有译文'
          : /[一-龥]/.test(s.description.slice(0, 12))
            ? '原生中文'
            : '待翻译',
      };
    if (m === 'deployed')
      return {
        title: (event?.estimated ? '位置创建时间估算：' : '') + readable(value),
        content: event ? (event.estimated ? '≈ ' : '') + stamp : '—',
      };
    return { title: readable(value), content: stamp };
  };
  return (
    <div
      className={'table-area' + (scrolled ? ' scrolled' : '')}
      role="region"
      aria-label={library ? '技能部署矩阵' : '技能清单'}
      tabIndex={0}
      onScroll={(e) => setScrolled(e.currentTarget.scrollLeft > 0)}
      onMouseLeave={() => setHover('')}
    >
      <table
        className={'matrix' + (library ? '' : ' listing')}
        style={{
          minWidth: library
            ? 'calc(var(--summary-min) + ' + columns.length + ' * var(--agent-size) + 112px)'
            : 540,
        }}
      >
        <caption className="sr-only">
          按{sortTitles[sort]}
          {dir === 1 ? '升序' : '降序'}排列，点击应用图标可筛选该应用已部署的技能。
        </caption>
        <colgroup>
          <col className="choose-col" />
          <col className="info-col" />
          {library ? (
            <>
              <col className="when-col" />
              <col className="when-col" />
              {columns.map((a) => (
                <col
                  key={a.id}
                  className={'agent-col' + (hover === a.id || agent === a.id ? ' highlighted' : '')}
                />
              ))}
            </>
          ) : (
            <col className="where-col" />
          )}
          <col className="actions-col" />
        </colgroup>
        <thead>
          <tr>
            <th className="choose" scope="col">
              {!issues && (
                <label>
                  <input
                    type="checkbox"
                    disabled={!rows.length}
                    checked={all}
                    ref={(el) => {
                      if (el) el.indeterminate = !!selected.length && !all;
                    }}
                    aria-label="全选当前结果"
                    onChange={() => {
                      anchor.current = '';
                      select(all ? [] : rows.map((s) => s.key));
                    }}
                  />
                </label>
              )}
            </th>
            {header('name', issues ? '技能与检查结果' : '技能', 'info')}
            {library ? (
              <>
                <th
                  className="when"
                  scope="col"
                  aria-sort={sort === metric ? (dir === 1 ? 'ascending' : 'descending') : undefined}
                >
                  <div className="metric-head">
                    <label className="metric-pick" title="选择排序指标">
                      <span>{sortTitles[metric]}</span>
                      <ChevronDown size={12} aria-hidden />
                      <select
                        aria-label="选择排序指标"
                        value={metric}
                        onChange={(e) => chooseMetric('primary', e.target.value as Metric)}
                      >
                        {metricOptions.map(([id, label]) => (
                          <option key={id} value={id}>
                            {label}
                          </option>
                        ))}
                      </select>
                    </label>
                    {sort === metric && (
                      <button
                        type="button"
                        className="metric-dir"
                        title={dir === 1 ? '当前升序，点击切降序' : '当前降序，点击切升序'}
                        aria-label={dir === 1 ? '当前升序，点击切降序' : '当前降序，点击切升序'}
                        onClick={toggleDir}
                      >
                        {dir === 1 ? <ArrowUp size={13} /> : <ArrowDown size={13} />}
                      </button>
                    )}
                  </div>
                </th>
                <th className="when secondary-when" scope="col">
                  <div className="metric-head">
                    <label
                      className="metric-pick"
                      title="选择对照指标（仅显示，不参与排序）"
                    >
                      <span>{sortTitles[secondary]}</span>
                      <ChevronDown size={12} aria-hidden />
                      <select
                        aria-label="选择对照指标"
                        value={secondary}
                        onChange={(e) => chooseMetric('secondary', e.target.value as Metric)}
                      >
                        {metricOptions.map(([id, label]) => (
                          <option key={id} value={id} disabled={id === metric}>
                            {label}
                          </option>
                        ))}
                      </select>
                    </label>
                  </div>
                </th>
                {columns.map((a) => {
                  const count = data.skills.filter(
                    (s) => s.managed && s.locations.some((l) => l.agent === a.id && l.status !== 'broken'),
                  ).length;
                  return (
                    <th
                      key={a.id}
                      scope="col"
                      className="app-heading"
                      onMouseEnter={() => setHover(a.id)}
                      onMouseLeave={() => setHover('')}
                    >
                      <button
                        title={`${a.name} · 已部署 ${count} 个\n${a.root}\n点击${agent === a.id ? '取消筛选' : '只看此应用'}`}
                        aria-label={`${a.name} 已部署 ${count} 个`}
                        aria-pressed={agent === a.id}
                        onClick={() => setAgent(agent === a.id ? '' : a.id)}
                      >
                        <AgentMark id={a.id} />
                        <span>{count}</span>
                      </button>
                    </th>
                  );
                })}
              </>
            ) : (
              header('locations', '所在位置', 'where')
            )}
            <th scope="col" className="actions">
              <span className="sr-only">操作</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map((s, i) => {
            const picked = selected.includes(s.key);
            const primaryInfo = metricInfo(s, metric);
            const secondaryInfo = metricInfo(s, secondary);
            const hidden = s.locations.filter((l) => !colIds.has(l.agent) && l.status !== 'broken');
            const description = issues
              ? s.issues.join('；')
              : s.zh || s.description || s.issues[0] || '暂无说明';
            return (
              <tr
                key={s.key}
                className={`${s.key === open ? 'focused' : ''} ${picked ? 'selected' : ''}`}
                onClick={() => inspect(s)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  menu(s);
                }}
                onMouseOver={(e) => {
                  const index = (e.target as HTMLElement).closest('td')?.cellIndex;
                  setHover(index === undefined ? '' : (columns[index - 4]?.id ?? ''));
                }}
              >
                <td className="choose" onClick={(e) => e.stopPropagation()}>
                  {!issues && (
                    <label title="按住 Shift 连选">
                      <input
                        aria-label={'选择 ' + s.name}
                        checked={picked}
                        type="checkbox"
                        onChange={(e) => range(s, i, (e.nativeEvent as MouseEvent).shiftKey)}
                      />
                    </label>
                  )}
                </td>
                <th scope="row" className="info">
                  <div className="identity">
                    <Publisher owner={s.githubOwner} plugin={s.plugin} />
                    <div className="identity-copy">
                      <div className="identity-title">
                        <button
                          title={s.directory}
                          className="skill-name"
                          aria-expanded={open === s.key}
                          onClick={(e) => {
                            e.stopPropagation();
                            inspect(s);
                          }}
                        >
                          {s.name}
                        </button>
                        {s.nameZh && (
                          <span className="zh-name" title={s.nameZh} lang="zh-CN">
                            {s.nameZh}
                          </span>
                        )}
                        {s.issues.length > 0 && (
                          <CircleAlert className="alert-icon" size={15} aria-label="有问题" />
                        )}
                        <button
                          className="origin"
                          title={'只看来源：' + s.source}
                          onClick={(e) => {
                            e.stopPropagation();
                            source(s);
                          }}
                        >
                          {s.githubOwner ? <GitFork size={12} /> : <HardDrive size={12} />}
                          <span>{s.source}</span>
                        </button>
                        {library && hidden.length > 0 && (
                          <span
                            className="extra"
                            title={hidden.map((l) => agentName(data.agents, l.agent)).join('、')}
                          >
                            另 {hidden.length} 个应用
                          </span>
                        )}
                      </div>
                      <span className={'summary' + (issues ? ' warning' : '')} title={description}>
                        {description}
                      </span>
                    </div>
                  </div>
                </th>
                {library ? (
                  <>
                    <td className="when" title={primaryInfo.title}>
                      {primaryInfo.content}
                    </td>
                    <td className="when secondary-when" title={secondaryInfo.title}>
                      {secondaryInfo.content}
                    </td>
                    {!s.available && columns.length ? (
                      <td className="unavailable" colSpan={columns.length}>
                        <span title="中央副本不可用，查看详情">
                          <TriangleAlert size={15} />
                          {columns.length > 2 && '中央副本不可用'}
                        </span>
                      </td>
                    ) : (
                      columns.map((a) => {
                        const slot = slotFor(s, a, external);
                        return (
                          <AgentCell
                            key={a.id}
                            s={s}
                            a={a}
                            slot={slot}
                            busy={busy === s.key + '|' + a.id}
                            toggle={() => toggle(s, a, slot)}
                          />
                        );
                      })
                    )}
                  </>
                ) : (
                  <td className="where">
                    <div>
                      {s.locations.map((l) => (
                        <span key={l.path} title={l.path}>
                          <AgentMark id={l.agent} />
                          {agentName(data.agents, l.agent)}
                        </span>
                      ))}
                      {!s.locations.length && '中央库'}
                    </div>
                  </td>
                )}
                <td className="actions" onClick={(e) => e.stopPropagation()}>
                  <SmallButton label={s.name + ' 的更多操作'} icon={Ellipsis} onClick={() => menu(s)} />
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {!rows.length && empty}
    </div>
  );
}
