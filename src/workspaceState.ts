import { type Layout, paneIds, remove } from "./layout";
import type { ProgramStatus } from "./programStatus";
import { countStatuses, topState } from "./projectStatus";
import type { Cli, Session } from "./useGroups";

// cwd: 이 탭의 터미널들이 뜨는 폴더 (원본 프로젝트 폴더 또는 작업그룹의 worktree 폴더).
// group: 작업그룹으로 연 탭이면 그 그룹 이름. worktree: 새 worktree로 만든 작업그룹이면 그 이름 (탭 제목).
// 둘 다 없으면 터미널 제목을 쓴다. name: 사용자가 바꾼 탭 이름 (탭 제목만 바뀌고 worktree·브랜치 이름은 그대로).
// setup: 작업그룹 준비 스크립트가 있는 탭이면 그 상태.
// git: Git Graph 탭 (프로젝트마다 하나, src/GitGraph.tsx). repo: 고른 저장소 이름. 터미널이 없고 layout은 자리용 창 하나.
// doc: 문서 탭 (마크다운 파일 하나, src/DocView.tsx). path: 파일의 절대 경로. git 탭처럼 터미널이 없다.
// groupId: 연 작업그룹 설정의 id. instance: 프로젝트 폴더에 연 작업그룹 탭의 이름 (design-1 등, 채팅 그룹 이름과 결과물 폴더의
// {name}. worktree 그룹은 worktree가 그 이름이고 첫 "원본" 탭은 없음)
// orchId: 오케스트레이션 머리 탭이면 그 오케스트레이션의 id (열 때 정한 UUID). parent: 오케스트레이션 아래에 연 하위 탭이면 머리 탭의
// orchId (docs/orchestration-plan.md 2단계. 탭 번호는 다시 켤 때 바뀔 수 있어 문자열 id로 잇는다)
export type Tab = {
  id: number;
  layout: Layout;
  focus: number;
  cwd: string;
  group?: string;
  groupId?: string;
  worktree?: string;
  instance?: string;
  name?: string;
  setup?: Setup;
  git?: GitTab;
  doc?: DocTab;
  orchId?: string;
  parent?: string;
  // 이 탭을 만들 때 작업그룹 만들기가 준 폴더 표시의 세대 번호 (src-tauri/src/worktrees.rs Claims). 이번 실행에서만 뜻이 있어
  // 저장하지 않는다 (toSaved)
  claim?: number;
};
export type GitTab = { repo?: string };
export type DocTab = { path: string };
// 터미널 대신 보기 화면을 둔 탭 (분할·세션 추가가 없다)
export const isViewer = (t: Tab) => !!(t.git || t.doc);

// 사이드바 작업그룹 목록 (docs/orchestration-plan.md 4단계). 보기 탭이 아니고 작업그룹 표시가 하나라도 있는 탭 (그룹 이름만 있는
// 예전 탭도, 리뷰 R1). 셸 탭(⌘T)은 표시가 없어 빠진다
export const isListedTab = (t: Tab) => !isViewer(t) && !!(t.groupId || t.group || t.worktree || t.instance || t.orchId || t.parent);
// 줄: 탭 번호, 이름(탭 바와 같음), 머리·하위·단독, 탭 폴더, worktree 이름, 상태 (없으면 null)
export type GroupRow = { tab: number; name: string; kind: "head" | "child" | "solo"; cwd: string; worktree?: string; state: GroupState | null };
export type GroupState = "awaiting" | "error" | "working" | "done";
// 순서: 오케스트레이션 머리, 그 하위(탭 순서), 그 뒤 단독(탭 순서). 머리가 없는 하위는 단독
export function groupRows(tabs: Tab[], nameOf: (tab: Tab, i: number) => string, stateOf: (tab: Tab) => GroupState | null = () => null): GroupRow[] {
  const row = (tab: Tab, kind: GroupRow["kind"]): GroupRow => ({ tab: tab.id, name: nameOf(tab, tabs.indexOf(tab)), kind, cwd: tab.cwd, ...(tab.worktree ? { worktree: tab.worktree } : {}), state: stateOf(tab) });
  const listed = tabs.filter(isListedTab);
  const head = listed.find((t) => t.orchId);
  const children = head ? listed.filter((t) => t.parent === head.orchId) : [];
  return [
    ...(head ? [row(head, "head"), ...children.map((t) => row(t, "child"))] : []),
    ...listed.filter((t) => t !== head && !children.includes(t)).map((t) => row(t, "solo")),
  ];
}
// 목록을 숨긴다: 줄이 없거나, 오케스트레이션이 없고 줄 하나가 프로젝트 폴더 탭이면 (지금 화면과 같게, 사용자 결정. worktree 하나는 보임)
export const hideGroupRows = (rows: GroupRow[]) => rows.length === 0 || (!rows.some((r) => r.kind === "head") && rows.length === 1 && !rows[0].worktree);
// 탭의 상태: 창들을 프로젝트 줄과 같은 집계로 모아 가장 급한 하나 (기다림 > 오류 > 작업 중 > 완료, 리뷰 R4). 멈춤은 작업그룹 단위라 뺀다
export function tabState(panes: readonly { status?: ProgramStatus; awaiting: boolean }[]): GroupState | null {
  const top = topState(countStatuses(panes));
  return top === "paused" ? null : top;
}

// 오케스트레이션 묶음 (docs/orchestration-plan.md 2단계): 머리 탭과 그 하위 탭은 늘 붙어 있다. 탭 목록을 바꾼 뒤 하위 탭을 머리 탭
// 바로 뒤로 모은다 (하위 탭끼리의 순서는 그대로). 머리가 없는 하위 탭은 단독 탭으로 본다
export function bundled(tabs: Tab[]): Tab[] {
  const heads = new Set(tabs.flatMap((t) => (t.orchId ? [t.orchId] : [])));
  if (!tabs.some((t) => t.parent && heads.has(t.parent))) return tabs;
  const out: Tab[] = [];
  // 같은 orchId의 머리가 둘이어도 하위는 첫 머리 뒤에만 (탭을 겹쳐 넣지 않는다)
  const placed = new Set<string>();
  for (const t of tabs) {
    if (t.parent && heads.has(t.parent)) continue;
    out.push(t);
    if (t.orchId && !placed.has(t.orchId)) {
      placed.add(t.orchId);
      out.push(...tabs.filter((c) => c.parent === t.orchId));
    }
  }
  return out.length === tabs.length && out.every((t, i) => t === tabs[i]) ? tabs : out;
}
// 하위 탭의 채팅 그룹 이름 앞머리 (`orch.<탭 이름>`), 머리 탭은 `orch` (사용자 결정 8). 그 밖은 탭 이름 그대로
export const chatGroupOf = (tab: Tab) => (tab.orchId ? "orch" : tab.parent ? `orch.${tab.worktree ?? tab.instance ?? "origin"}` : (tab.worktree ?? tab.instance ?? "origin"));
// 하위 탭의 자리 키 (orch.rs가 센다): 그 탭의 이름 (worktree 이름 또는 프로젝트 폴더 탭 이름, 프로젝트 안에서 하나뿐)
export const childKey = (tab: Tab) => tab.worktree ?? tab.instance ?? String(tab.id);
// 창에서 돌리는 세션. setup: 작업그룹 준비를 돌리는 창 (이름표는 번역 문구). sid: 창마다 정한 세션 ID (인자의 {session}).
// 창 키이기도 하다 (채팅 이름, 대화 ID 알림이 창을 찾는 키). 바꾸지 않는다.
// cur: CLI가 지금 쓰는 대화 ID (claude SessionStart 훅이 알림, src-tauri/src/chat.rs /session/. codex는 채팅 도구 호출에
// 실은 대화 ID, chat.rs codex_thread). /clear·/background가 대화 ID를 바꾸므로 이어서 하기는 이것으로 한다. 없으면 sid
// ({session}), codex의 {thread}는 --last.
// prompt: 세션을 만들 때 정한 프롬프트 (인자의 {prompt}, useGroups.ts promptOf). resumed: 복원한 세션이라 이어서 하기(resume)
// 인자로 띄운다.
// curAt: cur를 받은 시각 (ISO). codexMark: codex 창 표시 `<sid>.<세대>` (역할 글 끝에 붙여 기록 파일에서 이 창이 만든 대화를
// 찾는다), codexSince: 그 세대를 시작한 시각 (src-tauri/src/convo.rs, docs/session-cli-plan.md "codex 대화 찾기")
// fresh: 이름 줄에서 CLI를 바꿔 새 대화로 시작한 창 (docs/session-cli-plan.md 3단계). 대화 근거(claude 훅·codex 대화 ID)가 오기
// 전에 앱을 다시 켜도 이어서 하기로 옛 대화를 열지 않게 저장한다. claude는 미리 정한 cur의 기록이 없으면 그 ID로 새로 시작한다
// lead: 오케스트레이션 머리 탭을 열 때 그 그룹의 첫 세션으로 만든 창 (lead 도구, 3단계 리뷰 R4: 이름으로 정하면 같은 이름의 세션도 받았다)
export type PaneSession = Session & { setup?: boolean; sid?: string; cur?: string; curAt?: string; prompt?: string; resumed?: boolean; codexMark?: string; codexSince?: string; fresh?: boolean; lead?: boolean };

// 머리 탭의 lead 창: lead 표시가 있는 창. 표시가 없는 예전 머리 탭(2단계에서 연 것)은 그 그룹의 첫 세션 이름인 창 중 가장 먼저 만든 것
// (창 번호가 가장 작은 것). 그 밖의 탭은 없음
export function leadPane(tab: Tab, sessions: Record<number, PaneSession>, firstName: string | undefined): number | null {
  if (!tab.orchId) return null;
  const panes = paneIds(tab.layout).filter((p) => sessions[p]?.command && !sessions[p]?.setup);
  const marked = panes.filter((p) => sessions[p]?.lead);
  if (marked.length) return Math.min(...marked);
  if (panes.some((p) => sessions[p]?.lead === false)) return null;
  const named = panes.filter((p) => sessions[p]?.name === firstName);
  return named.length ? Math.min(...named) : null;
}

// 새 창의 세션: 창마다 새 sid, codex면 새 세대의 창 표시
export function newPaneSession(session: Session, extra: Partial<PaneSession> = {}): PaneSession {
  const sid = crypto.randomUUID();
  const codex = session.cli === "codex" ? { codexMark: `${sid}.${crypto.randomUUID().slice(0, 8)}`, codexSince: new Date().toISOString() } : {};
  return { ...session, ...extra, sid, ...codex };
}

// 이름 줄에서 CLI를 바꾼 창의 세션 (docs/session-cli-plan.md 3단계): 새 CLI 틀의 인자로 새 대화를 시작한다. 이전 CLI용 추가
// 인자는 버리고 ⇧↩은 틀의 값으로. 채팅 키 sid·역할 글(prompt)·이름은 그대로. claude는 새 대화 ID를 cur로 미리 정해
// --session-id로 띄우고, codex는 cur를 비우고 새 세대의 창 표시를 둔다 (돌아와도 옛 codex 대화를 잇지 않게)
export type CliTemplate = { args: string[]; resume: string[]; shiftEnter: string };
export function switchedSession(session: PaneSession, cli: Cli, t: CliTemplate): PaneSession {
  const { cur: _c, curAt: _a, codexMark: _m, codexSince: _s, ...rest } = session;
  const base: PaneSession = { ...rest, cli, command: cli, args: t.args, resume: t.resume, shiftEnter: t.shiftEnter, resumed: false, fresh: true };
  if (cli === "claude") return { ...base, cur: crypto.randomUUID() };
  return { ...base, codexMark: `${session.sid}.${crypto.randomUUID().slice(0, 8)}`, codexSince: new Date().toISOString() };
}

// 다시 시작 잠금을 풀어도 되는지: 기다리는 새 세대(want, 넘기기 전이면 null)의 창 실행 번호 이상인 터미널이 떴거나 띄우지
// 못했을 때만 (옛 세대의 늦은 알림은 풀지 않는다, docs/session-cli-plan.md 3단계)
export const restartReleasedBy = (want: number | null | undefined, run: number) => want != null && run >= want;

// codex 창 표시 줄 (convo.rs mark_line과 같아야 한다)
export const markLine = (mark: string) => `ddak pane: ${mark}`;
// 작업그룹 준비. 세션(CLI)은 준비가 성공하거나 사용자가 "그래도 시작"을 누를 때까지(started) 띄우지 않는다.
// pane: 준비 창 (닫았으면 null). run: 몇 번째 실행인지 (다시 준비하면 터미널을 새로 만들고, 이전 실행의 종료는
// 무시한다). code: 실패한 종료 코드, null이면 중단 (창을 닫음·시그널). spawnFailed: 준비 창의 터미널을 만들지 못함
// (작업 폴더가 없음 등). session: 다시 준비할 때 띄울 명령.
export type Setup = {
  pane: number | null;
  run: number;
  status: "running" | "ok" | "failed";
  code: number | null;
  spawnFailed?: boolean;
  started: boolean;
  session: PaneSession;
};
// root: 프로젝트 폴더. sessions: 작업그룹 세션으로 띄운 터미널 → 그 세션. 없으면 그냥 셸.
// loaded: 저장한 상태를 읽었는지 (읽기 전에는 아무것도 띄우지 않는다). saveBlocked: 저장한 상태를 읽지 못해서
// 저장하지 않는다 (덮어쓰지 않게). slowSave: 마지막 변화가 잦은 것(구분선 끌기)이라 모았다가 저장한다.
export type State = {
  root: string;
  tabs: Tab[];
  active: number;
  titles: Record<number, string>;
  sessions: Record<number, PaneSession>;
  nextId: number;
  loaded: boolean;
  saveBlocked?: boolean;
  slowSave?: boolean;
  // 닫기 요청이 작업그룹의 마지막 탭을 닫게 되어 묻는 중 (Workspace.tsx: 작업그룹 끝내기 창을 연다). 저장하지 않는다
  askClose?: { tab: number; pane?: number };
  // 오케스트레이션 머리 탭을 닫으려 해서 묻는 중 (모두 닫기 / 하위 그룹은 단독으로 남기기 / 취소). 저장하지 않는다
  askOrch?: { tab: number };
  // 하위 그룹 열기의 결과 (자리 예약 번호 → 붙인 하위 탭의 키, 거절했으면 null). 리듀서가 열기를 받거나 거절할 때 적고, Workspace가
  // 자리를 확정(orch_opened)하거나 돌려준(orch_failed) 뒤 지운다 (2단계 2차 재리뷰 R9: 시간으로 거절을 짐작하지 않는다). 저장하지 않는다
  // 받은 열기는 머리(parent)와 하위 탭 키를 적는다. 알릴 때 그 하위가 아직 그 머리 밑에 있는지 다시 본다 (R9 보완 리뷰 R10)
  seatResults?: Record<number, { parent: string; tab: string } | null>;
};

// 앱 데이터 workspaces/<프로젝트>.json에 두는 것 (src-tauri/src/workspace.rs). 터미널 제목·출력은 두지 않는다.
// version 2: 오케스트레이션 (탭의 orchId·parent). version 1은 읽을 때 모두 단독 탭으로 본다
const VERSION = 2;

export function toSaved(s: State): string {
  const panes = new Set(s.tabs.flatMap((t) => paneIds(t.layout)));
  const sessions = Object.fromEntries(
    Object.entries(s.sessions)
      .filter(([pane]) => panes.has(Number(pane)))
      .map(([pane, { resumed: _, ...session }]) => [pane, session]),
  );
  return JSON.stringify({ version: VERSION, active: s.active, tabs: s.tabs.map(({ claim: _, ...tab }) => tab), sessions });
}

// 풀 폴더 표시: 앞 상태에서 표시를 가진 탭 중 지금 없는 탭의 (폴더, 번호). 탭마다 그 탭을 만들 때 받은 번호를 쓴다: 폴더별로 마지막
// 번호를 기억하면, 같은 폴더를 다시 쓰는 새 탭의 번호를 옛 탭의 늦은 풀기가 보냈다 (리뷰 R4 새 범위)
export function claimsGone(before: Tab[], now: Tab[]): { path: string; claim: number }[] {
  const kept = new Set(now.flatMap((t) => (t.claim === undefined ? [] : [`${t.id}:${t.claim}`])));
  return before.flatMap((t) => (t.claim === undefined || kept.has(`${t.id}:${t.claim}`) ? [] : [{ path: t.cwd, claim: t.claim }]));
}

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const isString = (v: unknown): v is string => typeof v === "string";
const isOptString = (v: unknown) => v === undefined || isString(v);
const isInt = (v: unknown): v is number => Number.isInteger(v);
const isStrings = (v: unknown): v is string[] => Array.isArray(v) && v.every(isString);

function isLayout(v: unknown): v is Layout {
  if (!isObject(v)) return false;
  if ("pane" in v) return isInt(v.pane);
  return (v.dir === "row" || v.dir === "col") && typeof v.ratio === "number" && v.ratio > 0 && v.ratio < 1 && isLayout(v.a) && isLayout(v.b);
}

function isSession(v: unknown): v is PaneSession {
  return (
    isObject(v) &&
    isString(v.name) &&
    isString(v.command) &&
    isStrings(v.args) &&
    (v.resume === undefined || v.resume === null || isStrings(v.resume)) &&
    typeof v.readOnly === "boolean" &&
    (v.shiftEnter === null || isString(v.shiftEnter)) &&
    isOptString(v.sid) &&
    isOptString(v.cur) &&
    isOptString(v.curAt) &&
    isOptString(v.prompt) &&
    (v.cli === undefined || v.cli === "claude" || v.cli === "codex") &&
    isOptString(v.codexMark) &&
    isOptString(v.codexSince) &&
    (v.fresh === undefined || typeof v.fresh === "boolean") &&
    (v.lead === undefined || typeof v.lead === "boolean")
  );
}

function isSetup(v: unknown): v is Setup {
  return (
    isObject(v) &&
    (v.pane === null || isInt(v.pane)) &&
    isInt(v.run) &&
    (v.status === "running" || v.status === "ok" || v.status === "failed") &&
    (v.code === null || isInt(v.code)) &&
    typeof v.started === "boolean" &&
    isSession(v.session)
  );
}

function isTab(v: unknown): v is Tab {
  return (
    isObject(v) &&
    isInt(v.id) &&
    isLayout(v.layout) &&
    isInt(v.focus) &&
    isString(v.cwd) &&
    isOptString(v.group) &&
    isOptString(v.worktree) &&
    isOptString(v.groupId) &&
    isOptString(v.instance) &&
    isOptString(v.name) &&
    isOptString(v.orchId) &&
    isOptString(v.parent) &&
    (v.setup === undefined || isSetup(v.setup)) &&
    (v.git === undefined || (isObject(v.git) && isOptString(v.git.repo))) &&
    (v.doc === undefined || (isObject(v.doc) && isString(v.doc.path)))
  );
}

// 저장한 상태로 되돌린다. 모양이 틀리면 null (처음처럼 연다).
// - 준비 창은 되살리지 않는다. 준비를 마치기 전에 닫혔으면 중단으로 보고 세션 창에 다시 준비 / 그래도 시작을 보인다.
// - 세션은 이어서 하기(resume)로 띄운다. 준비를 기다리던 탭의 세션은 아직 뜬 적이 없어서 처음처럼.
// - 셸은 같은 폴더에서 새로 띄운다 (출력은 되살리지 않는다).
export function fromSaved(text: string, root: string): State | null {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return null;
  }
  if (!isObject(raw) || (raw.version !== 1 && raw.version !== VERSION) || !Array.isArray(raw.tabs) || !raw.tabs.every(isTab) || !isObject(raw.sessions)) return null;
  // version 1에는 묶음이 없다 (있어도 쓰지 않는다)
  const v1 = raw.version === 1;
  const saved = raw.sessions;
  if (!Object.entries(saved).every(([pane, session]) => isInt(Number(pane)) && isSession(session))) return null;
  const ids = new Set<number>();
  const tabs: Tab[] = [];
  const sessions: Record<number, PaneSession> = {};
  for (const t of raw.tabs as Tab[]) {
    let layout: Layout | null = t.layout;
    let setup = t.setup;
    if (setup) {
      if (setup.pane !== null && paneIds(layout).includes(setup.pane)) layout = remove(layout, setup.pane);
      const finished = setup.started || setup.status !== "running";
      setup = { ...setup, pane: null, status: finished ? setup.status : "failed", code: finished ? setup.code : null };
    }
    if (!layout) continue;
    const panes = paneIds(layout);
    // 같은 번호가 두 번 나오면 깨진 것 (다른 탭과도, 같은 탭 안에서도. 리뷰 P2: 한 분할의 양쪽이 같은 번호였다)
    for (const p of [t.id, ...panes]) {
      if (ids.has(p)) return null;
      ids.add(p);
    }
    const waiting = !!setup && !setup.started;
    for (const p of panes) {
      const session = saved[p] as PaneSession | undefined;
      if (session && !session.setup) sessions[p] = { ...session, resumed: !waiting };
    }
    const { orchId, parent, ...plain } = t;
    tabs.push({ ...plain, ...(v1 ? {} : { orchId, parent }), layout, setup, focus: panes.includes(t.focus) ? t.focus : panes[0] });
  }
  const active = isInt(raw.active) && tabs.some((t) => t.id === raw.active) ? (raw.active as number) : (tabs[0]?.id ?? 0);
  // 오케스트레이션은 하나만 (처음 것). 머리가 없는 하위 탭은 단독 탭으로
  // 머리는 탭으로 고른다: 같은 orchId의 머리가 둘이어도 첫 탭만 (코드 리뷰 R5: 둘 다 남아 하위 탭이 두 번 붙었다)
  const headTab = tabs.find((t) => t.orchId);
  const head = headTab?.orchId;
  const fixed = bundled(
    tabs.map((t) => {
      if (t.orchId && t !== headTab) return { ...t, orchId: undefined };
      if (t.parent && (t.parent !== head || t.orchId)) return { ...t, parent: undefined };
      return t;
    }),
  ).map((t) => Object.fromEntries(Object.entries(t).filter(([, v]) => v !== undefined)) as Tab);
  return { root, tabs: fixed, active, titles: {}, sessions, nextId: Math.max(0, ...ids) + 1, loaded: true };
}

// 세션을 띄울 명령. 복원한 세션은 resume 인자로 띄우고, 그것이 실패하면 (이어서 할 대화가 아직 없음 등) 처음 인자로
// 띄운다 (src-tauri/src/pty.rs fallback). 인자의 자리표시자는 여기서 바꾸지 않고 값(vars)과 함께 넘긴다: Rust가 {chat}까지
// 한 번에 바꾼다 (차례로 바꾸면 넣은 프롬프트 안의 {chat} 등이 다시 바뀌었다). {session}은 지금 대화 ID(cur, 없으면 sid).
// fallbackVars: fallback에만 덮어쓸 값. 대화 ID를 알려 오는 창(처음 인자에 {sessionStart})은 새로 시작할 때 새 ID를 쓴다:
// 앞 ID로 시작하면 claude가 "already in use"로 거절한다. 새 ID는 훅이 알려 cur가 된다. 알려 오지 않는 창은 새 ID를 저장할
// 길이 없어서 지금처럼 같은 ID로 (리뷰 R1, docs/reviews/2026-10-31-claude-session-follow.md). 터미널은 띄울 때 한 번만 읽는다.
// launch: 잘 아는 CLI의 복원 창을 띄우기 전에 정한 것 (Workspace가 convo.rs로 정한다). thread: 이을 codex 대화, fresh: 대화가
// 없었거나 사용자가 새로 시작을 고름 (처음 인자로), model·effort: 그 대화의 마지막 값 (이어서 하기 인자 뒤에 붙인다: claude는
// effort를, codex는 둘 다 되살리지 않는다, docs/reviews/2026-12-11-session-cli-stage0.md)
export type Launch = { thread?: string; fresh?: boolean; model?: string; effort?: string };

// 이어서 하기 인자에 기록의 마지막 모델·effort를 붙인다. 대화 기록이 설정보다 우선한다 (사용자 결정 #640: 마지막에 쓰던 모델로
// 이어 가기): 기록에 값이 있으면 설정(추가 인자)의 같은 옵션을 모든 형식에서 빼고 붙인다. codex는 같은 옵션을 두 번 받으면
// 끝난다 (코드 리뷰 R5). 기록에 값이 없으면 설정의 옵션을 그대로 둔다. 설정의 모델은 새로 시작할 때 그대로 쓰인다.
// - codex 모델: -m X, -mX, --model X, --model=X. effort: -c/--config의 model_reasoning_effort=… (-cX, --config=X 포함)
// - claude 모델: --model X, --model=X. effort: --effort X, --effort=X
export function withModel(cli: PaneSession["cli"], args: string[], launch: Launch | undefined): string[] {
  const model = launch?.model;
  const effort = launch?.effort;
  if ((cli !== "claude" && cli !== "codex") || (!model && !effort)) return args;
  const isEffort = (v: string) => v.trim().startsWith("model_reasoning_effort=");
  const out: string[] = [];
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (model && (a === "--model" || (cli === "codex" && a === "-m"))) {
      i++;
      continue;
    }
    if (model && (a.startsWith("--model=") || (cli === "codex" && a.startsWith("-m") && !a.startsWith("--")))) continue;
    if (cli === "claude" && effort && a === "--effort") {
      i++;
      continue;
    }
    if (cli === "claude" && effort && a.startsWith("--effort=")) continue;
    if (cli === "codex" && (a === "-c" || a === "--config") && i + 1 < args.length) {
      // 값을 옵션으로 잘못 보지 않게 짝으로 넘긴다
      if (!(effort && isEffort(args[i + 1]))) out.push(a, args[i + 1]);
      i++;
      continue;
    }
    if (cli === "codex" && effort && ((a.startsWith("-c") && !a.startsWith("--") && isEffort(a.slice(2))) || (a.startsWith("--config=") && isEffort(a.slice(9))))) continue;
    out.push(a);
  }
  if (cli === "claude") return [...out, ...(model ? ["--model", model] : []), ...(effort ? ["--effort", effort] : [])];
  return [...out, ...(model ? ["-m", model] : []), ...(effort ? ["-c", `model_reasoning_effort=${effort}`] : [])];
}

export function commandOf(
  s: PaneSession | undefined,
  launch?: Launch,
): {
  command?: string[];
  fallback?: string[];
  vars?: Record<string, string>;
  fallbackVars?: Record<string, string>;
} {
  if (!s?.command) return {};
  // {thread}: CLI가 알려 온 대화 ID (codex는 채팅 도구 호출로 알린다, chat.rs codex_thread), 아직 없으면 --last (그 폴더의
  // 가장 최근 대화). codex는 ddak이 정한 sid로 이어 갈 수 없어서 {session}과 따로 둔다 (기본 설정 resume {thread}).
  // 잘 아는 codex 창은 띄우기 전에 정한 대화(launch.thread)를 쓴다 (--last를 쓰지 않는다)
  // codex 창 표시: 역할 글 끝에 붙인다 (대화를 만들 때 기록 파일에 남는다)
  const prompt = s.cli === "codex" && s.codexMark ? [s.prompt, markLine(s.codexMark)].filter(Boolean).join("\n\n") : (s.prompt ?? "");
  const vars = { session: s.cur ?? s.sid ?? "", thread: launch?.thread ?? s.cur ?? "--last", prompt };
  const first = [s.command, ...s.args];
  if (!s.resumed || !s.resume || launch?.fresh) return { command: first, vars };
  const reports = s.args.some((a) => a.includes("{sessionStart}"));
  return { command: [s.command, ...withModel(s.cli, s.resume, launch)], fallback: first, vars, fallbackVars: reports ? { session: crypto.randomUUID() } : undefined };
}

// CLI가 알린 새 대화 ID를 창 키(sid)로 찾은 창의 cur에 둔다 (같으면 그대로: 저장하지 않게). 준비 창은 없다.
// 받은 시각(curAt)도 둔다: codex 대화 찾기에서 창 표시로 찾은 대화와 어느 쪽이 나중인지 본다 (convo.rs)
export function followSession(sessions: Record<number, PaneSession>, key: string, id: string, at = new Date().toISOString()): Record<number, PaneSession> {
  const hit = Object.entries(sessions).find(([, x]) => x.sid === key && !x.setup);
  if (!hit) return sessions;
  // CLI를 바꾼 창(fresh)은 근거가 오면 표시를 지운다. claude는 미리 정한 cur와 같은 ID가 오므로 같은지 보기 전에 (3단계 리뷰 #670)
  if (hit[1].fresh) {
    const { fresh: _, ...rest } = hit[1];
    return { ...sessions, [hit[0]]: rest.cur === id ? rest : { ...rest, cur: id, curAt: at } };
  }
  if ((hit[1].cur ?? hit[1].sid) === id) return sessions;
  return { ...sessions, [hit[0]]: { ...hit[1], cur: id, curAt: at } };
}
