import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, beforeEach, vi } from "vitest";

// 大部分测试检查中文文字；英文由 english.test.tsx 检查。
localStorage.setItem("pcuc-language", "zh");

// jsdom 没有画布，图表内容由 charts 目录下的纯函数测试覆盖。
vi.mock("../charts/Chart", () => ({
  Chart: ({ label }: { label: string }) => createElement("div", { role: "img", "aria-label": label }),
}));

// jsdom 没有实现模态弹窗。
HTMLDialogElement.prototype.showModal = function () {
  this.open = true;
};
HTMLDialogElement.prototype.close = function () {
  this.open = false;
  this.dispatchEvent(new Event("close"));
};

beforeEach(() => {
  localStorage.clear();
  // 大部分测试不关心第一次打开时的检查。
  localStorage.setItem("pcuc-setup-seen", "1");
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
