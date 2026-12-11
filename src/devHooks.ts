import type { Terminal } from "@xterm/xterm";
import { ask } from "@tauri-apps/plugin-dialog";
import type { Groups } from "./useGroups";

// 자체 테스트(src/selftest.ts)가 화면에 떠 있는 터미널의 버퍼를 읽기 위한 목록.
// 키는 터미널을 담은 .terminal 요소. 개발 빌드에서만 채워진다.
export const liveTerms = new Map<HTMLElement, Terminal>();

export const devHooks: {
  // 첫 Workspace를 열 때의 재리뷰 횟수 (협업 제한을 읽은 뒤에 여는지, App.tsx)
  limitsAtFirstWorkspace?: number;
  // 협업 제한 읽기(limits_get)를 늦춘다 (창이 읽기 전에 열리는 경우, src/limits.ts)
  limitsGetDelay?: number;
  // 확인 대화상자. 네이티브 대화상자는 자체 테스트가 누를 수 없어서 테스트가 바꿔 끼운다.
  confirm: (message: string, labels: { okLabel: string; cancelLabel: string }) => Promise<boolean>;
  // 폴더 선택 대화상자 없이 프로젝트를 추가한다 (개발 빌드에서 App이 채운다).
  // group: 첫 탭으로 열 작업그룹 id (그룹 고르기 창에서 고른 것처럼. 없으면 기본 그룹)
  addProject?: (path: string, activate?: boolean, group?: string) => Promise<void>;
  // 폴더 선택 대화상자 대신 이 경로를 고른 것처럼 한다 (자체 테스트: 프로젝트 추가 → 그룹 고르기 창). null이면 취소
  pickFolder?: () => Promise<string | null>;
  // 지금 쓰고 있는 작업그룹 설정 (개발 빌드에서 App이 채운다)
  groups?: Groups | null;
  // 터미널이 PTY 생성 응답을 이만큼(ms) 늦게 받은 것처럼 한다 (자체 테스트)
  spawnDelay?: number;
  // 세션 다시 시작이 옛 터미널이 다 끝나기를 기다리는 것 (pty_wait_closed) 대신 쓴다: 늦게 끝남·끝나지 않음 (자체 테스트)
  paneWaitClosed?: (pty: number) => Promise<boolean>;
  // 새 worktree 작업그룹 만들기(group_create) 대신 쓴다: 늦게 끝나는 만들기 (자체 테스트)
  groupCreate?: (args: { project: string; prefix: string; inUse: string[]; taken: string[] }) => Promise<unknown>;
  // 잘 아는 CLI의 복원 창 (자체 테스트): 띄울 명령을 바꿔 끼운다 / 이어 갈 대화 정하기(convo.rs) 대신 쓴다
  spawnCommand?: (command: string[]) => string[];
  codexResolve?: (args: { pane: unknown; others: unknown[] }) => Promise<unknown>;
  claudeConvo?: (id: string) => Promise<unknown>;
  codexModelOf?: (id: string) => Promise<unknown>;
  // 창 선택 요청을 올린 응답을 이만큼(ms) 늦게 받는다
  paneAskOpenDelay?: number;
  // 작업그룹 설정 창의 저장(groups_save)을 이 약속이 풀릴 때까지 늦춘다 (저장 중 편집 막기, 자체 테스트)
  groupsSaveGate?: Promise<void>;
  // 폰의 세션 다시 시작에서 restart_take 대신 쓴다: 응답을 늦게 받음 (옛 터미널의 종료 알림이 먼저 옴, 자체 테스트)
  restartTake?: (request: number, pty: number) => Promise<boolean>;
  // 보이는 프로젝트의 지금 탭 세션을 다시 띄운다 (작업그룹 끝내기 실패 뒤와 같은 길, 자체 테스트. Workspace가 채운다)
  relaunchActiveTab?: () => void;
  // 자체 테스트: 보이는 프로젝트 화면의 다시 시작 (Workspace restartPane), 다시 시작이 새 세대를 넘긴 바로 뒤 (그리기 전)
  restartPane?: (pane: number, how: { update?: boolean }) => Promise<void>;
  afterRestartHandoff?: (pane: number) => void;
  restartLocks?: () => number[];
  // 하위 그룹 자리의 결과 알리기를 이것이 풀릴 때까지 늦춘다 (Workspace seatResults)
  seatGate?: Promise<void>;
  // 하위 그룹 자리 알림 줄(Workspace.tsx orchInOrder)에 이때 넣은 알림을 이 약속이 풀릴 때까지 붙잡는다 (재리뷰 R11, 자체 테스트)
  orchSendGate?: Promise<void>;
  // 자체 테스트: 보이는 프로젝트 화면에서 오케스트레이션 아래에 그 그룹을 연다 (같은 틱에 두 번 부르는 경합 시험)
  openChild?: (groupId: string) => Promise<void>;
  // 자체 테스트: 보이는 프로젝트 화면에서 그 그룹을 단독으로 연다 (＋ 메뉴의 그룹 항목과 같음)
  openGroup?: (groupId: string) => void;
  // 자체 테스트: 프로젝트 폴더 하위 열기가 예약을 시작한 뒤 이름을 고르기 전에 기다린다 (같은 틱의 단독 열기 경합)
  childStartGate?: Promise<void>;
  // 작업그룹 준비 창이 설정을 읽을 때마다 불러서, 그 응답을 돌려준 값(ms)만큼 늦게 받은 것처럼 한다 (자체 테스트)
  setupLoadDelay?: () => number;
  // 작업 화면 상태 읽기·저장 (자체 테스트): load가 있으면 읽기를 이것으로 바꾼다 (실패·늦게 오기), saveDelay는 저장할
  // 때마다 불러서 그만큼(ms) 늦게 보낸다 (저장 순서)
  workspaceLoad?: (project: string) => Promise<string | null>;
  workspaceSaveDelay?: () => number;
  // 채팅 패널 (자체 테스트): 보내기를 이만큼(ms) 늦게 보낸다 / 참여자 응답을 부를 때마다 돌려준 값만큼 늦게 받는다 /
  // 이벤트 등록을 이만큼 늦춘다
  chatPostDelay?: number;
  chatMembersDelay?: () => number;
  chatListenDelay?: number;
  // 이 이름의 채팅 이벤트 등록을 실패시킨다 / 프로젝트마다 채팅 메시지를 읽은 횟수 (남은 리스너를 보려고)
  chatListenFail?: string;
  chatLoads?: Record<string, number>;
  // 채팅 패널이 자동 깨우기를 멈춘 작업그룹을 읽을 때 이 이름들을 더한다 (여러 그룹이 멈춘 화면, 자체 테스트)
  chatPausedExtra?: string[];
  // 터미널의 깨우기 이벤트 등록을 이만큼(ms) 늦춘다 (터미널은 등록이 끝난 뒤 뜬다)
  wakeListenDelay?: number;
  // 터미널이 프로그램 상태(pty_awaiting·pty_working)를 보낼 때마다 불러서 그만큼(ms) 늦게 보낸다 (보낸 순서, 자체 테스트)
  statusDelay?: (cmd: string, args: Record<string, unknown>) => number;
  // Git Graph (자체 테스트): 커밋 상세 응답을 돌려준 값만큼 늦추거나(ms) 실패시킨다 / 그래프 읽기를 부를 때마다 물어 true면 실패
  gitDetailDelay?: (sha: string) => number;
  gitDetailFail?: (sha: string) => boolean;
  gitGraphFail?: () => boolean;
  // 채팅 패널의 제한 초기화를 실패시킨다 (ResetLimitsButton의 실패 → 다시 눌러 성공 검사)
  resetLimitsFail?: boolean;
  // Git Graph의 커밋하지 않은 변경 응답을 늦춘다 (ms, 폴링 주기보다 오래 걸리는 조회. 리뷰 R1)
  gitStatusDelay?: () => number;
  gitFingerprintFail?: () => boolean;
} = {
  confirm: (message, labels) => ask(message, { kind: "warning", ...labels }),
};
