import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  ArrowDown,
  ArrowUp,
  Boxes,
  Check,
  CloudDownload,
  Columns3,
  EyeOff,
  FileSearch,
  FolderInput,
  FolderOpen,
  Info,
  LoaderCircle,
  Minus,
  Plus,
  Power,
  RefreshCw,
  RotateCcw,
  Search,
  Settings as Gear,
  ShieldCheck,
  SlidersHorizontal,
  Square,
  Trash2,
  TriangleAlert,
  LockKeyhole,
  Link2,
  X,
} from 'lucide-react';
import {
  agentName,
  api,
  chinese,
  deployed,
  deployment,
  deploymentCount,
  desktop,
  type Pack,
  type Action,
  type Agent,
  type Page,
  type Preview,
  type Report,
  type Skill,
  type Snapshot,
} from './api';
import { Choice, Modal, SmallButton } from './Controls';
import { Wallpaper } from './Wallpaper';
import { Inspector, type Ignore } from './Inspector';
import Operation from './Operation';
import { Settings } from './Pages';
import { Market } from './Market';
import { PackEditor, Packs } from './Packs';
import { Updates, useUpstream } from './Updates';
import { ShowAvatars } from './Identity';
import { Matrix, ColumnSettings, sortTitles, type Metric, type Sort } from './Matrix';
import {
  defaults,
  indexExternal,
  orderedAgents,
  readLayout,
  slotFor,
  type Layout,
  type Slot,
} from './deploymentModel';
import './App.css';
import './Panels.css';
import './Matrix.css';
import './Workspace.css';

const navigation = {
  library: '技能库',
  external: '外部技能',
  market: '技能市场',
  packs: '组合包',
  updates: '技能更新',
  issues: '状态检查',
  settings: '设置',
};
const collator = new Intl.Collator('zh-CN', { numeric: true, sensitivity: 'base' });
const visibleProblem = (s: Skill) => s.issues.length > 0 && !s.ignored && !s.plugin && !s.archive;
const win = desktop ? getCurrentWindow() : undefined;
function preference(key: string) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function loadLibrarySort() {
  const isMetric = (v: string | null): v is Metric =>
    !!v && v in sortTitles && (v as Sort) !== 'name';
  const savedSort = preference('library-sort') as Sort | null;
  const primary: Metric = isMetric(preference('library-primary'))
    ? (preference('library-primary') as Metric)
    : isMetric(savedSort)
      ? (savedSort as Metric)
      : 'installed';
  let secondary: Metric = isMetric(preference('library-secondary'))
    ? (preference('library-secondary') as Metric)
    : primary === 'githubStars'
      ? 'marketInstalls'
      : 'githubStars';
  if (secondary === primary) secondary = primary === 'githubStars' ? 'marketInstalls' : 'githubStars';
  const sort: Sort =
    savedSort &&
    savedSort in sortTitles &&
    (savedSort === 'name' || savedSort === primary || savedSort === secondary)
      ? savedSort
      : primary;
  const dir: -1 | 1 = preference('library-dir') === '1' ? 1 : -1;
  return { primary, secondary, sort, dir };
}
const groups: Record<string, [string, string, (s: Skill) => boolean][]> = {
  library: [
    ['all', '全部技能', () => true],
    ['active', '已部署', deployed],
    ['inactive', '未部署', (s) => !deployed(s)],
    ['zh', '待翻译', (s) => !chinese(s)],
  ],
  external: [
    ['all', '独立技能', (s) => !s.ignored && !s.archive && !s.plugin],
    ['plugins', '插件自带', (s) => s.plugin && !s.ignored],
    ['archive', '旧库', (s) => s.archive && !s.ignored],
    ['ignored', '已忽略', (s) => s.ignored],
  ],
  issues: [
    ['all', '全部问题', () => true],
    ['managed', '中央库', (s) => s.managed],
    ['other', '外部', (s) => !s.managed],
  ],
};
function App() {
  const [page, setPage] = useState<Page>('library');
  const [data, setData] = useState<Snapshot>();
  const [problem, setProblem] = useState('');
  const [loading, setLoading] = useState(false);
  const [query, setQuery] = useState('');
  const [tab, setTab] = useState('all');
  const [agent, setAgent] = useState('');
  const [days, setDays] = useState('0');
  const [source, setSource] = useState('');
  const initialSort = loadLibrarySort();
  const [primary, setPrimary] = useState<Metric>(initialSort.primary);
  const [secondary, setSecondary] = useState<Metric>(initialSort.secondary);
  const [sort, setSort] = useState<Sort>(initialSort.sort);
  const [dir, setDir] = useState<-1 | 1>(initialSort.dir);
  const starsAsked = useRef(false);
  const [selected, setSelected] = useState<string[]>([]);
  const [open, setOpen] = useState('');
  const [filters, setFilters] = useState(false);
  const [editColumns, setEditColumns] = useState(false);
  const [layout, setLayout] = useState<Layout | null>(readLayout);
  const [menu, setMenu] = useState<Skill>();
  const [wall, setWall] = useState(() => preference('wall') || '');
  const [avatars, setAvatars] = useState(() => preference('avatars') !== 'off');
  const [showNames, setShowNames] = useState(() => preference('show-zh-names') !== 'off');
  const [operation, setOperation] = useState<Action>();
  const [editingPack, setEditingPack] = useState<Pack>();
  const [marketLoading, setMarketLoading] = useState(false);
  const [countsLoading, setCountsLoading] = useState(false);
  const countsAsked = useRef(new Set<string>());
  const countsBusy = useRef(false);
  const [hiding, setHiding] = useState<{ keys: string[]; source: boolean; restore: boolean }>();
  const [message, setMessage] = useState('');
  const timer = useRef(0);
  const request = useRef(0);
  const [pending, setPending] = useState('');
  const changing = useRef(false);
  const notify = useCallback((msg: string) => {
    setMessage(msg);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setMessage(''), 4500);
  }, []);
  const remember = (key: string, value: string) => {
    try {
      localStorage.setItem(key, value);
    } catch {
      notify('未能保存偏好，下次打开将恢复默认设置');
    }
  };
  const load = useCallback(async (silent = false) => {
    const id = ++request.current;
    if (!silent) setLoading(true);
    try {
      const snapshot = await api<Snapshot>({ op: 'list' });
      if (id === request.current) {
        setData(snapshot);
        setLayout((prev) => prev ?? defaults(snapshot));
        setProblem('');
      }
    } catch (e) {
      if (id === request.current) setProblem(String(e));
    } finally {
      if (id === request.current) setLoading(false);
    }
  }, []);
  const updater = useUpstream(!!data, () => load(true), notify);
  useEffect(() => {
    void load();
    return () => {
      clearTimeout(timer.current);
    };
  }, [load]);
  useEffect(() => {
    if (!data || countsBusy.current) return;
    const missing = data.skills.filter(
      (s) => s.githubOwner && s.marketInstalls == null && !countsAsked.current.has(s.key),
    );
    if (!missing.length) return;
    for (const s of missing) countsAsked.current.add(s.key);
    countsBusy.current = true;
    setCountsLoading(true);
    api<{ updated: number }>({ op: 'install-counts' })
      .then((r) => {
        if (r.updated > 0) void load(true);
      })
      .catch(() => {})
      .finally(() => {
        countsBusy.current = false;
        setCountsLoading(false);
      });
  }, [data, load]);
  useEffect(() => {
    if (!data || starsAsked.current) return;
    if (primary !== 'githubStars' && secondary !== 'githubStars') return;
    const sources = Array.from(
      new Set(
        data.skills
          .filter((x) => x.managed && x.githubOwner && x.source.includes('/') && x.githubStars == null)
          .map((x) => x.source),
      ),
    );
    if (!sources.length) return;
    starsAsked.current = true;
    api<{ checked: number; errors: string[] }>({ op: 'github-stars', keys: sources })
      .then((r) => {
        if (r.errors?.length) notify('部分仓库无法读取 GitHub Star：' + r.errors[0]);
        return load(true);
      })
      .catch(() => {})
      .finally(() => {});
  }, [data, primary, secondary, load, notify]);
  useEffect(() => {
    if (!desktop) return;
    let running = false;
    async function scan() {
      if (
        document.hidden ||
        !document.hasFocus() ||
        document.querySelector('dialog[open]') ||
        running ||
        changing.current
      )
        return;
      running = true;
      try {
        if (data?.autosync && data.skills.some((s) => s.locations.some((l) => l.status === 'outdated'))) {
          const report = await api<Report>({ op: 'autofollow' });
          if (report.done || report.failed)
            notify(
              `更新了 ${report.done} 个副本${report.failed ? `，${report.failed} 项未成功，请查看状态检查` : ''}`,
            );
        }
        await load(true);
      } catch (e) {
        notify(String(e));
      } finally {
        running = false;
      }
    }
    const interval = window.setInterval(scan, 30000);
    window.addEventListener('focus', scan);
    return () => {
      clearInterval(interval);
      window.removeEventListener('focus', scan);
    };
  }, [data, notify, load]);
  useEffect(() => {
    document.title = `${navigation[page]} · Skill Loom`;
    const key = (e: KeyboardEvent) => {
      if (document.querySelector('dialog[open]')) return;
      if ((e.ctrlKey || e.metaKey) && ['k', 'f'].includes(e.key.toLowerCase())) {
        const input = document.querySelector<HTMLInputElement>('#search');
        if (input) {
          e.preventDefault();
          input.focus();
          input.select();
        }
      }
      if (e.key === 'Escape' && !open) setSelected([]);
    };
    document.addEventListener('keydown', key);
    return () => document.removeEventListener('keydown', key);
  }, [page, open]);
  const reset = () => {
    setOpen('');
    setSelected([]);
  };
  const go = (p: Page, q = '') => {
    if (page === 'library') {
      remember('library-primary', primary);
      remember('library-secondary', secondary);
      remember('library-sort', sort);
      remember('library-dir', String(dir));
    }
    setPage(p);
    setTab('all');
    setDays('0');
    setSource('');
    setAgent('');
    setQuery(q);
    reset();
    if (p === 'library') {
      const saved = loadLibrarySort();
      setPrimary(saved.primary);
      setSecondary(saved.secondary);
      setSort(saved.sort);
      setDir(saved.dir);
    } else {
      setSort('name');
      setDir(1);
    }
  };
  const skills = data?.skills ?? [];
  const agents = data?.agents ?? [];
  const library = page === 'library';
  const external = page === 'external';
  const issues = page === 'issues';
  const base = skills.filter((s) => (library ? s.managed : external ? !s.managed : visibleProblem(s)));
  const alerts = skills.filter(visibleProblem).length + (data?.warnings.length ?? 0);
  const sections = groups[page] ?? groups.library;
  const tokens = query.toLowerCase().trim().split(/\s+/).filter(Boolean);
  const filtered = base.filter(
    (s) =>
      (!agent || s.locations.some((l) => l.agent === agent && (!library || l.status !== 'broken'))) &&
      (!source || s.source === source) &&
      (!Number(days) || (s.installed > 0 && s.installed >= data!.scanned - Number(days) * 86400)) &&
      tokens.every((term) =>
        [s.description, s.zh, s.name, s.nameZh, s.directory, s.source, s.path, ...s.issues].some((v) =>
          v.toLowerCase().includes(term),
        ),
      ),
  );
  const active = sections.find(([id]) => id === tab) ?? sections[0];
  const rows = filtered.filter(active[2]).sort((a, b) => {
    let diff = 0;
    if (sort === 'name' || sort === 'source') diff = collator.compare(a[sort], b[sort]);
    else if (sort === 'locations') diff = deploymentCount(a) - deploymentCount(b);
    else if (
      sort === 'marketInstalls' ||
      sort === 'recentHeat' ||
      sort === 'githubStars' ||
      sort === 'deployed'
    ) {
      const get = (s: Skill) =>
        sort === 'marketInstalls'
          ? s.marketInstalls
          : sort === 'githubStars'
            ? s.githubStars
            : sort === 'recentHeat'
              ? s.recentInstalls
              : deployment(s, agent)?.deployed || null;
      const va = get(a),
        vb = get(b);
      if ((va == null) !== (vb == null)) return va == null ? 1 : -1;
      diff = (va ?? 0) - (vb ?? 0);
    } else if (sort === 'translation') diff = Number(chinese(a)) - Number(chinese(b));
    else {
      if (!a[sort] !== !b[sort]) return a[sort] ? -1 : 1;
      diff = a[sort] - b[sort];
    }
    return dir * diff || collator.compare(a.directory, b.directory);
  });
  const defaultDir = (s: Sort) => (['name', 'source', 'translation'].includes(s) ? 1 : -1);
  const persistLibrarySort = (s: Sort, d: number) => {
    if (library) {
      remember('library-sort', s);
      remember('library-dir', String(d));
    }
  };
  const refreshSortData = (s: Sort) => {
    if ((s === 'marketInstalls' || s === 'recentHeat') && !marketLoading) {
      if (s === 'marketInstalls') countsAsked.current.clear();
      setMarketLoading(true);
      api({ op: 'board', scope: 'all' })
        .then(() => load(true))
        .catch((e) => notify('无法刷新市场安装量：' + String(e)))
        .finally(() => setMarketLoading(false));
    }
    if (s === 'githubStars' && !marketLoading) {
      const sources = Array.from(
        new Set(
          skills
            .filter((x) => x.managed && x.githubOwner && x.source.includes('/'))
            .map((x) => x.source),
        ),
      );
      if (!sources.length) return;
      setMarketLoading(true);
      api<{ checked: number; errors: string[] }>({ op: 'github-stars', keys: sources })
        .then((r) => {
          if (r.errors?.length) notify('部分仓库暂时无法读取 GitHub Star：' + r.errors[0]);
          return load(true);
        })
        .catch((e) => notify('无法读取 GitHub Star：' + String(e)))
        .finally(() => setMarketLoading(false));
    }
  };
  const sortBy = (s: Sort) => {
    const nextDir = s === sort ? (dir === 1 ? -1 : 1) : defaultDir(s);
    setDir(nextDir);
    setSort(s);
    persistLibrarySort(s, nextDir);
    refreshSortData(s);
  };
  const toggleDir = () => {
    const next = dir === 1 ? -1 : 1;
    setDir(next);
    if (library) remember('library-dir', String(next));
  };
  const chooseMetric = (slot: 'primary' | 'secondary', m: Metric) => {
    const current = slot === 'primary' ? primary : secondary;
    if (m === current) return;
    const other = slot === 'primary' ? secondary : primary;
    if (m === other) {
      if (slot === 'primary') {
        setPrimary(other);
        setSecondary(current);
        remember('library-primary', other);
        remember('library-secondary', current);
      } else {
        setSecondary(other);
        setPrimary(current);
        remember('library-secondary', other);
        remember('library-primary', current);
      }
      return;
    }
    if (slot === 'primary') {
      setPrimary(m);
      remember('library-primary', m);
    } else {
      setSecondary(m);
      remember('library-secondary', m);
    }
    if (sort === current) {
      const nextDir = defaultDir(m);
      setSort(m);
      setDir(nextDir);
      persistLibrarySort(m, nextDir);
      refreshSortData(m);
    } else if (m === 'githubStars' || m === 'marketInstalls' || m === 'recentHeat') {
      refreshSortData(m);
    }
  };
  const saveAsPack = (keys: string[]) =>
    setEditingPack({ name: '', skills: keys, agents: agent ? [agent] : [], claims: 0 });
  const focused = skills.find((s) => s.key === open);
  const chosen = rows.filter((s) => selected.includes(s.key)).map((s) => s.key);
  const columns =
    data && layout
      ? orderedAgents(data, layout).filter((a) => !layout.hidden.includes(a.id) || agent === a.id)
      : [];
  const occupancy = useMemo(() => indexExternal(skills), [skills]);
  const start = (r: Action) => {
    if (data?.blocked) {
      notify(data.blocked);
      return;
    }
    setOperation(r);
  };
  const refresh = async () => {
    setSelected([]);
    await load(true);
  };
  const ignore: Ignore = (keys, source = false, restore = false) => setHiding({ keys, source, restore });
  const changeIgnore = async () => {
    if (!hiding) return;
    try {
      await api({
        op: hiding.restore ? 'restore' : 'ignore',
        scope: hiding.source ? 'source' : '',
        keys: hiding.keys,
      });
      notify(hiding.restore ? '已恢复显示' : '已忽略，文件未改动');
      reset();
      await load(true);
    } catch (e) {
      notify(String(e));
    } finally {
      setHiding(undefined);
    }
  };
  const toggle = async (s: Skill, a: Agent, slot: Slot) => {
    if (!slot.action) {
      setOpen(slot.related ?? s.key);
      return;
    }
    if (changing.current) {
      notify('上一项仍在处理中，请稍后重试');
      return;
    }
    if (data?.blocked) {
      notify(data.blocked);
      return;
    }
    const action: Action = { op: slot.action, keys: [s.key], agents: [a.id] };
    if (!['on', 'off'].includes(slot.kind)) {
      start(action);
      return;
    }
    changing.current = true;
    setPending(s.key + '|' + a.id);
    try {
      const plan = await api<Preview>(action);
      if (!plan.quick) {
        start(action);
        return;
      }
      const report = await api<Report>({ ...action, apply: true, token: plan.token });
      const first = report.results[0];
      notify(
        first?.error ||
          first?.skipped ||
          `${s.name} · ${a.name} ${slot.actual ? '已停用' : first.detail?.actual === 'copy' ? '已复制部署' : '已链接'}`,
      );
    } catch (e) {
      notify(String(e));
    } finally {
      await load(true);
      changing.current = false;
      setPending('');
    }
  };
  function inspectorControl(id: string) {
    const a = agents.find((agent) => agent.id === id);
    if (!a || !focused || !['direct', 'ccs'].includes(a.kind)) return null;
    const slot = slotFor(focused, a, occupancy);
    const click = () => void toggle(focused, a, slot);
    const busy = pending === focused.key + '|' + id;
    if (slot.kind === 'blocked') return <small>已保护</small>;
    if (slot.kind === 'external' || slot.kind === 'shared' || slot.kind === 'repair' || slot.kind === 'sync')
      return (
        <button className="text-btn" title={slot.label} disabled={busy} onClick={click}>
          {
            { external: '查看外部项', shared: '共享同名 · 部署', repair: '检查部署', sync: '更新副本' }[
              slot.kind
            ]
          }
        </button>
      );
    return (
      <button
        className="switch"
        role="switch"
        title={slot.label}
        aria-label={a.name + ' 部署'}
        disabled={busy}
        aria-checked={slot.actual}
        onClick={click}
      />
    );
  }
  const updates = skills.filter((s) => s.locations.some((l) => l.status === 'outdated')).map((s) => s.key);
  const hasFilters = !!(agent || source || days !== '0' || tab !== 'all' || query);
  const inUse = skills.filter((s) => s.managed && deployed(s)).length;
  const sourceFilter = (s: Skill) => {
    reset();
    setSource((old) => (old === s.source ? '' : s.source));
  };
  const agentFilter = (id: string) => {
    reset();
    setAgent(id);
  };
  const empty = (
    <div className="empty">
      {issues && !base.length ? <ShieldCheck /> : <FileSearch />}
      <strong>
        {issues && !base.length
          ? '未发现需要处理的问题'
          : library && tab === 'zh' && !query
            ? '当前技能都有中文说明'
            : '没有匹配的技能'}
      </strong>
      {hasFilters && (
        <button className="btn" onClick={() => go(page)}>
          清除筛选
        </button>
      )}
      {!base.length && library && (
        <button className="btn" onClick={() => go('market')}>
          浏览市场
        </button>
      )}
    </div>
  );
  return (
    <ShowAvatars.Provider value={avatars}>
      <div className="shell" data-show-names={showNames}>
        <Wallpaper wall={wall} />
        <header className="titlebar" data-tauri-drag-region>
          <div className="brand" data-tauri-drag-region>
            <img src="/loom.svg" alt="" />
            Skill Loom
          </div>
          <nav aria-label="主导航">
            {(['library', 'packs', 'market', 'external', 'updates', 'issues'] as const).map((id) => (
              <button key={id} aria-current={page === id ? 'page' : undefined} onClick={() => go(id)}>
                {navigation[id]}
                {id === 'updates' && skills.some((s) => s.check?.state === 'available') && (
                  <span>{skills.filter((s) => s.check?.state === 'available').length}</span>
                )}
                {id === 'issues' && alerts > 0 && <span>{alerts}</span>}
              </button>
            ))}
          </nav>
          <div className="window-buttons">
            <SmallButton
              label="设置"
              icon={Gear}
              onClick={() => go(page === 'settings' ? 'library' : 'settings')}
            />
            {win && (
              <>
                <SmallButton label="最小化" icon={Minus} onClick={() => void win.minimize()} />
                <SmallButton label="最大化或还原" icon={Square} onClick={() => void win.toggleMaximize()} />
                <SmallButton label="关闭窗口" icon={X} onClick={() => void win.close()} />
              </>
            )}
          </div>
        </header>
        <main>
          {problem && (
            <div className="banner" role="alert">
              {problem}
              <button onClick={() => void load()}>重试</button>
            </div>
          )}
          {!data ? (
            !problem && (
              <div className="empty" role="status">
                <LoaderCircle className="spin" />
                正在扫描全局技能…
              </div>
            )
          ) : (
            <>
              {data.blocked && (
                <div className="banner">
                  <TriangleAlert size={16} />
                  {data.blocked}
                </div>
              )}
              {page === 'settings' ? (
                <Settings
                  data={data}
                  refresh={refresh}
                  notify={notify}
                  wall={wall}
                  setWall={setWall}
                  onResync={() => start({ op: 'resync', keys: [] })}
                  showNames={showNames}
                  setShowNames={(on) => {
                    setShowNames(on);
                    remember('show-zh-names', on ? 'on' : 'off');
                  }}
                  avatars={avatars}
                  setAvatars={(on) => {
                    setAvatars(on);
                    remember('avatars', on ? 'on' : 'off');
                  }}
                />
              ) : page === 'market' ? (
                <Market
                  data={data}
                  start={start}
                  goLibrary={(q) => go('library', q)}
                  loaded={() => void load(true)}
                />
              ) : page === 'packs' ? (
                <Packs
                  data={data}
                  start={start}
                  edit={setEditingPack}
                  refresh={() => void refresh()}
                  notify={notify}
                />
              ) : page === 'updates' ? (
                <Updates data={data} start={start} updater={updater} />
              ) : (
                <>
                  <h1 className="sr-only">{navigation[page]}</h1>
                  <div className="toolstrip">
                    <label className="search global-search">
                      <Search aria-hidden size={17} />
                      <input
                        id="search"
                        type="search"
                        value={query}
                        onChange={(e) => {
                          setQuery(e.target.value);
                          reset();
                        }}
                        aria-label={'搜索' + navigation[page]}
                        placeholder="搜索名称、中文说明或仓库"
                      />
                      {!query && <kbd>Ctrl K</kbd>}
                    </label>
                    <Choice
                      label={external ? '技能归属' : '部署状态'}
                      value={tab}
                      onChange={(v) => {
                        setTab(v);
                        reset();
                      }}
                      options={sections.map(([id, label, test]) => [
                        id,
                        label + '  ' + filtered.filter(test).length,
                      ])}
                    />
                    {!library && (
                      <div className="sort-pick">
                        <Choice
                          label="排序方式"
                          value={sort}
                          onChange={(v) => sortBy(v as Sort)}
                          options={Object.entries(sortTitles).filter(([id]) =>
                            ['name', 'source', 'locations'].includes(id),
                          )}
                        />
                        <SmallButton
                          label={dir === 1 ? '当前升序，切换降序' : '当前降序，切换升序'}
                          icon={dir === 1 ? ArrowUp : ArrowDown}
                          onClick={toggleDir}
                        />
                      </div>
                    )}
                    <button
                      className="tool"
                      aria-label="筛选技能"
                      aria-pressed={days !== '0' || !!agent || !!source}
                      onClick={() => setFilters(true)}
                    >
                      <SlidersHorizontal size={16} />
                      筛选
                    </button>
                    <div className="toolbar">
                      {library && (
                        <button className="tool" onClick={() => setEditColumns(true)}>
                          <Columns3 size={16} />
                          Agent 列
                        </button>
                      )}
                      <SmallButton
                        label="重新扫描"
                        icon={RefreshCw}
                        busy={loading}
                        onClick={() => void load()}
                      />
                      {library && (
                        <button className="btn primary" onClick={() => go('market')}>
                          <Plus size={17} />
                          安装技能
                        </button>
                      )}
                      {issues && updates.length > 0 && (
                        <button className="btn primary" onClick={() => start({ op: 'sync', keys: updates })}>
                          <CloudDownload size={16} />
                          更新副本
                        </button>
                      )}
                    </div>
                  </div>
                  {(agent || source || days !== '0') && (
                    <div className="chips">
                      {agent && (
                        <button onClick={() => agentFilter('')}>
                          <X size={13} />
                          {agentName(agents, agent)}
                        </button>
                      )}
                      {source && (
                        <button
                          onClick={() => {
                            reset();
                            setSource('');
                          }}
                        >
                          <X size={13} />
                          {source}
                        </button>
                      )}
                      {days !== '0' && (
                        <button
                          onClick={() => {
                            reset();
                            setDays('0');
                          }}
                        >
                          <X size={13} />
                          最近 {days} 天
                        </button>
                      )}
                      <button className="text-btn" onClick={() => go(page)}>
                        清除筛选
                      </button>
                    </div>
                  )}
                  {filters && (
                    <Modal title="筛选技能" onClose={() => setFilters(false)}>
                      <div className="dialog-content filter-options">
                        <div className="spread">
                          Agent
                          <Choice
                            label="按 Agent 筛选"
                            value={agent}
                            onChange={agentFilter}
                            options={[
                              ['', '全部 Agent'],
                              ...agents
                                .filter((a) => a.detected && (!library || ['direct', 'ccs'].includes(a.kind)))
                                .map((a): [string, string] => [a.id, a.name]),
                            ]}
                          />
                        </div>
                        {library && (
                          <div className="spread">
                            安装时间
                            <Choice
                              label="按安装时间筛选"
                              value={days}
                              onChange={(v) => {
                                setDays(v);
                                reset();
                              }}
                              options={[
                                ['0', '全部时间'],
                                ['7', '最近 7 天'],
                                ['30', '最近 30 天'],
                              ]}
                            />
                          </div>
                        )}
                      </div>
                      <div className="dialog-actions">
                        <button
                          className="btn"
                          onClick={() => {
                            go(page);
                            setFilters(false);
                          }}
                        >
                          清除筛选
                        </button>
                        <button className="btn primary" onClick={() => setFilters(false)}>
                          完成
                        </button>
                      </div>
                    </Modal>
                  )}
                  {issues &&
                    data.warnings.map((w) => (
                      <div className="banner" key={w}>
                        {w}
                      </div>
                    ))}
                  {library &&
                    (sort === 'marketInstalls' || sort === 'recentHeat' || sort === 'githubStars') && (
                      <p className="explanation">
                        {sort === 'recentHeat'
                          ? marketLoading
                            ? '正在读取 skills.sh 近期数据…'
                            : '按 skills.sh 最近 4 周新增安装量排序。不在总榜内的来源技能或本地导入显示 —，不计为零。'
                          : sort === 'githubStars'
                            ? marketLoading
                              ? '正在读取 GitHub Star…'
                              : '按来源仓库的 GitHub Star 排序（仓库级累计值，不代表最近热度）；非 GitHub 来源或读取失败显示 —。'
                            : marketLoading || countsLoading
                              ? '正在读取 skills.sh 安装量…'
                              : '按 skills.sh 安装量排序。本地导入显示「本地」，有来源但搜索暂时查不到显示「未查到」，不计为零。'}
                      </p>
                    )}
                  {library && sort === 'deployed' && (
                    <p className="explanation">
                      {agent ? '当前应用' : '各应用中最近一次'}独立部署的时间。≈
                      表示根据当前链接或副本创建时间估算，重新同步可能改变该时间。
                    </p>
                  )}
                  {external && (
                    <p className="explanation">
                      {
                        {
                          all: '独立安装的技能只在这里展示，选择导入后才会纳入中央库。',
                          plugins: '由插件或其他工具提供。默认只读，不会主动导入、覆盖或清理。',
                          archive: '仅在喜鹊旧库发现的副本。同名但路径不同的技能会分别保留。',
                          ignored: '忽略只会隐藏提示，不会移动或删除技能。',
                        }[tab]
                      }
                    </p>
                  )}
                  <div className={'workspace' + (focused ? ' with-inspector' : '')}>
                    <Matrix
                      key={[page, tab, agent, days, query, source].join('|')}
                      data={data}
                      library={library}
                      issues={issues}
                      rows={rows}
                      columns={columns}
                      agent={agent}
                      setAgent={agentFilter}
                      external={occupancy}
                      selected={chosen}
                      select={setSelected}
                      open={open}
                      inspect={(s) => setOpen(s.key === open ? '' : s.key)}
                      busy={pending}
                      toggle={toggle}
                      sort={sort}
                      dir={dir}
                      primary={primary}
                      secondary={secondary}
                      sortBy={sortBy}
                      chooseMetric={chooseMetric}
                      source={sourceFilter}
                      empty={empty}
                      menu={setMenu}
                    />
                    {focused && (
                      <Inspector
                        key={focused.key}
                        control={inspectorControl}
                        skill={focused}
                        data={data}
                        close={() => setOpen('')}
                        start={start}
                        ignore={ignore}
                        saved={() => {
                          notify('已保存中文译文');
                          void load(true);
                        }}
                      />
                    )}
                  </div>
                  {chosen.length ? (
                    <footer className="batch">
                      <span role="status">已选 {chosen.length} 项</span>
                      <button className="text-btn" onClick={() => setSelected([])}>
                        取消选择
                      </button>
                      <div className="toolbar">
                        {library ? (
                          <>
                            <button className="btn" onClick={() => saveAsPack(chosen)}>
                              <Boxes size={15} />
                              存为组合包
                            </button>
                            <button className="btn" onClick={() => start({ op: 'disable', keys: chosen })}>
                              <Power size={15} />
                              批量停用
                            </button>
                            <button
                              className="btn danger"
                              onClick={() => start({ op: 'remove', keys: chosen })}
                            >
                              <Trash2 size={15} />
                              移除所选
                            </button>
                            <button
                              className="btn primary"
                              onClick={() => start({ op: 'enable', keys: chosen })}
                            >
                              <Boxes size={16} />
                              部署到 Agent
                            </button>
                          </>
                        ) : tab === 'ignored' ? (
                          <button className="btn" onClick={() => ignore(chosen, false, true)}>
                            <RotateCcw size={15} />
                            恢复显示
                          </button>
                        ) : (
                          <>
                            <button className="btn" onClick={() => ignore(chosen)}>
                              <EyeOff size={15} />
                              忽略所选
                            </button>
                            {tab !== 'plugins' && (
                              <button
                                className="btn primary"
                                onClick={() => start({ op: 'import', keys: chosen })}
                              >
                                <FolderInput size={15} />
                                导入中央库
                              </button>
                            )}
                          </>
                        )}
                      </div>
                    </footer>
                  ) : (
                    <footer>
                      <span role="status">{loading ? '扫描中…' : `显示 ${rows.length} 项`}</span>
                      {library && <span>全库已部署 {inUse} 项</span>}
                      {library && (
                        <span className="legend">
                          <LockKeyhole size={13} />
                          外部占用 <Link2 size={14} />
                          共享同名 <TriangleAlert size={13} />
                          需检查
                        </span>
                      )}
                      <span title={data.library}>
                        CC Switch ·{' '}
                        {new Date(data.scanned * 1000).toLocaleTimeString('zh-CN', { hour12: false })} 扫描
                      </span>
                    </footer>
                  )}
                </>
              )}
              {editColumns && layout && (
                <ColumnSettings
                  data={data}
                  layout={layout}
                  close={() => setEditColumns(false)}
                  save={(value) => {
                    setLayout(value);
                    remember('agent-layout', JSON.stringify(value));
                    setEditColumns(false);
                    agentFilter('');
                  }}
                />
              )}
              {editingPack && (
                <PackEditor
                  data={data}
                  initial={editingPack}
                  close={() => setEditingPack(undefined)}
                  saved={() => {
                    setEditingPack(undefined);
                    go('packs');
                    void refresh();
                    notify('已保存组合包，尚未更改部署');
                  }}
                />
              )}
              {menu && (
                <Modal title={menu.name} onClose={() => setMenu(undefined)}>
                  <div className="dialog-content action-menu">
                    <button
                      onClick={() => {
                        setOpen(menu.key);
                        setMenu(undefined);
                      }}
                    >
                      <Info size={16} />
                      查看详情与译文
                    </button>
                    {menu.available && (
                      <button
                        onClick={() => {
                          void api({ op: 'folder', keys: [menu.key] }).catch((e) => notify(String(e)));
                          setMenu(undefined);
                        }}
                      >
                        <FolderOpen size={16} />
                        打开所在目录
                      </button>
                    )}
                    {menu.managed && menu.available && (
                      <>
                        <button
                          onClick={() => {
                            start({ op: 'enable', keys: [menu.key] });
                            setMenu(undefined);
                          }}
                        >
                          <Boxes size={16} />
                          部署到多个 Agent
                        </button>
                        <button
                          onClick={() => {
                            saveAsPack([menu.key]);
                            setMenu(undefined);
                          }}
                        >
                          <Boxes size={16} />
                          存为组合包
                        </button>
                        <button
                          className="danger"
                          onClick={() => {
                            start({ op: 'remove', keys: [menu.key] });
                            setMenu(undefined);
                          }}
                        >
                          <Trash2 size={16} />
                          从技能库移除
                        </button>
                        <button
                          onClick={() => {
                            start({ op: 'disable', keys: [menu.key] });
                            setMenu(undefined);
                          }}
                        >
                          <Power size={16} />
                          在指定 Agent 中停用
                        </button>
                      </>
                    )}
                    {!menu.managed && !menu.ignored && !menu.plugin && menu.available && (
                      <button
                        onClick={() => {
                          start({ op: 'import', keys: [menu.key] });
                          setMenu(undefined);
                        }}
                      >
                        <FolderInput size={16} />
                        导入中央库
                      </button>
                    )}
                    {!menu.managed && (
                      <button
                        onClick={() => {
                          ignore([menu.key], false, menu.ignored);
                          setMenu(undefined);
                        }}
                      >
                        <EyeOff size={16} />
                        {menu.ignored ? '恢复显示' : '忽略此项'}
                      </button>
                    )}
                    <button
                      onClick={() => {
                        sourceFilter(menu);
                        setMenu(undefined);
                      }}
                    >
                      <Check size={16} />
                      {source === menu.source ? '清除来源筛选' : '只看此来源'}
                    </button>
                  </div>
                </Modal>
              )}
              {operation && (
                <Operation
                  initial={operation}
                  data={data}
                  refresh={() => void refresh()}
                  close={() => setOperation(undefined)}
                />
              )}
              {hiding && (
                <Modal
                  title={
                    hiding.restore
                      ? '恢复显示？'
                      : hiding.source
                        ? '忽略这个来源目录？'
                        : `忽略 ${hiding.keys.length} 项？`
                  }
                  onClose={() => setHiding(undefined)}
                >
                  <div className="dialog-content">
                    <p>
                      {hiding.restore
                        ? '恢复所选技能。若之前忽略了整个来源，同一来源的其他技能也将重新显示。'
                        : hiding.source
                          ? '此目录现在和将来新增的外部技能都会归入「已忽略」。'
                          : '可以在「外部技能 → 已忽略」中恢复。'}
                      不会改动任何技能文件。
                    </p>
                    {hiding.source && <code>{skills.find((s) => s.key === hiding.keys[0])?.group}</code>}
                  </div>
                  <div className="dialog-actions">
                    <button className="btn" onClick={() => setHiding(undefined)}>
                      取消
                    </button>
                    <button className="btn primary" onClick={changeIgnore}>
                      {hiding.restore ? '恢复显示' : '确认忽略'}
                    </button>
                  </div>
                </Modal>
              )}
            </>
          )}
        </main>
        <div className="toast" role="status">
          {message}
        </div>
      </div>
    </ShowAvatars.Provider>
  );
}
export default App;
