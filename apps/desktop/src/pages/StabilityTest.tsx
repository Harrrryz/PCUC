import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { Link } from "react-router-dom";

import {
  loadTestTools,
  startStabilityTest,
  stopStabilityTest,
  type ActiveTest,
  type CoreTuningEntry,
  type StabilityStatus,
} from "../api";
import { Segmented } from "../components";
import { formatSeconds } from "../format";
import {
  buildPlan,
  describeProgress,
  DURATIONS,
  estimateSeconds,
  findPendingCores,
  type Content,
  type Duration,
} from "../stability";
import { tr } from "../language";

export function TestProgress({ active }: { active: ActiveTest }) {
  const queryClient = useQueryClient();
  const stop = useMutation({
    mutationFn: stopStabilityTest,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["stability"] }),
  });
  return (
    <p className="change" role="status">
      {describeProgress(active)}
      <button type="button" className="text" disabled={stop.isPending} onClick={() => stop.mutate()}>
        {tr("Stop", "停止")}
      </button>
    </p>
  );
}

export function TestDialog({
  cores,
  status,
  onClose,
}: {
  cores: CoreTuningEntry[];
  status: StabilityStatus;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const queryClient = useQueryClient();
  const [content, setContent] = useState<Content>("both");
  const [duration, setDuration] = useState<Duration>("quick");
  const [scope, setScope] = useState<"pending" | "all">("pending");
  const tools = useQuery({ queryKey: ["test-tools"], queryFn: loadTestTools });

  useEffect(() => {
    dialog.current?.showModal();
  }, []);

  const all = cores.map((core) => core.core_index);
  const pending = findPendingCores(cores, status.cores, DURATIONS[duration].coreSeconds);
  // 全都要测或全都测过时，不需要选范围。
  const canChooseScope = content !== "multi" && pending.length > 0 && pending.length < all.length;
  const plan = buildPlan(content, duration, canChooseScope && scope === "pending" ? pending : all);
  const missing = tools.data
    ? [
        ...(plan.multi_seconds !== null && !tools.data.cinebench ? ["Cinebench R23"] : []),
        ...(plan.cores.length > 0 && !tools.data.corecycler ? ["CoreCycler"] : []),
      ]
    : [];
  const start = useMutation({
    mutationFn: () => startStabilityTest(plan),
    onSuccess: async () => {
      await Promise.all(["stability", "live"].map((key) => queryClient.invalidateQueries({ queryKey: [key] })));
      dialog.current?.close();
    },
  });

  return (
    <dialog
      ref={dialog}
      aria-label={tr("Stability test", "稳定性测试")}
      onClose={onClose}
      onClick={(event) => event.target === dialog.current && dialog.current.close()}
    >
      <div className="dialog-body">
        <header>
          <div>
            <h1>{tr("Stability test", "稳定性测试")}</h1>
            <p className="muted">
              {tr("About", "大约")} {formatSeconds(estimateSeconds(plan))}
            </p>
          </div>
          <button type="button" aria-label={tr("Close", "关闭")} onClick={() => dialog.current?.close()}>
            ✕
          </button>
        </header>
        <Segmented
          label={tr("Content", "内容")}
          options={[
            { value: "both", label: tr("Multi + single core", "多核 + 单核") },
            { value: "multi", label: tr("Multi-core only", "只测多核") },
            { value: "single", label: tr("Single-core only", "只测单核") },
          ]}
          value={content}
          onChange={setContent}
        />
        <Segmented
          label={tr("Duration", "时长")}
          options={(Object.keys(DURATIONS) as Duration[]).map((value) => ({ value, label: DURATIONS[value].label }))}
          value={duration}
          onChange={setDuration}
        />
        {canChooseScope && (
          <Segmented
            label={tr("Cores", "核心")}
            options={[
              {
                value: "pending",
                label: tr(`${pending.length} changed or not passed`, `改过或没通过的 ${pending.length} 个`),
              },
              { value: "all", label: tr(`All ${all.length}`, `全部 ${all.length} 个`) },
            ]}
            value={scope}
            onChange={setScope}
          />
        )}
        <p>
          {tr(
            "Save your work first: the PC may crash if the undervolt is unstable.",
            "请先保存手头的工作：降压不稳时，电脑可能会死机。",
          )}
        </p>
        {start.isError && <p className="danger">{start.error.message}</p>}
        {tools.isError && <p className="danger">{tr("Couldn't load the test tools", "读取测试工具失败")}</p>}
        {missing.length > 0 ? (
          <p>
            {tr(`${missing.join(" and ")} not found.`, `没有找到 ${missing.join(" 和 ")}。`)}{" "}
            <Link to="/settings">{tr("Download in settings", "去设置里下载")}</Link>
          </p>
        ) : (
          <button
            type="button"
            className="primary"
            disabled={!tools.data || start.isPending}
            onClick={() => start.mutate()}
          >
            {start.isPending ? tr("Starting…", "正在启动…") : tr("Start test", "开始测试")}
          </button>
        )}
      </div>
    </dialog>
  );
}
