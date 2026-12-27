import type { ReactNode } from "react";

export function Segmented<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: Array<{ value: T; label: string }>;
  value: T;
  onChange: (value: T) => void;
}) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          role="radio"
          aria-checked={option.value === value}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

export function Message({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="message" role="status">
      <strong>{title}</strong>
      {children}
    </div>
  );
}

export function LoadError({ error, retry }: { error: Error; retry: () => void }) {
  const isOffline = error instanceof TypeError;
  return (
    <Message title={isOffline ? "连不上录制器" : "读取失败"}>
      {isOffline ? (
        <p>
          请先运行 <code>.\scripts\windows\start-phase2-recorder.ps1 -Serve</code>
        </p>
      ) : (
        <p>{error.message}</p>
      )}
      <button type="button" onClick={retry}>
        重试
      </button>
    </Message>
  );
}

export function Stat({ label, value, unit }: { label: string; value: string; unit?: string }) {
  return (
    <div className="stat">
      <span>{label}</span>
      <strong>
        {value}
        {unit && value !== "–" && <small> {unit}</small>}
      </strong>
    </div>
  );
}
