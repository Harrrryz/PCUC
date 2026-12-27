import { CustomChart, LineChart, ScatterChart } from "echarts/charts";
import {
  AxisPointerComponent,
  DataZoomComponent,
  GridComponent,
  MarkAreaComponent,
  TitleComponent,
  TooltipComponent,
} from "echarts/components";
import { init, use, type ECharts, type EChartsCoreOption } from "echarts/core";
import { CanvasRenderer } from "echarts/renderers";
import { useEffect, useRef } from "react";

use([
  AxisPointerComponent,
  CanvasRenderer,
  CustomChart,
  DataZoomComponent,
  GridComponent,
  LineChart,
  MarkAreaComponent,
  ScatterChart,
  TitleComponent,
  TooltipComponent,
]);

export interface VisibleRange {
  startMs: number;
  endMs: number;
}

interface ChartProps {
  label: string;
  option: EChartsCoreOption;
  /** 不填时铺满父元素。 */
  height?: number;
  /** 当前显示的时间段；单独传入，拖动缩放条时就不必重建图表。 */
  visible?: VisibleRange;
  onZoom?: (range: VisibleRange) => void;
  /** 鼠标所在的时刻，移出图表时为空。 */
  onPointer?: (ms: number | null) => void;
}

function readZoom(chart: ECharts): VisibleRange | null {
  const zoom = (chart.getOption().dataZoom as Array<{ startValue: number; endValue: number }> | undefined)?.[0];
  return zoom ? { startMs: zoom.startValue, endMs: zoom.endValue } : null;
}

function applyZoom(chart: ECharts, visible: VisibleRange) {
  const current = readZoom(chart);
  if (current && (current.startMs !== visible.startMs || current.endMs !== visible.endMs)) {
    // 静默更新，避免被当成用户手动缩放。
    chart.dispatchAction(
      { type: "dataZoom", startValue: visible.startMs, endValue: visible.endMs },
      { silent: true },
    );
  }
}

export function Chart({ label, option, height, visible, onZoom, onPointer }: ChartProps) {
  const element = useRef<HTMLDivElement>(null);
  const chart = useRef<ECharts | null>(null);
  const zoomHandler = useRef(onZoom);
  zoomHandler.current = onZoom;
  const pointerHandler = useRef(onPointer);
  pointerHandler.current = onPointer;

  useEffect(() => {
    const instance = init(element.current!);
    chart.current = instance;
    instance.on("datazoom", () => {
      const zoom = readZoom(instance);
      if (zoom) {
        zoomHandler.current?.(zoom);
      }
    });
    instance.getZr().on("mousemove", ({ offsetX, offsetY }) => {
      if (!pointerHandler.current) {
        return;
      }
      const isInside = instance.containPixel({ gridIndex: "all" }, [offsetX, offsetY]);
      pointerHandler.current(isInside ? Number(instance.convertFromPixel({ xAxisIndex: 0 }, offsetX)) : null);
    });
    instance.getZr().on("globalout", () => pointerHandler.current?.(null));
    const observer = new ResizeObserver(() => instance.resize());
    observer.observe(element.current!);
    return () => {
      observer.disconnect();
      instance.dispose();
      chart.current = null;
    };
  }, []);

  useEffect(() => {
    chart.current?.setOption(option, { notMerge: true });
    if (chart.current && visible) {
      applyZoom(chart.current, visible);
    }
    // 只在内容变化时重建；时间段变化由下面的 effect 处理。
  }, [option]);

  useEffect(() => {
    if (chart.current && visible) {
      applyZoom(chart.current, visible);
    }
  }, [visible?.startMs, visible?.endMs]);

  return <div ref={element} role="img" aria-label={label} style={{ height: height ?? "100%" }} />;
}
