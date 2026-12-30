import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { loadTaskbarItems, saveTaskbarItems, type TaskbarItem } from "../api";
import { tr } from "../language";

const ITEMS: Array<{ id: TaskbarItem; label: string }> = [
  { id: "cpu_temperature", label: tr("CPU temperature", "CPU 温度") },
  { id: "cpu_power", label: tr("CPU power", "CPU 功耗") },
  { id: "gpu_temperature", label: tr("GPU temperature", "显卡温度") },
  { id: "gpu_power", label: tr("GPU power", "显卡功耗") },
];

/** 任务栏右下角显示哪些数字；都不选就不显示。 */
export function TaskbarSetting() {
  const queryClient = useQueryClient();
  const items = useQuery({ queryKey: ["taskbar"], queryFn: loadTaskbarItems });
  const save = useMutation({
    mutationFn: saveTaskbarItems,
    onSettled: () => queryClient.invalidateQueries({ queryKey: ["taskbar"] }),
  });
  if (!items.data) {
    return null;
  }
  // 保存期间先显示新的选择。
  const chosen = save.isPending ? save.variables : items.data;
  const toggle = (id: TaskbarItem) =>
    save.mutate(chosen.includes(id) ? chosen.filter((item) => item !== id) : [...chosen, id]);
  return (
    <div className="setting">
      <span>{tr("Numbers on the taskbar", "任务栏数字")}</span>
      <p className="muted hint">
        {tr(
          "Next to the clock. If you don't see them, click ^ and drag them onto the taskbar.",
          "显示在时间旁边。看不到时，点 ^ 把它拖到任务栏上。",
        )}
      </p>
      <div className="setting-choices">
        {ITEMS.map(({ id, label }) => (
          <label key={id}>
            <input
              type="checkbox"
              checked={chosen.includes(id)}
              disabled={save.isPending}
              onChange={() => toggle(id)}
            />
            {label}
          </label>
        ))}
      </div>
      {save.error && <p className="danger">{save.error.message}</p>}
    </div>
  );
}
