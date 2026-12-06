// 세션 다시 시작의 판정과 기록 글 (docs/spec.md "세션 다시 시작"). 폰 화면도 쓰므로 Tauri API를 들이지 않는다.
import type { MessageKey } from "./i18n";

type T = (key: MessageKey, vars?: Record<string, string | number>) => string;

// codex가 업데이트를 마치고 끝날 때 마지막으로 찍는 문구 (codex 0.174.0 실행 파일. 앞에 이모지가 붙는다)
export const CODEX_UPDATED = "Update ran successfully! Please restart Codex.";

// 세션 명령이 codex인지 (경로·Windows 확장자는 떼고 본다)
export function isCodex(command: string | undefined): boolean {
  const base = (command ?? "").split(/[\\/]/).pop()?.toLowerCase() ?? "";
  return ["codex", "codex.exe", "codex.cmd"].includes(base);
}

// 화면 버퍼에서 xterm의 줄 (필요한 것만: 테스트가 가짜 버퍼를 줄 수 있게)
type Line = { isWrapped: boolean; translateToString(trimRight?: boolean): string };
export type Buffer = { baseY: number; cursorY: number; getLine(y: number): Line | undefined };

// 커서가 있는 행부터 위로 보아 처음 나오는 빈 것 아닌 논리 줄. 자동 줄바꿈된 행(isWrapped)은 앞 행에 이어 붙인다
// (좁은 창에서 문구가 여러 행으로 나뉜다, 리뷰 R4)
export function lastLogicalLine(buffer: Buffer): string {
  let row = buffer.baseY + buffer.cursorY;
  while (row >= 0) {
    let start = row;
    while (start > 0 && buffer.getLine(start)?.isWrapped) start--;
    let text = "";
    for (let y = start; y <= row; y++) text += buffer.getLine(y)?.translateToString(y === row) ?? "";
    if (text.trim()) return text.trim();
    row = start - 1;
  }
  return "";
}

// 세션 명령(codex)이 업데이트를 마치고 끝났는지: 종료 코드 0이고 그때 화면의 마지막 줄이 완료 문구
export function codexUpdated(command: string | undefined, code: number | null, lastLine: string): boolean {
  return isCodex(command) && code === 0 && lastLine.endsWith(CODEX_UPDATED);
}

// src-tauri/src/chat.rs RestartRecord
export type RestartRecord = { member: string; reason: "phone" | "update"; result: "restarted" | "failed" | "busy" | "unknown"; error?: string };

// 기록의 글
export function restartText(r: RestartRecord, t: T) {
  const vars = { member: r.member, error: r.error ?? "" };
  if (r.result === "restarted") return t(r.reason === "update" ? "restart.result.updated" : "restart.result.restarted", vars);
  if (r.result === "busy") return t("restart.result.busy", vars);
  if (r.result === "unknown") return t("restart.result.unknown", vars);
  return t(r.error ? "restart.result.failedWhy" : "restart.result.failed", vars);
}
