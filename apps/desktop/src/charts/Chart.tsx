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
  onHover?: (isHovering: boolean) => void;
  /** 实时跟随时填写：新数据到来后，时间轴连续平移到新的范围，而不是跳过去。 */
  glide?: Glide;
}

interface Glide {
  range: VisibleRange;
  refreshMs: number;
  isPaused: boolean;
}

/** 落后较多时（例如鼠标刚移开）快速追上。 */
const CATCH_UP_MS = 400;
const MIN_FRAME_MS = 33;
/** 每次至少移动这么多像素才重画，避免白白占用 CPU。 */
const MIN_STEP_PX = 0.25;

const isSameRange = (left: VisibleRange, right: VisibleRange) =>
  left.startMs === right.startMs && left.endMs === right.endMs;

/** 只有整体平移才适合连续移动；切换时间段时直接跳过去。 */
const isShift = (from: VisibleRange, to: VisibleRange, refreshMs: number) =>
  Math.abs(to.startMs - from.startMs - (to.endMs - from.endMs)) < refreshMs * 3 &&
  to.endMs >= from.endMs &&
  to.endMs - from.endMs < from.endMs - from.startMs;

function setAxisRange(chart: ECharts, axisCount: number, { startMs, endMs }: VisibleRange) {
  chart.setOption({ xAxis: Array.from({ length: axisCount }, () => ({ min: startMs, max: endMs })) });
}

const countAxes = ({ xAxis }: EChartsCoreOption) => (Array.isArray(xAxis) ? xAxis.length : 1);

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

/** 放大后左右滑动触控板，或按住 Shift 滚动滚轮；返回是否已经处理。 */
function panByWheel(chart: ECharts, event: WheelEvent, width: number): boolean {
  const distance = event.shiftKey && event.deltaX === 0 ? event.deltaY : event.deltaX;
  const isSideways = event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY);
  const zoom = (chart.getOption().dataZoom as Array<{ start: number; end: number }> | undefined)?.[0];
  if (!isSideways || !zoom || zoom.end - zoom.start > 99.9) {
    return false;
  }
  const span = zoom.end - zoom.start;
  const start = Math.min(100 - span, Math.max(0, zoom.start + (distance / Math.max(1, width)) * span));
  chart.dispatchAction({ type: "dataZoom", start, end: start + span });
  // 鼠标没动，但下面的内容变了。
  chart.dispatchAction({ type: "showTip", x: event.offsetX, y: event.offsetY });
  return true;
}

export function Chart({ label, option, height, visible, onZoom, onPointer, onHover, glide }: ChartProps) {
  const element = useRef<HTMLDivElement>(null);
  const chart = useRef<ECharts | null>(null);
  /** 平移过程中时间轴实际显示的范围。 */
  const axisRange = useRef<VisibleRange | null>(null);
  const pointer = useRef<[number, number] | null>(null);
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
      pointer.current = [offsetX, offsetY];
      if (!pointerHandler.current) {
        return;
      }
      const isInside = instance.containPixel({ gridIndex: "all" }, [offsetX, offsetY]);
      pointerHandler.current(isInside ? Number(instance.convertFromPixel({ xAxisIndex: 0 }, offsetX)) : null);
    });
    instance.getZr().on("dblclick", () => {
      if (readZoom(instance)) {
        instance.dispatchAction({ type: "dataZoom", start: 0, end: 100 });
      }
    });
    instance.getZr().on("globalout", () => {
      pointer.current = null;
      pointerHandler.current?.(null);
    });
    const container = element.current!;
    // ECharts 收到滚轮事件就会阻止页面滚动，所以赶在它之前，只把缩放留给它。
    const onWheel = (event: WheelEvent) => {
      if (event.ctrlKey) {
        return;
      }
      event.stopPropagation();
      if (panByWheel(instance, event, container.clientWidth)) {
        // 否则浏览器会当成后退或滚动页面。
        event.preventDefault();
      }
    };
    container.addEventListener("wheel", onWheel, { passive: false, capture: true });
    const observer = new ResizeObserver(() => instance.resize());
    observer.observe(container);
    return () => {
      container.removeEventListener("wheel", onWheel, { capture: true });
      observer.disconnect();
      instance.dispose();
      chart.current = null;
    };
  }, []);

  useEffect(() => {
    const instance = chart.current!;
    const from = axisRange.current;
    instance.setOption(option, { notMerge: true });
    if (glide && from && isShift(from, glide.range, glide.refreshMs)) {
      setAxisRange(instance, countAxes(option), from);
    } else {
      axisRange.current = glide?.range ?? null;
      if (visible) {
        applyZoom(instance, visible);
      }
    }
    if (pointer.current) {
      // 重建会清掉提示框，在鼠标原来的位置重新显示。
      const [x, y] = pointer.current;
      instance.dispatchAction({ type: "showTip", x, y });
    }
    // 只在内容变化时重建；时间段变化由下面的 effect 处理。
  }, [option]);

  useEffect(() => {
    const instance = chart.current!;
    if (glide) {
      instance.dispatchAction({ type: "dataZoom", start: 0, end: 100 }, { silent: true });
      return;
    }
    axisRange.current = null;
    if (visible) {
      applyZoom(instance, visible);
    }
  }, [glide === undefined, glide ? null : visible?.startMs, glide ? null : visible?.endMs]);

  useEffect(() => {
    const from = axisRange.current;
    if (!glide || glide.isPaused || !from || isSameRange(from, glide.range)) {
      return;
    }
    const to = glide.range;
    const shiftMs = to.endMs - from.endMs;
    const durationMs = shiftMs > glide.refreshMs * 1.5 ? CATCH_UP_MS : glide.refreshMs;
    const msPerPixel = (to.endMs - to.startMs) / Math.max(1, element.current!.clientWidth);
    const frameMs = Math.max(MIN_FRAME_MS, (MIN_STEP_PX * msPerPixel * durationMs) / Math.max(1, shiftMs));
    const axisCount = countAxes(option);
    const startedAt = performance.now();
    let drawnAt = startedAt;
    let frame = requestAnimationFrame(function step(now) {
      const progress = Math.min(1, Math.max(0, (now - startedAt) / durationMs));
      if (progress === 1 || now - drawnAt >= frameMs) {
        drawnAt = now;
        axisRange.current = {
          startMs: from.startMs + (to.startMs - from.startMs) * progress,
          endMs: from.endMs + shiftMs * progress,
        };
        setAxisRange(chart.current!, axisCount, axisRange.current);
      }
      if (progress < 1) {
        frame = requestAnimationFrame(step);
      }
    });
    return () => cancelAnimationFrame(frame);
  }, [option, glide === undefined, glide?.isPaused]);

  return (
    <div
      ref={element}
      role="img"
      aria-label={label}
      style={{ height: height ?? "100%" }}
      onPointerEnter={() => onHover?.(true)}
      onPointerLeave={() => onHover?.(false)}
    />
  );
}
