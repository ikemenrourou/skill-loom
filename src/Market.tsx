import { useEffect, useState } from 'react';
import {
  ArrowDownToLine,
  Check,
  ChevronRight,
  CircleAlert,
  Download,
  ExternalLink,
  Languages,
  LoaderCircle,
  RefreshCw,
  Search,
  X,
} from 'lucide-react';
import { api, readable, type Snapshot, type Hit, type Action } from './api';
import { Modal, SmallButton } from './Controls';
import { Publisher } from './Identity';

const views = {
  weeks: '近期热门',
  rising: '飙升榜',
  github: 'GitHub 新星',
  repos: '热门仓库',
  all: '总安装榜',
};
type View = keyof typeof views;
type Row = Hit & {
  change?: number | null;
  recent4?: number | null;
  lastWeek?: number | null;
  growth?: number | null;
  weekly?: number[] | null;
};
type Board = { items: Row[]; fetched: number; sample: number; warning?: string };
type Repository = { source: string; skills: Row[]; count: number };
type GhRepo = {
  source: string;
  name: string;
  description: string;
  stars: number;
  forks: number;
  created: number;
  pushed: number;
  archived: boolean;
  topics: string[];
  velocity: number;
  ageDays: number;
  descriptionZh?: string;
  warning?: string;
};
type GhBoard = { items: GhRepo[]; fetched: number; cached?: boolean; warning?: string };
type GhSkill = { skillId: string; name: string; description: string; folder: string };
const compact = new Intl.NumberFormat('zh-CN', { notation: 'compact', maximumFractionDigits: 1 });
const fmtDate = (ts: number) =>
  ts > 0
    ? new Date(ts * 1000).toLocaleDateString('zh-CN', { year: 'numeric', month: '2-digit', day: '2-digit' })
    : '未知';
function Spark({ weeks }: { weeks?: number[] | null }) {
  if (!weeks?.length) return null;
  const max = Math.max(...weeks, 1);
  return (
    <span className="spark" aria-hidden="true" title="最近 8 周安装量">
      {weeks.map((v, i) => (
        <i
          key={i}
          className={i === weeks.length - 1 ? 'last' : undefined}
          style={{ height: `${Math.max(2, Math.round((v / max) * 100))}%` }}
        />
      ))}
    </span>
  );
}
function reposFor(items: Row[]) {
  const map = new Map<string, Repository>();
  for (const hit of items) {
    const repo = map.get(hit.source) ?? { source: hit.source, skills: [], count: 0 };
    repo.skills.push(hit);
    repo.count += hit.installs;
    map.set(hit.source, repo);
  }
  return [...map.values()].sort((a, b) => b.count - a.count);
}
export function Market({
  data,
  start,
  goLibrary,
  loaded,
}: {
  data: Snapshot;
  start: (r: Action) => void;
  goLibrary: (q: string) => void;
  loaded: () => void;
}) {
  const [query, setQuery] = useState('');
  const [term, setTerm] = useState('');
  const [view, setView] = useState<View>('weeks');
  const [board, setBoard] = useState<Board>();
  const [ghBoard, setGhBoard] = useState<GhBoard>();
  const [ghRepo, setGhRepo] = useState<GhRepo>();
  const [ghSkills, setGhSkills] = useState<GhSkill[]>();
  const [ghBusy, setGhBusy] = useState(false);
  const [ghError, setGhError] = useState('');
  const [zh, setZh] = useState(() => {
    try {
      return localStorage.getItem('market-zh') !== 'off';
    } catch {
      return true;
    }
  });
  const toggleZh = () => {
    const next = !zh;
    setZh(next);
    try {
      localStorage.setItem('market-zh', next ? 'on' : 'off');
    } catch {
      // preference is optional
    }
  };
  const [revision, setRevision] = useState(0);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState('');
  const [limit, setLimit] = useState(24);
  const [repo, setRepo] = useState<Repository>();
  const [picked, setPicked] = useState<string[]>([]);
  const [force, setForce] = useState(false);
  useEffect(() => {
    let alive = true;
    setBusy(true);
    setError('');
    setLimit(24);
    setBoard(undefined);
    setGhBoard(undefined);
    (async () => {
      try {
        if (term) {
          const items = await api<Row[]>({ op: 'search', query: term });
          if (alive) setBoard({ items, fetched: 0, sample: items.length });
        } else if (view === 'github') {
          const result = await api<GhBoard>({ op: 'github-board', query: force ? 'refresh' : '' });
          if (alive) setGhBoard(result);
        } else {
          const result = await api<Board>({
            op: 'board',
            scope: view === 'repos' ? 'weeks' : view,
            query: force ? 'refresh' : '',
          });
          if (!alive) return;
          setBoard(result);
          if (['all', 'weeks', 'repos', 'rising'].includes(view)) loaded();
        }
      } catch (e) {
        if (alive) setError(String(e));
      } finally {
        if (alive) setBusy(false);
      }
    })();
    return () => {
      alive = false;
    };
  }, [view, term, revision]);
  const groups = !term && view === 'repos';
  const githubView = !term && view === 'github';
  const entries = board?.items ?? [];
  const repos = groups ? reposFor(entries) : [];
  const local = (hit: Row) =>
    data.skills.find((s) => s.managed && s.directory.toLowerCase() === hit.skillId.toLowerCase());
  const install = (source: string, keys: string[]) => {
    setRepo(undefined);
    start({ op: 'install', source, keys });
  };
  const openGithub = async (repoInfo: GhRepo) => {
    setGhRepo(repoInfo);
    setGhSkills(undefined);
    setGhError('');
    setGhBusy(true);
    try {
      const result = await api<{ items: GhSkill[] }>({ op: 'github-skills', source: repoInfo.source });
      setGhSkills(result.items);
    } catch (e) {
      setGhError(String(e));
    } finally {
      setGhBusy(false);
    }
  };
  const meta = githubView ? ghBoard : board;
  const selectView = (v: View) => {
    setForce(false);
    setQuery('');
    setTerm('');
    setView(v);
  };
  const retry = () => {
    setForce(true);
    setRevision((n) => n + 1);
  };
  const valid = repo?.skills.filter((h) => !local(h)).map((h) => h.skillId) ?? [];
  const count = githubView ? (ghBoard?.items.length ?? 0) : groups ? repos.length : entries.length;
  const descriptions = {
    weeks: '按最近 4 个周数据点的安装量之和排序（约 4 周，不是精确的 30 天下载量）。',
    rising: '本周新增安装量相对前 4 周平均值的增幅；要求本周新增至少 1,000 次，同一仓库最多显示 2 项。',
    github:
      '近 180 天创建、带 skill 线索的 GitHub 仓库，按创建以来的平均 Star/天排序；点击仓库可查看其中的 SKILL.md 技能。不是 GitHub 官方 24 小时趋势。',
    repos: '按最近 4 周新增安装量汇总仓库。只统计上榜项，不代表仓库全部技能。',
    all: '按历史累计安装量排列。',
  };
  const label = (hit: Row) => {
    const s = local(hit);
    return s?.source === hit.source && s.name === hit.name ? s.nameZh : hit.nameZh;
  };
  return (
    <section className="subpage discovery">
      <div className="view-heading">
        <div>
          <h1>技能市场</h1>
          <span>skills.sh · GitHub</span>
        </div>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (query.trim()) {
              setTerm(query.trim());
              setForce(false);
              setRevision((n) => n + 1);
            }
          }}
        >
          <label className="search">
            <Search size={16} />
            <input
              type="search"
              id="search"
              aria-label="搜索技能市场"
              value={query}
              placeholder="搜索技能名称或用途"
              onChange={(e) => {
                setQuery(e.target.value);
                if (!e.target.value) setTerm('');
              }}
            />
          </label>
          <button className="btn primary" disabled={busy || !query.trim()}>
            搜索
          </button>
        </form>
      </div>
      <div className="board-nav" role="group" aria-label="市场榜单">
        {(Object.keys(views) as View[]).map((v) => (
          <button key={v} aria-pressed={!term && v === view} onClick={() => selectView(v)}>
            {views[v]}
          </button>
        ))}
        <div className="board-tools">
          <button
            type="button"
            className="lang-btn"
            aria-pressed={zh}
            title={zh ? '当前显示中文译文，点击切换为原文' : '当前显示原文，点击切换为中文'}
            onClick={toggleZh}
          >
            <Languages size={15} aria-hidden />
            {zh ? '中文' : '原文'}
          </button>
          <SmallButton icon={RefreshCw} label="刷新榜单" busy={busy} onClick={retry} />
        </div>
      </div>
      {term && (
        <div className="chips">
          <button onClick={() => selectView(view)}>
            <X size={14} />“{term}” 的搜索结果
          </button>
        </div>
      )}
      {busy ? (
        <div role="status" className="empty">
          <LoaderCircle className="spin" />
          正在读取{term ? '搜索结果' : views[view]}…
        </div>
      ) : error ? (
        <div className="empty" role="alert">
          <CircleAlert />
          无法加载市场：{error}
          <button className="btn" onClick={retry}>
            重试
          </button>
        </div>
      ) : (
        <>
          {meta?.warning && <p className="banner">更新失败，正在显示上次的数据。{meta.warning}</p>}
          {!term && meta && (
            <div className="board-meta">
              <span>{descriptions[view]}</span>
              <span title={readable(meta.fetched)}>
                {githubView ? `共 ${ghBoard?.items.length ?? 0} 个仓库` : `样本 ${board?.sample ?? 0} 项`} ·{' '}
                {new Date(meta.fetched * 1000).toLocaleTimeString('zh-CN', { hour12: false })}
              </span>
            </div>
          )}
          {!count ? (
            <div className="empty">没有匹配的结果，请换个关键词。</div>
          ) : githubView ? (
            <div className="repo-grid">
              {(ghBoard?.items ?? []).slice(0, limit).map((g) => (
                <button
                  key={g.source}
                  className="repo-entry github-entry"
                  onClick={() => void openGithub(g)}
                  title={g.source}
                >
                  <div>
                    <Publisher owner={g.source.split('/')[0]} />
                    <div>
                      <strong>{g.source}</strong>
                      <small>
                        创建 {fmtDate(g.created)} · 最近推送 {fmtDate(g.pushed)}
                      </small>
                    </div>
                  </div>
                  <p title={g.description}>
                    {(zh && g.descriptionZh) || g.description || '暂无说明'}
                  </p>
                  <div className="spread">
                    <span title={`GitHub Star ${g.stars.toLocaleString()}`}>★ {compact.format(g.stars)}</span>
                    <span title={`按创建 ${g.ageDays} 天计算的平均增长速度`}>
                      ≈ {compact.format(Math.round(g.velocity))} Star/天 <ChevronRight size={14} />
                    </span>
                  </div>
                </button>
              ))}
            </div>
          ) : groups ? (
            <div className="repo-grid">
              {repos.slice(0, limit).map((r) => (
                <button
                  key={r.source}
                  className="repo-entry"
                  onClick={() => {
                    setPicked([]);
                    setRepo(r);
                  }}
                  title={r.source}
                >
                  <div>
                    <Publisher owner={r.source.split('/')[0]} />
                    <div>
                      <strong>{r.source}</strong>
                      <small>{r.skills.length} 个技能上榜</small>
                    </div>
                  </div>
                  <p>
                    {r.skills
                      .slice(0, 7)
                      .map((h) => (zh ? label(h) : '') || h.name)
                      .join('、')}
                  </p>
                  <div className="spread">
                    <span title={'近 4 周新增安装 ' + r.count.toLocaleString() + ' 次'}>
                      <Download size={14} />
                      {compact.format(r.count)}
                    </span>
                    <span>
                      挑选技能 <ChevronRight size={14} />
                    </span>
                  </div>
                </button>
              ))}
            </div>
          ) : (
            <div className="ranking">
              {entries.slice(0, limit).map((h, i) => {
                const installed = local(h);
                const zhName = label(h);
                const gain =
                  h.growth != null
                    ? `${h.growth >= 0 ? '+' : ''}${Math.round(h.growth * 100)}%`
                    : '';
                const shown = !term && view === 'rising' ? (h.lastWeek ?? 0) : h.installs;
                const installTitle = term
                  ? '累计安装量'
                  : view === 'weeks'
                    ? '近 4 周新增安装量'
                    : view === 'rising'
                      ? `本周新增 ${shown.toLocaleString()} 次${gain ? `，较前 4 周平均 ${gain}` : ''}`
                      : view === 'repos'
                        ? '近 4 周新增安装量'
                        : '历史累计安装量';
                return (
                  <div className="rank-item" key={h.source + '/' + h.skillId}>
                    <span className="rank-no">{i + 1}</span>
                    <Publisher owner={h.source.split('/')[0]} />
                    <div className="hit-title">
                      <strong>{h.name}</strong>
                      {zh && zhName && <span className="zh-name">{zhName}</span>}
                      <small>{h.source}</small>
                    </div>
                    <span className="installs" title={installTitle}>
                      <Download size={14} />
                      {shown.toLocaleString()}
                      {!term && view === 'rising' && gain && <small className="gain">{gain}</small>}
                      {!term && <Spark weeks={h.weekly} />}
                    </span>
                    {installed ? (
                      <button className="btn" onClick={() => goLibrary(h.skillId)}>
                        {installed.source === h.source ? (
                          <>
                            <Check size={15} />
                            已安装
                          </>
                        ) : (
                          <>
                            <ExternalLink size={14} />
                            同名项
                          </>
                        )}
                      </button>
                    ) : (
                      <button className="btn" onClick={() => install(h.source, [h.skillId])}>
                        <ArrowDownToLine size={15} />
                        安装
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          )}
          {count > limit && (
            <button className="btn load-more" onClick={() => setLimit((n) => n + 24)}>
              显示更多（{limit} / {count}）
            </button>
          )}
        </>
      )}
      {repo && (
        <Modal title={repo.source} onClose={() => setRepo(undefined)}>
          <div className="dialog-content">
            <div className="spread">
              <span>上榜技能 · {repo.skills.length} 项</span>
              <button
                className="text-btn"
                disabled={!valid.length}
                onClick={() => setPicked(valid.length === picked.length ? [] : valid)}
              >
                {picked.length === valid.length ? '取消全选' : '全选可安装项'}
              </button>
            </div>
            {repo.skills.map((h) => {
              const existing = local(h);
              return (
                <label key={h.skillId} className="pick-row">
                  <input
                    type="checkbox"
                    disabled={!!existing}
                    checked={picked.includes(h.skillId)}
                    onChange={(e) =>
                      setPicked(
                        e.target.checked ? [...picked, h.skillId] : picked.filter((k) => k !== h.skillId),
                      )
                    }
                  />
                  <div>
                    {h.name}
                    {zh && label(h) && <small className="zh-name">{label(h)}</small>}
                  </div>
                  <small>
                    {existing
                      ? existing.source === h.source
                        ? '已安装'
                        : '已有同名项'
                      : compact.format(h.installs) + ' 次'}
                  </small>
                </label>
              );
            })}
          </div>
          <div className="dialog-actions">
            <button className="btn" onClick={() => setRepo(undefined)}>
              返回市场
            </button>
            <button
              className="btn primary"
              disabled={!picked.length}
              onClick={() => install(repo.source, picked)}
            >
              预览安装 {picked.length} 项
            </button>
          </div>
        </Modal>
      )}
      {ghRepo && (
        <Modal title={ghRepo.source} onClose={() => setGhRepo(undefined)}>
          <div className="dialog-content">
            <div className="spread">
              <span>
                ★ {ghRepo.stars.toLocaleString()} · Fork {ghRepo.forks.toLocaleString()}
              </span>
              <span>≈ {Math.round(ghRepo.velocity).toLocaleString()} Star/天</span>
            </div>
            <p className="note">
              创建 {fmtDate(ghRepo.created)} · 最近推送 {fmtDate(ghRepo.pushed)}
              {ghRepo.description
                ? ` · ${(zh && ghRepo.descriptionZh) || ghRepo.description}`
                : ''}
            </p>
            {ghRepo.warning && <p className="banner">{ghRepo.warning}</p>}
            {ghBusy ? (
              <div className="empty">
                <LoaderCircle className="spin" />
                正在读取仓库里的技能…
              </div>
            ) : ghError ? (
              <div className="empty" role="alert">
                无法读取：{ghError}
              </div>
            ) : !ghSkills?.length ? (
              <div className="empty">这个仓库里没有找到 SKILL.md。</div>
            ) : (
              ghSkills.map((sk) => {
                const existing = data.skills.find(
                  (x) =>
                    x.managed &&
                    x.source.toLowerCase() === ghRepo.source.toLowerCase() &&
                    x.directory.toLowerCase() === sk.skillId.toLowerCase(),
                );
                return (
                  <div className="spread pick-row" key={sk.skillId}>
                    <div>
                      <strong>{sk.name}</strong>
                      <small>{sk.description || sk.folder}</small>
                    </div>
                    {existing ? (
                      <small>已安装</small>
                    ) : (
                      <button
                        className="btn"
                        onClick={() => {
                          const source = ghRepo.source;
                          setGhRepo(undefined);
                          start({ op: 'install', source, keys: [sk.skillId] });
                        }}
                      >
                        <ArrowDownToLine size={14} />
                        安装
                      </button>
                    )}
                  </div>
                );
              })
            )}
          </div>
          <div className="dialog-actions">
            <button className="btn" onClick={() => setGhRepo(undefined)}>
              关闭
            </button>
          </div>
        </Modal>
      )}
    </section>
  );
}
