import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode, useMemo } from "react";
import Markdown, { type Components } from "react-markdown";
import { Link } from "react-router-dom";
import remarkGfm from "remark-gfm";

import { loadAiSettings, useStability } from "../api";
import { ask, clearChat, stopAnswer, toDisplay, useChat, type PendingTurn } from "../chat";
import { Chart } from "../charts/Chart";
import { buildFanCurveChart, fanCurveColors } from "../charts/fanCurve";
import { PALETTES } from "../charts/palette";
import { listSteps, type ChatStep, type FanPlan } from "../chatSteps";
import { LoadError, Message } from "../components";
import { formatSeconds } from "../format";
import { Toolbar } from "../Shell";
import { useTheme } from "../theme";
import { TestProgress } from "./StabilityTest";
import { plural, tr } from "../language";

const EXAMPLES = [
  tr("My fans keep speeding up and slowing down. How do I fix that?", "平时风扇忽快忽慢，怎么调？"),
  tr("Can it run cooler or quieter under full load?", "满载时能更凉或更安静吗？"),
  tr("What else can I tune on my CPU?", "我的 CPU 还能怎么调？"),
  tr("Compare my last two recordings", "对比最近两次录制"),
];

/** 链接和图片都不加载：内容由 AI 生成，不应该让它打开网页或向外发请求。 */
const COMPONENTS: Components = {
  a: ({ children }) => <>{children}</>,
  img: ({ alt }) => <>{alt}</>,
};

/** “55~65 度”里的波浪号不是删除线。 */
const MARKDOWN_OPTIONS = { singleTilde: false };

const Answer = ({ text }: { text: string }) => (
  <div className="answer">
    <Markdown remarkPlugins={[[remarkGfm, MARKDOWN_OPTIONS]]} components={COMPONENTS}>
      {text}
    </Markdown>
  </div>
);

/** 等得久了显示秒数，让用户知道没有卡住。 */
function Waiting({ since, children }: { since: number; children?: ReactNode }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1_000);
    return () => clearInterval(timer);
  }, []);
  const seconds = Math.floor((now - since) / 1_000);
  return (
    <>
      {children}…{seconds >= 3 && ` ${formatSeconds(seconds)}`}
    </>
  );
}

function StepList({ steps, since }: { steps: ChatStep[]; since?: number }) {
  return (
    <ul className="steps" aria-label={tr("Lookup steps", "查询步骤")}>
      {steps.map((step, index) => (
        <li key={index} data-state={step.state} title={step.state === "failed" ? step.result : step.detail}>
          <span>
            {step.title}
            {step.state === "running" && since !== undefined && <Waiting since={since} />}
          </span>
          {step.result && (
            <span className="muted">{step.state === "failed" ? tr("Nothing found", "没查到") : step.result}</span>
          )}
        </li>
      ))}
    </ul>
  );
}

/** 回答完成后收起，想知道依据时再展开。 */
const FinishedSteps = ({ steps }: { steps: ChatStep[] }) =>
  steps.length === 0 ? null : (
    <details className="finished-steps">
      <summary>{tr(`Looked up ${plural(steps.length, "item")}`, `查了 ${steps.length} 项数据`)}</summary>
      <StepList steps={steps} />
    </details>
  );

function FanCurve({ plan }: { plan: FanPlan }) {
  const palette = PALETTES[useTheme().mode];
  // 每次渲染都会重新整理消息，内容没变就不用重画。
  const key = JSON.stringify(plan);
  const option = useMemo(() => buildFanCurveChart(JSON.parse(key), palette), [key, palette]);
  const colors = fanCurveColors(palette);
  return (
    <figure className="fan-curve">
      <div className="legend">
        {plan.plans.map((item, index) => (
          <span key={item.name}>
            <i style={{ background: colors[index] }} />
            {item.name}
          </span>
        ))}
        <span>
          <i style={{ background: palette.inkMuted }} />
          {tr("Now (dashed)", "现在（虚线）")}
        </span>
      </div>
      <Chart label={tr("Fan curve", "风扇曲线")} option={option} height={220} />
    </figure>
  );
}

export function AiPage() {
  const settings = useQuery({ queryKey: ["ai-settings"], queryFn: loadAiSettings });
  const { history, pending } = useChat();
  const messages = toDisplay(history);
  const queryClient = useQueryClient();
  const activeTest = useStability().data?.active;
  // AI 可能刚开始或停止了测试。
  useEffect(() => {
    void queryClient.invalidateQueries({ queryKey: ["stability"] });
  }, [pending?.messages.length, queryClient]);
  const isRunning = pending?.state === "running";
  const isEmpty = messages.length === 0 && !pending;

  if (settings.isPending) {
    return <Message title={tr("Loading…", "正在读取…")} />;
  }
  if (settings.isError) {
    return <LoadError error={settings.error} retry={() => settings.refetch()} />;
  }
  const { base_url, has_key, model } = settings.data;
  const { hostname } = new URL(base_url);
  const isReady = has_key || ["localhost", "127.0.0.1"].includes(hostname);
  return (
    <section className="page">
      <Toolbar title="AI" detail={isReady ? model : undefined}>
        {!isEmpty && (
          <button type="button" onClick={clearChat}>
            {tr("New chat", "新对话")}
          </button>
        )}
      </Toolbar>
      {!isReady ? (
        <Message title={tr("No API key yet", "还没有填写 API key")}>
          <p className="muted">
            {tr(
              "You can use DeepSeek or any other service with an OpenAI-compatible API.",
              "可以用 DeepSeek，或其他兼容 OpenAI 格式的服务。",
            )}
          </p>
          <Link className="button" to="/settings">
            {tr("Open settings", "去设置")}
          </Link>
        </Message>
      ) : (
        <div className="chat">
          {isEmpty ? (
            <Message title={tr("What would you like to tune?", "想调什么？")}>
              <div className="examples">
                {EXAMPLES.map((example) => (
                  <button key={example} type="button" onClick={() => void ask(example)}>
                    {example}
                  </button>
                ))}
              </div>
              <p className="muted hint">
                {tr(`Data is sent to ${hostname}, without window titles`, `数据会发给 ${hostname}，不含窗口标题`)}
              </p>
            </Message>
          ) : (
            <Conversation messages={messages} pending={pending} />
          )}
          {activeTest?.kind === "test" && <TestProgress active={activeTest} />}
          <Composer isRunning={isRunning} />
        </div>
      )}
    </section>
  );
}

function Conversation({ messages, pending }: { messages: ReturnType<typeof toDisplay>; pending: PendingTurn | null }) {
  const list = useRef<HTMLDivElement>(null);
  // 用户往上翻看时不要拉回底部。
  const isAtBottom = useRef(true);
  useEffect(() => {
    if (isAtBottom.current && list.current) {
      list.current.scrollTop = list.current.scrollHeight;
    }
  }, [messages.length, pending]);
  useEffect(() => {
    isAtBottom.current = true;
  }, [pending?.question]);

  return (
    <div
      ref={list}
      className="chat-list"
      onScroll={({ currentTarget: { scrollHeight, scrollTop, clientHeight } }) => {
        isAtBottom.current = scrollHeight - scrollTop - clientHeight < 40;
      }}
    >
      {messages.map((message, index) =>
        message.role === "user" ? (
          <p key={index} className="question">
            {message.text}
          </p>
        ) : (
          <div key={index}>
            <FinishedSteps steps={message.steps} />
            <Answer text={message.text} />
            {message.fanPlan && <FanCurve plan={message.fanPlan} />}
          </div>
        ),
      )}
      {pending && (
        <>
          <p className="question">{pending.question}</p>
          {pending.messages.length > 0 && (
            <StepList
              // 停止或出错后，没做完的步骤不再显示为进行中。
              steps={listSteps(pending.messages).filter(
                (step) => pending.state === "running" || step.state !== "running",
              )}
              since={pending.state === "running" ? pending.waitingSince : undefined}
            />
          )}
          {pending.text && <Answer text={pending.text} />}
          {pending.activity && (
            <p className="muted" role="status">
              <Waiting key={pending.waitingSince} since={pending.waitingSince}>
                {pending.activity}
              </Waiting>
            </p>
          )}
          {pending.state !== "running" && (
            <p className={pending.state === "failed" ? "danger" : "muted"}>
              {pending.state === "failed" ? pending.error : tr("Stopped", "已停止")}{" "}
              <button type="button" className="text" onClick={() => void ask(pending.question)}>
                {tr("Answer again", "重新回答")}
              </button>
            </p>
          )}
        </>
      )}
    </div>
  );
}

function Composer({ isRunning }: { isRunning: boolean }) {
  const [text, setText] = useState("");
  const send = () => {
    const question = text.trim();
    if (question && !isRunning) {
      setText("");
      void ask(question);
    }
  };
  const onKeyDown = (event: KeyboardEvent) => {
    // 用输入法选字时的回车不是发送。
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      send();
    }
  };
  return (
    <form
      className="composer"
      onSubmit={(event) => {
        event.preventDefault();
        send();
      }}
    >
      <textarea
        aria-label={tr("Question", "问题")}
        placeholder={tr("Ask something, press Enter to send", "问点什么，按回车发送")}
        rows={2}
        autoFocus
        value={text}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={onKeyDown}
      />
      {isRunning ? (
        <button type="button" onClick={stopAnswer}>
          {tr("Stop", "停止")}
        </button>
      ) : (
        <button type="submit" className="primary" disabled={text.trim() === ""}>
          {tr("Send", "发送")}
        </button>
      )}
    </form>
  );
}
