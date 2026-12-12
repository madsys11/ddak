import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { devHooks } from "./devHooks";
import { draggedPath, droppedFiles, insertAt, isFileDrag, isPathDrag, noteFileDrag } from "./dragPath";
import { PANEL_SIZES, usePrefs } from "./prefs";
import { PromptChoices, answerText, lastAnswers, type Answer, type Prompt } from "./PromptChoices";
import { modeText, type ModeChange } from "./ModePicker";
import { restartText, type RestartRecord } from "./sessionRestart";
import { RequestChoices, lastResults, requestResultText, type RequestRecord, type RequestResult } from "./orchRequest";
import { Resizer } from "./Resizer";
import { ChatFilterBar } from "./ChatFilterBar";
import { applyFilter, chipMembers, everyoneMention, groupsIn, loadFilter, saveFilter, type ChatFilter } from "./chatFilter";
import { useLimits } from "./limits";
import { ChatText } from "./ChatText";
import { openLink } from "./terminalLinks";
import { ResetLimitsButton } from "./ResetLimitsButton";

// src-tauri/src/chat.rs Message
// held: 자동 깨우기 제한에 걸려 받는 사람을 깨우지 않음. via: 사용자가 폰에서 보냈으면 그 기기 이름 (mobile.rs)
// prompt: 세션이 띄운 선택 창, answer: 그 답의 기록 (prompts.rs), mode: 권한 모드를 바꾼 기록 (modes.rs)
export type ChatMessage = { id: number; time: number; from: string; text: string; to: string[]; held?: boolean; via?: string; prompt?: Prompt; answer?: Answer; mode?: ModeChange; restart?: RestartRecord; request?: RequestRecord; requestResult?: RequestResult };


const USER = "user";
// 프로젝트마다 기억하는 채팅 필터 (src/chatFilter.ts)
export const FILTER_KEY = "ddak.chatFilter";
// src-tauri/src/chat.rs NO_RECIPIENT: 받을 참여자가 없어 보내지 않음
const NO_RECIPIENT = "no-recipient";

// 프로젝트 채팅방 (docs/spec.md "채팅방 설계"): 오른쪽 패널. 사용자(user)로 읽고 쓴다.
// 닫혀 있어도 떠 있으면서 새 메시지를 받고, 닫혀 있는 동안 세션이 사용자에게 보낸 메시지 수를 onUnread로 알린다
// (채팅 버튼의 점, 사이드바 프로젝트 배지, Dock 배지).
// 메시지·참여자가 바뀌면 Rust가 이벤트("chat", "chat-members")를 보내고, 받으면 이 프로젝트 것을 다시 읽는다
// (이벤트의 프로젝트는 실제 경로라 여기의 경로와 다를 수 있어서 비교하지 않는다). 이벤트를 먼저 등록하고 처음 상태를
// 읽는다 (리뷰 P2: 읽은 뒤 등록하기 전에 온 메시지를 놓쳤다). 읽기가 겹치면 마지막 요청의 결과만 쓴다.
// watching: 사용자가 실제로 보고 있다 (패널이 열려 있고, 이 프로젝트가 보이고, 창이 앞에 있음). 그때만 읽은 것으로 친다
// (리뷰 R2: 열어 둔 채 다른 프로젝트로 가면 숨은 패널이 메시지를 읽은 것으로 처리해 배지가 빠졌다).
// 안 읽은 수는 Rust가 센다 (chat.rs unread, 폰에서 읽은 것도 같은 수): 보고 있으면 본 번호를 올리고 (chat_seen), 아니면 새 메시지나
// 본 번호가 바뀔 때 ("chat-seen") 그 수를 읽는다.
export function ChatPanel({ project, open, watching, onClose, onUnread, onPaused }: {
  project: string;
  open: boolean;
  watching: boolean;
  onClose: () => void;
  onUnread: (unread: number) => void;
  // 자동 깨우기가 멈춘 작업그룹 수가 바뀜 (사이드바 프로젝트 줄의 "재개 필요", src/projectStatus.ts)
  onPaused: (groups: number) => void;
}) {
  const { t, locale, panels, setPanelWidth } = usePrefs();
  // 자동 깨우기 제한의 지금 값 (협업 제한, 멈춤 문구)
  const { wakeLimit } = useLimits();
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [members, setMembers] = useState<string[]>([]);
  // 깨우기를 기다리는 참여자 (터미널 이름 줄의 배지와 같은 상태. 채팅을 보는 동안에도 보이게)
  const [waiting, setWaiting] = useState<string[]>([]);
  // 자동 깨우기가 멈춘 작업그룹 (세션끼리 WAKE_LIMIT개를 주고받음). 사용자가 그 그룹에 쓰거나 재개하면 풀린다.
  const [paused, setPaused] = useState<string[]>([]);
  // 맥에 아직 열려 있는 선택 창 id (이것만 누를 수 있다, prompts.rs)
  const [prompts, setPrompts] = useState<string[]>([]);
  // 맥이 답을 기다리는 오케스트레이션 lead 요청 번호 (이것만 누를 수 있다, orch.rs)
  const [requests, setRequests] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  // 이벤트를 등록하지 못함: 새 메시지를 스스로 다시 읽지 못한다
  const [listenError, setListenError] = useState<string | null>(null);
  const [draft, setDraftState] = useState("");
  // 초안을 바꿀 때마다 바로 하나씩 올린다 (앱 밖 파일을 놓고 경로를 묻는 동안 바뀌었는지 본다. 렌더 뒤 효과로 올리면
  // 같은 배치의 다른 갱신을 놓친다, 리뷰 재리뷰 R2)
  const draftRev = useRef(0);
  const setDraft = (u: React.SetStateAction<string>) => {
    draftRev.current++;
    setDraftState(u);
  };
  const [sending, setSending] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const atBottom = useRef(true);
  // 마지막으로 받은 메시지 번호 (보게 되면 여기까지 본 것으로)
  const last = useRef(0);
  const latest = useRef({ watching, onUnread, onPaused });
  latest.current = { watching, onUnread, onPaused };
  // 사이드바에 알린다 (닫혀 있어도 떠 있으므로 숨은 프로젝트도 갱신된다)
  useEffect(() => latest.current.onPaused(paused.length), [paused.length]);
  // 보이는 것만 거른다 (읽음은 그대로: 보고 있으면 마지막 메시지까지)
  const [filter, setFilterState] = useState<ChatFilter>(() => loadFilter(FILTER_KEY, project));
  const setFilter = (f: ChatFilter) => {
    setFilterState(f);
    saveFilter(FILTER_KEY, project, f);
    atBottom.current = true;
  };

  useEffect(() => {
    let alive = true;
    const dev = import.meta.env.DEV;
    let n = 0;
    const loadMessages = () => {
      if (dev) devHooks.chatLoads = { ...devHooks.chatLoads, [project]: (devHooks.chatLoads?.[project] ?? 0) + 1 };
      const mine = ++n;
      invoke<ChatMessage[]>("chat_messages", { project }).then(
        (m) => {
          if (!alive || mine !== n) return;
          setMessages(m);
          setError(null);
          last.current = m.at(-1)?.id ?? 0;
          if (latest.current.watching) invoke("chat_seen", { project, id: last.current }).catch(() => {});
          else loadUnread();
        },
        (e) => alive && mine === n && setError(String(e)),
      );
    };
    // 안 읽은 수도 마지막 요청만. 보고 있는 동안은 0
    let nu = 0;
    const loadUnread = () => {
      const mine = ++nu;
      invoke<number>("chat_unread", { project }).then((u) => alive && mine === nu && !latest.current.watching && latest.current.onUnread(u), () => {});
    };
    // 참여자도 마지막 요청만 (리뷰 P2: 늦게 온 이전 응답이 나간 참여자를 되살렸다)
    let nm = 0;
    const loadMembers = () => {
      const mine = ++nm;
      const delay = dev ? (devHooks.chatMembersDelay?.() ?? 0) : 0;
      invoke<string[]>("chat_members", { project })
        .then(async (m) => {
          if (delay) await new Promise((r) => setTimeout(r, delay));
          return m;
        })
        .then((m) => alive && mine === nm && setMembers(m), () => {});
    };
    // 대기도 마지막 요청만. "chat-wake"(대기가 바뀜)와 "chat-members"(나가면 대기도 빠짐) 때 다시 읽는다.
    let nw = 0;
    const loadWaiting = () => {
      const mine = ++nw;
      invoke<string[]>("chat_waiting", { project }).then((w) => alive && mine === nw && setWaiting(w), () => {});
    };
    let np = 0;
    const loadPaused = () => {
      const mine = ++np;
      const extra = dev ? (devHooks.chatPausedExtra ?? []) : [];
      invoke<string[]>("chat_paused", { project }).then((g) => alive && mine === np && setPaused([...g, ...extra]), () => {});
    };
    let nq = 0;
    const loadPrompts = () => {
      const mine = ++nq;
      invoke<string[]>("chat_prompts", { project }).then((q) => alive && mine === nq && setPrompts(q), () => {});
      invoke<string[]>("chat_requests", { project }).then((r) => alive && mine === nq && setRequests(r), () => {});
    };
    const onMembers = () => {
      loadMembers();
      loadWaiting();
    };
    const offs: (() => void)[] = [];
    (async () => {
      const delay = dev ? (devHooks.chatListenDelay ?? 0) : 0;
      if (delay) await new Promise((r) => setTimeout(r, delay));
      // 등록마다 성공하는 즉시 해제를 맡는다 (이미 정리됐으면 바로 푼다). 하나라도 실패하면 성공한 것도 풀고 알린다
      // (리뷰 후속 P2: Promise.all이 실패하면 성공한 등록이 남고 처음 읽기도 하지 않았다). 처음 읽기는 그래도 한다.
      const register = (name: string, f: () => void) =>
        (dev && devHooks.chatListenFail === name ? Promise.reject(new Error(`${name}: injected failure`)) : listen(name, f)).then((off) => {
          if (alive) offs.push(off);
          else off();
        });
      const results = await Promise.allSettled([register("chat", loadMessages), register("chat-members", onMembers), register("chat-wake", loadWaiting), register("chat-limit", loadPaused), register("chat-prompts", loadPrompts), register("chat-seen", loadUnread)]);
      if (!alive) return;
      const failed = results.find((r): r is PromiseRejectedResult => r.status === "rejected");
      if (failed) {
        offs.splice(0).forEach((f) => f());
        setListenError(String(failed.reason));
      }
      loadMessages();
      loadMembers();
      loadWaiting();
      loadPaused();
      loadPrompts();
    })();
    return () => {
      alive = false;
      offs.forEach((f) => f());
    };
  }, [project]);

  // 열면 입력란으로
  useEffect(() => {
    if (open) input.current?.focus();
  }, [open]);
  // 보게 되면 (열기, 이 프로젝트로 돌아오기, 창이 앞으로) 다 본 것으로
  useEffect(() => {
    if (!watching) return;
    invoke("chat_seen", { project, id: last.current }).catch(() => {});
    onUnread(0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [watching]);

  // 맨 아래를 보고 있었으면 새 메시지를 따라 내려간다 (필터를 바꾸면 맨 아래로)
  useLayoutEffect(() => {
    const el = list.current;
    if (el && atBottom.current) el.scrollTop = el.scrollHeight;
  }, [messages, open, filter]);

  async function send() {
    const sent = draft;
    const text = sent.trim();
    if (!text || sending) return;
    setSending(true);
    try {
      const delay = import.meta.env.DEV ? (devHooks.chatPostDelay ?? 0) : 0;
      if (delay) await new Promise((r) => setTimeout(r, delay));
      await invoke("chat_post", { project, text });
      // 보내는 동안 새로 쓴 것은 남긴다 (리뷰 P2: 응답이 오면서 다음 초안을 지웠다)
      setDraft((d) => (d === sent ? "" : d));
      atBottom.current = true;
      setError(null);
    } catch (e) {
      // 받는 사람이 없으면 보내지 않았다 (src-tauri/src/chat.rs NO_RECIPIENT). 초안은 그대로 둔다
      setError(String(e) === NO_RECIPIENT ? t("chat.noRecipient") : String(e));
    } finally {
      setSending(false);
    }
  }

  // 대화를 모두 지운다 (확인을 받고. 지운 내용은 앱 데이터에 남는다, src-tauri/src/chat.rs clear). 목록은 "chat" 이벤트로 바뀐다.
  async function clear() {
    const ok = await devHooks.confirm(t("chat.clearConfirm"), { okLabel: t("chat.clearOk"), cancelLabel: t("common.cancel") });
    if (ok) invoke("chat_clear", { project }).catch((e) => setError(String(e)));
  }

  const mention = (name: string) => {
    setDraft((d) => `${d}${d && !d.endsWith(" ") ? " " : ""}@${name} `);
    input.current?.focus();
  };
  // 선택 창마다 마지막 답 기록 (필터 전 전체로: 답 기록이 숨어도 질문의 상태는 그대로)
  const answers = lastAnswers(messages);
  const results = lastResults(messages);
  const { shown, hidden, hiddenToMe } = applyFilter(messages, filter);
  // 참여자 칩은 고른 작업그룹 탭을 따른다 (src/chatFilter.ts chipMembers)
  const chips = chipMembers(members, filter.group);
  const everyone = everyoneMention(chips, filter.group);
  // 앱 언어로 (시스템 언어가 아니라)
  const time = (ms: number) => new Date(ms).toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" });

  return (
    <aside className="chat-panel" style={{ width: panels.chatWidth, display: open ? undefined : "none" }}>
      <Resizer edge="left" width={panels.chatWidth} {...PANEL_SIZES.chat} onWidth={(w) => setPanelWidth("chat", w)} onReset={() => setPanelWidth("chat", null)} />
      <div className="chat-head">
        <span className="chat-title">{t("chat.title")}</span>
        {/* 협업 제한 초기화: 이 프로젝트의 모든 작업그룹 셈을 지운다 (멈춘 그룹은 재개, chat.rs reset_limits). 되돌릴 것이 없어 확인은 받지 않는다 */}
        <ResetLimitsButton
          className="chat-clear"
          t={t}
          onReset={() => (devHooks.resetLimitsFail ? Promise.reject("injected failure") : invoke("chat_reset_limits", { project }))}
          setError={setError}
          errorText={String}
        />
        <button className="chat-clear" data-action="chat-clear" title={t("chat.clear")} disabled={messages.length === 0} onClick={clear}>
          {t("chat.clear")}
        </button>
        <button className="chat-close" title={t("chat.close")} onClick={onClose}>
          ×
        </button>
      </div>
      <ChatFilterBar filter={filter} groups={groupsIn(messages, members, filter.group)} hidden={hidden} hiddenToMe={hiddenToMe} t={t} onChange={setFilter} />
      <div
        ref={list}
        className="chat-list"
        onScroll={(e) => {
          const el = e.currentTarget;
          atBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 8;
        }}
      >
        {messages.length === 0 && !error && <div className="chat-none">{t("chat.empty")}</div>}
        {messages.length > 0 && shown.length === 0 && <div className="chat-none" data-filter-empty>{t("chat.filterEmpty")}</div>}
        {shown.map((m) => (
          <div key={m.id} className={`chat-msg${m.from === USER ? " mine" : ""}${m.to.includes(USER) ? " to-me" : ""}`} data-id={m.id}>
            <div className="chat-meta">
              <span className="chat-from">{m.from === USER ? t("chat.you") : m.from}</span>
              {m.via && (
                <span className="chat-via" data-via={m.via}>
                  {t("chat.via", { device: m.via })}
                </span>
              )}
              {m.to.length > 0 && <span className="chat-to">→ {m.to.map((x) => (x === USER ? t("chat.you") : x)).join(", ")}</span>}
              {m.held && (
                <span className="chat-held" data-held title={t("chat.heldHint")}>
                  {t("chat.held")}
                </span>
              )}
              <time>{time(m.time)}</time>
            </div>
            {m.prompt ? (
              <PromptChoices prompt={m.prompt} open={prompts.includes(m.prompt.id)} last={answers.get(m.prompt.id)} t={t} onAnswer={(option) => invoke("chat_answer", { project, prompt: m.prompt!.id, option })} />
            ) : m.answer ? (
              <div className={`chat-text chat-answer ${m.answer.result}`} data-answer={m.answer.result}>
                {answerText(m.answer, t)}
              </div>
            ) : m.mode ? (
              <div className={`chat-text chat-answer ${m.mode.result}`} data-mode-result={m.mode.result}>
                {modeText(m.mode, t)}
              </div>
            ) : m.request ? (
              <RequestChoices
                request={m.request}
                open={requests.includes(m.request.id)}
                last={results.get(m.request.id)}
                t={t}
                onAnswer={(approve) => invoke("chat_request_answer", { project, request: m.request!.id, approve })}
              />
            ) : m.requestResult ? (
              <div className={`chat-text chat-answer ${m.requestResult.result === "opened" ? "sent" : "failed"}`} data-request-result={m.requestResult.result}>
                {requestResultText(m.requestResult, t)}
              </div>
            ) : m.restart ? (
              <div className={`chat-text chat-answer ${m.restart.result === "restarted" ? "sent" : "failed"}`} data-restart-result={m.restart.result}>
                {restartText(m.restart, t)}
              </div>
            ) : (
              <div className="chat-text">
                <ChatText text={m.text} onOpen={openLink} />
              </div>
            )}
          </div>
        ))}
      </div>
      {/* 멈춘 작업그룹이 많아도 입력란을 밀어내지 않게 높이를 정한 스크롤 영역에 둔다 (리뷰 2단계 R2) */}
      {paused.length > 0 && (
        <div className="chat-paused-list">
          {paused.map((g) => (
            <div key={g} className="chat-paused" data-paused={g}>
              <span>{t("chat.paused", { group: g, n: wakeLimit })}</span>
              <button onClick={() => invoke("chat_resume", { project, group: g }).catch((e) => setError(String(e)))}>{t("chat.resume")}</button>
            </div>
          ))}
        </div>
      )}
      {error && <div className="chat-error">{error}</div>}
      {listenError && <div className="chat-error" data-listen-error>{t("chat.listenError", { detail: listenError })}</div>}
      {/* 참여자 칩은 입력란 바로 위에 둔다 (누르면 멘션을 넣으므로 쓰는 곳 가까이) */}
      <div className="chat-members" title={t("chat.membersHint")}>
        {/* 모두에게는 @all을 골라야 한다 (멘션이 없으면 보내지 않는다). 그룹 탭에서는 그 그룹 세션을 모두 */}
        {everyone !== null && (
          <button className="chat-member" data-member="all" data-mention={everyone} title={filter.group === null ? undefined : `@${everyone}`} onClick={() => mention(everyone)}>
            {filter.group === null ? t("chat.all") : t("chat.allInGroup")}
          </button>
        )}
        {chips.map((m) => (
          <span key={m} className="chat-member-wrap">
            <button className={`chat-member${waiting.includes(m) ? " waiting" : ""}`} data-member={m} onClick={() => mention(m)}>
              {m}
            </button>
            {waiting.includes(m) && (
              <button className="chat-member-wake" data-waiting={m} title={t("chat.wakeHint")} onClick={() => invoke("chat_wake_member", { project, name: m }).catch(() => {})}>
                {t("chat.waiting")}
              </button>
            )}
          </span>
        ))}
        {members.length <= 1 && <span className="chat-none">{t("chat.noMembers")}</span>}
        {members.length > 1 && chips.length === 0 && <span className="chat-none" data-no-group-members>{t("chat.noGroupMembers")}</span>}
      </div>
      <textarea
        ref={input}
        className="chat-input"
        rows={3}
        value={draft}
        placeholder={t("chat.placeholder")}
        onChange={(e) => setDraft(e.target.value)}
        // 파일 트리에서 끌어다 놓으면 트리 루트 기준 상대 경로를 커서 자리에 넣는다 (루트 밖이면 절대 경로).
        // Finder 등 앱 밖에서 놓은 파일은 절대 경로 (여러 개면 공백으로)
        onDragOver={(e) => {
          if (!isPathDrag(e.dataTransfer) && !isFileDrag(e.dataTransfer)) return;
          if (isFileDrag(e.dataTransfer)) noteFileDrag();
          e.preventDefault();
          e.dataTransfer.dropEffect = "copy";
        }}
        onDrop={(e) => {
          const el = e.currentTarget;
          const [before, start, end] = [el.value, el.selectionStart, el.selectionEnd];
          // 앱 밖 파일은 경로를 묻는 동안 초안이 바뀌면(입력, 보내기, 다른 놓기) 넣지 않는다 (놓을 때의 자리가 틀려진다)
          const rev = draftRev.current;
          const insert = (paths: string[]) => {
            if (!paths.length || rev !== draftRev.current || !el.isConnected) return;
            const text = `${paths.join(" ")} `;
            setDraft(insertAt(before, start, end, text));
            el.focus();
            requestAnimationFrame(() => el.setSelectionRange(start + text.length, start + text.length));
          };
          const dropped = draggedPath(e.dataTransfer);
          if (dropped) {
            e.preventDefault();
            insert([dropped.rel ?? dropped.path]);
          } else if (isFileDrag(e.dataTransfer)) {
            e.preventDefault();
            droppedFiles(e.dataTransfer).then(insert);
          }
        }}
        onKeyDown={(e) => {
          // 한글 조합을 확정하는 Enter는 보내지 않는다
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            send();
          }
        }}
      />
    </aside>
  );
}
