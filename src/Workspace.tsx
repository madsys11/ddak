import { Fragment, useEffect, useReducer, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AddSessionDialog, type PickedSession, isWriter } from "./AddSessionDialog";
import { ContextMenu, type MenuItem, type MenuState } from "./ContextMenu";
import { EndGroupDialog } from "./EndGroupDialog";
import { endDetail } from "./orchRequest";
import { devHooks } from "./devHooks";
import { codeError } from "./errors";
import { DocView } from "./DocView";
import { baseName } from "./docs";
import { GitGraph } from "./GitGraph";
import { ChatIcon, DocIcon, GitIcon, MoreIcon, PlusIcon, WorktreeIcon } from "./icons";
import { Layout, Path, equalize, measure, paneIds, remove, row, setRatio, split } from "./layout";
import { usePointerTrack } from "./pointerTrack";
import { Terminal } from "./Terminal";
import type { ProgramStatus } from "./programStatus";
import { type ProjectStatus, countStatuses, sameStatus } from "./projectStatus";
import { useT } from "./prefs";
import { type Cli, type Group, groupChoices, isGroupTabOf, nextInstance, opensMany, promptOf } from "./useGroups";
import { openLink } from "./terminalLinks";
import { codexUpdated } from "./sessionRestart";
import { cmdKey, keyLabels, otherKey, relativeTo } from "./platform";
import {
  type CliTemplate,
  type Launch,
  type PaneSession,
  type Setup,
  type State,
  type Tab,
  bundled,
  chatGroupOf,
  childKey,
  claimsGone,
  commandOf,
  followSession,
  fromSaved,
  groupRows,
  isListedTab,
  isViewer,
  leadPane,
  tabState,
  type GroupRow,
  newPaneSession,
  restartReleasedBy,
  switchedSession,
  toSaved,
} from "./workspaceState";

// 새로 만든 worktree 작업그룹 (src-tauri/src/worktrees.rs Created). setup: 준비 창에서 돌릴 명령 (복제 + 준비 스크립트)
// 하위 탭만의 표시 (lead의 닫기 요청이 가리킴, src-tauri/src/orch.rs Child.uid): 이 화면(페이지)마다 다른 값 + 탭 번호. 탭 번호는
// 한 화면 안에서 다시 쓰지 않고, 화면이 다시 읽히면 값이 달라져 옛 요청이 새 탭을 가리키지 않는다 (리뷰 R1)
const PAGE_UID = Math.random().toString(36).slice(2, 10);
const tabUid = (tab: Tab) => `${PAGE_UID}:${tab.id}`;
// claim: 폴더를 탭에 넘긴 표시의 세대 번호 (src-tauri/src/worktrees.rs Claims. 개발용 groupCreate 바꾸기에는 없음)
type Created = { name: string; path: string; setup: string[] | null; claim?: number | null };

// 복원 창을 띄우기 전에 정하는 것 (convo.rs의 답과 그 상태)
type Candidate = { id: string; first: string; lastAt: number; chosen: boolean };
type Resolve =
  | { kind: "resume"; id: string; model: string | null; effort: string | null }
  | { kind: "fresh" }
  | { kind: "ask"; candidates: Candidate[]; error: string | null };
type ClaudeConvo = { exists: boolean; missing?: boolean; model: string | null; effort: string | null };
// 오케스트레이션 아래에 여는 하위 그룹 (Workspace openChild): 머리의 orchId, 만들기 바로 전의 시작(예약이 지났으면 false), 결과
// seat: 자리 예약 번호 (newGroupTab에 실어 리듀서가 결과를 적는다)
type Child = { parent: string; seat: number; start: () => Promise<boolean>; fail: () => void };
// CLI 틀 인자 (groups.rs groups_templates). 앱이 도는 동안 바뀌지 않아 한 번만 읽는다
type Templates = { claude: [string[], string[]]; codex: [string[], string[]]; codexReadOnly: [string[], string[]]; shiftEnter: string };
let templates: Promise<Templates> | null = null;
const cliTemplates = () => {
  templates ??= invoke<Templates>("groups_templates").catch((e) => {
    templates = null;
    throw e;
  });
  return templates;
};
type Launching =
  | { key: string; state: "pending"; choice?: string }
  | { key: string; state: "ready"; launch: Launch }
  | { key: string; state: "ask"; prompt: string; candidates: Candidate[]; error: string | null };
// 잘 아는 CLI의 복원 창은 띄우기 전에 정한다
const needsLaunch = (session: PaneSession | undefined) => !!session && !session.setup && !!session.resumed && !!session.cli && !!session.command;
// 묻는 창의 후보 글: 첫 메시지(없으면 대화 ID 앞부분)와 마지막 기록 시각
const candidateLabel = (c: Candidate) => `${c.first || c.id.slice(0, 13)} · ${new Date(c.lastAt).toLocaleString()}`;

type Action =
  | { type: "loaded"; saved: State | null; group: Group | null; blocked: boolean }
  | { type: "newTab" }
  | { type: "newGroupTab"; group: Group | null; cwd: string; made?: Created; instance?: string; orchId?: string; parent?: string; seat?: number }
  | { type: "seatsDone"; seats: number[] }
  | { type: "closeTabs"; ids: number[] }
  | { type: "detachChildren"; orchId: string }
  | { type: "selectTab"; id: number }
  | { type: "selectTabAt"; index: number }
  | { type: "cycleTab"; delta: number }
  | { type: "closeTab"; id: number; ask?: boolean }
  | { type: "split"; dir: "row" | "col" }
  | { type: "closePane"; pane?: number; ask?: boolean }
  | { type: "askCloseDone" }
  | { type: "restartPane"; pane: number }
  | { type: "switchCli"; pane: number; cli: Cli; template: CliTemplate }
  | { type: "sessionId"; key: string; id: string }
  | { type: "chooseConvo"; pane: number; id?: string }
  | { type: "focus"; pane: number }
  | { type: "reveal"; pane: number }
  | { type: "ratio"; tab: number; path: Path; ratio: number }
  | { type: "equalize"; tab: number }
  | { type: "title"; pane: number; title: string }
  | { type: "renameTab"; id: number; name: string }
  | { type: "moveTab"; id: number; index: number }
  | { type: "setupExit"; tab: number; run: number; code: number | null; spawnFailed?: boolean }
  | { type: "setupRetry"; tab: number }
  | { type: "setupStart"; tab: number }
  | { type: "resumeTabs"; ids: number[] }
  | { type: "addSession"; tab: number; session: PickedSession }
  | { type: "openGit" }
  | { type: "gitRepo"; tab: number; repo: string }
  | { type: "openDoc"; path: string };

// 작업그룹 탭을 하나 더한다: 그룹의 세션들을 나란히 띄운다. 그룹이 없으면 (설정을 못 읽음) 셸 하나.
// 새 worktree에 준비 스크립트가 있으면 세션 아래에 setup 창을 하나 더 두고 거기서 돌린다.
// 세션은 준비가 성공한 뒤에 뜬다 (의존성이 없는 폴더에서 CLI가 먼저 일을 시작하지 않게). 그동안 포커스는 준비 창.
// instance: 프로젝트 폴더에 연 작업그룹 탭의 이름 (design-1 등). 채팅 그룹 이름과 결과물 폴더({output})의 {name}이 된다
function addGroupTab(s: State, group: Group | null, cwd: string, made?: Created, instance?: string, orch: { orchId?: string; parent?: string } = {}): State {
  const id = s.nextId;
  const sessions: PaneSession[] = group?.sessions ?? [];
  const panes = sessions.length ? sessions.map((_, i) => id + 1 + i) : [id + 1];
  let layout = row(panes);
  // 창마다 세션 ID를 정한다 (인자의 {session}, 복원할 때 같은 대화를 이어 가게). 프롬프트({prompt})도 지금 정해 저장한다.
  // 결과물 폴더({output})의 {name}은 그 탭의 이름: worktree 이름, 프로젝트 폴더 그룹의 이름, 첫 탭은 origin (코드 리뷰 R1)
  // 오케스트레이션 머리 탭이면 첫 세션 창에 lead 표시 (나머지는 false: 예전 머리 탭과 구별한다)
  const added: [number, PaneSession][] = sessions.map((x, i) => [
    panes[i],
    newPaneSession(x, { prompt: promptOf(group!, x, undefined, made?.name ?? instance ?? "origin"), ...(orch.orchId ? { lead: i === 0 } : {}) }),
  ]);
  let nextId = id + 1 + panes.length;
  let setup: Setup | undefined;
  if (made?.setup) {
    const setupPane = nextId++;
    layout = withSetupPane(layout, setupPane);
    const [command, ...args] = made.setup;
    const session: PaneSession = { name: "setup", command, args, resume: null, readOnly: false, shiftEnter: null, setup: true };
    added.push([setupPane, session]);
    setup = { pane: setupPane, run: 0, status: "running", code: null, started: false, session };
  }
  const tab: Tab = { id, layout, focus: setup?.pane ?? panes[0], cwd, group: group?.name, groupId: group?.id, worktree: made?.name, instance, setup, ...orch, ...(made?.claim != null ? { claim: made.claim } : {}) };
  return { ...s, tabs: [...s.tabs, tab], active: id, sessions: { ...s.sessions, ...Object.fromEntries(added) }, nextId };
}

// 준비 창은 탭 아래쪽에 둔다
const withSetupPane = (layout: Layout, pane: number): Layout => ({ dir: "col", ratio: 0.7, a: layout, b: { pane } });

// 프로젝트마다 상태 파일 읽기·치우기·저장을 한 줄로 세운다 (모듈 전역: Workspace 인스턴스와 상관없이). Workspace가
// 사라졌다 다시 생겨도 (StrictMode, 프로젝트를 뺐다 다시 넣음) 이전 인스턴스의 남은 저장이 끝난 뒤에 읽고, 읽은 뒤의
// 저장이 이전 인스턴스의 늦은 저장에 덮이지 않는다 (리뷰 P2: 컴포넌트마다 있던 줄이 언마운트 뒤에도 이어져 덮었다).
const fileQueues = new Map<string, Promise<unknown>>();
function inOrder<T>(project: string, task: () => Promise<T>): Promise<T> {
  const run = (fileQueues.get(project) ?? Promise.resolve()).then(task);
  fileQueues.set(project, run.catch(() => {}));
  return run;
}

// 프로젝트마다 하위 그룹 자리 알림(확정·돌려줌·닫힘·맞춤)을 부른 순서대로 하나씩 보낸다 (모듈 전역, 위 fileQueues와 같은 까닭).
// 늦게 보낸 확정이 먼저 보낸 닫힘을 앞지르지 않고 (R9 보완 리뷰 R10), 프로젝트를 뺐다 다시 넣어도 이전 인스턴스의 남은 알림이
// 새 인스턴스의 알림보다 먼저 닿는다 (재리뷰 R11: 인스턴스마다 있던 줄이 따로 돌아 옛 닫힘이 새로 연 같은 이름의 자리를 지웠다).
const orchQueues = new Map<string, Promise<void>>();
// 맡길 일 보내기·준비 실패 알림도 이 줄로 보낸다: 자리 확정(orch_opened)보다 먼저 닿으면 Rust가 받지 않는다 (3단계 리뷰 R2).
// 돌려준 값을 받을 수 있다 (실패하면 undefined)
function orchInOrder<T = unknown>(project: string, cmd: string, args: Record<string, unknown>): Promise<T | undefined> {
  const gate = import.meta.env.DEV ? devHooks.orchSendGate : undefined;
  const run = (orchQueues.get(project) ?? Promise.resolve()).then(() => gate).then(() => invoke<T>(cmd, args)).then(
    (v) => v,
    () => undefined,
  );
  orchQueues.set(project, run.then(() => {}));
  return run;
}

// 저장한 상태를 읽기 전. 읽으면 그것으로, 없으면 첫 탭 = 원본 폴더에서 작업하는 작업그룹 (기본 그룹).
const initial = (root: string): State => ({ root, tabs: [], active: 0, titles: {}, sessions: {}, nextId: 1, loaded: false });

// 하위 그룹을 단독 탭으로 (parent를 지움)
const detach = (s: State, orchId: string): State => ({ ...s, tabs: s.tabs.map((t) => (t.parent === orchId ? (({ parent: _, ...rest }) => rest)(t) : t)) });

function closeTab(s: State, id: number): State {
  const i = s.tabs.findIndex((t) => t.id === id);
  const tabs = s.tabs.filter((t) => t.id !== id);
  // 닫은 탭이 활성 탭이면 그 오른쪽, 없으면 왼쪽 탭으로
  const active = s.active === id ? (tabs[i] ?? tabs[i - 1])?.id ?? 0 : s.active;
  return { ...s, tabs, active };
}

// 구분선 끌기처럼 잦은 변화는 모았다가 저장하고, 나머지(탭·분할·이름 등)는 바로 저장한다 (종료 직전 변화를 덜 잃게)
function reducer(s: State, a: Action): State {
  const next = step(s, a);
  if (next === s) return s;
  // 오케스트레이션 묶음은 늘 붙어 있다 (머리를 끌면 묶음째, 다른 탭이 사이에 들어오면 묶음 뒤로)
  const tabs = bundled(next.tabs);
  return { ...next, tabs, slowSave: a.type === "ratio" };
}

function step(s: State, a: Action): State {
  const tab = s.tabs.find((t) => t.id === s.active);
  const update = (id: number, f: (t: Tab) => Tab) => ({ ...s, tabs: s.tabs.map((t) => (t.id === id ? f(t) : t)) });

  // 저장한 상태를 읽기 전에 온 동작(단축키 등)은 무시한다 (읽은 상태로 바뀌며 사라진다)
  if (!s.loaded && a.type !== "loaded") return s;
  switch (a.type) {
    case "loaded": {
      if (s.loaded) return s;
      const opened = a.saved ?? addGroupTab({ ...s, loaded: true }, a.group, s.root);
      return { ...opened, saveBlocked: a.blocked };
    }
    // Git Graph 탭: 프로젝트마다 하나. 있으면 그 탭으로. 터미널은 없고 layout은 자리용 창 하나 (닫기·순서·저장을 그대로 쓴다)
    case "openGit": {
      const open = s.tabs.find((t) => t.git);
      if (open) return { ...s, active: open.id };
      const pane = s.nextId + 1;
      return { ...s, tabs: [...s.tabs, { id: s.nextId, layout: { pane }, focus: pane, cwd: s.root, git: {} }], active: s.nextId, nextId: s.nextId + 2 };
    }
    case "gitRepo":
      return update(a.tab, (t) => ({ ...t, git: { ...t.git, repo: a.repo } }));
    // 문서 탭: 파일마다 하나. 이미 열려 있으면 그 탭으로. git 탭처럼 터미널이 없다
    case "openDoc": {
      const open = s.tabs.find((t) => t.doc?.path === a.path);
      if (open) return { ...s, active: open.id };
      const pane = s.nextId + 1;
      return { ...s, tabs: [...s.tabs, { id: s.nextId, layout: { pane }, focus: pane, cwd: s.root, doc: { path: a.path } }], active: s.nextId, nextId: s.nextId + 2 };
    }
    case "newTab": {
      // 셸 탭은 원본 프로젝트 폴더에서 연다
      const pane = s.nextId + 1;
      return { ...s, tabs: [...s.tabs, { id: s.nextId, layout: { pane }, focus: pane, cwd: s.root }], active: s.nextId, nextId: s.nextId + 2 };
    }
    case "newGroupTab": {
      // 하위 그룹 열기면 받았는지 거절했는지를 그 예약 번호로 적는다 (R9)
      const seat = (next: State, tab: { parent: string; tab: string } | null) =>
        a.seat === undefined ? next : { ...next, seatResults: { ...next.seatResults, [a.seat]: tab } };
      // 오케스트레이션은 프로젝트마다 하나 (사용자 결정 6). 하위 탭은 머리가 있을 때만
      if (a.orchId && s.tabs.some((t) => t.orchId)) return s;
      // 머리가 그사이 닫혔으면 하위 탭을 열지 않는다 (코드 리뷰 R2: 모두 닫기 뒤 늦게 만든 하위가 단독 탭으로 열렸다)
      if (a.parent && !s.tabs.some((t) => t.orchId === a.parent)) return seat(s, null);
      // 같은 이름의 탭이 이미 있으면 열지 않는다 (코드 리뷰 R1: 같은 틱의 두 열기가 같은 이름을 골랐다)
      if (a.instance && s.tabs.some((t) => t.instance === a.instance || t.worktree === a.instance)) return seat(s, null);
      const added = addGroupTab(s, a.group, a.cwd, a.made, a.instance, { orchId: a.orchId, parent: a.parent });
      return seat(added, a.parent ? { parent: a.parent, tab: childKey(added.tabs[added.tabs.length - 1]) } : null);
    }
    case "seatsDone": {
      if (!s.seatResults) return s;
      const rest = Object.fromEntries(Object.entries(s.seatResults).filter(([k]) => !a.seats.includes(Number(k))));
      return { ...s, seatResults: Object.keys(rest).length ? rest : undefined };
    }
    // 오케스트레이션 모두 닫기: 머리와 하위 탭을 한꺼번에 (작업그룹 끝내기를 묻지 않는다. worktree는 남는다)
    case "closeTabs":
      return a.ids.reduce((acc, id) => closeTab(acc, id), s);
    // 하위 그룹을 단독으로 남긴다 (머리 탭을 닫기 전에)
    case "detachChildren":
      return detach(s, a.orchId);
    case "selectTab":
      return { ...s, active: a.id };
    case "selectTabAt":
      return s.tabs[a.index] ? { ...s, active: s.tabs[a.index].id } : s;
    case "cycleTab": {
      if (s.tabs.length === 0) return s;
      const i = s.tabs.findIndex((t) => t.id === s.active);
      return { ...s, active: s.tabs[(i + a.delta + s.tabs.length) % s.tabs.length].id };
    }
    case "closeTab": {
      const target = s.tabs.find((x) => x.id === a.id);
      // 오케스트레이션 머리 탭: 모두 닫기 / 하위 그룹은 단독으로 남기기 / 취소를 묻는다 (사용자 결정 4). 하위가 없으면 그냥 닫는다
      if (a.ask && target?.orchId && s.tabs.some((x) => x.parent === target.orchId)) return { ...s, askOrch: { tab: a.id } };
      if (a.ask && target && lastOfGroup(s, target)) return { ...s, askClose: { tab: a.id } };
      return closeTab(s, a.id);
    }
    case "askCloseDone":
      return { ...s, askClose: undefined, askOrch: undefined };
    case "split": {
      if (!tab || isViewer(tab)) return s;
      const pane = s.nextId;
      return { ...update(tab.id, (t) => ({ ...t, layout: split(t.layout, t.focus, a.dir, pane), focus: pane })), nextId: s.nextId + 1 };
    }
    case "closePane": {
      const pane = a.pane ?? tab?.focus;
      const owner = s.tabs.find((t) => paneIds(t.layout).includes(pane!));
      if (!owner) return s;
      const layout = remove(owner.layout, pane!);
      // 오케스트레이션 머리의 마지막 창: 머리 탭 닫기와 같다 (코드 리뷰 R3). 묻는 닫기면 같은 확인 창, 프로그램이 끝나 닫히면
      // 하위 그룹은 단독으로 남긴다 (묻지 않는 닫기라 채팅 이름은 그대로)
      if (!layout && owner.orchId && s.tabs.some((x) => x.parent === owner.orchId)) {
        if (a.ask) return { ...s, askOrch: { tab: owner.id } };
        return closeTab(detach(s, owner.orchId), owner.id);
      }
      if (!layout && a.ask && lastOfGroup(s, owner)) return { ...s, askClose: { tab: owner.id, pane } };
      if (!layout) return closeTab(s, owner.id);
      const focus = owner.focus === pane ? paneIds(layout)[0] : owner.focus;
      // 돌던 준비 창을 닫으면 준비가 중단된 것으로 본다 (세션은 계속 기다리고, 다시 준비 / 그래도 시작을 고른다)
      let setup = owner.setup;
      if (setup && setup.pane === pane) {
        setup = setup.status === "running" ? { ...setup, pane: null, status: "failed", code: null } : { ...setup, pane: null };
      }
      return update(owner.id, (t) => ({ ...t, layout, focus, setup }));
    }
    // 세션 다시 시작: 그 창의 세션을 설정의 이어서 하기(resume) 인자로 다시 띄운다 (터미널은 paneRuns를 늘려 새로 만든다).
    // CLI가 끝나 셸만 남은 창에서 손으로 CLI를 띄우면 ddak 인자(채팅 주소 등)가 빠지므로 이것으로 되살린다 (2026-10-28)
    case "restartPane": {
      const session = s.sessions[a.pane];
      if (!session?.command || session.setup) return s;
      return { ...s, sessions: { ...s.sessions, [a.pane]: { ...session, resumed: true } } };
    }
    // 이름 줄에서 CLI 바꾸기: 그 창만 새 CLI의 틀로 새 대화를 시작한다 (docs/session-cli-plan.md 3단계)
    case "switchCli": {
      const session = s.sessions[a.pane];
      if (!session?.cli || session.setup || session.cli === a.cli) return s;
      return { ...s, sessions: { ...s.sessions, [a.pane]: switchedSession(session, a.cli, a.template) } };
    }
    // CLI가 대화 ID를 바꿈 (claude /clear·/background 등): 그 창의 이어서 하기 ID(cur)를 옮긴다. 떠 있는 터미널은 그대로
    // (띄울 때만 명령을 읽는다)
    case "sessionId": {
      const sessions = followSession(s.sessions, a.key, a.id);
      return sessions === s.sessions ? s : { ...s, sessions };
    }
    // 이어 갈 codex 대화를 사용자가 고름 (묻는 창): 그 대화를 지금 받은 것처럼 cur·curAt으로 둔다. 새로 시작이면 새 세대의 창
    // 표시로 (그 전 기록으로는 다시 묻지 않게, docs/session-cli-plan.md "codex 대화 찾기")
    case "chooseConvo": {
      const session = s.sessions[a.pane];
      if (!session) return s;
      const now = new Date().toISOString();
      const { fresh: _, ...rest } = session;
      const next: PaneSession = a.id
        ? { ...rest, cur: a.id, curAt: now }
        : { ...rest, cur: undefined, curAt: undefined, codexMark: `${session.sid}.${crypto.randomUUID().slice(0, 8)}`, codexSince: now };
      return { ...s, sessions: { ...s.sessions, [a.pane]: next } };
    }
    // 세션 추가: 그 탭의 포커스된 창 오른쪽에 새 창을 두고 그 세션을 띄운다 (창마다 새 세션 ID)
    case "addSession": {
      const owner = s.tabs.find((t) => t.id === a.tab);
      if (!owner || isViewer(owner)) return s;
      const pane = s.nextId;
      return {
        ...update(owner.id, (t) => ({ ...t, layout: split(t.layout, t.focus, "row", pane), focus: pane })),
        active: owner.id,
        sessions: { ...s.sessions, [pane]: newPaneSession(a.session) },
        nextId: s.nextId + 1,
      };
    }
    // 작업그룹을 끝내다가 멈춰 그 탭들의 세션을 다시 띄운다: 이어서 하기(resume)로. 준비를 기다리던 세션은 뜬 적이 없다.
    case "resumeTabs": {
      const sessions = { ...s.sessions };
      for (const tab of s.tabs.filter((t) => a.ids.includes(t.id) && (!t.setup || t.setup.started))) {
        for (const p of paneIds(tab.layout)) if (sessions[p] && !sessions[p].setup) sessions[p] = { ...sessions[p], resumed: true };
      }
      return { ...s, sessions };
    }
    case "focus": {
      const owner = s.tabs.find((t) => paneIds(t.layout).includes(a.pane));
      return owner && owner.focus !== a.pane ? update(owner.id, (t) => ({ ...t, focus: a.pane })) : s;
    }
    // 그 창의 탭을 보이고 그 창을 고른다 (알림을 누름)
    case "reveal": {
      const owner = s.tabs.find((t) => paneIds(t.layout).includes(a.pane));
      return owner ? { ...update(owner.id, (t) => ({ ...t, focus: a.pane })), active: owner.id } : s;
    }
    case "ratio":
      return update(a.tab, (t) => ({ ...t, layout: setRatio(t.layout, a.path, a.ratio) }));
    // 구분선 더블클릭: 그 탭의 창들을 같은 크기로 (layout.ts equalize)
    case "equalize":
      return update(a.tab, (t) => ({ ...t, layout: equalize(t.layout) }));
    case "title":
      return s.titles[a.pane] === a.title ? s : { ...s, titles: { ...s.titles, [a.pane]: a.title } };
    case "renameTab": {
      // 비우면 원래 제목으로 돌아간다
      const name = a.name.trim() || undefined;
      return update(a.id, (t) => ({ ...t, name }));
    }
    case "setupExit": {
      const owner = s.tabs.find((t) => t.id === a.tab);
      const setup = owner?.setup;
      if (!owner || !setup || setup.run !== a.run || setup.status !== "running") return s;
      const ok = a.code === 0;
      // 성공하면 세션을 띄우고 포커스를 첫 세션으로 옮긴다 (준비 창에 있었으면)
      const first = paneIds(owner.layout).find((p) => !s.sessions[p]?.setup) ?? owner.focus;
      const focus = ok && owner.focus === setup.pane ? first : owner.focus;
      return update(owner.id, (t) => ({
        ...t,
        focus,
        setup: { ...setup, status: ok ? "ok" : "failed", code: ok ? null : a.code, spawnFailed: a.spawnFailed, started: setup.started || ok },
      }));
    }
    case "setupRetry": {
      const owner = s.tabs.find((t) => t.id === a.tab);
      const setup = owner?.setup;
      if (!owner || !setup || setup.status === "running") return s;
      const run = { ...setup, run: setup.run + 1, status: "running" as const, code: null, spawnFailed: undefined };
      if (setup.pane !== null) return update(owner.id, (t) => ({ ...t, focus: setup.pane!, setup: run }));
      // 준비 창을 닫았으면 다시 연다
      const pane = s.nextId;
      return {
        ...update(owner.id, (t) => ({ ...t, layout: withSetupPane(t.layout, pane), focus: pane, setup: { ...run, pane } })),
        sessions: { ...s.sessions, [pane]: setup.session },
        nextId: s.nextId + 1,
      };
    }
    case "setupStart":
      return update(a.tab, (t) => (t.setup ? { ...t, setup: { ...t.setup, started: true } } : t));
    case "moveTab": {
      const from = s.tabs.findIndex((t) => t.id === a.id);
      if (from < 0 || from === a.index) return s;
      const tabs = s.tabs.filter((t) => t.id !== a.id);
      tabs.splice(a.index, 0, s.tabs[from]);
      return { ...s, tabs };
    }
  }
}

const MENU: Record<string, Action> = {
  new_tab: { type: "newTab" },
  split_right: { type: "split", dir: "row" },
  split_down: { type: "split", dir: "col" },
  close_pane: { type: "closePane", ask: true },
};

// 이 탭이 그 작업그룹(새 worktree)의 마지막 탭인지: 같은 폴더를 쓰는 다른 탭이 없다. 원본 탭은 아니다
const lastOfGroup = (s: State, tab: Tab) => !!tab.worktree && !s.tabs.some((x) => x.id !== tab.id && x.cwd === tab.cwd);

const pct = (v: number) => `${v * 100}%`;

// 탭 영역(box) 안에서 탭(el)이 다 보이는지, 활성 탭이 보이게 스크롤하기.
// scrollIntoView는 넘친 내용을 숨긴 바깥 요소까지 스크롤할 수 있어 탭 영역만 직접 옮긴다.
// 탭 너비는 글자 폭 때문에 소수 픽셀이라 실제 위치(getBoundingClientRect)로 재고 모자란 쪽으로 올림한다.
// offsetLeft·offsetWidth는 반올림된 정수라 1px 안쪽이 가려진 채 남았다 (자체 테스트 간헐 실패).
const tabShown = (box: HTMLElement, el: HTMLElement) => {
  const [r, b] = [el.getBoundingClientRect(), box.getBoundingClientRect()];
  return r.left >= b.left - 0.5 && r.right <= b.right + 0.5;
};
function revealActiveTab(box: HTMLElement) {
  const el = box.querySelector<HTMLElement>(".tab.active");
  if (!el) return;
  const [r, b] = [el.getBoundingClientRect(), box.getBoundingClientRect()];
  if (r.left < b.left) box.scrollLeft += Math.floor(r.left - b.left);
  else if (r.right > b.right) box.scrollLeft += Math.ceil(r.right - b.right);
}

type Props = {
  cwd: string;
  visible: boolean;
  // 기본 작업그룹. 처음 열 때와 새 작업그룹을 만들 때 쓴다. 이미 뜬 세션은 설정이 바뀌어도 그대로 둔다.
  group: Group | null;
  // 프로젝트를 추가할 때 고른 작업그룹 (App의 그룹 고르기 창). 저장된 상태가 없을 때 첫 탭에만 쓴다. 없으면 group
  firstGroup?: Group | null;
  // 작업그룹 설정 전체 (세션 추가에서 고른다). 못 읽었으면 null.
  groups: Group[] | null;
  // 세션 구성에 shiftEnter가 없는 터미널의 ⇧↩: 앞에서 도는 프로그램 이름 → 보낼 입력 (groups.json shiftEnterFor, Terminal.tsx)
  shiftEnterFor: Record<string, string>;
  // 보고 있는 탭의 폴더가 바뀌면 알린다 (파일 트리가 그 폴더를 보여 준다). worktree: 작업그룹 이름 또는 null(원본)
  onTreeRoot: (cwd: string, worktree: string | null) => void;
  // 채팅 패널 (src/ChatPanel.tsx, App이 둔다): 열렸는지, 닫혀 있는 동안 나에게 온 메시지가 있는지, 여닫기
  chatOpen: boolean;
  chatUnread: boolean;
  onToggleChat: () => void;
  // 문서 탭으로 열 파일과 열고 나서 갈 제목 (App이 받은 요청, src/docs.ts requestOpenDoc). n이 바뀔 때마다 한 번 연다
  docRequest: { path: string; anchor?: string; n: number } | null;
  // 이 프로젝트 세션 창들의 상태 수 (사이드바 프로젝트 줄, src/projectStatus.ts). 바뀔 때만, 내려갈 때 null
  onSummary: (summary: ProjectStatus | null) => void;
  // 사이드바 작업그룹 목록 (docs/orchestration-plan.md 4단계): 줄과 지금 보는 탭. 바뀔 때만, 내려갈 때 null
  onGroups?: (groups: { rows: GroupRow[]; active: number } | null) => void;
  // 사이드바에서 누른 작업그룹 탭 (App이 받은 요청). n이 바뀔 때마다 한 번, 읽기를 마친 뒤 그 탭이 있으면 고른다.
  // 처리했으면 onTabHandled(n)으로 알려 App이 요청을 지운다 (리뷰 R1: 남은 요청을 다시 연 Workspace가 또 처리했다)
  tabRequest?: { tab: number; n: number } | null;
  onTabHandled?: (n: number) => void;
};

// 프로젝트마다 Workspace가 하나씩 떠 있다. 보이는(visible) 것만 단축키를 받는다.
// 이름표의 프로그램 상태. 사용자를 기다리면 무엇을 기다리는지 (선택 창만 보이면 "선택 대기"), 아니면 작업 중·완료·오류.
// 대기(idle)는 보이지 않는다. 사용자를 기다리는 동안 채팅 깨우기는 미뤄진다 (hint).
function StatusBadge({ status, awaiting }: { status?: ProgramStatus; awaiting: boolean }) {
  const t = useT();
  const blocked = status?.state === "blocked";
  const label = awaiting
    ? blocked
      ? t(status.kind ? `status.${status.kind}` : "status.blocked")
      : t("status.dialog")
    : status?.state === "working"
      ? t("status.working")
      : status?.state === "done"
        ? t("status.done")
        : status?.state === "error"
          ? t("status.error")
          : null;
  if (!label) return null;
  const tip = [status?.msg, awaiting ? t("status.awaitingHint") : null].filter(Boolean).join("\n");
  return (
    <span className={`pane-badge status${awaiting ? " awaiting" : ""}${status?.state === "error" ? " error" : ""}`} data-status={awaiting ? "awaiting" : status?.state} title={tip || undefined}>
      {label}
    </span>
  );
}

// 프로젝트 화면의 오류 종류 (보이는 순서)
const WORKSPACE_ERRORS = ["load", "group", "save"] as const;
type WorkspaceError = (typeof WORKSPACE_ERRORS)[number];

export function Workspace({ cwd, visible, group, firstGroup, groups, shiftEnterFor, onTreeRoot, chatOpen, chatUnread, onToggleChat, docRequest, onSummary, onGroups, tabRequest, onTabHandled }: Props) {
  const t = useT();
  const setupProblem = (setup: Setup) =>
    setup.spawnFailed ? t("setup.spawnFailed") : setup.code === null ? t("setup.stopped") : t("setup.failed", { code: setup.code });
  const [s, dispatch] = useReducer(reducer, cwd, initial);
  // 이 프로젝트 화면의 오류: 탭 바 아래 줄에 보이고 ×로 닫는다. 오류가 난 화면에 보여야 해서 사이드바(파일 트리 위)에 두지
  // 않는다 (탭 바의 새 작업그룹 실패가 파일 트리 오류처럼 보였다). 종류마다 하나: 작업그룹 만들기(다음 만들기가 성공하면 지움),
  // 저장한 탭 읽기, 탭 저장(다음 저장이 성공하면 지움)
  const [errors, setErrors] = useState<Partial<Record<WorkspaceError, string>>>({});
  const showError = (kind: WorkspaceError, text: string) => setErrors((e) => ({ ...e, [kind]: text }));
  const clearError = (kind: WorkspaceError) =>
    setErrors((e) => {
      if (!(kind in e)) return e;
      const next = { ...e };
      delete next[kind];
      return next;
    });
  const latest = useRef({ group, firstGroup, showError, clearError, onTreeRoot, onSummary, t, loaded: s.loaded, tabs: s.tabs, sessions: s.sessions });
  latest.current = { group, firstGroup, showError, clearError, onTreeRoot, onSummary, t, loaded: s.loaded, tabs: s.tabs, sessions: s.sessions };
  const creating = useRef(false);
  // 방금 만든 worktree 이름: 그 탭이 상태에 나타날 때까지 프로젝트 폴더 탭 이름으로 쓰지 않는다 (재리뷰 R4)
  const madeNames = useRef(new Set<string>());
  const bodies = useRef<Record<number, HTMLDivElement | null>>({});
  const root = useRef<HTMLDivElement>(null);
  const [renaming, setRenaming] = useState<number | null>(null);
  const [dragging, setDragging] = useState<number | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  // 끝내기 창을 연 작업그룹 탭
  const [ending, setEnding] = useState<Tab | null>(null);
  // 작업그룹의 마지막 탭을 닫으려 해서 끝내기 창을 열었으면, "탭만 닫기"로 할 닫기 (사용자 결정 2026-10-29)
  const [closeOnly, setCloseOnly] = useState<(() => void) | null>(null);
  // 세션 추가 창을 연 탭
  const [adding, setAdding] = useState<number | null>(null);
  // 채팅 깨우기를 기다리는 창 → 바로 깨우기 (src-tauri/src/pty.rs wake)
  const [waking, setWaking] = useState<Record<number, () => void>>({});
  // 창마다 앞에서 도는 프로그램의 상태와 사용자를 기다리는지 (src/programStatus.ts, 이름표에 보인다)
  const [statuses, setStatuses] = useState<Record<number, { status?: ProgramStatus; awaiting: boolean }>>({});
  const activeRef = useRef(s.active);
  activeRef.current = s.tabs.some((tab) => tab.id === s.active) ? s.active : -1;
  // 탭마다 터미널을 다시 띄운 횟수. 터미널 key에 넣어서, 늘면 그 탭의 터미널을 새로 띄운다.
  const [runs, setRuns] = useState<Record<number, number>>({});
  // 창마다 세션을 다시 시작한 횟수 (세션 다시 시작). 터미널 key에 넣어 그 창의 터미널만 새로 띄운다
  const [paneRuns, setPaneRuns] = useState<Record<number, number>>({});
  // 다시 시작이 다음 실행 번호를 정할 때 (그리기 전에도 최신)
  const paneRunsRef = useRef(paneRuns);
  paneRunsRef.current = paneRuns;
  // 창마다 터미널의 PTY 번호 (Terminal onPty): 그 터미널의 key와 함께 둔다. 지금 터미널(keyOf)의 것이 아니면 아직 만드는 중으로
  // 본다 — 작업그룹 끝내기 실패 뒤 다시 띄우기처럼 ↻가 아닌 길로 터미널이 바뀌어도 옛 번호를 쓰지 않게 (재리뷰 2회 R4).
  // pty null은 만들지 못함. 만드는 중에는 다시 시작을 막는다 (재리뷰 R1: 번호가 오기 전에는 이미 떠 있을 수 있는 옛 프로세스를
  // 기다릴 수 없다)
  const [ptys, setPtys] = useState<Record<number, { key: string; pty: number | null }>>({});
  const keyOf = useRef<Record<number, string>>({});
  // 지금 터미널의 PTY 번호 (undefined: 만드는 중)
  const ptyNow = (pane: number, all = ptys) => (all[pane] && all[pane].key === keyOf.current[pane] ? all[pane].pty : undefined);
  const ptyOf = useRef(ptys);
  ptyOf.current = ptys;
  // 다시 시작을 처리하는 창 (확인을 묻는 동안 포함). 창마다 하나만 (재리뷰 R1: 겹친 두 번째 요청이 기다림을 건너뛰었다).
  // ↻·폰·업데이트·CLI 바꾸기가 함께 쓴다. 값: 기다리는 새 세대의 창 실행 번호(paneRuns), 넘기기 전이면 null.
  // 새 세대의 onPty·onSpawnError까지 잡아 둔다 (3단계 리뷰 #669: dispatch부터 다음 그리기 전까지 ptyNow가 옛 pty를 보여
  // 업데이트 재시작이 겹칠 수 있었다). 옛 세대의 늦은 알림은 풀지 않는다. 창이 닫히면 지운다
  const restartBusy = useRef(new Map<number, number | null>());
  const releaseRestart = (pane: number, run: number) => {
    if (restartReleasedBy(restartBusy.current.get(pane), run)) restartBusy.current.delete(pane);
  };
  // 다시 시작하는 창: 옛 터미널이 다 끝나기를 기다리는 중(waiting) / 끝나지 않아 띄우지 않음(failed). 그동안 터미널 대신 안내
  const [restarting, setRestarting] = useState<Record<number, "waiting" | "failed">>({});
  const without = <T,>(all: Record<number, T>, pane: number) => {
    const { [pane]: _, ...rest } = all;
    return rest;
  };
  // 폰의 다시 시작이 옛 터미널을 끝내는 동안 그 터미널(세대 key)의 종료 알림을 보류한다: 창 ID → { key, 받았는지 }.
  // Rust가 먼저 끝낸 터미널의 종료가 restart_take 응답보다, 또는 응답 뒤 그 Terminal이 정리되기 전에 오면 창을 닫았다 (리뷰 R5).
  // 새로 연 여러 창이 같은 key(term-0-0)일 수 있어 창 ID와 key를 함께 본다
  const exitHold = useRef<Record<number, { key: string; got: boolean }>>({});
  // 다시 띄운 터미널의 결과를 알릴 요청 번호 (창 → restarts.rs 요청). 새 터미널의 onPty·onSpawnError가 알린다
  const pendingResult = useRef<Record<number, number>>({});
  const report = (request: number | null | undefined, result: "restarted" | "failed" | "busy", error?: string) => {
    if (request != null) void invoke("restart_result", { request, result, error: error ?? null }).catch(() => {});
  };
  // 이 프로젝트 화면이 떠 있는지. 다시 시작 중에 화면이 내려가면 (프로젝트를 목록에서 뺌) 새 터미널이 뜨지 않으므로 기다리던 결과를
  // failed로 알린다 (리뷰 R6: 결과가 끝내 오지 않아 요청이 남았다)
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      for (const request of Object.values(pendingResult.current)) report(request, "failed", "the project was closed");
      pendingResult.current = {};
    };
  }, []);
  // 작업그룹 만들기가 탭에 넘긴 폴더의 표시(worktrees.rs Claims)는 그 탭이 없어지면 그 탭의 번호로 푼다 (claimsGone). 남은 작업그룹
  // 정리는 풀기 전까지 그 폴더를 끝내지 않는다 (정리 창이 읽은 탭 목록에 아직 없는 새 탭의 폴더를 지우지 않게, 리뷰 R3 재리뷰). 번호는
  // 렌더한 상태의 탭에서 읽는다: 늦게 도는 effect가 같은 폴더를 다시 쓴 새 탭의 번호를 보내지 않게 (리뷰 R4 새 범위). 화면이
  // 내려가면 모두 푼다
  const claimedTabs = useRef<Tab[]>([]);
  const releaseClaims = (items: { path: string; claim: number }[]) => {
    if (items.length) void invoke("group_release", { items }).catch(() => {});
  };
  useEffect(() => {
    const now = s.tabs.filter((tab) => tab.claim !== undefined);
    releaseClaims(claimsGone(claimedTabs.current, now));
    claimedTabs.current = now;
  }, [s.tabs]);
  useEffect(() => () => releaseClaims(claimsGone(claimedTabs.current, [])), []);
  // 잘 아는 CLI의 복원 창 (docs/session-cli-plan.md 1단계): 띄우기 전에 이을 대화와 그 모델을 정한다 (src-tauri/src/convo.rs).
  // claude는 기록의 마지막 모델·effort를, codex는 창 표시·cur로 대화를 고르고(설명되지 않는 기록이 있으면 사용자에게 묻는다)
  // 그 대화의 모델·effort를 이어서 하기 인자 뒤에 붙인다. 터미널 세대(key)마다 한 번. 정하는 동안·묻는 동안 터미널을 만들지 않는다.
  // 묻기는 창 안의 목록과 채팅(폰 포함)의 창 선택 요청 둘 다로 (prompts.rs pane_ask_open, 어느 쪽에서 답해도 같다)
  // 바꾸기는 모두 launchesRef를 먼저 바꾼다 (같은 틱에 온 두 답이 둘 다 묻는 중으로 보지 않게, 코드 리뷰 R1)
  const [launches, setLaunches] = useState<Record<number, Launching>>({});
  const launchesRef = useRef(launches);
  const putLaunches = (next: Record<number, Launching>) => {
    if (next === launchesRef.current) return;
    launchesRef.current = next;
    setLaunches(next);
  };
  const setLaunch = (pane: number, key: string, l: Launching | null) => {
    const all = launchesRef.current;
    if (l === null) putLaunches(all[pane]?.key === key ? without(all, pane) : all);
    else putLaunches(all[pane] && all[pane].key !== key && l.state !== "pending" ? all : { ...all, [pane]: l });
  };
  // 이 codex 창이 이을 대화 (convo.rs codex_resolve). 같은 폴더의 다른 codex 창이 지금 쓰는 대화는 설명된 기록이다
  const codexResolve = async (pane: number, session: PaneSession, tab: Tab): Promise<Resolve> => {
    const all = latest.current;
    const ref = (x: PaneSession, cwd: string) => ({ cwd, mark: x.codexMark ?? null, since: x.codexSince ?? null, cur: x.cur ?? null, curAt: x.curAt ?? null });
    const others = all.tabs.flatMap((t) =>
      t.cwd === tab.cwd ? paneIds(t.layout).filter((p) => p !== pane && all.sessions[p]?.cli === "codex" && !all.sessions[p].setup).map((p) => ref(all.sessions[p], t.cwd)) : [],
    );
    const run = (import.meta.env.DEV && devHooks.codexResolve) || ((args: { pane: unknown; others: unknown[] }) => invoke<Resolve>("codex_resolve", args));
    return (await run({ pane: ref(session, tab.cwd), others }).catch((e) => ({ kind: "ask", candidates: [], error: String(e) }))) as Resolve;
  };
  // CLI 칩 툴팁: 그 창의 지금 대화의 모델·effort를 마우스를 올릴 때 읽는다 (docs/session-cli-plan.md 3단계, 리뷰 #670).
  // 띄울 때와 같은 판단(claude_convo, codex_resolve)을 쓰고 묻지는 않는다. 결과는 5초 두고, CLI·대화·창 표시·터미널 세대가
  // 바뀌면 버린다. 조회 중에 이것들이 바뀌었으면 늦게 온 결과도 버린다
  const cliInfo = useRef<Record<number, { sig: string; at: number; text: string }>>({});
  // sig: 그 결과를 읽은 때의 서명. 지금 서명과 다르면 보이지 않고 다시 읽는다 (3단계 코드 리뷰 R1: 대화·세대가 바뀌어도 떠 있던
  // 툴팁에 옛 대화의 모델이 남았다)
  const [cliTip, setCliTip] = useState<{ pane: number; sig: string; text: string | null } | null>(null);
  const cliSig = (pane: number, x: PaneSession) => [x.cli, x.cur ?? "", x.codexMark ?? "", keyOf.current[pane] ?? ""].join("|");
  const modelText = (model: string | null | undefined, effort: string | null | undefined) =>
    model ? [model, effort].filter(Boolean).join(" · ") : t("pane.cliNoModel");
  const readCli = async (pane: number, session: PaneSession, tab: Tab): Promise<string> => {
    if (session.cli === "claude") {
      const get = (import.meta.env.DEV && devHooks.claudeConvo) || ((id: string) => invoke<ClaudeConvo>("claude_convo", { id }));
      const c = (await get(session.cur ?? session.sid ?? "").catch(() => null)) as ClaudeConvo | null;
      if (!c) return t("pane.cliNoModel");
      return c.exists ? modelText(c.model, c.effort) : t("pane.cliNew");
    }
    const r = await codexResolve(pane, session, tab);
    if (r.kind === "resume") return modelText(r.model, r.effort);
    if (r.kind === "fresh") return t("pane.cliNew");
    return r.error ? `${t("pane.cliUnknown")} (${r.error})` : t("pane.cliUnknown");
  };
  const showCliTip = async (pane: number, tab: Tab) => {
    const session = latest.current.sessions[pane];
    if (!session?.cli) return;
    const sig = cliSig(pane, session);
    const hit = cliInfo.current[pane];
    if (hit && hit.sig === sig && Date.now() - hit.at < 5000) {
      setCliTip({ pane, sig, text: hit.text });
      return;
    }
    setCliTip({ pane, sig, text: null });
    const text = await readCli(pane, session, tab);
    const now = latest.current.sessions[pane];
    if (!mounted.current || !now || cliSig(pane, now) !== sig) return;
    cliInfo.current[pane] = { sig, at: Date.now(), text };
    setCliTip((c) => (c?.pane === pane && c.sig === sig ? { pane, sig, text } : c));
  };
  // 떠 있는 툴팁의 대화·세대가 바뀌면 다시 읽는다 (창이 없어졌거나 잘 아는 CLI가 아니면 닫는다)
  useEffect(() => {
    if (!cliTip) return;
    const session = s.sessions[cliTip.pane];
    const tab = s.tabs.find((x) => paneIds(x.layout).includes(cliTip.pane));
    if (!session?.cli || session.setup || !tab) setCliTip(null);
    else if (cliSig(cliTip.pane, session) !== cliTip.sig) void showCliTip(cliTip.pane, tab);
  });
  // CLI 칩 메뉴: claude / codex (읽기 전용 창은 claude를 고를 수 없다, #667), 아래에 작업그룹 설정
  const openCliMenu = (e: React.MouseEvent, pane: number, session: PaneSession) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    setCliTip(null);
    const item = (cli: Cli) => {
      const cur = cli === session.cli;
      const blocked = cli === "claude" && session.readOnly;
      return {
        id: `cli-${cli}`,
        label: `${cur ? "✓ " : ""}${cli}`,
        note: cur ? t("pane.cliCurrent") : blocked ? t("pane.cliNoReadOnly") : t("pane.cliFresh"),
        disabled: blocked,
        title: blocked ? t("pane.cliNoReadOnlyHint") : undefined,
        action: () => {
          if (!cur && !blocked) void restartPane(pane, session.name, { switchTo: cli });
        },
      };
    };
    setMenu({
      x: r.left,
      y: r.bottom + 2,
      items: [{ header: t("pane.cliMenu") }, item("claude"), item("codex"), "separator", { id: "cli-settings", label: t("pane.cliSettings"), action: () => window.dispatchEvent(new Event("ddak-edit-groups")) }],
    });
  };
  const resolveLaunch = async (pane: number, key: string, session: PaneSession, tab: Tab) => {
    const still = () => mounted.current && launchesRef.current[pane]?.key === key;
    if (session.cli === "claude") {
      const get = (import.meta.env.DEV && devHooks.claudeConvo) || ((id: string) => invoke<ClaudeConvo>("claude_convo", { id }));
      const c = (await get(session.cur ?? session.sid ?? "").catch(() => null)) as ClaudeConvo | null;
      // CLI를 바꿔 새로 시작한 창(fresh)은 미리 정한 cur의 기록이 아직 없으면 그 ID로 새로 시작한다 (3단계 리뷰 #670.
      // 기록이 있는 ID의 --session-id는 오류라 있으면 잇는다). 다른 창도 기록이 없는 것이 확인되면(missing) 같은 ID로 새로 시작한다:
      // 새로 시작한 뒤 아무것도 보내지 않은 대화는 기록이 없어 이어서 하기가 늘 실패하고 다시 켤 때마다 물었다 (convo.rs claude_convo)
      if (!still()) return;
      if (c && !c.exists && (session.fresh || c.missing)) setLaunch(pane, key, { key, state: "ready", launch: { fresh: true } });
      else setLaunch(pane, key, { key, state: "ready", launch: { model: c?.model ?? undefined, effort: c?.effort ?? undefined } });
      return;
    }
    const r = await codexResolve(pane, session, tab);
    if (!still()) return;
    if (r.kind === "resume") setLaunch(pane, key, { key, state: "ready", launch: { thread: r.id, model: r.model ?? undefined, effort: r.effort ?? undefined } });
    else if (r.kind === "fresh") setLaunch(pane, key, { key, state: "ready", launch: { fresh: true } });
    else {
      // 요청 id는 여기서 정해 묻는 상태에 먼저 둔다: 요청을 채팅에 올린 응답보다 폰의 답이 먼저 와도 찾는다 (코드 리뷰 R2)
      const prompt = crypto.randomUUID().replace(/-/g, "");
      setLaunch(pane, key, { key, state: "ask", prompt, candidates: r.candidates, error: r.error });
      const name = `${tab.worktree ?? tab.instance ?? "origin"}/${session.name}`;
      const question = [t("pane.askConvo", { name }), r.error ? t("pane.askConvoError", { error: r.error }) : t("pane.askConvoWhy")];
      const opened = await invoke("pane_ask_open", { id: prompt, project: s.root, member: name, question, options: [...r.candidates.map(candidateLabel), t("pane.askConvoNew")] }).then(
        async () => {
          // 자체 테스트: 올린 응답이 늦게 오는 순서 (그 사이 폰의 답)
          if (import.meta.env.DEV && devHooks.paneAskOpenDelay) await new Promise((r) => setTimeout(r, devHooks.paneAskOpenDelay));
          return true;
        },
        () => false,
      );
      // 그 사이 답했거나 창이 닫혔으면 요청을 바로 닫는다
      const now = launchesRef.current[pane];
      if (opened && (!mounted.current || now?.key !== key || now.state !== "ask" || now.prompt !== prompt)) void invoke("pane_ask_close", { prompt, option: null }).catch(() => {});
    }
  };
  // 묻는 창의 답 (창 안의 목록 또는 채팅·폰): choice가 후보 수와 같으면 새로 시작
  // 처음 온 답 하나만 쓴다 (창·채팅·폰이 함께 답해도, 코드 리뷰 R1): 묻는 중일 때만 받고 바로 정하는 중(choice)으로 바꾼다.
  // 모델을 읽어 온 뒤에도 그 답이 아직 지금 것일 때만 띄운다
  const answerLaunch = async (pane: number, key: string, choice: number) => {
    const l = launchesRef.current[pane];
    if (!l || l.key !== key || l.state !== "ask") return;
    const c = l.candidates[choice];
    const token = c?.id ?? "new";
    setLaunch(pane, key, { key, state: "pending", choice: token });
    if (l.prompt) void invoke("pane_ask_close", { prompt: l.prompt, option: choice }).catch(() => {});
    if (!c) {
      dispatch({ type: "chooseConvo", pane });
      setLaunch(pane, key, { key, state: "ready", launch: { fresh: true } });
      return;
    }
    dispatch({ type: "chooseConvo", pane, id: c.id });
    const get = (import.meta.env.DEV && devHooks.codexModelOf) || ((id: string) => invoke<{ model: string | null; effort: string | null }>("codex_model_of", { id }));
    const m = (await get(c.id).catch(() => null)) as { model: string | null; effort: string | null } | null;
    const now = launchesRef.current[pane];
    if (mounted.current && now?.key === key && now.state === "pending" && now.choice === token) setLaunch(pane, key, { key, state: "ready", launch: { thread: c.id, model: m?.model ?? undefined, effort: m?.effort ?? undefined } });
  };
  // 띄울 창마다 정하기를 시작한다 (터미널 세대가 바뀌면 다시: ↻, 다시 띄우기). 닫힌 창·더 정할 필요가 없는 창의 것은 지운다
  const resolveRef = useRef(resolveLaunch);
  resolveRef.current = resolveLaunch;
  useEffect(() => {
    if (!s.loaded) return;
    const live = new Set<number>();
    for (const tab of s.tabs) {
      if (isViewer(tab) || (tab.setup && !tab.setup.started)) continue;
      for (const pane of paneIds(tab.layout)) {
        const session = s.sessions[pane];
        if (!session || !needsLaunch(session)) continue;
        live.add(pane);
        const key = `term-${runs[tab.id] ?? 0}-${paneRuns[pane] ?? 0}`;
        const old = launchesRef.current[pane];
        if (old?.key === key) continue;
        if (old?.state === "ask" && old.prompt) void invoke("pane_ask_close", { prompt: old.prompt, option: null }).catch(() => {});
        putLaunches({ ...launchesRef.current, [pane]: { key, state: "pending" } });
        void resolveRef.current(pane, key, session, tab);
      }
    }
    for (const [p, l] of Object.entries(launchesRef.current)) {
      if (live.has(Number(p))) continue;
      if (l.state === "ask" && l.prompt) void invoke("pane_ask_close", { prompt: l.prompt, option: null }).catch(() => {});
      putLaunches(without(launchesRef.current, Number(p)));
    }
  }, [s.loaded, s.tabs, s.sessions, runs, paneRuns]);
  const answerLaunchRef = useRef(answerLaunch);
  answerLaunchRef.current = answerLaunch;
  useEffect(() => {
    const unlisten = listen<{ prompt: string; option: number }>("pane-ask-answer", ({ payload }) => {
      const hit = Object.entries(launchesRef.current).find(([, l]) => l.state === "ask" && l.prompt === payload.prompt);
      if (hit) void answerLaunchRef.current(Number(hit[0]), hit[1].key, payload.option);
    });
    return () => {
      unlisten.then((u) => u());
      // 화면이 내려가면 열린 요청을 닫는다
      for (const l of Object.values(launchesRef.current)) if (l.state === "ask" && l.prompt) void invoke("pane_ask_close", { prompt: l.prompt, option: null }).catch(() => {});
    };
  }, []);
  // 세션 다시 시작 (docs/spec.md "세션 다시 시작"): 옛 터미널을 내린 뒤 (안내로 바꾸면 Terminal이 PTY를 닫는다) 그 프로세스가
  // 다 끝나기를 기다렸다가 같은 세션을 이어서 하기로 띄운다 (리뷰 R1: 바로 띄우면 옛 프로세스가 아직 세션을 쥐고 있었다).
  // 끝나지 않으면 띄우지 않는다. 옛 터미널의 상태 배지·깨우기 단추는 지운다 (리뷰 R2: 새 터미널은 상태가 바뀌기 전에는 알리지
  // 않는다). 옛 선택 창은 Rust가 PTY를 닫을 때 닫는다 (prompts.rs pty_gone).
  // - ↻: 확인을 받는다. 기록하지 않는다.
  // - request (폰, restarts.rs): 확인 없이. 옛 터미널은 restart_take가 요청을 검사하며 끝낸다 (리뷰 R2). 결과를 기록한다.
  // - update (codex 업데이트를 마치고 끝남): 확인 없이. 참여자를 restart_track으로 잡아 두고 결과를 기록한다.
  // - switchTo (이름 줄의 CLI 칩): 확인을 받은 뒤 새 CLI의 틀로 새 대화를 시작한다 (docs/session-cli-plan.md 3단계)
  // 창의 터미널(PTY)이 끝남 (docs/reviews/2026-12-10-session-pane-keep-on-exit.md). 종료 이유(exit, 시스템·앱 종료, 강제 종료)를
  // 묻지 않고 같게 다룬다:
  // - 준비 창: 결과를 적고 출력을 볼 수 있게 남긴다 (setupExit). 작업그룹 끝내기 중(stopping): 아무것도 바꾸지 않는다.
  // - 세션 창(명령이 있음): 닫지 않는다. 터미널을 띄우지 못한 창과 같이 PTY 없음으로 두고 (↻로 바로 다시 띄움, ✕로 닫기) 저장된
  //   상태에 창·세션(sid·cur)이 남는다. 그 창의 프로그램 상태·깨우기는 지운다 (끝난 Terminal은 더 알리지 않는다, 리뷰 R17).
  //   생성 응답보다 종료가 먼저 와 새 세대가 onPty를 부르지 못했으면 다시 시작 잠금을 풀고 기다리던 결과를 failed로 알린다.
  // - 그냥 셸 창: 닫는다.
  // key: 끝난 터미널의 세대 key, pty: 그 PTY 번호 (모르면 null). onExit과 폰 다시 시작이 보류해 둔 종료(restartPane, 리뷰 R16)가
  // 함께 쓴다. 끝난 PTY의 Rust 정리(pty_kill)는 Terminal이 이미 요청했다
  const paneExited = (pane: number, key: string, code: number | null, pty: number | null) => {
    const now = latest.current;
    const tab = now.tabs.find((x) => paneIds(x.layout).includes(pane));
    const session = now.sessions[pane];
    if (!tab) return;
    if (session?.setup) {
      if (tab.setup) dispatch({ type: "setupExit", tab: tab.id, run: tab.setup.run, code });
      return;
    }
    if (stopping.current.has(runKey(tab.id))) return;
    if (!session?.command) {
      dispatch({ type: "closePane", pane });
      return;
    }
    setPtys((all) => ({ ...all, [pane]: { key, pty: null } }));
    // ↻는 이 PTY의 남은 프로세스가 다 끝나기를 기다린 뒤 띄운다 (정리는 비동기다. 코드 리뷰 R21: 옛 CLI가 남은 채 새 CLI를 겹쳐
    // 띄우지 않게)
    if (pty !== null) endedPty.current[pane] = { key, pty };
    setStatuses((all) => without(all, pane));
    setWaking((all) => without(all, pane));
    releaseRestart(pane, paneRunsRef.current[pane] ?? 0);
    const request = pendingResult.current[pane];
    if (request !== undefined) {
      delete pendingResult.current[pane];
      report(request, "failed", "the session ended right after it started");
    }
  };
  // 끝난 세션 창의 마지막 PTY (세대 key와 함께). 창의 PTY는 없음(null)으로 두고 다시 시작의 기다림에만 쓴다
  const endedPty = useRef<Record<number, { key: string; pty: number }>>({});
  const paneExitedRef = useRef(paneExited);
  paneExitedRef.current = paneExited;
  const restartPane = async (pane: number, name: string, how: { request?: number; update?: boolean; switchTo?: Cli } = {}) => {
    if (restartBusy.current.has(pane) || ptyNow(pane, ptyOf.current) === undefined) {
      report(how.request, "busy");
      return;
    }
    restartBusy.current.set(pane, null);
    let handed = false;
    let request: number | null | undefined = how.request;
    try {
      let template: CliTemplate | undefined;
      if (how.switchTo) {
        const session = latest.current.sessions[pane];
        if (!session?.cli || session.cli === how.switchTo || (how.switchTo === "claude" && session.readOnly)) return;
        const all = await cliTemplates().catch(() => null);
        if (!all) return;
        const [args, resume] = how.switchTo === "claude" ? all.claude : session.readOnly ? all.codexReadOnly : all.codex;
        template = { args, resume, shiftEnter: all.shiftEnter };
        // 추가 인자: 지금 CLI 틀 뒤에 붙은 것 (이전 CLI용이라 지운다)
        const [now] = session.cli === "claude" ? all.claude : session.readOnly ? all.codexReadOnly : all.codex;
        const extra = session.args.length > now.length && now.every((a, i) => session.args[i] === a) ? session.args.length - now.length : 0;
        const lines = [t("pane.switchConfirm", { name, cli: how.switchTo }), t("pane.switchKeeps")];
        if (extra) lines.push(t("pane.switchExtra", { count: extra, cli: session.cli }));
        const ok = await devHooks.confirm(lines.join("\n\n"), { okLabel: t("pane.switchOk", { cli: how.switchTo }), cancelLabel: t("common.cancel") });
        if (!ok) return;
      } else if (how.request === undefined && !how.update) {
        const ok = await devHooks.confirm(t("pane.restartConfirm", { name }), { okLabel: t("pane.restart"), cancelLabel: t("common.cancel") });
        if (!ok) return;
      }
      const pty = ptyNow(pane, ptyOf.current);
      if (pty === undefined) {
        report(how.request, "busy");
        return;
      }
      if (how.request !== undefined) {
        if (pty === null) return;
        // 보류는 restart_take를 부르기 전에 같은 틱에서 건다
        exitHold.current[pane] = { key: keyOf.current[pane], got: false };
        const take = (import.meta.env.DEV && devHooks.restartTake) || ((r: number, p: number) => invoke<boolean>("restart_take", { request: r, pty: p }));
        const taken = await take(how.request, pty).catch(() => false);
        if (!taken) {
          // 가져가지 못함 (요청이 지났거나 터미널이 이미 없음): 보류한 종료가 있으면 보통 종료처럼 처리한다 (세션 창은 남는다,
          // 리뷰 R16). 요청은 Rust가 끝낸다
          const held = exitHold.current[pane];
          delete exitHold.current[pane];
          if (held?.got) paneExitedRef.current(pane, held.key, null, pty);
          return;
        }
      } else if (how.update && pty !== null) {
        request = await invoke<number | null>("restart_track", { pty }).catch(() => null);
      }
      setStatuses((all) => without(all, pane));
      setWaking((all) => without(all, pane));
      setRestarting((all) => ({ ...all, [pane]: "waiting" }));
      const wait = import.meta.env.DEV && devHooks.paneWaitClosed ? devHooks.paneWaitClosed : (id: number) => invoke<boolean>("pty_wait_closed", { id, timeoutMs: 8000 });
      // 끝난 세션 창이면 그 PTY의 정리를 기다린다 (없으면 띄우지 못한 창이라 기다릴 것이 없다)
      const gone = endedPty.current[pane]?.key === keyOf.current[pane] ? endedPty.current[pane].pty : null;
      const target = pty ?? gone;
      const ended = target === null || (await wait(target).catch(() => false));
      if (!mounted.current) {
        report(request, "failed", "the project was closed");
        return;
      }
      // 기다리는 동안 창이 닫혔으면 띄우지 않는다 (3단계 코드 리뷰 R2: 닫힌 창으로 dispatch하고 풀 수 없는 잠금을 남겼다)
      if (!latest.current.tabs.some((tab) => paneIds(tab.layout).includes(pane))) {
        report(request, "failed", "the pane was closed");
        return;
      }
      if (!ended) {
        setRestarting((all) => ({ ...all, [pane]: "failed" }));
        report(request, "failed", "the previous program did not end");
        return;
      }
      if (request != null) pendingResult.current[pane] = request;
      if (how.switchTo && template) dispatch({ type: "switchCli", pane, cli: how.switchTo, template });
      else dispatch({ type: "restartPane", pane });
      // 잠금은 새 세대가 뜨거나 띄우지 못할 때 푼다 (releaseRestart)
      const run = (paneRunsRef.current[pane] ?? 0) + 1;
      restartBusy.current.set(pane, run);
      paneRunsRef.current = { ...paneRunsRef.current, [pane]: run };
      handed = true;
      setPaneRuns((r) => ({ ...r, [pane]: run }));
      setRestarting((all) => without(all, pane));
      // 자체 테스트: finally 뒤, 다음 그리기 전에 같은 창의 다른 다시 시작을 넣어 본다
      if (import.meta.env.DEV && devHooks.afterRestartHandoff) {
        const hook = devHooks.afterRestartHandoff;
        queueMicrotask(() => hook(pane));
      }
    } finally {
      if (!handed) restartBusy.current.delete(pane);
    }
  };
  // 닫힌 창의 다시 시작 잠금은 지운다 (새 세대가 뜨지 않으므로)
  useEffect(() => {
    const open = new Set(s.tabs.flatMap((tab) => paneIds(tab.layout)));
    for (const p of [...restartBusy.current.keys()]) if (!open.has(p)) restartBusy.current.delete(p);
  }, [s.tabs]);
  const restartRef = useRef(restartPane);
  restartRef.current = restartPane;
  // 폰의 다시 시작 (restarts.rs): 그 터미널이 이 프로젝트 화면의 지금 터미널일 때만 처리한다. 아니면 답하지 않는다 (리뷰 R3:
  // 열린 프로젝트마다 Workspace가 있다. 요청은 Rust의 시간 초과로 끝난다)
  useEffect(() => {
    const unlisten = listen<{ pty: number; request: number }>("pane-restart", ({ payload }) => {
      const pane = Object.keys(ptyOf.current).map(Number).find((id) => ptyNow(id, ptyOf.current) === payload.pty);
      if (pane !== undefined) void restartRef.current(pane, "", { request: payload.request });
    });
    return () => {
      unlisten.then((u) => u());
    };
  }, []);
  // 그 탭들의 세션을 이어서 하기로 다시 띄운다 (작업그룹 끝내기가 세션을 끝낸 뒤 멈췄을 때). 끝낸 터미널의 늦은 종료는 이전 key의
  // 것이라 창을 닫지 않는다
  // 옛 터미널의 상태·깨우기도 지운다 (↻처럼. 리뷰 R5: 새 터미널은 상태가 바뀌기 전에는 알리지 않아 옛 기다림이 사이드바에 남았다)
  const relaunchTabs = (ids: number[]) => {
    const panes = latest.current.tabs.filter((tab) => ids.includes(tab.id)).flatMap((tab) => paneIds(tab.layout));
    setStatuses((all) => panes.reduce((rest, p) => without(rest, p), all));
    setWaking((all) => panes.reduce((rest, p) => without(rest, p), all));
    dispatch({ type: "resumeTabs", ids });
    setRuns((r) => ({ ...r, ...Object.fromEntries(ids.map((id) => [id, (r[id] ?? 0) + 1])) }));
  };
  // 자체 테스트: 지금 탭을 위처럼 다시 띄운다 (↻가 아닌 길로 터미널이 바뀌는 경우, 재리뷰 2회 R4)
  if (import.meta.env.DEV && visible) devHooks.relaunchActiveTab = () => relaunchTabs([s.active]);
  if (import.meta.env.DEV && visible) devHooks.restartPane = (pane, how) => restartRef.current(pane, "", how);
  if (import.meta.env.DEV && visible) devHooks.restartLocks = () => [...restartBusy.current.keys()];
  if (import.meta.env.DEV && visible) devHooks.openGroup = (id) => openGroupRef.current(groups?.find((x) => x.id === id) ?? null);
  if (import.meta.env.DEV && visible) devHooks.openChild = async (id) => {
    const g = groups?.find((x) => x.id === id);
    if (g) await openChildRef.current(g);
  };
  // 탭·창 닫기 요청 (탭의 ×, 창의 ×, ⌘W: ask). 작업그룹의 마지막 탭이 닫히게 되면 리듀서가 닫지 않고 askClose를 남기고, 여기서
  // 작업그룹 끝내기 창을 열어 끝낼지("작업그룹 끝내기") 탭만 닫을지("탭만 닫기") 고르게 한다. 닫으면 작업그룹 폴더·브랜치가 남아
  // 쌓이므로 (사용자 결정 2026-10-29). 판단은 리듀서가 그때의 상태로 한다 (⌘W가 빠르게 이어져도). 같은 폴더를 쓰는 다른 탭이
  // 있거나 원본 탭이면 묻지 않는다. 프로그램이 스스로 끝나 닫히는 것(exit)과 끝낸 뒤 닫기는 묻지 않는다 (ask 없음)
  useEffect(() => {
    const ask = s.askClose;
    if (!ask) return;
    dispatch({ type: "askCloseDone" });
    const target = s.tabs.find((x) => x.id === ask.tab);
    if (!target) return;
    setCloseOnly(() => () => dispatch(ask.pane === undefined ? { type: "closeTab", id: ask.tab } : { type: "closePane", pane: ask.pane }));
    setEnding(target);
  }, [s.askClose, s.tabs]);
  // 오케스트레이션 머리 탭 닫기 확인 (사용자 결정 4)
  const [orchClosing, setOrchClosing] = useState<Tab | null>(null);
  useEffect(() => {
    const ask = s.askOrch;
    if (!ask) return;
    dispatch({ type: "askCloseDone" });
    const target = s.tabs.find((x) => x.id === ask.tab && x.orchId);
    if (target) setOrchClosing(target);
  }, [s.askOrch, s.tabs]);
  // 작업그룹을 끝내느라 세션을 끝내는(끝낸) 터미널 ("탭:횟수"). 그 터미널은 끝나도 창을 닫지 않는다.
  const stopping = useRef(new Set<string>());
  // 그 폴더(작업그룹 폴더)에서 띄운 탭. group_end가 그 폴더의 터미널을 모두 끝낸다.
  const tabsIn = (dir: string) => s.tabs.filter((t) => t.cwd === dir || relativeTo(t.cwd, dir) !== undefined).map((t) => t.id);
  const runKey = (tab: number) => `${tab}:${runs[tab] ?? 0}`;
  const tabsRef = useRef<HTMLDivElement>(null);
  const visibleRef = useRef(visible);
  visibleRef.current = visible;

  const titleOf = (tab: Tab, i: number) =>
    tab.name ?? (tab.git ? t("git.title") : undefined) ?? (tab.doc ? baseName(tab.doc.path) : undefined) ?? tab.worktree ?? tab.instance ?? tab.group ?? (s.titles[tab.focus] || t("workspace.tabTitle", { n: i + 1 }));

  // 터미널 번호는 Workspace마다 따로 매기므로 자기 영역 안에서만 찾는다.
  const focusPane = (pane: number) =>
    root.current?.querySelector<HTMLElement>(`.pane[data-pane="${pane}"] .xterm-helper-textarea`)?.focus();

  // 새 작업그룹: 저장소마다 worktree를 만들고 (src-tauri/src/worktrees.rs) 그 폴더에서 기본 그룹을 띄운다.
  // git이 몇 초 걸릴 수 있어 끝나면 탭을 연다. 만드는 중에 또 누르면 무시한다.
  // child: 오케스트레이션 아래에 여는 하위 그룹 (예약한 자리로. start는 만들기 바로 전, done·fail은 결과)
  async function createGroup(picked?: Group | null, child?: Child) {
    // 저장한 상태를 읽기 전에는 만들지 않는다: 만들어도 그 결과를 읽은 상태가 덮어 탭이 생기지 않는다 (리뷰 P2)
    if (creating.current || !latest.current.loaded) return child?.fail();
    creating.current = true;
    const { showError, clearError, t, tabs } = latest.current;
    const group = picked === undefined ? latest.current.group : picked;
    try {
      // 탭이 쓰는 폴더는 넘긴다: Rust는 쓰지 않는 남은 작업그룹 폴더를 다시 쓴다 (worktrees.rs reuse)
      const inUse = tabs.map((tab) => tab.cwd);
      // 프로젝트 폴더에 연 탭의 이름은 worktree 이름으로 쓰지 않는다 (채팅 그룹 이름이 겹치지 않게, 코드 리뷰 R4)
      const taken = tabs.flatMap((tab) => (tab.instance ? [tab.instance] : []));
      const args = { project: cwd, prefix: group?.id ?? "shell", inUse, taken };
      // 하위 그룹: 예약이 지났으면 만들지 않는다 (orch.rs: 시작한 예약만 결과까지 자리를 쥔다)
      if (child && !(await child.start())) return child.fail();
      const made = (await ((import.meta.env.DEV && devHooks.groupCreate) || ((a: typeof args) => invoke<Created>("group_create", a)))(args)) as Created;
      // 하위 그룹: 만드는 동안 머리가 닫혔거나 이 화면이 내려갔으면 탭을 붙이지 않는다 (코드 리뷰 R2. 만든 worktree는 남는다)
      if (child && (!mounted.current || !latest.current.tabs.some((tab) => tab.orchId === child.parent))) {
        // 탭을 붙이지 않으니 만들기가 적은 폴더 표시를 푼다 (남은 작업그룹으로 정리할 수 있게, worktrees.rs Claims)
        if (made.claim != null) void invoke("group_release", { items: [{ path: made.path, claim: made.claim }] }).catch(() => {});
        return child.fail();
      }
      madeNames.current.add(made.name);
      dispatch({ type: "newGroupTab", group, cwd: made.path, made, parent: child?.parent, seat: child?.seat });
      // 만들었으면 앞서 실패한 오류는 지운다 (원인을 고친 뒤에도 남았다)
      clearError("group");
    } catch (raw) {
      const { code, detail } = codeError(raw);
      // 링크를 만들 권한이 없음: Windows 개발자 모드 (worktrees.rs, platform::link_privilege_missing)
      const reason = code === "noRepos" ? t("group.noRepos") : code === "linkPrivilege" ? t("group.linkPrivilege", { name: detail }) : detail;
      showError("group", t("group.createFailed", { detail: reason }));
      child?.fail();
    } finally {
      creating.current = false;
    }
  }
  const createGroupRef = useRef(createGroup);
  createGroupRef.current = createGroup;
  // 작업그룹을 그 종류의 여는 곳에 연다 (docs/spec.md "작업그룹 종류"): 새 worktree면 만들고, 프로젝트 폴더면 비어 있는 가장 작은
  // 번호로 이름을 붙여(<그룹 id>-<n>) 원본 폴더에 연다. 결과물 폴더를 나누지 않는 그룹이 이미 열려 있으면 열지 않는다 (opensMany)
  const openGroup = (g: Group | null) => {
    if (!g || g.opens !== "project") return void createGroup(g);
    // worktree를 만드는 동안은 열지 않는다: 그 worktree의 이름을 아직 몰라 같은 이름을 고를 수 있다 (재리뷰 R4)
    if (creating.current) return;
    const tabs = latest.current.tabs;
    // 한 번만 열기는 아직 그리지 않은 열기(하위 포함)도 본다 (2단계 재리뷰 R1)
    if (!opensMany(g) && (tabs.some((tab) => isGroupTabOf(tab, g, s.root)) || [...openingProject.current.values()].includes(g.id))) return;
    const made = [...madeNames.current, ...openingProject.current.keys()].map((worktree) => ({ worktree }));
    const instance = nextInstance(g.id, [...tabs, ...made]);
    // 고른 이름은 그 탭이 나타날 때까지 다른 열기(하위 포함)가 고르지 않게 (2단계 재리뷰 R8)
    openingProject.current.set(instance, g.id);
    dispatch({ type: "newGroupTab", group: g, cwd: s.root, instance });
  };
  const openGroupRef = useRef(openGroup);
  openGroupRef.current = openGroup;

  // ---- 오케스트레이션 (docs/orchestration-plan.md 2단계) ----
  const orchGroup = groups?.find((g) => g.orchestration) ?? null;
  const orchHead = s.tabs.find((tab) => tab.orchId);
  // 열기: 프로젝트 폴더에서, 프로젝트마다 하나 (리듀서도 막는다)
  const openOrchestration = () => {
    if (!orchGroup || latest.current.tabs.some((tab) => tab.orchId)) return;
    dispatch({ type: "newGroupTab", group: orchGroup, cwd: s.root, orchId: crypto.randomUUID() });
  };
  // 연 하위 프로젝트 폴더 탭의 이름 → 그룹 id (그 탭이 나타날 때까지 이름 후보와 한 번만 열기 판정에 넣는다, 코드 리뷰 R1)
  const openingProject = useRef(new Map<string, string>());
  // 결과를 기다리는 자리 예약 (프로젝트 화면이 내려가면 돌려준다)
  const seats = useRef(new Set<number>());
  // 자리 알림은 프로젝트의 한 줄로 (orchInOrder)
  const orchSend = <T = unknown,>(cmd: string, args: Record<string, unknown>) => orchInOrder<T>(cwd, cmd, args);
  useEffect(
    () => () => {
      for (const reservation of seats.current) orchSend("orch_failed", { reservation });
      seats.current.clear();
    },
    [],
  );
  // lead 요청으로 연 하위: 자리 예약 번호 → 요청 번호 (확정되면 맡길 일을 보낼 탭으로 옮긴다, 3단계)
  const requestOfSeat = useRef(new Map<number, string>());
  // 맡길 일을 보낼 하위 탭: 탭 키 → 요청 번호 (그 탭의 세션이 모두 채팅에 들어오면 orch_deliver)
  const pendingTasks = useRef(new Map<string, string>());
  // 준비 실패를 알린 요청 (한 번만)
  const setupReported = useRef(new Set<string>());
  // 하위 그룹 열기: 자리를 예약하고, 만들기 바로 전에 시작으로 바꾸고, 결과를 알린다 (수동 ＋와 3단계 승인이 같은 길).
  // approved: lead 요청을 사용자가 승인해 Rust가 이미 예약한 자리 (orch-open). 그 오케스트레이션이 아니면 돌려준다
  const openChild = async (g: Group, approved?: { orch: string; reservation: number; request: string }) => {
    const head = latest.current.tabs.find((tab) => tab.orchId);
    if (approved && (head?.orchId !== approved.orch || g.orchestration)) return void orchSend("orch_failed", { reservation: approved.reservation });
    if (!head?.orchId || g.orchestration) return;
    const orchId = head.orchId;
    let reservation: number;
    if (approved) reservation = approved.reservation;
    else
      try {
        reservation = await invoke<number>("orch_reserve", { project: s.root, orch: orchId });
      } catch (e) {
        showError("group", String(e) === "full" ? t("orch.full") : t("group.createFailed", { detail: String(e) }));
        return;
      }
    seats.current.add(reservation);
    if (approved) requestOfSeat.current.set(reservation, approved.request);
    // 자리는 리듀서가 그 열기를 받았는지 거절했는지로 확정하거나 돌려준다 (seatResults. 2단계 재리뷰 R8·R9)
    const child: Child = {
      parent: orchId,
      seat: reservation,
      start: () => invoke("orch_start", { reservation }).then(() => true, () => false),
      fail: () => {
        seats.current.delete(reservation);
        orchSend("orch_failed", { reservation });
      },
    };
    if (g.opens !== "project") return void createGroup(g, child);
    // 프로젝트 폴더 하위: 예약을 기다리는 동안 같은 그룹을 다시 열 수 있으므로 시작한 뒤 다시 본다. 이름은 고르자마자 madeNames에
    // 넣어 그 탭이 나타날 때까지 다른 열기가 고르지 않게 한다 (코드 리뷰 R1)
    const blockedNow = () =>
      creating.current || (!opensMany(g) && (latest.current.tabs.some((tab) => isGroupTabOf(tab, g, s.root)) || [...openingProject.current.values()].includes(g.id)));
    if (blockedNow() || !(await child.start())) return child.fail();
    if (import.meta.env.DEV && devHooks.childStartGate) await devHooks.childStartGate;
    if (blockedNow() || !mounted.current || !latest.current.tabs.some((tab) => tab.orchId === orchId)) return child.fail();
    const made = [...madeNames.current, ...openingProject.current.keys()].map((worktree) => ({ worktree }));
    const instance = nextInstance(g.id, [...latest.current.tabs, ...made]);
    openingProject.current.set(instance, g.id);
    dispatch({ type: "newGroupTab", group: g, cwd: s.root, instance, parent: orchId, seat: reservation });
  };
  // 리듀서가 적은 하위 열기 결과로 자리를 확정하거나(orch_opened) 돌려준다(orch_failed). 시간으로 짐작하지 않는다 (R9)
  // 한 결과는 한 번만 알린다 (seats에서 뺄 수 있을 때만. 화면이 내려가 이미 돌려준 것도 다시 알리지 않는다)
  useEffect(() => {
    const results = s.seatResults;
    if (!results) return;
    const entries = Object.entries(results).map(([k, tab]) => [Number(k), tab] as const);
    dispatch({ type: "seatsDone", seats: entries.map(([reservation]) => reservation) });
    // 자체 테스트: 알리기를 늦춘다 (화면 반영이 늦어도 시간으로 돌려주지 않는지)
    const gate = (import.meta.env.DEV && devHooks.seatGate) || Promise.resolve();
    void gate.then(() => {
      for (const [reservation, got] of entries) {
        if (!seats.current.delete(reservation)) continue;
        // 받은 뒤 알리기 전에 그 하위가 닫혔거나 단독으로 빠졌으면 자리를 돌려준다 (R10: 늦은 확정이 유령 자리를 남겼다).
        // 닫힘 알림은 이 하위를 본 적이 있을 때만 가고, 확정과 같은 줄로 보내므로 순서가 바뀌지 않는다
        const alive = !!got && latest.current.tabs.some((tab) => tab.parent === got.parent && childKey(tab) === got.tab);
        const request = requestOfSeat.current.get(reservation);
        requestOfSeat.current.delete(reservation);
        if (alive) {
          orchSend("orch_opened", { reservation, tab: got.tab });
          if (request !== undefined) pendingTasks.current.set(got.tab, request);
        } else orchSend("orch_failed", { reservation });
      }
      if (pendingTasks.current.size) deliverTasks();
    });
  }, [s.seatResults]);
  // 맡길 일 보내기 (3단계, 계획 리뷰 R5): 하위 탭의 세션이 모두 채팅에 들어왔을 때 lead 이름으로 한 번. 준비가 도는 동안은
  // 기다리고, 준비가 실패하면 알린다 (다시 준비해 세션이 뜨면 그때 보낸다). 보내기 전에 탭을 닫으면 버린다
  const deliverTasks = () => {
    const { tabs, sessions } = latest.current;
    for (const [key, request] of [...pendingTasks.current]) {
      const tab = tabs.find((x) => x.parent && childKey(x) === key);
      if (!tab) {
        pendingTasks.current.delete(key);
        continue;
      }
      if (tab.setup?.status === "failed" && !setupReported.current.has(request)) {
        setupReported.current.add(request);
        void orchSend("orch_setup_failed", { request });
      }
      const keys = paneIds(tab.layout)
        .map((pane) => [pane, sessions[pane]] as const)
        .filter(([, x]) => x?.command && !x.setup)
        .map(([pane, x]) => x!.sid ?? String(pane));
      if (!keys.length) continue;
      void orchSend<boolean>("orch_deliver", { project: s.root, request, keys }).then((sent) => sent && pendingTasks.current.get(key) === request && pendingTasks.current.delete(key));
    }
  };
  const deliverRef = useRef(deliverTasks);
  deliverRef.current = deliverTasks;
  useEffect(() => {
    if (pendingTasks.current.size) deliverTasks();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [s.tabs, s.sessions]);
  useEffect(() => {
    const unlisten = listen("chat-members", () => pendingTasks.current.size && deliverRef.current());
    return () => void unlisten.then((u) => u());
  }, []);
  // 사용자가 승인한 lead 요청: 그 오케스트레이션이 이 화면에 있으면 연다 (자리는 Rust가 예약해 둠). 없으면 Rust가 15초 뒤 끝낸다
  useEffect(() => {
    const unlisten = listen<{ orch: string; kind: string; reservation: number; request: string }>("orch-open", ({ payload }) => {
      if (!latest.current.tabs.some((tab) => tab.orchId === payload.orch)) return;
      const g = choicesRef.current.find((x) => x.id === payload.kind);
      if (!g) return void orchSend("orch_failed", { reservation: payload.reservation });
      void openChildRef.current(g, { orch: payload.orch, reservation: payload.reservation, request: payload.request });
    });
    return () => void unlisten.then((u) => u());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const openChildRef = useRef(openChild);
  openChildRef.current = openChild;
  // 사용자가 승인한 lead의 닫기 요청 (src-tauri/src/orch.rs close_group, docs/group-cleanup-plan.md 4단계): 그 오케스트레이션이 이
  // 화면에 있으면 받아(orch_close_start, 15초 안) 그 하위 탭을 닫거나(tab) 작업그룹을 끝내고(end: 끝내기 창과 같이 세션을 끝낸 뒤
  // group_end. 막는 것이 있으면 끝내지 않는다) 결과를 알린다 (orch_close_done)
  async function closeChild(p: { request: string; orch: string; tab: string; mode: string; uid: string }) {
    if (!latest.current.tabs.some((tab) => tab.orchId === p.orch)) return;
    const done = (result: string, error?: string, detail?: string) =>
      void invoke("orch_close_done", { request: p.request, result, error: error ?? null, detail: detail ?? null }).catch(() => {});
    if (!(await invoke("orch_close_start", { request: p.request }).then(() => true, () => false))) return;
    // 요청을 만들 때의 그 탭(uid)만: 같은 이름을 다시 쓴 새 탭은 닫지 않는다 (리뷰 R1)
    const tab = latest.current.tabs.find((t) => t.parent === p.orch && childKey(t) === p.tab && tabUid(t) === p.uid);
    if (!tab) return done("failed", "gone");
    if (p.mode !== "end" || !tab.worktree) {
      dispatch({ type: "closeTab", id: tab.id });
      return done("closed");
    }
    const ids = tabsIn(tab.cwd);
    ids.forEach((id) => stopping.current.add(runKey(id)));
    try {
      const ended = await invoke<{ kept: { label: string; branch: string; reason: string }[]; archived: string[] }>("group_end", { project: s.root, group: tab.cwd });
      ids.forEach((id) => dispatch({ type: "closeTab", id }));
      done("ended", undefined, endDetail(ended.kept, ended.archived) || undefined);
    } catch (raw) {
      // src-tauri/src/worktrees.rs EndError.stopped·archived: 세션을 끝낸 뒤 실패했으면 다시 띄운다. 앞서 보관한 곳도 알린다 (리뷰 R2)
      const err = typeof raw === "object" && raw !== null ? (raw as { stopped?: boolean; archived?: string[] }) : {};
      if (err.stopped === true) relaunchTabs(ids);
      else ids.forEach((id) => stopping.current.delete(runKey(id)));
      const { code, detail } = codeError(raw);
      done("failed", "blocked", [`${code}: ${detail}`, endDetail([], err.archived ?? [])].filter(Boolean).join(" "));
    }
  }
  const closeChildRef = useRef(closeChild);
  closeChildRef.current = closeChild;
  useEffect(() => {
    const unlisten = listen<{ request: string; orch: string; tab: string; mode: string; uid: string }>("orch-close", ({ payload }) => void closeChildRef.current(payload));
    return () => void unlisten.then((u) => u());
  }, []);
  // 열린 하위 탭이 닫히거나 단독으로 빠지면 자리를 돌려준다. 처음 읽은 뒤에는 복원한 하위 탭으로 다시 센다
  const orchSeen = useRef<Map<string, Set<string>> | null>(null);
  useEffect(() => {
    if (!s.loaded) return;
    const now = new Map<string, Set<string>>();
    for (const head of s.tabs) if (head.orchId) now.set(head.orchId, new Set(s.tabs.filter((c) => c.parent === head.orchId).map(childKey)));
    const before = orchSeen.current;
    if (!before) for (const [orch, keys] of now) orchSend("orch_sync", { project: s.root, orch, tabs: [...keys] });
    else
      for (const [orch, keys] of before)
        for (const tab of keys) if (!now.get(orch)?.has(tab)) orchSend("orch_closed", { project: s.root, orch, tab });
    orchSeen.current = now;
  }, [s.loaded, s.tabs]);
  // 묶음 끝 ＋와 머리 탭 오른쪽 클릭의 항목: 하위로 열 그룹 (자리가 없거나 열 수 없으면 흐림), 닫기, 끝내기
  const orchItems = async (head: Tab): Promise<MenuItem[]> => {
    const count = await invoke<{ used: number; max: number }>("orch_count", { project: s.root, orch: head.orchId }).catch(() => null);
    const full = !!count && count.used >= count.max;
    const tabs = latest.current.tabs;
    const blocked = (g: Group) => !opensMany(g) && tabs.some((tab) => isGroupTabOf(tab, g, s.root));
    const making = (g: Group) => g.opens === "project" && creating.current;
    return [
      { header: count ? t("orch.addHeader", { n: count.used, max: count.max }) : t("orch.addHeaderPlain") },
      ...choices.map((g) => ({
        label: g.name,
        note: g.opens === "project" ? t("workspace.opensProject") : t("workspace.opensWorktree"),
        disabled: full || blocked(g) || making(g),
        title: full ? t("orch.full") : making(g) ? t("workspace.waitWorktree") : blocked(g) ? t("workspace.opensOnce") : (g.description ?? undefined),
        id: `orch-add:${g.id}`,
        action: () => void openChild(g),
      })),
      "separator",
      { label: t("orch.close"), id: "orch-close", action: () => dispatch({ type: "closeTab", id: head.id, ask: true }) },
      { label: t("orch.end"), id: "orch-end", action: () => startOrchEnd(head) },
    ];
  };
  // 모두 닫기 / 단독으로 남기기 (닫기 확인 창에서)
  const closeOrch = async (head: Tab, detach: boolean) => {
    setOrchClosing(null);
    const children = latest.current.tabs.filter((tab) => tab.parent === head.orchId);
    if (!detach) return dispatch({ type: "closeTabs", ids: [head.id, ...children.map((c) => c.id)] });
    // 하위 창들의 채팅 이름에서 orch.을 뗀다 (chat.rs rename. 겹치면 -2. 실패하면 그 창은 옛 이름 그대로 두고 알린다)
    const sessions = latest.current.sessions;
    const failed: string[] = [];
    for (const tab of children)
      for (const pane of paneIds(tab.layout)) {
        const session = sessions[pane];
        if (!session?.command || session.setup || !session.sid) continue;
        const name = `${tab.worktree ?? tab.instance ?? "origin"}/${session.name}`;
        await invoke<string>("chat_rename", { project: s.root, key: session.sid, name }).catch((e) => failed.push(`${name}: ${String(e)}`));
      }
    if (failed.length) showError("group", t("orch.renameFailed", { detail: failed.join(", ") }));
    dispatch({ type: "detachChildren", orchId: head.orchId! });
    dispatch({ type: "closeTab", id: head.id });
  };
  // 끝내기: 하위 worktree 탭마다 작업그룹 끝내기 창을 차례로. 하나라도 끝내지 않고 닫으면 멈춘다. 다 끝내면 남은 묶음을 닫는다
  const orchEnd = useRef<{ orchId: string; rest: Tab[]; ended: boolean } | null>(null);
  const finishOrchEnd = (orchId: string) => {
    orchEnd.current = null;
    const ids = latest.current.tabs.filter((tab) => tab.orchId === orchId || tab.parent === orchId).map((tab) => tab.id);
    dispatch({ type: "closeTabs", ids });
  };
  const startOrchEnd = (head: Tab) => {
    const seen = new Set<string>();
    const rest = latest.current.tabs.filter((tab) => tab.parent === head.orchId && tab.worktree && !seen.has(tab.cwd) && seen.add(tab.cwd));
    if (!rest.length) return finishOrchEnd(head.orchId!);
    orchEnd.current = { orchId: head.orchId!, rest: rest.slice(1), ended: false };
    setCloseOnly(null);
    setEnding(rest[0]);
  };
  useEffect(() => {
    for (const tab of s.tabs) {
      if (tab.worktree) madeNames.current.delete(tab.worktree);
      if (tab.instance) openingProject.current.delete(tab.instance);
    }
  }, [s.tabs]);

  // 마지막 상태 (src-tauri/src/workspace.rs). 없으면 처음처럼 기본 작업그룹으로 연다. 모양이 틀리면 옆으로 치운 뒤
  // 기본으로 연다. 읽지 못하면 (또는 치우지 못하면) 기본으로 열되 저장하지 않는다: 그 상태를 덮어쓰지 않게 (리뷰 P1).
  // 정리된 Workspace(alive가 아님)는 읽지도, 파일을 치우지도, 알리지도 않는다 (리뷰 P2: 취소된 읽기가 늦게 와서 새로
  // 저장한 파일까지 치웠다).
  useEffect(() => {
    let alive = true;
    const load = (import.meta.env.DEV && devHooks.workspaceLoad) || ((project: string) => invoke<string | null>("workspace_load", { project }));
    inOrder(cwd, async () => {
      if (!alive) return null;
      try {
        const text = await load(cwd);
        if (!alive) return null;
        const saved = text ? fromSaved(text, cwd) : null;
        if (text && !saved) await invoke("workspace_set_aside", { project: cwd });
        return { saved, blocked: false };
      } catch (e) {
        if (!alive) return null;
        latest.current.showError("load", latest.current.t("workspace.loadFailed", { detail: codeError(e).detail }));
        return { saved: null, blocked: true };
      }
    }).then((r) => r && alive && dispatch({ type: "loaded", saved: r.saved, blocked: r.blocked, group: latest.current.firstGroup ?? latest.current.group }));
    return () => {
      alive = false;
    };
  }, [cwd]);

  // CLI가 대화를 시작·전환함 (claude SessionStart 훅, src-tauri/src/chat.rs /session/). 창 키(sid)는 창마다 다른 UUID라
  // 프로젝트 경로를 맞추지 않고 키로 이 Workspace의 창을 찾는다 (없으면 그대로). 바뀌면 저장된다.
  useEffect(() => {
    const unlisten = listen<{ key: string; id: string }>("session-id", ({ payload }) => dispatch({ type: "sessionId", key: payload.key, id: payload.id }));
    return () => {
      unlisten.then((u) => u());
    };
  }, []);

  // 문서 탭 열기 요청. 저장한 상태를 읽은 뒤에 연다 (읽기 전의 동작은 무시된다). 같은 파일은 실제 경로로 한 탭
  const docHandled = useRef(0);
  // 다른 문서의 #제목 링크로 열었으면 그 문서 탭이 열고 나서 갈 제목 (리뷰 R2)
  const [jump, setJump] = useState<{ path: string; anchor: string; n: number } | null>(null);
  useEffect(() => {
    if (!docRequest || !s.loaded || docRequest.n === docHandled.current) return;
    docHandled.current = docRequest.n;
    const { path, anchor, n } = docRequest;
    invoke<string>("real_path", { path })
      .catch(() => path)
      .then((real) => {
        dispatch({ type: "openDoc", path: real });
        if (anchor) setJump({ path: real, anchor, n });
      });
  }, [docRequest, s.loaded]);

  // 바뀌면 저장한다 (터미널 제목은 저장하지 않으므로 보지 않는다). 프로젝트의 줄(inOrder)에서 앞 저장이 끝난 뒤에
  // 보낸다: 요청은 따로 가서 도착 순서가 보장되지 않아, 늦게 도착한 이전 상태가 새 상태를 덮을 수 있었다 (리뷰 P2).
  useEffect(() => {
    if (!s.loaded || s.saveBlocked) return;
    const state = toSaved(s);
    const save = () => {
      const delay = import.meta.env.DEV ? (devHooks.workspaceSaveDelay?.() ?? 0) : 0;
      inOrder(cwd, async () => {
        if (delay) await new Promise((r) => setTimeout(r, delay));
        await invoke("workspace_save", { project: cwd, state });
      }).then(
        () => latest.current.clearError("save"),
        (e) => latest.current.showError("save", latest.current.t("workspace.saveFailed", { detail: codeError(e).detail })),
      );
    };
    if (!s.slowSave) return save();
    const timer = setTimeout(save, 300);
    return () => clearTimeout(timer);
  }, [s.loaded, s.saveBlocked, s.tabs, s.active, s.sessions]);

  // 단축키 대부분은 네이티브 메뉴(src-tauri/src/menu.rs)가 받아서 "menu" 이벤트로 보낸다.
  useEffect(() => {
    const unlisten = listen<string>("menu", (e) => {
      if (!visibleRef.current) return;
      if (e.payload === "new_group") openGroupRef.current(latest.current.group);
      else if (e.payload === "add_session") activeRef.current >= 0 && setAdding(activeRef.current);
      else if (e.payload === "git_graph") dispatch({ type: "openGit" });
      else if (MENU[e.payload]) dispatch(MENU[e.payload]);
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  // 채팅 패널을 닫으면 (× 또는 버튼) 선택된 터미널로 포커스를 돌린다. 터미널의 focused 값은 그대로라 터미널이 스스로
  // 돌아오지 않는다 (리뷰 P2: 숨은 채팅 입력란에 남았다).
  const chatWasOpen = useRef(chatOpen);
  useEffect(() => {
    const tab = s.tabs.find((x) => x.id === s.active);
    if (chatWasOpen.current && !chatOpen && visibleRef.current && tab) focusPane(tab.focus);
    chatWasOpen.current = chatOpen;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [chatOpen]);

  // 보고 있는 탭의 폴더를 알린다 (탭이 없으면 원본)
  const activeTab = s.tabs.find((tab) => tab.id === s.active);
  // 원본 폴더에 골라 열 수 있는 작업그룹 (탭 바 메뉴, 탭 없을 때 화면)
  const choices = groupChoices(group, groups);
  // 오케스트레이션 머리 탭의 lead 세션 이름 (그 그룹의 첫 세션)
  const leadName = (tab: Tab) => groups?.find((g) => g.id === tab.groupId)?.sessions[0]?.name;
  const choicesRef = useRef(choices);
  choicesRef.current = choices;
  // lead 도구가 보는 것 (3단계): 이 프로젝트에 지금 열린 오케스트레이션과 하위로 열 수 있는 그룹 종류(결과물 폴더 틀 포함,
  // docs/orch-output-rule-plan.md). 바뀔 때마다, 화면이 내려가면
  // 없음으로 알린다 (Rust가 그 전 오케스트레이션의 답을 기다리는 요청을 취소한다)
  const headOrch = s.loaded ? (s.tabs.find((tab) => tab.orchId)?.orchId ?? null) : undefined;
  const kindsKey = JSON.stringify(choices.filter((g) => !g.orchestration).map((g) => ({ id: g.id, name: g.name, opens: g.opens ?? "worktree", description: g.description ?? null, output: g.output ?? null })));
  // 하위 탭도 알린다 (작업그룹 정리 4단계, lead의 group_status·close_group): 채팅 이름의 탭 키, 폴더, 새 worktree인지
  const childrenKey = JSON.stringify(headOrch ? s.tabs.filter((tab) => tab.parent === headOrch).map((tab) => ({ tab: childKey(tab), cwd: tab.cwd, worktree: !!tab.worktree, uid: tabUid(tab) })) : []);
  useEffect(() => {
    if (headOrch === undefined) return;
    void invoke("orch_state", { project: s.root, orch: headOrch, kinds: headOrch ? JSON.parse(kindsKey) : [], children: JSON.parse(childrenKey) }).catch(() => {});
  }, [headOrch, kindsKey, childrenKey]);
  useEffect(() => () => void invoke("orch_state", { project: cwd, orch: null, kinds: [], children: [] }).catch(() => {}), [cwd]);
  const treeCwd = activeTab?.cwd ?? cwd;
  const treeWorktree = activeTab?.worktree ?? null;
  useEffect(() => {
    latest.current.onTreeRoot(treeCwd, treeWorktree);
  }, [treeCwd, treeWorktree]);

  // 사이드바 프로젝트 줄의 상태: 지금 있는 창만 센다 (닫은 창의 항목이 남아도 세지 않게). 재시작은 statuses를 먼저 비운다
  const livePanes = s.tabs.flatMap((tab) => paneIds(tab.layout));
  const summary = countStatuses(livePanes.flatMap((p) => (statuses[p] ? [statuses[p]] : [])));
  const reported = useRef<ProjectStatus | null>(null);
  useEffect(() => {
    if (sameStatus(reported.current ?? undefined, summary)) return;
    reported.current = summary;
    latest.current.onSummary(summary);
  });
  useEffect(
    () => () => {
      reported.current = null;
      latest.current.onSummary(null);
    },
    [],
  );

  // 사이드바 작업그룹 목록: 탭마다 창들의 상태를 프로젝트 줄과 같은 집계로 (4단계, 리뷰 R4)
  const groupList = s.loaded ? { rows: groupRows(s.tabs, titleOf, (tab) => tabState(paneIds(tab.layout).flatMap((p) => (statuses[p] ? [statuses[p]] : [])))), active: s.active } : null;
  const groupKey = JSON.stringify(groupList);
  const onGroupsRef = useRef(onGroups);
  onGroupsRef.current = onGroups;
  useEffect(() => {
    if (groupList) onGroupsRef.current?.(groupList);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [groupKey]);
  useEffect(() => () => onGroupsRef.current?.(null), []);
  // 사이드바에서 누른 탭을 고른다 (읽기를 마친 뒤, 그 탭이 있을 때만)
  const tabHandled = useRef(0);
  useEffect(() => {
    if (!tabRequest || !s.loaded || tabRequest.n === tabHandled.current) return;
    tabHandled.current = tabRequest.n;
    if (s.tabs.some((tab) => tab.id === tabRequest.tab)) dispatch({ type: "selectTab", id: tabRequest.tab });
    onTabHandled?.(tabRequest.n);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tabRequest?.n, s.loaded]);

  // 활성 탭을 탭 영역에서 보이게 스크롤한다 (새 탭, ⌘1~9 등으로 바뀔 때).
  // 탭 너비는 나중에도 바뀐다 (셸이 보내는 터미널 제목, 탭 추가·닫기). 그때도 다시 맞추되, 사용자가 휠로 넘겨 활성 탭이
  // 화면 밖에 있으면 그대로 둔다 (claude는 일하는 동안 제목을 계속 바꿔서 되돌아오면 넘겨 볼 수 없다).
  // follow: 따라가는 중인지. 활성 탭이 바뀔 때만 다시 켠다. 탭 수가 바뀔 때 관찰 대상만 다시 잡고 이 값은 그대로
  // 둔다 (리뷰 지적 6: 다른 탭을 닫으면 넘겨 둔 자리가 되돌아왔다).
  const follow = useRef(true);
  useEffect(() => {
    follow.current = true;
    if (tabsRef.current) revealActiveTab(tabsRef.current);
  }, [s.active]);
  useEffect(() => {
    const box = tabsRef.current;
    if (!box) return;
    // 휠로 생긴 스크롤일 때만 판단한다. 여기서 맞춘 스크롤의 scroll 이벤트는 다음 화면 갱신에 오는데,
    // 그 사이 제목이 와서 탭이 넓어지면 활성 탭이 밖에 있는 것으로 보여 따라가기를 멈췄다 (자체 테스트에서 재현).
    let wheeled = false;
    const onWheel = () => (wheeled = true);
    const onScroll = () => {
      const el = box.querySelector<HTMLElement>(".tab.active");
      if (wheeled && el) follow.current = tabShown(box, el);
      wheeled = false;
    };
    const resized = new ResizeObserver(() => follow.current && revealActiveTab(box));
    resized.observe(box);
    for (const tab of box.querySelectorAll(".tab")) resized.observe(tab);
    box.addEventListener("wheel", onWheel);
    box.addEventListener("scroll", onScroll);
    return () => {
      resized.disconnect();
      box.removeEventListener("wheel", onWheel);
      box.removeEventListener("scroll", onScroll);
    };
  }, [s.tabs.length]);

  // 메뉴에 넣기 애매한 탭 이동 단축키. 터미널보다 먼저 받도록 capture 단계에서 처리한다.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!visibleRef.current || !cmdKey(e) || e.altKey || otherKey(e)) return;
      let action: Action | undefined;
      if (!e.shiftKey && e.key >= "1" && e.key <= "9") {
        action = e.key === "9" ? { type: "selectTabAt", index: s.tabs.length - 1 } : { type: "selectTabAt", index: Number(e.key) - 1 };
      } else if (e.shiftKey && e.code === "BracketLeft") action = { type: "cycleTab", delta: -1 };
      else if (e.shiftKey && e.code === "BracketRight") action = { type: "cycleTab", delta: 1 };
      if (!action) return;
      e.preventDefault();
      e.stopPropagation();
      dispatch(action);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [s.tabs.length]);

  // 끌기(탭·구분선)의 시작·끝 정리 (src/pointerTrack.ts)
  const trackPointer = usePointerTrack();

  // 탭을 끌어서 순서 바꾸기. 4px 넘게 움직여야 끌기로 본다 (그냥 누르기·더블클릭과 구분).
  // 끄는 동안 포인터가 지나간 자리로 바로 옮기고, 탭 영역 끝에 가면 그쪽으로 스크롤한다.
  function startTabDrag(e: React.PointerEvent, id: number) {
    if (e.button !== 0 || (e.target as Element).closest(".tab-close, .tab-input")) return;
    const box = tabsRef.current!;
    const startX = e.clientX;
    let moved = false;
    const move = (ev: PointerEvent, end: () => void) => {
      if (!box.querySelector(`.tab[data-tab="${id}"]`)) return end(); // 끄는 중에 탭이 닫힘
      if (!moved) {
        if (Math.abs(ev.clientX - startX) < 4) return;
        moved = true;
        setDragging(id);
      }
      const b = box.getBoundingClientRect();
      if (ev.clientX < b.left + 24) box.scrollLeft -= 12;
      else if (ev.clientX > b.right - 24) box.scrollLeft += 12;
      // 끄는 탭을 뺀 나머지 중 가운데가 포인터 왼쪽에 있는 탭 수 = 새 자리
      const others = [...box.querySelectorAll<HTMLElement>(".tab")].filter((el) => el.dataset.tab !== String(id));
      const index = others.filter((el) => {
        const r = el.getBoundingClientRect();
        return r.left + r.width / 2 < ev.clientX;
      }).length;
      dispatch({ type: "moveTab", id, index });
    };
    trackPointer(move, () => setDragging(null));
  }

  function startDrag(e: React.PointerEvent, tab: number, d: ReturnType<typeof measure>["dividers"][number]) {
    e.preventDefault();
    const body = bodies.current[tab]!.getBoundingClientRect();
    trackPointer((ev) => {
      const ratio =
        d.dir === "row"
          ? (ev.clientX - body.left - d.parent.x * body.width) / (d.parent.w * body.width)
          : (ev.clientY - body.top - d.parent.y * body.height) / (d.parent.h * body.height);
      dispatch({ type: "ratio", tab, path: d.path, ratio: Math.min(0.9, Math.max(0.1, ratio)) });
    });
  }

  return (
    <div className="workspace" ref={root}>
      {/* 탭 바를 눌러도 터미널이 포커스를 잃지 않게 한다. Terminal의 포커스 효과는
          focused 값이 바뀔 때만 돌아서, 활성 탭을 다시 누르거나 다른 탭의 ×를 누르면 복원되지 않는다.
          탭 이름 입력란은 예외 (눌러서 커서를 옮길 수 있게). */}
      <div className="tabbar" onMouseDownCapture={(e) => !(e.target instanceof HTMLInputElement) && e.preventDefault()}>
        {/* 탭이 많으면 탭 영역만 가로로 스크롤한다. 버튼은 늘 보이게 둔다. 스크롤바는 숨기고 휠로 넘긴다. */}
        <div
          className="tabs"
          ref={tabsRef}
          onWheel={(e) => {
            // 마우스 휠(세로)을 가로 스크롤로. 트랙패드의 가로 움직임은 그대로 스크롤된다.
            if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) e.currentTarget.scrollLeft += e.deltaY;
          }}
        >
          {s.tabs.map((tab, i) => {
            // 오케스트레이션 묶음: 머리·하위 탭 아래에 색 줄, 묶음 끝에 ＋
            const bundle = tab.orchId ?? (tab.parent && orchHead?.orchId === tab.parent ? tab.parent : undefined);
            const bundleEnd = !!bundle && s.tabs[i + 1]?.parent !== bundle;
            const head = bundle ? orchHead : undefined;
            return (
            <Fragment key={tab.id}>
            <div
              data-tab={tab.id}
              data-orch={tab.orchId ? "head" : bundle ? "child" : undefined}
              className={`tab${tab.id === s.active ? " active" : ""}${tab.id === dragging ? " dragging" : ""}${bundle ? " orch" : ""}`}
              onPointerDown={(e) => startTabDrag(e, tab.id)}
              onMouseDown={() => {
                // 활성 탭을 누르면 다른 곳(파일 트리 등)에 있던 포커스를 터미널로 가져온다.
                if (tab.id === s.active) focusPane(tab.focus);
                else dispatch({ type: "selectTab", id: tab.id });
              }}
              onDoubleClick={() => setRenaming(tab.id)}
              onContextMenu={(e) => {
                e.preventDefault();
                const items = [{ label: t("workspace.renameTab"), action: () => setRenaming(tab.id) }];
                if (!isViewer(tab)) items.push({ label: t("addSession.menu"), action: () => setAdding(tab.id) });
                if (tab.doc) items.push({ label: t("doc.openDefault"), action: () => openLink(tab.doc!.path) });
                // 새 worktree로 만든 작업그룹이면 끝내기 (원본 그룹·셸 탭은 지울 것이 없다)
                if (tab.worktree) items.push({ label: t("endGroup.menu"), action: () => setEnding(tab) });
                const at = { x: e.clientX, y: e.clientY };
                // 머리 탭: 하위 그룹 추가·오케스트레이션 닫기·끝내기
                if (tab.orchId) void orchItems(tab).then((more) => setMenu({ ...at, items: [...items, "separator", ...more] }));
                else setMenu({ ...at, items });
              }}
            >
              {tab.orchId && (
                <span className="tab-orch-mark" aria-hidden="true">
                  ◆
                </span>
              )}
              {/* 작업그룹 탭(머리 말고)은 종류 점 (시안: 새 worktree 그룹·프로젝트 폴더 그룹의 색). 그 밖의 worktree 탭은 아이콘 */}
              {isListedTab(tab) && !tab.orchId ? (
                <span className={`tab-kind ${tab.worktree ? "worktree" : "project"}`} title={tab.cwd} data-kind={tab.worktree ? "worktree" : "project"} />
              ) : (
                tab.worktree && <WorktreeIcon title={tab.cwd} />
              )}
              {tab.git && <GitIcon />}
              {tab.doc && <DocIcon />}
              {tab.setup?.status === "failed" && (
                <span className="tab-warn" title={setupProblem(tab.setup)}>
                  !
                </span>
              )}
              {renaming === tab.id ? (
                <TabNameInput
                  initial={titleOf(tab, i)}
                  onDone={(name, refocus) => {
                    if (name !== null) dispatch({ type: "renameTab", id: tab.id, name });
                    setRenaming(null);
                    if (refocus) focusPane(tab.focus);
                  }}
                />
              ) : (
                <span className="tab-title" title={tab.doc?.path ?? tab.cwd}>
                  {titleOf(tab, i)}
                </span>
              )}
              <span
                className="tab-close"
                title={t("workspace.closeTab")}
                onMouseDown={(e) => e.stopPropagation()}
                onClick={() => dispatch({ type: "closeTab", id: tab.id, ask: true })}
              >
                ×
              </span>
            </div>
            {bundleEnd && head && (
              <button
                className="tab-orch-add"
                data-action="orch-add"
                title={t("orch.add")}
                onMouseDown={(e) => e.stopPropagation()}
                onClick={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  void orchItems(head).then((items) => setMenu({ x: r.left, y: r.bottom + 2, items }));
                }}
              >
                <PlusIcon />
              </button>
            )}
            </Fragment>
            );
          })}
        </div>
        {/* ＋: 누르면 메뉴. 새 탭(셸)과 설정의 작업그룹들 (그 종류의 여는 곳에 연다, 기본 그룹 먼저) */}
        <button
          className="tabbar-btn"
          data-action="create"
          title={t("workspace.create")}
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            const blocked = (g: Group) => !opensMany(g) && s.tabs.some((tab) => isGroupTabOf(tab, g, s.root));
            const making = (g: Group) => g.opens === "project" && creating.current;
            setMenu({
              x: r.left,
              y: r.bottom + 2,
              items: [
                { label: t("workspace.newShellTab"), hint: keyLabels("⌘T"), id: "new-tab", action: () => dispatch({ type: "newTab" }) },
                // 오케스트레이션은 프로젝트마다 하나: 열려 있으면 흐림 (사용자 결정 6)
                ...(orchGroup
                  ? [
                      {
                        label: t("orch.new"),
                        note: t("workspace.opensProject"),
                        id: "orch-new",
                        disabled: !!orchHead,
                        title: orchHead ? t("orch.once") : (orchGroup.description ?? undefined),
                        action: openOrchestration,
                      },
                    ]
                  : []),
                ...(choices.length
                  ? [
                      "separator" as const,
                      { header: t("workspace.groupsHeader") },
                      ...choices.map((g) => ({
                        label: g.name,
                        note: g.opens === "project" ? t("workspace.opensProject") : t("workspace.opensWorktree"),
                        hint: g === group ? keyLabels("⇧⌘T") : undefined,
                        disabled: blocked(g) || making(g),
                        title: making(g) ? t("workspace.waitWorktree") : blocked(g) ? t("workspace.opensOnce") : (g.description ?? undefined),
                        id: `group:${g.id}`,
                        action: () => openGroup(g),
                      })),
                    ]
                  : []),
              ],
            });
          }}
        >
          <PlusIcon />
        </button>
        <div className="tabbar-spacer" />
        {/* ⋯: 분할 둘과 Git Graph (보기 탭에서는 분할을 흐리게) */}
        <button
          className="tabbar-btn"
          data-action="more"
          title={t("workspace.more")}
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            const noSplit = !activeTab || isViewer(activeTab);
            setMenu({
              x: r.right,
              y: r.bottom + 2,
              items: [
                { label: t("workspace.splitRightItem"), hint: keyLabels("⌘D"), id: "split-right", disabled: noSplit, action: () => dispatch({ type: "split", dir: "row" }) },
                { label: t("workspace.splitDownItem"), hint: keyLabels("⇧⌘D"), id: "split-down", disabled: noSplit, action: () => dispatch({ type: "split", dir: "col" }) },
                "separator",
                { label: t("git.open"), id: "git", action: () => dispatch({ type: "openGit" }) },
              ],
            });
          }}
        >
          <MoreIcon />
        </button>
        <div className="tabbar-sep" />
        <button
          className={`tabbar-btn${chatOpen ? " active" : ""}${chatUnread && !chatOpen ? " unread" : ""}`}
          data-action="chat"
          title={chatUnread && !chatOpen ? t("chat.unread") : t("chat.toggle")}
          onClick={onToggleChat}
        >
          <ChatIcon />
        </button>
      </div>
      {/* 이 프로젝트 화면의 오류 (위 errors). 읽기·만들기·저장 순 */}
      {Object.keys(errors).length > 0 && (
        <div className="workspace-errors">
          {WORKSPACE_ERRORS.filter((k) => errors[k]).map((k) => (
            <div key={k} className="workspace-error" data-error={k}>
              <span>{errors[k]}</span>
              <button className="workspace-error-close" title={t("common.close")} aria-label={t("common.close")} onClick={() => clearError(k)}>
                ×
              </button>
            </div>
          ))}
        </div>
      )}
      {/* 탭이 하나도 없으면: 탭 바는 그대로 두고, 열 수 있는 것을 모두 보여 준다 */}
      {s.loaded && s.tabs.length === 0 && (
        <div className="workspace-empty">
          <div className="workspace-empty-actions">
            {/* 설정의 작업그룹마다 원본 폴더에 열기. 기본 그룹이 먼저 (data-action=origin-group) */}
            {choices.map((g) => (
              <button
                key={g.id}
                className={g === choices[0] && g === group ? undefined : "secondary"}
                data-action={g === group ? "origin-group" : undefined}
                data-group={g.id}
                onClick={() => dispatch({ type: "newGroupTab", group: g, cwd: s.root })}
              >
                {t("workspace.openGroup", { name: g.name })}
              </button>
            ))}
            <button className="secondary" onClick={() => openGroup(group)}>
              {t("workspace.newGroup")}
            </button>
            <button className="secondary" onClick={() => dispatch({ type: "newTab" })}>
              {t("workspace.newTerminal")}
            </button>
          </div>
        </div>
      )}
      {/* 분할이나 탭 전환 때 터미널이 다시 만들어지면 셸이 죽는다.
          그래서 탭 안의 터미널은 모두 형제로 두고 위치만 바꾼다. */}
      {s.tabs.map((tab) => {
        const { panes, dividers } = measure(tab.layout);
        const active = tab.id === s.active;
        if (tab.doc) {
          return (
            <div key={tab.id} className="tab-body" style={{ display: active ? undefined : "none" }}>
              <DocView path={tab.doc.path} project={s.root} jump={jump?.path === tab.doc.path ? jump : undefined} />
            </div>
          );
        }
        if (tab.git) {
          // 작업그룹 표시: 터미널 탭마다 폴더, 이름, 세션 이름 (그 폴더의 worktree가 있는 커밋에 붙인다)
          const places = s.tabs
            .filter((x) => !isViewer(x))
            .map((x) => ({
              cwd: x.cwd,
              label: titleOf(x, s.tabs.indexOf(x)),
              sessions: paneIds(x.layout).flatMap((p) => (s.sessions[p] && !s.sessions[p].setup ? [s.sessions[p].name] : [])),
            }));
          return (
            <div key={tab.id} className="tab-body" style={{ display: active ? undefined : "none" }}>
              <GitGraph project={s.root} repo={tab.git.repo} visible={visible && active} places={places} onRepo={(repo) => dispatch({ type: "gitRepo", tab: tab.id, repo })} />
            </div>
          );
        }
        return (
          <div
            key={tab.id}
            ref={(el) => {
              bodies.current[tab.id] = el;
            }}
            className="tab-body"
            style={{ display: active ? undefined : "none" }}
          >
            {panes.map(({ id, rect }) => {
              const session = s.sessions[id];
              const setup = tab.setup;
              // 준비를 기다리는 세션 창: 터미널 대신 안내 (터미널을 만들면 CLI가 바로 뜬다)
              const waiting = session && !session.setup && setup && !setup.started;
              const termKey = session?.setup ? `setup-${setup?.run}` : `term-${runs[tab.id] ?? 0}-${paneRuns[id] ?? 0}`;
              keyOf.current[id] = termKey;
              // 잘 아는 CLI의 복원 창: 이을 대화를 정한 뒤에 띄운다 (정하는 중·묻는 중에는 터미널 대신 안내)
              const launching = needsLaunch(session) && !waiting ? launches[id] : undefined;
              const launchReady = launching?.key === termKey && launching.state === "ready" ? launching.launch : undefined;
              const launchBlock = needsLaunch(session) && !waiting && !launchReady;
              return (
              <div
                key={id}
                className={`pane${panes.length > 1 && tab.focus === id ? " focused" : ""}${s.sessions[id] ? " session" : ""}`}
                data-pane={id}
                // 자체 테스트: 이 창이 지금 터미널의 PTY 번호로 아는 것 (null: 없음·끝남, undefined: 만드는 중)
                data-pty-now={import.meta.env.DEV ? String(ptyNow(id)) : undefined}
                style={{ left: pct(rect.x), top: pct(rect.y), width: pct(rect.w), height: pct(rect.h) }}
                onMouseDown={(e) => {
                  // 터미널 둘레의 여백을 눌러도 그 터미널로 포커스
                  if ((e.target as Element).closest(".xterm")) return;
                  e.preventDefault();
                  focusPane(id);
                }}
              >
                {/* 작업그룹 세션이면 역할 이름. 같은 탭에 CLI가 여럿이라 어느 창이 누구인지 보이게 */}
                {session && (
                  <div className="pane-label">
                    <span className="pane-name">{session.setup ? t("session.setup") : session.name}</span>
                    {session.readOnly && <span className="pane-badge">{t("session.readOnly")}</span>}
                    {statuses[id] && <StatusBadge {...statuses[id]} />}
                    {/* CLI 칩: 잘 아는 CLI 세션만 (직접 입력 세션은 없음). 다시 시작·바꾸기 중에는 누를 수 없다 */}
                    {session.cli && !session.setup && (
                      <span className="pane-cli-wrap">
                        <button
                          className="pane-cli"
                          data-cli={session.cli}
                          disabled={!!waiting || restarting[id] === "waiting" || ptyNow(id) === undefined}
                          onMouseEnter={() => void showCliTip(id, tab)}
                          onMouseLeave={() => setCliTip((c) => (c?.pane === id ? null : c))}
                          onClick={(e) => openCliMenu(e, id, session)}
                        >
                          {session.cli} <span className="pane-cli-caret">▾</span>
                        </button>
                        {cliTip?.pane === id && cliTip.sig === cliSig(id, session) && (
                          <span className="pane-cli-tip" data-cli-tip>
                            {cliTip.text ?? "…"}
                          </span>
                        )}
                      </span>
                    )}
                    {waking[id] && (
                      <button className="pane-badge wake" data-wake title={t("chat.wakeHint")} onClick={waking[id]}>
                        {t("chat.wakePending")}
                      </button>
                    )}
                    {session.setup && setup && (
                      <span className={`pane-badge${setup.status === "failed" ? " error" : ""}`} data-setup-status={setup.status}>
                        {setup.status === "running" ? t("setup.running") : setup.status === "ok" ? t("setup.done") : setupProblem(setup)}
                      </span>
                    )}
                    {/* 오른쪽 끝: 세션 다시 시작(확인을 받음), 창 닫기(탭의 ×처럼 묻지 않음, ⌘W와 같음) */}
                    <span className="pane-actions">
                      {session.command && !session.setup && !waiting && restarting[id] !== "waiting" && ptyNow(id) !== undefined && (
                        <button className="pane-action" data-action="pane-restart" title={t("pane.restart")} onClick={() => restartPane(id, session.name)}>
                          ↻
                        </button>
                      )}
                      <button className="pane-action" data-action="pane-close" title={t("pane.close")} onClick={() => dispatch({ type: "closePane", pane: id, ask: true })}>
                        ×
                      </button>
                    </span>
                  </div>
                )}
                {restarting[id] ? (
                  <div className="setup-wait pane-restarting" data-restarting={restarting[id]}>
                    <div className={restarting[id] === "failed" ? "setup-wait-error" : undefined}>
                      {restarting[id] === "failed" ? t("pane.restartFailed") : t("pane.restarting")}
                    </div>
                  </div>
                ) : waiting ? (
                  <div className="setup-wait">
                    {setup.status === "failed" ? (
                      <>
                        <div className="setup-wait-error">{setupProblem(setup)}</div>
                        <div className="setup-wait-actions">
                          <button data-action="setup-retry" onClick={() => dispatch({ type: "setupRetry", tab: tab.id })}>
                            {t("setup.retry")}
                          </button>
                          <button className="secondary" data-action="setup-start" onClick={() => dispatch({ type: "setupStart", tab: tab.id })}>
                            {t("setup.startAnyway")}
                          </button>
                        </div>
                      </>
                    ) : (
                      <div>{t("setup.waiting")}</div>
                    )}
                  </div>
                ) : launchBlock ? (
                  <div className="setup-wait pane-launch" data-launch={launching?.key === termKey ? launching.state : "pending"}>
                    {launching?.key === termKey && launching.state === "ask" ? (
                      <div className="pane-ask">
                        <div>{t("pane.askConvo", { name: session.name })}</div>
                        <div className={launching.error ? "setup-wait-error" : "pane-ask-why"}>
                          {launching.error ? t("pane.askConvoError", { error: launching.error }) : t("pane.askConvoWhy")}
                        </div>
                        <div className="pane-ask-options">
                          {launching.candidates.map((c, i) => (
                            <button key={c.id} className="secondary" data-convo={c.id} onClick={() => void answerLaunch(id, termKey, i)}>
                              <span className="pane-ask-first">{c.first || t("pane.askConvoEmpty")}</span>
                              <span className="pane-ask-meta">
                                {new Date(c.lastAt).toLocaleString()}
                                {c.chosen ? ` · ${t("pane.askConvoChosen")}` : ""}
                              </span>
                            </button>
                          ))}
                          <button data-convo="new" onClick={() => void answerLaunch(id, termKey, launching.candidates.length)}>
                            {t("pane.askConvoNew")}
                          </button>
                        </div>
                      </div>
                    ) : (
                      <div>{t("pane.launchResolving")}</div>
                    )}
                  </div>
                ) : (
                  <Terminal
                    // 다시 준비하면 새 터미널에서 다시 돌린다
                    key={termKey}
                    cwd={tab.cwd}
                    {...commandOf(session, launchReady)}
                    shiftEnter={session?.shiftEnter}
                    shiftEnterFor={shiftEnterFor}
                    shellAfter={session?.setup ? false : undefined}
                    onStatus={(status, awaiting) =>
                      setStatuses((all) => {
                        if (!status && !awaiting) {
                          const { [id]: _, ...rest } = all;
                          return rest;
                        }
                        return { ...all, [id]: { status, awaiting } };
                      })
                    }
                    onWake={(pending, wakeNow) =>
                      setWaking((w) => {
                        if (!pending) {
                          const { [id]: _, ...rest } = w;
                          return rest;
                        }
                        return { ...w, [id]: wakeNow };
                      })
                    }
                    // 작업그룹 세션(명령이 있는 것)은 채팅방에 "작업그룹/역할"로 참여한다 (원본 작업그룹은 origin)
                    // 머리 탭의 첫 세션(lead)에게는 lead 도구를 준다 (orchId, 3단계)
                    chat={
                      session?.command && !session.setup
                        ? { project: s.root, name: `${chatGroupOf(tab)}/${session.name}`, key: session.sid ?? String(id), lead: tab.orchId && leadPane(tab, s.sessions, leadName(tab)) === id ? tab.orchId : null }
                        : undefined
                    }
                    focused={visible && active && tab.focus === id}
                    onFocus={() => dispatch({ type: "focus", pane: id })}
                    onReveal={() => dispatch({ type: "reveal", pane: id })}
                    onTitle={(title) => dispatch({ type: "title", pane: id, title })}
                    // 준비 창·세션 창은 끝나도 남긴다 (paneExited. 닫기는 ✕·⌘W)
                    onExit={(code, pty) => {
                      // 폰의 다시 시작이 끝내는 중인 세대의 종료는 보류한다 (exitHold, 리뷰 R5)
                      const held = exitHold.current[id];
                      if (held && held.key === termKey) {
                        held.got = true;
                        return;
                      }
                      paneExited(id, termKey, code, pty);
                    }}
                    // 세션 창이 끝나면 화면 끝에 안내 한 줄 (창은 남는다)
                    exitNote={session?.command && !session.setup ? t("terminal.sessionEnded") : undefined}
                    // codex가 업데이트를 마치고 끝나면 자동으로 다시 시작한다 (셸이 남아 채팅·폰으로는 되살릴 수 없었다)
                    onCommandExit={(code, lastLine) => {
                      if (session && !session.setup && codexUpdated(session.command, code, lastLine)) void restartRef.current(id, session.name, { update: true });
                    }}
                    // 준비 창을 띄우지 못하면 준비 실패로 (세션이 계속 기다리지 않게)
                    onPty={(pty) => {
                      setPtys((all) => ({ ...all, [id]: { key: termKey, pty } }));
                      releaseRestart(id, paneRuns[id] ?? 0);
                      // 새 세대가 떴으면 옛 세대의 종료 보류를 지운다 (옛 Terminal은 그 전에 정리됐다. 그때까지는 언제 온 종료도 버린다)
                      if (exitHold.current[id] && exitHold.current[id].key !== termKey) delete exitHold.current[id];
                      // 다시 시작(폰·업데이트)으로 띄운 터미널이면 결과를 알린다
                      const request = pendingResult.current[id];
                      if (request !== undefined) {
                        delete pendingResult.current[id];
                        report(request, "restarted");
                      }
                    }}
                    // 세션 창은 띄우지 못해도 다시 시작할 수 있게 (기다릴 프로세스 없음)
                    onSpawnError={
                      session?.setup && setup
                        ? () => dispatch({ type: "setupExit", tab: tab.id, run: setup.run, code: null, spawnFailed: true })
                        : (error) => {
                            setPtys((all) => ({ ...all, [id]: { key: termKey, pty: null } }));
                            releaseRestart(id, paneRuns[id] ?? 0);
                            const request = pendingResult.current[id];
                            if (request !== undefined) {
                              delete pendingResult.current[id];
                              report(request, "failed", error);
                            }
                          }
                    }
                  />
                )}
              </div>
              );
            })}
            {dividers.map((d) => {
              const pos = d.dir === "row" ? d.parent.x + d.parent.w * d.ratio : d.parent.y + d.parent.h * d.ratio;
              const style =
                d.dir === "row"
                  ? { left: pct(pos), top: pct(d.parent.y), height: pct(d.parent.h) }
                  : { top: pct(pos), left: pct(d.parent.x), width: pct(d.parent.w) };
              return (
                <div
                  key={d.path.join("")}
                  className={`divider ${d.dir}`}
                  style={style}
                  title={t("pane.dividerHint")}
                  onPointerDown={(e) => startDrag(e, tab.id, d)}
                  onMouseDown={(e) => e.preventDefault()}
                  onDoubleClick={() => dispatch({ type: "equalize", tab: tab.id })}
                />
              );
            })}
          </div>
        );
      })}
      {menu && <ContextMenu menu={menu} onClose={() => setMenu(null)} />}
      {adding !== null && s.tabs.some((tab) => tab.id === adding) && (
        <AddSessionDialog
          // 오케스트레이션의 세션은 다른 탭에 더하지 않는다 (지휘·리뷰어는 그 묶음의 머리 탭에만)
          groups={groups?.filter((g) => !g.orchestration) ?? null}
          writers={paneIds(s.tabs.find((tab) => tab.id === adding)!.layout).flatMap((p) => (s.sessions[p] && isWriter(s.sessions[p]) ? [s.sessions[p].name] : []))}
          tabName={((tab) => tab?.worktree ?? tab?.instance ?? "origin")(s.tabs.find((tab) => tab.id === adding))}
          onAdd={(session) => dispatch({ type: "addSession", tab: adding, session })}
          onNewGroup={() => openGroupRef.current(group)}
          onClose={() => setAdding(null)}
        />
      )}
      {orchClosing && (
        <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && setOrchClosing(null)}>
          <div
            className="modal"
            data-dialog="orch-close"
            tabIndex={-1}
            ref={(el) => el?.focus()}
            onKeyDown={(e) => e.key === "Escape" && setOrchClosing(null)}
          >
            <div className="modal-title">{t("orch.closeTitle")}</div>
            <div className="modal-hint">{t("orch.closeBody", { n: s.tabs.filter((tab) => tab.parent === orchClosing.orchId).length })}</div>
            <ul className="orch-close-list">
              {s.tabs
                .filter((tab) => tab.parent === orchClosing.orchId)
                .map((tab) => (
                  <li key={tab.id}>{titleOf(tab, s.tabs.indexOf(tab))}</li>
                ))}
            </ul>
            <div className="modal-actions">
              <button type="button" className="secondary" data-action="orch-cancel" onClick={() => setOrchClosing(null)}>
                {t("common.cancel")}
              </button>
              <button type="button" className="secondary" data-action="orch-detach" onClick={() => void closeOrch(orchClosing, true)}>
                {t("orch.detach")}
              </button>
              <button type="button" data-action="orch-close-all" onClick={() => void closeOrch(orchClosing, false)}>
                {t("orch.closeAll")}
              </button>
            </div>
          </div>
        </div>
      )}
      {ending?.worktree && (
        <EndGroupDialog
          project={s.root}
          group={ending.cwd}
          name={ending.worktree}
          onClose={() => {
            setEnding(null);
            setCloseOnly(null);
            // 오케스트레이션 끝내기: 끝냈으면 다음 하위 그룹, 끝내지 않고 닫았으면 멈춘다
            const run = orchEnd.current;
            if (!run) return;
            if (!run.ended) return void (orchEnd.current = null);
            const next = run.rest.shift();
            run.ended = false;
            if (next) setTimeout(() => setEnding(next));
            else finishOrchEnd(run.orchId);
          }}
          onCloseTab={closeOnly ?? undefined}
          onStopping={() => tabsIn(ending.cwd).forEach((id) => stopping.current.add(runKey(id)))}
          onFailed={(stopped) => {
            const ids = tabsIn(ending.cwd);
            if (!stopped) return ids.forEach((id) => stopping.current.delete(runKey(id)));
            relaunchTabs(ids);
          }}
          // 끝났으면 그 폴더의 탭을 닫는다 (세션은 이미 끝났다)
          onEnded={() => {
            tabsIn(ending.cwd).forEach((id) => dispatch({ type: "closeTab", id }));
            if (orchEnd.current) orchEnd.current.ended = true;
          }}
        />
      )}
    </div>
  );
}

// 탭 이름 입력란. Enter나 다른 곳을 누르면 확정, Esc는 취소 (onDone(null)).
// 파일 트리의 이름 입력란과 달리 다른 곳을 눌러도 확정한다: 디스크를 바꾸지 않아 실수해도 다시 바꾸면 된다.
// refocus: 키보드로 끝냈으면 터미널로 포커스를 돌려준다 (다른 곳을 눌렀으면 그곳에 둔다).
function TabNameInput({ initial, onDone }: { initial: string; onDone: (name: string | null, refocus: boolean) => void }) {
  const [name, setName] = useState(initial);
  const done = useRef(false);
  const finish = (value: string | null, refocus: boolean) => {
    if (done.current) return; // Enter·Esc 뒤 입력란이 사라지며 blur가 한 번 더 온다
    done.current = true;
    onDone(value, refocus);
  };
  return (
    <input
      className="tab-input"
      autoFocus
      spellCheck={false}
      value={name}
      size={Math.max(8, name.length)}
      onFocus={(e) => e.currentTarget.select()}
      onChange={(e) => setName(e.target.value)}
      onKeyDown={(e) => {
        // 한글 조합을 확정하는 Enter는 확정이 아니다. WebKit은 조합 중 키에 keyCode 229를 준다.
        if (e.nativeEvent.isComposing || e.keyCode === 229) return;
        if (e.key === "Enter") finish(name, true);
        else if (e.key === "Escape") finish(null, true);
      }}
      onBlur={() => finish(name, false)}
      onMouseDown={(e) => e.stopPropagation()} // 탭을 누른 것으로 치지 않게 (터미널로 포커스 이동)
      onDoubleClick={(e) => e.stopPropagation()}
    />
  );
}
