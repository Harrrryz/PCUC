import { Segmented } from "../components";
import { useTheme, type ThemeChoice } from "../theme";

const THEME_OPTIONS: Array<{ value: ThemeChoice; label: string }> = [
  { value: "system", label: "跟随系统" },
  { value: "light", label: "浅色" },
  { value: "dark", label: "深色" },
];

export function SettingsPage() {
  const { choice, setChoice } = useTheme();
  return (
    <section className="page narrow">
      <h1>设置</h1>
      <div className="card setting">
        <span>外观</span>
        <Segmented label="外观" options={THEME_OPTIONS} value={choice} onChange={setChoice} />
      </div>
    </section>
  );
}
