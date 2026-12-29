import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import Markdown, { type Components } from "react-markdown";
import { Link } from "react-router-dom";
import remarkGfm from "remark-gfm";

import { loadAiSettings, useStability } from "../api";
import { ask, clearChat, stopAnswer, toDisplay, useChat, type PendingTurn } from "../chat";
import { LoadError, Message } from "../components";
import { Toolbar } from "../Shell";
import { TestProgress } from "./StabilityTest";

const EXAMPLES = ["平时风扇忽快忽慢，怎么调？", "满载时能更凉或更安静吗？", "我的 CPU 还能怎么调？", "对比最近两次录制"];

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

export function AiPage() {
  const settings = useQuery({ queryKey: ["ai-settings"], queryFn: loadAiSettings });
  const { history, pending } = useChat();
  const messages = toDisplay(history);
  const queryClient = useQueryClient();
  const activeTest = useStability().data?.active;
  // AI 可能刚开始或停止了测试。
  useEffect(() => {
    void queryClient.invalidateQueries({ queryKey: ["stability"] });
  }, [pending?.activity, queryClient]);
  const isRunning = pending?.state === "running";
  const isEmpty = messages.length === 0 && !pending;

  if (settings.isPending) {
    return <Message title="正在读取…" />;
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
            新对话
          </button>
        )}
      </Toolbar>
      {!isReady ? (
        <Message title="还没有填写 API key">
          <p className="muted">可以用 DeepSeek，或其他兼容 OpenAI 格式的服务。</p>
          <Link className="button" to="/settings">
            去设置
          </Link>
        </Message>
      ) : (
        <div className="chat">
          {isEmpty ? (
            <Message title="想调什么？">
              <div className="examples">
                {EXAMPLES.map((example) => (
                  <button key={example} type="button" onClick={() => void ask(example)}>
                    {example}
                  </button>
                ))}
              </div>
              <p className="muted hint">
                硬件数据和软件名会发给 {hostname}，不含窗口标题。AI 不能改设置，你说要测时它可以开始测试。它也可能说错。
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
          <Answer key={index} text={message.text} />
        ),
      )}
      {pending && (
        <>
          <p className="question">{pending.question}</p>
          {pending.text && <Answer text={pending.text} />}
          {pending.activity && (
            <p className="muted" role="status">
              {pending.activity}
            </p>
          )}
          {pending.state !== "running" && (
            <p className={pending.state === "failed" ? "danger" : "muted"}>
              {pending.state === "failed" ? pending.error : "已停止"}
              <button type="button" className="text" onClick={() => void ask(pending.question)}>
                重新回答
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
        aria-label="问题"
        placeholder="问点什么，按回车发送"
        rows={2}
        autoFocus
        value={text}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={onKeyDown}
      />
      {isRunning ? (
        <button type="button" onClick={stopAnswer}>
          停止
        </button>
      ) : (
        <button type="submit" className="primary" disabled={text.trim() === ""}>
          发送
        </button>
      )}
    </form>
  );
}
