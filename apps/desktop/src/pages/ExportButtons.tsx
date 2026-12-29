import { useMutation, useQueryClient } from "@tanstack/react-query";

import { loadAnalysis, loadAppUsage, loadRecorderStatus, loadStability } from "../api";
import type { VisibleRange } from "../charts/Chart";
import { renderSvg } from "../charts/renderSvg";
import { buildReport, renderHtml, renderText, type Report } from "../report";

function download(fileName: string, content: string) {
  const url = URL.createObjectURL(new Blob([content], { type: "text/html" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = fileName;
  link.click();
  // 立即释放可能会中断下载。
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

export function ExportButtons({ sessionId, bounds }: { sessionId: string; bounds: VisibleRange }) {
  const queryClient = useQueryClient();
  const load = async (): Promise<Report> => {
    // 分析页已经读过的直接使用。
    const [analysis, usage, stability, status] = await Promise.all([
      queryClient.fetchQuery({ queryKey: ["analysis", sessionId], queryFn: () => loadAnalysis(sessionId) }),
      queryClient.fetchQuery({ queryKey: ["app-usage", sessionId], queryFn: () => loadAppUsage(sessionId) }),
      loadStability(),
      loadRecorderStatus(),
    ]);
    return buildReport({ cpuName: status.runtime.cpu_name, ...bounds, analysis, usage, stability });
  };
  const save = useMutation({
    mutationFn: async () => {
      const report = await load();
      download(report.fileName, renderHtml(report, renderSvg));
    },
  });
  const copy = useMutation({ mutationFn: async () => navigator.clipboard.writeText(renderText(await load())) });
  return (
    <>
      <button type="button" title="保存成一个网页文件" disabled={save.isPending} onClick={() => save.mutate()}>
        {save.isPending ? "正在导出…" : save.isError ? "导出失败，重试" : "导出"}
      </button>
      <button type="button" title="可以贴给 AI 或发到论坛" disabled={copy.isPending} onClick={() => copy.mutate()}>
        {copy.isSuccess ? "已复制" : copy.isError ? "复制失败，重试" : "复制文字"}
      </button>
    </>
  );
}
