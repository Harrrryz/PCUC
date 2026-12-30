import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { loadAutostart, saveAutostart } from "../api";
import { Segmented } from "../components";
import { tr } from "../language";

const OPTIONS: Array<{ value: "on" | "off"; label: string }> = [
  { value: "on", label: tr("On", "开") },
  { value: "off", label: tr("Off", "关") },
];

/** 不是用安装包装的就没有这个设置。 */
export function AutostartSetting() {
  const queryClient = useQueryClient();
  const autostart = useQuery({ queryKey: ["autostart"], queryFn: loadAutostart });
  const save = useMutation({
    mutationFn: saveAutostart,
    onSettled: () => queryClient.invalidateQueries({ queryKey: ["autostart"] }),
  });
  const isEnabled = save.isPending ? save.variables : autostart.data;
  if (typeof isEnabled !== "boolean") {
    return null;
  }
  const label = tr("Start with Windows", "开机自动运行");
  return (
    <div className="setting">
      <div className="spread">
        <span>
          {label}
          <p className="muted hint">
            {tr("When off, recording starts when you open PCUC", "关闭后，打开 PCUC 时才开始记录")}
          </p>
        </span>
        <Segmented
          label={label}
          options={OPTIONS}
          value={isEnabled ? "on" : "off"}
          onChange={(value) => save.mutate(value === "on")}
        />
      </div>
      {save.error && <p className="danger">{save.error.message}</p>}
    </div>
  );
}
