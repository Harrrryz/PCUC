import { useQuery } from "@tanstack/react-query";

import { loadLiveStatus } from "../api";
import { Segmented } from "../components";
import { formatBytes } from "../format";
import { useTheme, type ThemeChoice } from "../theme";

const THEME_OPTIONS: Array<{ value: ThemeChoice; label: string }> = [
  { value: "system", label: "跟随系统" },
  { value: "light", label: "浅色" },
  { value: "dark", label: "深色" },
];

export function SettingsPage() {
  const { choice, setChoice } = useTheme();
  const live = useQuery({ queryKey: ["live"], queryFn: loadLiveStatus });
  return (
    <section className="page narrow">
      <h1>设置</h1>
      <div className="card setting">
        <span>外观</span>
        <Segmented label="外观" options={THEME_OPTIONS} value={choice} onChange={setChoice} />
      </div>
      {live.data && (
        <div className="card setting">
          <span>
            实时数据
            <p className="muted hint">
              保留最近 {live.data.retention_hours} 小时，最多 {formatBytes(live.data.max_bytes)}。保存的录制不受影响。
            </p>
          </span>
          <b>约 {formatBytes(live.data.used_bytes)}</b>
        </div>
      )}
    </section>
  );
}
