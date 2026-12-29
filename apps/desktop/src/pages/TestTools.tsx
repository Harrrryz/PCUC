import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { downloadTestTool, loadTestTools, saveTestTool, stopStabilityTest, useStability, type TestTool } from "../api";
import { tr } from "../language";

const TOOLS: Array<{ id: TestTool; name: string; purpose: string; size: string }> = [
  { id: "cinebench", name: "Cinebench R23", purpose: tr("tests all cores together", "测多核"), size: "250 MB" },
  { id: "corecycler", name: "CoreCycler", purpose: tr("tests one core at a time", "逐个核心测试"), size: "43 MB" },
];

/** 调校页的测试要用到的工具；平时不需要管。 */
export function TestTools() {
  const queryClient = useQueryClient();
  const tools = useQuery({ queryKey: ["test-tools"], queryFn: loadTestTools });
  const status = useStability();
  const active = status.data?.active ?? null;
  const isBusy = active !== null;

  useEffect(() => {
    if (!isBusy) {
      void queryClient.invalidateQueries({ queryKey: ["test-tools"] });
    }
  }, [isBusy, queryClient]);

  if (!tools.data) {
    return null;
  }
  return (
    <>
      {TOOLS.map((tool) => (
        <ToolRow
          key={tool.id}
          {...tool}
          path={tools.data[tool.id]}
          isBusy={isBusy}
          percent={active?.kind === "download" && active.tool === tool.id ? active.percent : null}
        />
      ))}
      {status.data?.download_error && <p className="danger">{status.data.download_error}</p>}
    </>
  );
}

function ToolRow({
  id,
  name,
  purpose,
  size,
  path,
  percent,
  isBusy,
}: (typeof TOOLS)[number] & { path: string | null; percent: number | null; isBusy: boolean }) {
  const queryClient = useQueryClient();
  const [location, setLocation] = useState<string | null>(null);
  const refresh = (key: string) => queryClient.invalidateQueries({ queryKey: [key] });
  const download = useMutation({ mutationFn: () => downloadTestTool(id), onSuccess: () => refresh("stability") });
  const stop = useMutation({ mutationFn: stopStabilityTest, onSuccess: () => refresh("stability") });
  const save = useMutation({
    mutationFn: (value: string) => saveTestTool(id, value),
    onSuccess: async () => {
      await refresh("test-tools");
      setLocation(null);
    },
  });
  const error = download.error ?? save.error;

  return (
    <div className="setting">
      <div className="spread">
        <span>
          {name}
          <span className="muted hint"> {purpose}</span>
        </span>
        {percent !== null ? (
          <span>
            {percent >= 99
              ? tr("Checking and extracting…", "正在检查和解压…")
              : `${tr("Downloading", "正在下载")} ${percent}%`}
            <button type="button" className="text" onClick={() => stop.mutate()}>
              {tr("Cancel", "取消")}
            </button>
          </span>
        ) : path ? (
          <span className="muted" title={path}>
            {tr("Found", "已找到")}
          </span>
        ) : (
          location === null && (
            <span className="tool-actions">
              <button type="button" onClick={() => setLocation("")}>
                {tr("I already have it", "我已经有了")}
              </button>
              <button
                type="button"
                className="primary"
                disabled={isBusy || download.isPending}
                onClick={() => download.mutate()}
              >
                {tr(`Download (${size})`, `下载（${size}）`)}
              </button>
            </span>
          )
        )}
      </div>
      {location !== null && !path && (
        <form
          className="tool-actions"
          onSubmit={(event) => {
            event.preventDefault();
            // 从资源管理器“复制为路径”会带引号。
            save.mutate(location.trim().replace(/^"|"$/g, ""));
          }}
        >
          <input
            aria-label={tr(`Location of ${name}`, `${name} 的位置`)}
            placeholder={tr("Paste the folder it is in", "粘贴它所在的文件夹")}
            value={location}
            onChange={(event) => setLocation(event.target.value)}
          />
          <button type="submit" className="primary" disabled={location.trim() === "" || save.isPending}>
            {tr("OK", "确定")}
          </button>
          <button type="button" onClick={() => setLocation(null)}>
            {tr("Cancel", "取消")}
          </button>
        </form>
      )}
      {error && <p className="danger">{error.message}</p>}
    </div>
  );
}
