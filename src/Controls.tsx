import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { Check, ChevronDown, Copy, X, type LucideIcon } from 'lucide-react';

export { AgentMark } from './Identity';
export function SmallButton({
  icon: Icon,
  label,
  onClick,
  busy = false,
  disabled = false,
}: {
  icon: LucideIcon;
  label: string;
  onClick: () => void;
  busy?: boolean;
  disabled?: boolean;
}) {
  return (
    <button
      className="icon-btn"
      type="button"
      aria-label={label}
      title={label}
      disabled={disabled || busy}
      onClick={onClick}
    >
      <Icon aria-hidden size={17} className={busy ? 'spin' : ''} />
    </button>
  );
}
export function Choice({
  label,
  value,
  onChange,
  options,
  icon: Icon,
  active = false,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  options: [string, string][];
  icon?: LucideIcon;
  active?: boolean;
}) {
  return (
    <label className={'choice' + (active ? ' active' : '')}>
      {Icon && <Icon size={15} aria-hidden />}
      <span>{options.find(([id]) => id === value)?.[1] ?? label}</span>
      <ChevronDown size={13} aria-hidden />
      <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)}>
        {options.map(([id, text]) => (
          <option key={id} value={id}>
            {text}
          </option>
        ))}
      </select>
    </label>
  );
}
export function PathLine({ value }: { value: string }) {
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState(false);
  return (
    <div className="path-line">
      <code>{value.replace(/\//g, '\\')}</code>
      <SmallButton
        label={copied ? '已复制' : '复制路径'}
        icon={copied ? Check : Copy}
        onClick={async () => {
          try {
            await navigator.clipboard.writeText(value);
            setCopied(true);
            setTimeout(() => setCopied(false), 1400);
          } catch {
            setError(true);
          }
        }}
      />
      {error && <small>请手动复制</small>}
    </div>
  );
}
export function Modal({
  title,
  onClose,
  children,
  busy = false,
  wide = false,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  busy?: boolean;
  wide?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const node = ref.current!;
    node.showModal();
    return () => node.close();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-labelledby={id}
      className={wide ? 'wide' : ''}
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) onClose();
      }}
    >
      <div className="dialog-head">
        <h1 id={id}>{title}</h1>
        <SmallButton label="关闭对话框" icon={X} disabled={busy} onClick={onClose} />
      </div>
      {children}
    </dialog>
  );
}
