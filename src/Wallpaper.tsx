import { useRef, useState } from 'react';
import { Image, RotateCcw } from 'lucide-react';

export function Wallpaper({ wall }: { wall: string }) {
  return (
    <div className="wall" aria-hidden="true">
      {wall ? (
        <img className="custom-wall" src={wall} alt="" />
      ) : (
        <>
          <img className="light-wall" src="/mist-light.webp" alt="" />
          <img className="dark-wall" src="/mist-dark.webp" alt="" />
        </>
      )}
    </div>
  );
}
export type WallProps = { wall: string; setWall: (wall: string) => void; notify: (msg: string) => void };
export function BackgroundPicker({ wall, setWall, notify }: WallProps) {
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  async function change(file?: File) {
    setBusy(true);
    try {
      if (!file) {
        localStorage.removeItem('wall');
        setWall('');
        return;
      }
      if (!['image/jpeg', 'image/png', 'image/webp'].includes(file.type) || file.size > 32 * 1024 * 1024)
        throw Error('请选择 32 MB 以内的 JPG、PNG 或 WebP 图片。');
      const bitmap = await createImageBitmap(file);
      try {
        // Keep only a small, already defocused local thumbnail, not the full image.
        const canvas = document.createElement('canvas');
        canvas.width = 320;
        canvas.height = 180;
        const ctx = canvas.getContext('2d')!;
        const scale = Math.max(400 / bitmap.width, 260 / bitmap.height);
        ctx.filter = 'blur(11px)';
        ctx.drawImage(
          bitmap,
          (320 - bitmap.width * scale) / 2,
          (180 - bitmap.height * scale) / 2,
          bitmap.width * scale,
          bitmap.height * scale,
        );
        const url = canvas.toDataURL('image/webp', 0.93);
        localStorage.setItem('wall', url);
        setWall(url);
      } finally {
        bitmap.close();
      }
    } catch (e) {
      notify('更换背景失败：' + String(e));
    } finally {
      setBusy(false);
      if (input.current) input.current.value = '';
    }
  }
  return (
    <div className="background-picker">
      <h2>窗口背景</h2>
      <div className="row-actions">
        <input
          ref={input}
          type="file"
          accept="image/jpeg,image/png,image/webp"
          hidden
          aria-label="选择本机图片"
          onChange={(e) => {
            const file = e.target.files?.[0];
            if (file) void change(file);
          }}
        />
        <button className="btn" disabled={busy} onClick={() => input.current?.click()}>
          <Image size={16} />
          选择图片
        </button>
        {wall && (
          <button className="btn" disabled={busy} onClick={() => void change()}>
            <RotateCcw size={15} />
            恢复默认
          </button>
        )}
      </div>
      <p className="note">图片会自动虚化，只在本机保存模糊缩略图。</p>
    </div>
  );
}
