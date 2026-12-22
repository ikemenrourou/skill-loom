import { useState } from 'react';
import { FolderOpen, Monitor, Moon, RefreshCw, Sun, Terminal } from 'lucide-react';
import { api, methods, type Method, type Snapshot } from './api';
import { PathLine } from './Controls';
import { BackgroundPicker, type WallProps } from './Wallpaper';

const themes = [
  ['light dark', '跟随系统', Monitor],
  ['light', '浅色', Sun],
  ['dark', '深色', Moon],
] as const;
export function Settings({
  data,
  refresh,
  notify,
  wall,
  setWall,
  showNames,
  setShowNames,
  avatars,
  setAvatars,
  onResync,
}: {
  data: Snapshot;
  refresh: () => void;
  onResync: () => void;
  showNames: boolean;
  setShowNames: (on: boolean) => void;
  avatars: boolean;
  setAvatars: (v: boolean) => void;
} & WallProps) {
  const [theme, setTheme] = useState(
    document.querySelector<HTMLMetaElement>('meta[name=color-scheme]')!.content,
  );
  const [busy, setBusy] = useState(false);
  const save = async (opts: { mode?: Method; autosync?: boolean }) => {
    setBusy(true);
    try {
      await api({ op: 'settings', ...opts });
      await refresh();
      notify('部署偏好已保存');
    } catch (e) {
      notify(String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="settings subpage">
      <div className="page-heading">
        <h1>设置</h1>
      </div>
      <div className="settings-grid">
        <div>
          <fieldset>
            <legend>外观</legend>
            <div className="segments">
              {themes.map(([id, label, Icon]) => (
                <button
                  key={id}
                  aria-pressed={theme === id}
                  onClick={() => {
                    document.querySelector<HTMLMetaElement>('meta[name=color-scheme]')!.content = id;
                    setTheme(id);
                    try {
                      localStorage.setItem('scheme', id === 'light dark' ? 'system' : id);
                    } catch {
                      notify('无法持久保存主题');
                    }
                  }}
                >
                  <Icon size={16} />
                  {label}
                </button>
              ))}
            </div>
          </fieldset>
          <div className="spread">
            <h2>显示技能中文名</h2>
            <button
              role="switch"
              className="switch"
              aria-checked={showNames}
              aria-label="显示技能中文名"
              onClick={() => setShowNames(!showNames)}
            />
          </div>
          <p className="note name-note">在原名旁显示中文短名。关闭后仍可用中文名搜索，中文说明不受影响。</p>
          <div className="spread">
            <h2>显示发布者头像</h2>
            <button
              role="switch"
              className="switch"
              aria-checked={avatars}
              aria-label="显示发布者头像"
              onClick={() => setAvatars(!avatars)}
            />
          </div>
          <p className="note">从 GitHub 获取发布者的公开头像并在本机缓存 30 天。关闭后不再请求。</p>
          <BackgroundPicker wall={wall} setWall={setWall} notify={notify} />
          <fieldset disabled={busy}>
            <legend>默认部署方式</legend>
            {Object.entries(methods).map(([k, label]) => (
              <label className="radio-row" key={k}>
                <input
                  type="radio"
                  name="method"
                  value={k}
                  checked={data.mode === k}
                  onChange={() => void save({ mode: k as Method })}
                />
                <div>
                  {label}
                  <small>
                    {k === 'auto'
                      ? '优先使用软链接，无法创建时改用复制。'
                      : k === 'symlink'
                        ? 'Windows 缺少权限时用目录联接，不回退复制。'
                        : '为每个 Agent 保留独立的受管副本。'}
                  </small>
                </div>
              </label>
            ))}
            <p className="note">
              仅影响本工具之后的部署。Antigravity 强制复制。CC Switch 当前设置为「
              {methods[data.ccsMode] ?? data.ccsMode}」。
            </p>
          </fieldset>
          <div className="spread">
            <h2>立即重新同步</h2>
            <button className="btn" onClick={onResync}>
              <RefreshCw size={15} />
              立即重新同步
            </button>
          </div>
          <p className="note">
            按 CCS
            开关和工具记录的受管位置，先预览再补齐缺失部署、移除已关闭的受管链接/副本、更新过期副本。外部同名文件和共享目录保持不动。
          </p>
          <div className="spread">
            <h2>自动更新受管副本</h2>
            <button
              disabled={busy}
              role="switch"
              className="switch"
              aria-checked={data.autosync}
              aria-label="自动更新受管副本"
              onClick={() => save({ autosync: !data.autosync })}
            />
          </div>
          <p className="note">
            从本机中央库同步至未被手改的受管复制件，写入前保留备份。GitHub
            上游的检查和自动更新请在「技能更新」中设置。
          </p>
        </div>
        <div>
          <h2>
            <FolderOpen size={18} />
            本机位置
          </h2>
          <h3>CC Switch 中央库</h3>
          <PathLine value={data.library} />
          <h3>译文、偏好与变更备份</h3>
          <PathLine value={data.stateDir} />
          <details>
            <summary>已检测到的全局目录</summary>
            {data.agents
              .filter((a) => a.detected)
              .map((a) => (
                <div key={a.id}>
                  <small>{a.name}</small>
                  <PathLine value={a.root} />
                </div>
              ))}
          </details>
          <hr />
          <h2>
            <Terminal size={18} />
            Agent 命令行
          </h2>
          <p className="note">在程序目录运行 skillsmgr.exe，输出 JSON。安装和部署默认仅预览。</p>
          <pre className="command">
            skillsmgr list --scope missing-zh{'\n'}skillsmgr list --agent pi{'\n'}skillsmgr --help
          </pre>
          <p className="note">只管理全局技能，不读取模型配置或 API 密钥。译文由你或 Agent 写入本机缓存。</p>
        </div>
      </div>
    </section>
  );
}
