import { useRef, useState } from "react";
import type { MessageKey } from "../i18n";
import { errorCode } from "../PromptChoices";

// 참여자 세션 메뉴 (docs/spec.md "세션 다시 시작"). 폰 채팅의 참여자 칩을 길게 누르면 뜬다 (짧게 누르면 멘션).
// 다시 시작을 누르면 맥이 그 세션을 끝내고 이어서 하기로 다시 띄운다 (src-tauri/src/restarts.rs). 결과는 채팅의 기록으로 온다.
// 메뉴 자체가 확인이라 한 번 더 묻지 않는다.

type T = (key: MessageKey, vars?: Record<string, string | number>) => string;

// 맥이 돌려준 오류 코드 → 문구 (restarts.rs begin)
const ERRORS: Record<string, MessageKey> = { none: "restart.err.none", ambiguous: "restart.err.ambiguous", busy: "restart.err.busy" };

export function SessionMenu({ member, t, onRestart, onClose }: { member: string; t: T; onRestart: () => Promise<unknown>; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const restart = async () => {
    setBusy(true);
    setError(null);
    try {
      await onRestart();
      onClose();
    } catch (e) {
      const code = errorCode(e);
      setError(ERRORS[code] ? t(ERRORS[code]) : t("restart.error", { detail: code }));
      setBusy(false);
    }
  };
  return (
    <div className="mode-picker" data-session-menu={member}>
      <div className="mode-title">{t("restart.title", { member })}</div>
      <div className="prompt-options">
        <button className="prompt-option" data-action="session-restart" disabled={busy} onClick={restart}>
          {t("restart.action")}
        </button>
      </div>
      <div className="prompt-state">{t("restart.hint")}</div>
      {busy && <div className="prompt-state">{t("restart.sending")}</div>}
      {error && <div className="prompt-error">{error}</div>}
      <button data-action="session-cancel" onClick={onClose}>
        {t("common.cancel")}
      </button>
    </div>
  );
}

// 길게 누르기 (LONG_PRESS ms): 길게 누르면 onLong, 짧게 누르면 onTap. 길게 누른 뒤 손을 떼도 onTap은 부르지 않는다.
// enabled가 false면 짧게 누른 것처럼만 한다 (맥이 다시 시작을 모르면 지금처럼 멘션만)
export const LONG_PRESS = 500;
export function useLongPress(enabled: boolean) {
  const timer = useRef<number | undefined>(undefined);
  const fired = useRef(false);
  return (onTap: () => void, onLong: () => void) => ({
    onPointerDown: () => {
      fired.current = false;
      if (!enabled) return;
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => {
        fired.current = true;
        onLong();
      }, LONG_PRESS);
    },
    onPointerUp: () => window.clearTimeout(timer.current),
    onPointerLeave: () => window.clearTimeout(timer.current),
    onPointerCancel: () => window.clearTimeout(timer.current),
    // 길게 누를 때 브라우저 메뉴(텍스트 선택·링크 메뉴)를 띄우지 않는다
    onContextMenu: (e: { preventDefault: () => void }) => {
      if (enabled) e.preventDefault();
    },
    onClick: () => {
      if (fired.current) {
        fired.current = false;
        return;
      }
      onTap();
    },
  });
}
