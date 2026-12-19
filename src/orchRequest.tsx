import { useEffect, useState } from "react";
import type { MessageKey } from "./i18n";
import { errorCode } from "./PromptChoices";

// 오케스트레이션 lead가 하위 그룹을 열자고 한 요청과 그 결과 (src-tauri/src/orch.rs, docs/orchestration-plan.md 3단계).
// 맥 채팅 패널이 쓴다 (폰 화면의 버튼은 4단계). Tauri API를 들이지 않는다: 답하기는 onAnswer로 받는다.

// src-tauri/src/chat.rs RequestRecord·RequestResult
// 닫기 요청 (작업그룹 정리 4단계, docs/group-cleanup-plan.md): action "close", tab(하위 탭 이름), mode "tab"(탭만 닫기)·"end"(끝내기)
export type RequestRecord = { id: string; member: string; kind: string; kindName: string; task: string; action?: "close"; tab?: string; mode?: "tab" | "end" };
// detail: 자세한 까닭 (ended: 남긴 브랜치, blocked: 막은 것)
export type RequestResult = { id: string; result: "opened" | "closed" | "ended" | "rejected" | "failed" | "cancelled"; error?: string; tab?: string; detail?: string };

type T = (key: MessageKey, vars?: Record<string, string | number>) => string;

// 요청마다 마지막 결과 기록 (메시지 번호와 함께)
export type LastResult = { id: number; result: RequestResult };
export function lastResults(messages: { id: number; requestResult?: RequestResult }[]) {
  const last = new Map<string, LastResult>();
  for (const m of messages) if (m.requestResult) last.set(m.requestResult.id, { id: m.id, result: m.requestResult });
  return last;
}

// 결과 기록의 글
export function requestResultText(r: RequestResult, t: T) {
  if (r.result === "opened") return t("orchRequest.opened", { id: r.id, tab: r.tab ?? "?" });
  if (r.result === "closed") return t("orchRequest.closedTab", { id: r.id });
  if (r.result === "ended") return t("orchRequest.ended", { id: r.id, detail: r.detail ?? "" }).trim();
  if (r.error === "gone") return t("orchRequest.failed", { id: r.id, detail: t("orchRequest.err.childGone") });
  if (r.error === "blocked") return t("orchRequest.notDone", { id: r.id, detail: r.detail ?? "" });
  if (r.result === "rejected") return t("orchRequest.rejected", { id: r.id });
  if (r.result === "cancelled") return t("orchRequest.cancelled", { id: r.id });
  const why: Record<string, MessageKey> = { limit: "orchRequest.err.limit", timeout: "orchRequest.err.timeout", setup: "orchRequest.err.setup", reload: "orchRequest.err.reload", closed: "orchRequest.err.gone" };
  return t("orchRequest.failed", { id: r.id, detail: r.error && why[r.error] ? t(why[r.error]) : "" }).trim();
}

// lead의 끝내기 결과에 붙일 자세한 까닭 (lead가 읽는 영어 글, src-tauri/src/orch.rs와 같다): 남긴 브랜치와, 이 작업그룹에서 보관하고
// 끝내기로 보관한 곳 (앞서 실패한 끝내기의 것 포함. 끝내면 그 기록이 지워져 여기서만 남는다, 리뷰 R2)
export function endDetail(kept: { label: string; branch: string; reason: string }[], archived: string[]) {
  const parts: string[] = [];
  if (kept.length) parts.push(`Kept branches: ${kept.map((k) => `${k.label || "(project)"} ${k.branch} (${k.reason})`).join(", ")}.`);
  if (archived.length) parts.push(`Uncommitted changes were saved to: ${archived.join(", ")}.`);
  return parts.join(" ");
}

const ERRORS: Record<string, MessageKey> = { closed: "orchRequest.err.closed" };

// open: 맥이 아직 답을 기다림 (이것만 누를 수 있다). last: 이 요청의 마지막 결과 기록.
// confirmOpen: [열기]를 누르면 바로 보내지 않고 카드 안에서 한 번 더 묻는다 (폰, 4단계 리뷰 Q1: 확인 전에는 보내는 중으로 바꾸지
// 않고, 취소하면 확인 줄만 닫혀 다시 누를 수 있다). [거절]은 늘 바로
export function RequestChoices({ request, open, last, t, onAnswer, confirmOpen }: { request: RequestRecord; open: boolean; last?: LastResult; t: T; onAnswer: (approve: boolean) => Promise<unknown>; confirmOpen?: boolean }) {
  // 맥이 받아 처리하는 중 (결과 기록이 오거나 닫히면 끝)
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (last) setBusy(false);
  }, [last?.id]);
  const answer = async (approve: boolean) => {
    setAsking(false);
    setBusy(true);
    setError(null);
    try {
      await onAnswer(approve);
    } catch (e) {
      const code = errorCode(e);
      setError(ERRORS[code] ? t(ERRORS[code]) : t("orchRequest.error", { detail: code }));
      setBusy(false);
    }
  };
  // 닫기 요청이면 묻는 글과 승인 단추가 다르다 (탭 닫기·끝내기)
  const close = request.action === "close";
  const approveLabel = close ? t(request.mode === "end" ? "orchRequest.end" : "orchRequest.close") : t("orchRequest.open");
  return (
    <div className="prompt orch-request" data-request={request.id} data-request-action={close ? `close-${request.mode}` : "open"}>
      <div className="prompt-question">
        {close
          ? t(request.mode === "end" ? "orchRequest.askEnd" : "orchRequest.askClose", { member: request.member, tab: request.tab ?? "?" })
          : t("orchRequest.ask", { member: request.member, kind: request.kindName })}
      </div>
      {close ? (
        <div className="orch-request-task">{t(request.mode === "end" ? "orchRequest.endWhat" : "orchRequest.closeWhat")}</div>
      ) : (
        <div className="orch-request-task">{request.task}</div>
      )}
      <div className="prompt-options">
        <button data-action="request-open" className="primary" disabled={!open || busy} onClick={() => (confirmOpen ? setAsking(true) : answer(true))}>
          {approveLabel}
        </button>
        <button data-action="request-reject" disabled={!open || busy} onClick={() => answer(false)}>
          {t("orchRequest.reject")}
        </button>
      </div>
      {asking && open && !busy && (
        <div className="prompt-confirm" data-confirm="request">
          <span>
            {close
              ? t(request.mode === "end" ? "orchRequest.confirmEnd" : "orchRequest.confirmClose", { tab: request.tab ?? "?" })
              : t("orchRequest.confirm", { kind: request.kindName })}
          </span>
          <button className="primary" data-action="request-confirm" onClick={() => answer(true)}>
            {approveLabel}
          </button>
          <button data-action="request-cancel" onClick={() => setAsking(false)}>
            {t("common.cancel")}
          </button>
        </div>
      )}
      {last ? (
        <div className="prompt-state" data-request-result={last.result.result}>
          {requestResultText(last.result, t)}
        </div>
      ) : busy ? (
        <div className="prompt-state">{t(close ? "orchRequest.closing" : "orchRequest.sending")}</div>
      ) : (
        !open && <div className="prompt-state">{t("orchRequest.closed")}</div>
      )}
      {error && <div className="prompt-error">{error}</div>}
    </div>
  );
}
