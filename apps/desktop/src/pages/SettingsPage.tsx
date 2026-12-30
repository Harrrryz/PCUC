import { Link } from "react-router-dom";

import { useLiveStatus } from "../api";
import { Segmented } from "../components";
import { formatBytes } from "../format";
import { Toolbar } from "../Shell";
import { useTheme, type ThemeChoice } from "../theme";
import { AiSettingsSection } from "./AiSettings";
import { AutostartSetting } from "./AutostartSetting";
import { TaskbarSetting } from "./TaskbarSetting";
import { TestTools } from "./TestTools";
import { LANGUAGE, setLanguage, tr, type Language } from "../language";

const THEME_OPTIONS: Array<{ value: ThemeChoice; label: string }> = [
  { value: "system", label: tr("System", "跟随系统") },
  { value: "light", label: tr("Light", "浅色") },
  { value: "dark", label: tr("Dark", "深色") },
];

/** 语言名称始终用自己的文字写，选错了也能认出来。 */
const LANGUAGE_OPTIONS: Array<{ value: Language; label: string }> = [
  { value: "en", label: "English" },
  { value: "zh", label: "简体中文" },
];

export function SettingsPage() {
  const { choice, setChoice } = useTheme();
  const live = useLiveStatus();
  return (
    <section className="page">
      <Toolbar title={tr("Settings", "设置")} />
      <div className="page-body">
        <div className="setting spread">
          <span>{tr("Language", "语言")}</span>
          <Segmented
            label={tr("Language", "语言")}
            options={LANGUAGE_OPTIONS}
            value={LANGUAGE}
            onChange={setLanguage}
          />
        </div>
        <div className="setting spread">
          <span>{tr("Appearance", "外观")}</span>
          <Segmented label={tr("Appearance", "外观")} options={THEME_OPTIONS} value={choice} onChange={setChoice} />
        </div>
        <AutostartSetting />
        <TaskbarSetting />
        {live.data && (
          <div className="setting spread">
            <span>
              {tr("Live data", "实时数据")}
              <p className="muted hint">
                {tr(
                  `Last ${live.data.retention_hours} hours, up to ${formatBytes(live.data.max_bytes)}`,
                  `最近 ${live.data.retention_hours} 小时，最多 ${formatBytes(live.data.max_bytes)}`,
                )}
              </p>
            </span>
            <b>
              {tr("About", "约")} {formatBytes(live.data.used_bytes)}
            </b>
          </div>
        )}
        <div className="setting spread">
          <span>{tr("Hardware data", "硬件数据")}</span>
          <Link to="/setup">{tr("Check what can be read", "检查能不能读到")}</Link>
        </div>
        <h2 className="setting-group">AI</h2>
        <AiSettingsSection />
        <h2 className="setting-group">{tr("Test tools", "测试工具")}</h2>
        <TestTools />
      </div>
    </section>
  );
}
