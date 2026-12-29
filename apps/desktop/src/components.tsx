import type { ReactNode } from "react";
import { tr } from "./language";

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
    <Message title={isOffline ? tr("Can't reach the recorder", "连不上录制器") : tr("Couldn't load", "读取失败")}>
      {isOffline ? (
        <p>
          {tr(
            "The recorder isn't running. Restart your PC. If that doesn't help, reinstall PCUC.",
            "录制器没有在运行。请重新启动电脑；还是不行就重新安装 PCUC。",
          )}
        </p>
      ) : (
        <p>{error.message}</p>
      )}
      <button type="button" onClick={retry}>
        {tr("Retry", "重试")}
      </button>
    </Message>
  );
}
