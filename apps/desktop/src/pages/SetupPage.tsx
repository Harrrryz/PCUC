import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Navigate, useNavigate } from "react-router-dom";

import { installDriver, loadSetup, loadWindow, openSdkPage, recheckHardware, toRange, useLiveStatus } from "../api";
import { LoadError, Message } from "../components";
import { describeSetup, SETUP_METRICS, type Fix, type SetupItem } from "../setup";
import { Toolbar } from "../Shell";
import { LivePage } from "./LivePage";
import { tr } from "../language";

const SEEN_KEY = "pcuc-setup-seen";
const RECENT_MS = 10_000;

/** 首页：第一次打开先检查。 */
export function HomePage() {
  return localStorage.getItem(SEEN_KEY) === null ? <Navigate to="/setup" replace /> : <LivePage />;
}

/** 第一次打开时显示：硬件数据能不能读到，缺什么就给一个按钮。 */
export function SetupPage() {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const isPaused = useLiveStatus().data?.is_paused === true;
  const setup = useQuery({ queryKey: ["setup"], queryFn: loadSetup, retry: true });
  const readings = useQuery({
    queryKey: ["setup-readings"],
    queryFn: () => loadWindow("live", toRange({ startMs: Date.now() - RECENT_MS, endMs: Date.now() }), SETUP_METRICS),
    refetchInterval: 2_000,
  });
  const action = useMutation({
    mutationFn: (run: () => Promise<void>) => run(),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["setup"] }),
  });

  if (setup.isError || readings.isError) {
    return <LoadError error={(setup.error ?? readings.error)!} retry={() => void queryClient.invalidateQueries()} />;
  }
  if (!setup.data || !readings.data) {
    return <Message title={tr("Checking…", "正在检查…")} />;
  }
  const items = describeSetup(setup.data, readings.data);
  const start = () => {
    localStorage.setItem(SEEN_KEY, "1");
    navigate("/");
  };
  return (
    <section className="page">
      <Toolbar title={tr("Check", "检查")} detail={setup.data.cpu_name}>
        <button type="button" disabled={action.isPending} onClick={() => action.mutate(recheckHardware)}>
          {tr("Check again", "重新检查")}
        </button>
      </Toolbar>
      <div className="page-body">
        {isPaused && (
          <p className="danger">
            {tr(
              "Logging is paused. Click “Resume logging” at the bottom left to check.",
              "记录已暂停，点左下角“继续记录”后才能检查。",
            )}
          </p>
        )}
        {!setup.data.is_elevated && (
          <p className="danger">
            {tr(
              "The recorder is not running as administrator, so some data can't be read. Please reinstall PCUC.",
              "录制器没有以管理员身份运行，读不到完整数据。请重新安装 PCUC。",
            )}
          </p>
        )}
        {items.map((item) => (
          <SetupRow
            key={item.name}
            item={item}
            isBusy={action.isPending}
            fix={(fix) => action.mutate(fix === "driver" ? installDriver : openSdkPage)}
          />
        ))}
        {action.isError && <p className="danger">{action.error.message}</p>}
        <p>
          <button type="button" className="primary" onClick={start}>
            {tr("Get started", "开始使用")}
          </button>
        </p>
      </div>
    </section>
  );
}

const FIX_LABELS: Record<Fix, string> = {
  driver: tr("Install driver", "安装驱动"),
  sdk: tr("Download from AMD", "去 AMD 官网下载"),
};

function SetupRow({ item, isBusy, fix }: { item: SetupItem; isBusy: boolean; fix: (fix: Fix) => void }) {
  const isOptional = item.fix === "sdk";
  return (
    <div className="setting spread">
      <span>
        <span className={item.value ? "ok" : isOptional ? "muted" : "danger"} aria-hidden="true">
          {item.value ? "✓" : isOptional ? "–" : "✕"}
        </span>{" "}
        {item.name}
      </span>
      {item.value ? (
        <b>{item.value}</b>
      ) : (
        <span>
          <span className="muted">{item.missing}</span>
          {item.fix && (
            <button type="button" className="text" disabled={isBusy} onClick={() => fix(item.fix!)}>
              {FIX_LABELS[item.fix]}
            </button>
          )}
        </span>
      )}
    </div>
  );
}
