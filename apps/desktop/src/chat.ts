import { useSyncExternalStore } from "react";

import { streamChat, type ChatMessage } from "./api";

const STORAGE_KEY = "pcuc-chat";

/** 正在进行，或者没有成功完成的一次提问。 */
export interface PendingTurn {
  question: string;
  text: string;
  /** AI 正在做什么。 */
  activity: string;
  state: "running" | "stopped" | "failed";
  error?: string;
}

export interface ChatState {
  /** 包括 AI 的思考和查询结果，下次提问要原样发回，不能改动。 */
  history: ChatMessage[];
  pending: PendingTurn | null;
}

export interface DisplayMessage {
  role: "user" | "assistant";
  text: string;
}

/** 只显示问题和回答；一次回答中途查询过数据时，前后的文字合并。 */
export function toDisplay(history: ChatMessage[]): DisplayMessage[] {
  const shown: DisplayMessage[] = [];
  for (const { role, content } of history) {
    if ((role !== "user" && role !== "assistant") || !content?.trim()) {
      continue;
    }
    const last = shown[shown.length - 1];
    if (role === "assistant" && last?.role === "assistant") {
      last.text += `\n\n${content}`;
    } else {
      shown.push({ role, text: content });
    }
  }
  return shown;
}

function readHistory(): ChatMessage[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "[]");
    return Array.isArray(saved) ? saved : [];
  } catch {
    return [];
  }
}

// 放在页面之外，切换到别的页面时回答不会中断。
let state: ChatState = { history: readHistory(), pending: null };
let controller: AbortController | null = null;
const listeners = new Set<() => void>();

function update(next: Partial<ChatState>) {
  state = { ...state, ...next };
  if (next.history) {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(state.history));
    } catch {
      // 存不下时只是下次打开看不到，不影响这次聊天。
    }
  }
  listeners.forEach((listener) => listener());
}

const patch = (changes: Partial<PendingTurn>) => state.pending && update({ pending: { ...state.pending, ...changes } });

export const useChat = () =>
  useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => state,
  );

export async function ask(question: string): Promise<void> {
  if (state.pending?.state === "running") {
    return;
  }
  const current = new AbortController();
  controller = current;
  const isCurrent = () => controller === current;
  const sent: ChatMessage[] = [...state.history, { role: "user", content: question }];
  update({ pending: { question, text: "", activity: "正在连接…", state: "running" } });
  try {
    let isFinished = false;
    await streamChat(sent, current.signal, (event) => {
      if (!isCurrent()) {
        return;
      }
      switch (event.type) {
        case "text":
          return void patch({ text: state.pending!.text + event.text, activity: "" });
        case "thinking":
          return void patch({ activity: "正在思考…" });
        case "activity":
          return void patch({
            text: state.pending!.text && `${state.pending!.text.trimEnd()}\n\n`,
            activity: `正在${event.text}…`,
          });
        case "done":
          isFinished = true;
          return update({ history: [...sent, ...event.messages], pending: null });
        case "error":
          throw new Error(event.message);
      }
    });
    if (!isFinished && isCurrent()) {
      throw new Error("和录制器的连接中断了，请重试");
    }
  } catch (error) {
    if (isCurrent()) {
      const message = error instanceof TypeError ? "连不上录制器，请重试" : (error as Error).message;
      patch({ state: "failed", activity: "", error: message });
    }
  }
}

export function stopAnswer() {
  controller?.abort();
  controller = null;
  patch({ state: "stopped", activity: "" });
}

export function clearChat() {
  controller?.abort();
  controller = null;
  update({ history: [], pending: null });
}
