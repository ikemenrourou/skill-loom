import { createContext, useContext, useEffect, useState } from 'react';
import { Folder, HardDrive, Plug } from 'lucide-react';
import { api, desktop } from './api';

// Local copies of the publisher marks also work when the machine is offline.
const png = new Set(['agy', 'copilot', 'cursor', 'hermes', 'mcode', 'opencode', 'qwen', 'workbuddy']);
export function AgentMark({ id }: { id: string }) {
  if (['agents', 'magpie', 'library'].includes(id)) return <Folder size={17} aria-hidden />;
  return (
    <img
      aria-hidden
      alt=""
      draggable={false}
      className={`agent-logo logo-${id}`}
      src={`/agents/${id}.${png.has(id) ? 'png' : 'svg'}`}
    />
  );
}

export const ShowAvatars = createContext(true);
const requests = new Map<string, Promise<string>>();
const queue: (() => void)[] = [];
let active = 0;
async function loadAvatar(owner: string) {
  if (!desktop) return `/demo-avatars.local/${owner}.png`;
  if (active >= 4) await new Promise<void>((resolve) => queue.push(resolve));
  active++;
  try {
    const data = await api<number[]>({ op: 'avatar', source: owner });
    const mime = data[0] === 137 ? 'png' : data[0] === 255 ? 'jpeg' : 'webp';
    return URL.createObjectURL(new Blob([new Uint8Array(data)], { type: 'image/' + mime }));
  } finally {
    active--;
    queue.shift()?.();
  }
}
// Limit in-memory images across many marketplace queries. The native cache
// survives restarts, but URLs belong to this WebView and never leave it.
function avatar(owner: string) {
  let pending = requests.get(owner);
  if (!pending) {
    pending = loadAvatar(owner).catch(() => {
      requests.delete(owner);
      return '';
    });
    requests.set(owner, pending);
    if (requests.size > 160) {
      const first = requests.keys().next().value!;
      requests.get(first)?.then((url) => {
        if (url.startsWith('blob:')) URL.revokeObjectURL(url);
      });
      requests.delete(first);
    }
  }
  return pending;
}
export function Publisher({ owner, plugin = false }: { owner?: string | null; plugin?: boolean }) {
  const enabled = useContext(ShowAvatars);
  const id = owner?.toLowerCase();
  const [loaded, setLoaded] = useState({ id: '', url: '' });
  useEffect(() => {
    if (!enabled || !id || !/^[a-z0-9-]{1,39}$/.test(id)) return;
    let alive = true;
    void avatar(id).then((url) => {
      if (alive && url) setLoaded({ id, url });
    });
    return () => {
      alive = false;
    };
  }, [id, enabled]);
  const src = enabled && loaded.id === id ? loaded.url : '';
  return (
    <span className={'publisher' + (id ? ' remote' : '')} aria-hidden>
      {src ? (
        <img src={src} alt="" draggable={false} onError={() => setLoaded({ id: '', url: '' })} />
      ) : id ? (
        id[0].toUpperCase()
      ) : plugin ? (
        <Plug size={18} />
      ) : (
        <HardDrive size={18} />
      )}
    </span>
  );
}
