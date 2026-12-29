import { useSyncExternalStore } from "react";

import { streamChat, type ChatMessage } from "./api";
import { findFanPlan, listSteps, type ChatStep, type FanPlan } from "./chatSteps";
import { tr } from "./language";

const STORAGE_KEY = "pcuc-chat";

/** 正在进行，或者没有成功完成的一次提问。 */
export interface PendingTurn {
  question: string;
  text: string;
  /** 到目前为止查询过的内容。 */
  messages: ChatMessage[];
  /** 没有在查询，也没有在输出文字时，AI 正在做什么。 */
  activity: string;
  /** 从什么时候开始等，用来显示已经等了多久。 */
  waitingSince: number;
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
  /** 回答之前查询过的内容。 */
  steps: ChatStep[];
  fanPlan: FanPlan | null;
}

/** 只显示问题和回答；一次回答中途查询过数据时，前后的文字合并。 */
export function toDisplay(history: ChatMessage[]): DisplayMessage[] {
  const shown: DisplayMessage[] = [];
  let turn: ChatMessage[] = [];
  const finishTurn = () => {
    const text = turn
      .filter(({ role, content }) => role === "assistant" && content?.trim())
      .map(({ content }) => content)
      .join("\n\n");
    if (text) {
      shown.push({ role: "assistant", text, steps: listSteps(turn), fanPlan: findFanPlan(turn) });
    }
    turn = [];
  };
  for (const message of history) {
    if (message.role === "user") {
      finishTurn();
      shown.push({ role: "user", text: message.content ?? "", steps: [], fanPlan: null });
    } else {
      turn.push(message);
    }
  }
  finishTurn();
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
  update({
    pending: {
      question,
      text: "",
      messages: [],
      activity: tr("Connecting", "正在连接"),
      waitingSince: Date.now(),
      state: "running",
    },
  });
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
          return void patch({ activity: tr("Thinking", "正在思考"), waitingSince: Date.now() });
        case "message": {
          const messages = [...state.pending!.messages, event.message];
          const isLookingUp = listSteps(messages).some((step) => step.state === "running");
          return void patch({
            messages,
            text: state.pending!.text && `${state.pending!.text.trimEnd()}\n\n`,
            activity: isLookingUp ? "" : tr("Reading the data", "正在看查到的数据"),
            waitingSince: event.message.role === "assistant" || !isLookingUp ? Date.now() : state.pending!.waitingSince,
          });
        }
        case "done":
          isFinished = true;
          return update({ history: [...sent, ...event.messages], pending: null });
        case "error":
          throw new Error(event.message);
      }
    });
    if (!isFinished && isCurrent()) {
      throw new Error(tr("Lost the connection to the recorder. Please try again.", "和录制器的连接中断了，请重试"));
    }
  } catch (error) {
    if (isCurrent()) {
      const message =
        error instanceof TypeError
          ? tr("Can't reach the recorder. Please try again.", "连不上录制器，请重试")
          : (error as Error).message;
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
