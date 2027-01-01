import type { GpuError } from "../api";
import { describeGpuState, formatApp, formatShortDate } from "../format";
import { LIST_SEPARATOR, tr } from "../language";

/** 显示报错前一刻占用显卡最多的软件，没有时显示当时在用的软件。 */
export function GpuErrorList({ errors }: { errors: GpuError[] }) {
  return (
    <ul className="gpu-errors">
      {[...errors].reverse().map((error) => {
        const app = error.gpu_app ?? error.foreground_app;
        return (
          <li
            key={error.at_utc}
            title={`${tr("Windows event", "Windows 事件编号")} ${error.event_ids.join(LIST_SEPARATOR)}`}
          >
            <span className="spread">
              <b className="ellipsis">{app === null ? tr("Unknown app", "不清楚是什么软件") : formatApp(app)}</b>
              <span className="muted">{formatShortDate(Date.parse(error.at_utc))}</span>
            </span>
            <span className="muted">{describeGpuState(error)}</span>
          </li>
        );
      })}
    </ul>
  );
}

export const GPU_ERRORS_TITLE = tr("GPU driver errors", "显卡驱动报错");
export const GPU_ERRORS_HINT = tr(
  "The app, clock and voltage are from just before the error. An unstable GPU overclock or undervolt can cause these errors, but so can the driver or the app itself.",
  "软件、频率和电压是报错前一刻的。显卡超频或降压不稳会造成报错，驱动或软件本身的问题也会。",
);
