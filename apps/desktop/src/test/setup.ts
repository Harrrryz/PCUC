import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import React from "react";
import { afterEach } from "vitest";
import { vi } from "vitest";

vi.mock("echarts-for-react", () => ({
  default: ({
    option,
  }: {
    option?: {
      series?: Array<{
        id?: string;
        name?: string;
        markLine?: {
          data?: Array<{
            name?: string;
            xAxis?: string | number;
          }>;
        };
      }>;
      xAxis?:
        | {
            min?: number;
            max?: number;
          }
        | Array<{
            min?: number;
            max?: number;
          }>;
      yAxis?:
        | Array<{
            name?: string;
          }>
        | {
            name?: string;
          };
    };
  }) => {
    const xAxis = Array.isArray(option?.xAxis) ? option?.xAxis[0] : option?.xAxis;
    const yAxis = Array.isArray(option?.yAxis) ? option?.yAxis : option?.yAxis ? [option.yAxis] : [];
    const firstMarkLine = option?.series?.[0]?.markLine?.data?.[0];

    return React.createElement("div", {
      "data-testid": "hardware-wave-chart",
      "data-series": JSON.stringify(option?.series?.map((series) => series.name) ?? []),
      "data-series-ids": JSON.stringify(option?.series?.map((series) => series.id ?? "") ?? []),
      "data-x-axis-min": xAxis?.min !== undefined ? String(xAxis.min) : "",
      "data-x-axis-max": xAxis?.max !== undefined ? String(xAxis.max) : "",
      "data-y-axis-names": JSON.stringify(yAxis.map((axis) => axis.name ?? "")),
      "data-mark-line-name": firstMarkLine?.name ?? "",
      "data-mark-line-x-axis": firstMarkLine?.xAxis !== undefined ? String(firstMarkLine.xAxis) : "",
    });
  },
}));

afterEach(() => {
  cleanup();
});
