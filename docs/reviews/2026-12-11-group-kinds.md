# 2026-12-11 오케스트레이션 1단계: 작업그룹 종류와 탭 바 메뉴

계획: `docs/orchestration-plan.md` 1단계 (계획 리뷰 #583~#596 통과, 사용자 승인).
대상: 기준 a8a7f7b + 커밋 안 된 변경.

## 구현

- `groups.rs`:
  - 그룹에 `opens`·`output`·`description`·`orchestration`을 더했다. 검증 오류로 `badOpens`와 `duplicateOrchestration`을 더했다.
  - 기본 설정: dev-review(worktree)와 design(project, `design/{name}`). shell 그룹은 뺐다.
  - 디자인 규약·director 역할의 경로를 `{output}/` 아래로 바꿨다. 예전 기본 글 그대로이고 output이 없으면 읽을 때 새 글로
    바꾼다. 여는 곳이 없으면 design·shell은 project, 그 밖은 worktree로 읽는다.
- `useGroups.ts`: `promptOf`가 `{output}`을 탭 이름으로 채운다. `opensMany`는 둘째 열기 판정이다.
- `Workspace.tsx`:
  - `openGroup`: worktree 그룹은 `group_create(그 그룹)`로, project 그룹은 `<id>-<n>`(`instance`)으로 원본 폴더에 연다.
  - 탭에 `groupId`와 `instance`를 저장하고, 채팅 이름·탭 제목에 instance를 쓴다.
  - 탭 바는 ＋(새 탭과 작업그룹들), ⋯(분할 둘과 Git Graph), 채팅. 여백은 7px이다.
  - ⇧⌘T, 빈 화면, 세션 추가의 "새 작업그룹"은 기본 그룹을 그 여는 곳에 연다.
- `ContextMenu.tsx`: 흐린 설명(note), 단축키 글(hint), 흐림(disabled), 머리글(header), 자체 테스트용 id를 더했다.

## 확인

- `cargo test` 157개 통과. 새 `group_kinds`가 보는 것:
  - 기본 설정의 여는 곳·결과물 폴더, 예전 파일 읽기, 고친 디자인 글은 그대로, 적은 opens는 그대로
  - `invalid_configs`에 badOpens·duplicateOrchestration
  - 대조: 예전 디자인 글 바꾸기를 끄면 `group_kinds` 실패
- 자체 테스트 `groupKinds`(새 단계):
  - opensMany 단위 6가지, 프롬프트의 {output}
  - ＋ 메뉴로 des·des·once·plain·plain → des-1, des-2, once-1, plain-1, plain-2
  - once의 둘째는 흐리고 이유가 나오며 열리지 않음
  - 탭마다 다른 결과물 폴더, 채팅 이름 des-1/s·des-2/s
  - 대조: opensMany를 늘 참으로 하면 두 검사가 실패
- 기존 단계를 ＋·⋯ 메뉴로 바꿨다: groupPick(＋ 메뉴 모양·duo-1), groupWorktree(아이콘 셋), gitGraph(⋯의 Git Graph·분할 흐림),
  tabScroll, lastExit(빈 화면의 탭 바 순서), prefs(＋ 툴팁 문구), corrupt 시나리오(기본 설정).
- 전체 `scripts/selftest.sh`: main의 실패는 이 변경 전과 같은 단계다.
  - 같은 단계: 폰 이름, 배율, 검색, sessionFollow의 /session 404와 그 연쇄(gitGraph·projects·groupErrorClear·lastExit), 채팅 필터,
    채팅 패널(addSession)
  - 연쇄로 떨어진 gitGraph·projects·groupErrorClear·tabScroll·lastExit·addSession·mobile은 따로 돌려 통과했다.
  - restart·corrupt·resume 시나리오는 통과했다.

## 코드 리뷰 (#600)

모두 코드와 대조해 타당으로 판단했다. 리뷰어가 메모리에서 재현한 경로와 코드가 맞는다.

- **R1 (P2): 첫 탭·빈 화면·세션 추가에서 `{output}`이 채워지지 않음.**
  - 수정: `addGroupTab`은 이름이 없으면 `origin`을 쓴다(첫 탭·빈 화면). AddSessionDialog는 더할 탭의 이름(`tabName`)으로 채운다.
  - 시험: groupPick(첫 탭 o/origin, 메뉴 duo-1, 빈 화면 o/origin), groupKinds(des-1에 세션 추가 → out/des-1).
  - 대조: 끄면 `{output}`이 남아 실패.
- **R2 (P2): groupId 없는 예전 탭이 하나 제한을 피함.**
  - 수정: `isGroupTabOf`가 groupId가 없으면 그룹 이름으로 본다.
  - 시험: `fromSaved`로 되살린 예전 탭이 같은 그룹으로 보이고, 다른 폴더나 다른 id는 아니다.
  - 대조: groupId만 보면 실패.
- **R3 (P2): 역할을 고친 디자인 그룹을 예전 기본으로 보고 이전함.**
  - 수정: 규약과 두 세션의 역할이 모두 예전 기본과 같을 때만 이전한다.
  - 시험: director 역할만 고침, artist 역할만 고침, artist 세션을 뺌, 세션을 더함.
  - 대조: 역할 검사를 빼면 `group_kinds` 실패.
- **R4 (P2): 프로젝트 폴더 탭 이름이 열린 worktree 이름과 겹침.**
  - 수정: `nextInstance`가 worktree 이름도 피한다. 반대 방향으로, `group_create`가 받은 `taken`의 이름은 다시 쓰지도 새로 만들지도
    않는다.
  - 시험: `nextInstance` 단위, Rust `reuses_the_smallest_idle_clean_group`에 taken 두 경우(폴더 없는 이름, 다시 쓸 수 있는 g-9).
  - 대조: worktree 이름을 빼면 실패.
- **R5 (P2): 메뉴 단축키 글이 Windows에서도 ⌘.**
  - 수정: hint를 `keyLabels`로 변환한다.
  - 시험: 네 단축키의 Windows 표기 단위. 메뉴가 그 함수를 거치는 것은 코드로만 확인했다(이 맥에서 Windows 표기 화면을 띄울 수
    없음).
- **R6 (P3): 메뉴 키보드.**
  - 수정: `role=menu`/`menuitem`, 첫 항목 포커스, ↑↓·Home·End, Enter·Space, Esc면 앞 포커스로.
  - 시험: 첫 항목 포커스, ↓로 다음, Esc 뒤 터미널로 복귀.

## 1차 재리뷰 (#602)

R1·R2·R3·R5·R6은 해소. R4는 부분 해소로 남았고, 타당하다고 판단했다.

- **R4 (P2): worktree를 만드는 동안 프로젝트 폴더 그룹을 열면 같은 이름이 생김.**
  - 근거: `createGroup`의 `tabs`·`taken`은 `group_create`를 부르기 전 스냅샷이고, `openGroup`(프로젝트 폴더)은 `creating`을 보지
    않는다. 만드는 중인 worktree 이름은 아직 탭에 없어 `nextInstance`가 같은 이름을 고를 수 있다.
  - 수정 1: worktree를 만드는 동안은 프로젝트 폴더 그룹을 열지 않는다. ＋ 메뉴 항목을 흐리게 하고 이유(`workspace.waitWorktree`)를
    보인다.
  - 수정 2: 만들기가 끝난 직후부터 그 탭이 상태에 나타날 때까지의 틈도 막는다. 방금 만든 이름(`madeNames`)을 그 탭이 나타날
    때까지 프로젝트 폴더 탭 이름 후보에서 뺀다.
  - 시험: `devHooks.groupCreate`로 만들기를 붙잡아 둔 채 ＋를 연다. des 항목이 흐리고 이유를 보이며 눌러도 탭이 생기지 않고,
    만들기가 끝나면 다시 열 수 있다.
  - 대조: 막기를 끄면 실패.
- **회귀 아님, 시험 시간 문제:** `groupWorktree`와 `addSession`을 함께 돌리면 `sessionRestart`류 검사("다시 시작을 기다리는 동안
  사이드바 기다림 지움")가 실패했다.
  - 조사: 그 순간 창 상태에는 기다림이 없었고, 사이드바 줄은 64ms 뒤에 지워졌다(Workspace onSummary → App 다음 그리기).
  - 수정: 검사 전에 사이드바가 지워지기를 최대 2초 기다린다. 지워지지 않으면 그대로 실패한다.
- **확인하지 못한 것 (메뉴 포커스 복귀):** 만들기 실패 시험 바로 뒤에 키보드 시험을 두면 Esc 뒤 포커스가 터미널로 돌아가지
  않았다. 기록해 보니 메뉴가 열릴 때의 포커스(돌아갈 곳)가 이미 body였다. 그 시점에 왜 터미널 포커스가 빠졌는지는 찾지 못했다.
  메뉴는 "열 때 포커스가 있던 곳"으로 돌려주는 동작 그대로이고, 시험은 만들기 시험 앞에 둔다.
- **전체 자체 테스트:** 이번 변경 전 코드에서도 같은 방식으로 실패하는 단계만 실패했다(배율, 폰 이름, 폰 채팅 필터). 트리 화살표
  회전과 `terminalContrast` 시간 초과도 이번 변경 전 코드에서 똑같이 실패했다(화면이 그려지지 않는 상태로 보임).
- **재시작 뒤 다시 확인:** 고친 단계들(groupPick·groupKinds·groupWorktree·addSession·lastExit·gitGraph·tabScroll·prefs)을 함께
  돌려 통과, corrupt 통과. 전체 실행에서는 앞의 변경 전부터 있던 실패(폰 이름, 배율, 검색, 채팅 패널·필터, sessionFollow의 404와
  그 연쇄인 Git Graph·projects·groupErrorClear·lastExit)에 더해 메뉴 키보드 검사가 실패했다.
  - 원인: projects 단계가 시간 초과로 멈추면 원본 프로젝트가 보이지 않는 채로 남는다. 숨은 작업 화면 안의 메뉴 항목에는 포커스가
    가지 않는다. 메뉴는 열렸고(첫 항목 new-tab) 작업 화면은 숨어 있었다(`shown=false`). `sessionFollow projects groupPick
    groupKinds`만 돌려도 같게 재현되고, 앞 단계가 통과하면 이 검사도 통과한다. 검사 설명에 메뉴 첫 항목과 보임 여부를 더했다.
