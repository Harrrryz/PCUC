import { Link } from "react-router-dom";

import { useLiveStatus } from "../api";
import { Segmented } from "../components";
import { formatBytes } from "../format";
import { Toolbar } from "../Shell";
import { useTheme, type ThemeChoice } from "../theme";
import { AiSettingsSection } from "./AiSettings";
import { TestTools } from "./TestTools";

const THEME_OPTIONS: Array<{ value: ThemeChoice; label: string }> = [
  { value: "system", label: "跟随系统" },
  { value: "light", label: "浅色" },
  { value: "dark", label: "深色" },
];

export function SettingsPage() {
  const { choice, setChoice } = useTheme();
  const live = useLiveStatus();
  return (
    <section className="page">
      <Toolbar title="设置" />
      <div className="page-body">
      <div className="setting spread">
        <span>外观</span>
        <Segmented label="外观" options={THEME_OPTIONS} value={choice} onChange={setChoice} />
      </div>
      {live.data && (
        <div className="setting spread">
          <span>
            实时数据
            <p className="muted hint">
              最近 {live.data.retention_hours} 小时，最多 {formatBytes(live.data.max_bytes)}
            </p>
          </span>
          <b>约 {formatBytes(live.data.used_bytes)}</b>
        </div>
      )}
      <div className="setting spread">
        <span>硬件数据</span>
        <Link to="/setup">检查能不能读到</Link>
      </div>
        <h2 className="setting-group">AI</h2>
        <AiSettingsSection />
        <h2 className="setting-group">测试工具</h2>
        <TestTools />
      </div>
    </section>
  );
}
