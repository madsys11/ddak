# 오케스트레이션 2단계: 묶음 (구현)

계획: `docs/orchestration-plan.md` "2단계: 오케스트레이션 묶음". 사용자 승인 (2026-12-11, 시안 승인과 계획 리뷰 R1~R8 해소 뒤),
진행 지시 "다음 진행해" (세션 CLI 3단계 커밋 뒤).

## 구현

- Rust
  - `groups.rs`: 기본 설정에 `orchestration` 그룹을 더했다. lead(claude) + reviewer(codex 읽기 전용), 규약 `orch_rules()`(공통 규약
    + 8~10), 역할 `LEAD_ROLE`·`ORCH_REVIEWER_ROLE`. `groups_load`가 오케스트레이션이 없는 설정에 기본 것을 더한다
    (`with_orchestration`, 파일은 그대로, 같은 id가 있으면 더하지 않음).
  - `limits.rs`: `maxChildren`(1~8, 기본 4)을 더했다.
  - `orch.rs`(새 파일): 자리 예약. `orch_count`·`orch_reserve`·`orch_start`·`orch_opened`·`orch_failed`·`orch_closed`·
    `orch_sync`. 대기 예약은 15초가 지나면 돌려준다 (부를 때마다 시각으로 걸러 냄).
  - `chat.rs`: `chat_rename`. join의 이름 정하기를 `pick_name`으로 빼서 같이 쓰고, 파일 쓰기는 `write_names`로 뺐다.
    읽지 못한 이름 파일이면 바꾸지 않는다.
- 프론트
  - `workspaceState.ts`
    - Tab에 `orchId`·`parent`를 더했다. 저장 형식은 version 2이고 1도 읽는다 (1은 단독 탭으로).
    - 되살릴 때 머리는 하나만 두고, 머리 없는 하위 탭은 단독으로 돌린다.
    - `bundled`·`chatGroupOf`·`childKey`를 더했고, State에 `askOrch`를 더했다.
  - `Workspace.tsx`
    - 리듀서가 탭 목록을 바꿀 때마다 `bundled`.
    - 동작: `newGroupTab`에 orchId·parent, `closeTabs`, `detachChildren`. `closeTab`은 하위가 있는 머리를 닫을 때 `askOrch`를 둔다.
    - ＋ 메뉴 "새 오케스트레이션", 묶음 끝 ＋와 머리 탭 오른쪽 클릭 메뉴(`orchItems`), 하위 그룹 열기(`openChild`).
      `createGroup`은 child 인자를 받아 시작·결과를 알린다.
    - 자리 맞추기 effect(처음에는 sync, 그 뒤에는 닫힌 하위만 closed), 언마운트 때 남은 예약을 failed로 알린다.
    - 닫기 확인 창(모두 닫기·단독으로 남기기·취소), 끝내기 순서(`orchEnd`), 채팅 이름(`chatGroupOf`).
    - 세션 추가에서 오케스트레이션 그룹은 뺐다.
  - `useGroups.ts` groupChoices에서 오케스트레이션 그룹을 뺐다 (＋ 메뉴 그룹 목록, 빈 화면, 첫 탭 고르기).
  - `chatFilter.ts`·`ChatFilterBar.tsx`: 묶음 탭 `orch*`(맨 앞, `orch`·`orch.…`), `inGroup`.
  - `limits.ts`·`LimitsDialog.tsx`: 하위 그룹 수 칸.
  - 테마 토큰 `--orch`(세 테마), CSS, i18n en·ko.
- `docs/spec.md`: 탭 바 ＋, 오케스트레이션, 기본 그룹, 협업 제한, 필터, 복원 형식.

## 계획과 다른 점

- 폰의 협업 제한 표시: 폰에는 협업 제한 화면이 없어서(`members`의 `wakeLimit`만 멈춤 문구에 씀) 더하지 않았다. 하위 그룹 한도는
  폰에서 쓰지 않는다. 3단계 승인을 폰에서 할 때 다시 본다.
- 다시 켜기 복원 시험: `restart` 시나리오를 늘리지 않았다. 대신 `toSaved`→`fromSaved`의 묶음 왕복, version 1, 머리 둘, 머리 없는
  하위를 단위로 본다 (복원 길은 `fromSaved` 하나). 복원 뒤 `orch_sync`는 앱 시험으로 보지 않았다.
- 끝내기는 앱 시험이 없다 (작업그룹 끝내기 창이 실제 worktree를 지운다). 계획의 시험 목록에도 없다.

## 확인

- cargo test 174개 통과 (새 시험: `orch::seats_count_open_and_reserved`, `chat::rename_follows_join_rules`,
  `groups::orchestration_added_when_missing`, 기본 설정·종류·틀 시험 갱신, 협업 제한 읽기 갱신).
- tsc, `git diff --check`, `selftest-changed --check` 통과.
- 자체 테스트 `orchestration` 단계 (단위 4개 + 앱 4개):
  - 단위: 묶음 정렬, 채팅 그룹 이름, 저장 형식, 필터 묶음 탭.
  - 앱: 열기와 하나뿐, 하위 그룹 둘(프로젝트 폴더·worktree)과 한도(2)에서 흐림·예약 거절, 머리 닫기의 취소·단독으로 남기기
    (`pg-1/s-2`, 자리 돌려줌), 모두 닫기.
- 기존 시험 고침:
  - 앱이 기본 오케스트레이션을 더해서, 그룹 수를 세는 곳은 `userGroups()`로 센다.
  - ＋ 메뉴 목록·키보드 순서 기대에 "새 오케스트레이션"을 더했다.
  - 진짜 CLI 막이(`usesRealCli`)는 오케스트레이션 그룹을 빼고 본다. 그 그룹은 열 때만 뜨고, 여는 단계는 자기 cat 그룹을 쓴다.
- 대조 (수정을 끄고 돌림): 리듀서의 `bundled`를 빼면 순서 검사가 실패했다 (`-,head,child,-,child`. 셸 탭을 먼저 연 뒤 하위를
  더하도록 시험 순서를 바꿨다).
- 전체 자체 테스트:
  - main은 `terminalContrast` 300초 시간 초과로 멈췄다. 그 전 실패는 변경 전부터 있던 것이다 (트리 화살표, 폰 이름·채팅·필터, 배율).
  - restart·resume 시나리오 통과.
  - corrupt 시나리오는 기본 그룹 목록 기대에 오케스트레이션을 더해 고친 뒤 통과했다.
  - 멈춘 뒤의 단계를 따로 돌렸다. 실패는 세션 CLI 3단계 때 기준 커밋과 비교한 목록과 같다 (검색, 채팅 패널, sessionFollow,
    Git Graph, projects 예외와 그 여파, 채팅 필터 넘침).
  - 여파로 실패하던 orchestration(앞 단계가 남긴 탭 때문에 순서 문자열이 달라짐)과 lastExit(탭 수)은 따로 돌리면 통과한다.
  - 순서 검사는 앞의 탭이 있어도 묶음과 그 뒤 셸 탭만 보도록 고쳤다.
- 시험 정리: worktree 하위 탭을 닫을 때 뜨는 작업그룹 끝내기 창에서 "탭만 닫기"를 누른다 (처음에는 창이 남아 뒤 단계가 멈췄다).

## 코드 리뷰 #679

- R1 (P2) 같은 틱의 두 하위 열기에서 이름·한 번만 열기·자리가 깨짐: 타당.
  - 근거: `openChild`가 `await child.start()` 앞에서만 검사했고, 이름은 그때의 탭으로 골랐다. 같은 배치면 두 열기가 같은 이름을
    골랐다.
  - 수정:
    - 시작한 뒤 다시 본다 (한 번만 열기, 머리·화면이 살아 있는지).
    - 고른 이름을 `openingProject`(이름 → 그룹 id)에 넣어, 그 탭이 나타날 때까지 이름 후보와 한 번만 열기 판정에 넣는다.
      단독 열기(`openGroup`)의 이름 고르기도 이것을 본다.
    - 리듀서도 같은 이름의 탭이 있으면 열지 않는다.
  - 시험: 같은 틱에 pg 두 번, once 두 번을 열면 `once-1,pg-1,pg-2`가 생기고 자리 3.
- R2 (P2) 모두 닫기 뒤 늦게 만든 하위가 단독 탭으로 열림: 타당.
  - 수정:
    - `createGroup`이 만든 뒤 머리와 화면이 살아 있는지 보고, 아니면 `fail`(자리 돌려줌)하고 탭을 붙이지 않는다 (worktree는 남김).
    - 리듀서도 머리가 없는 하위 열기는 버린다 (예전에는 단독 탭으로 열었다).
  - 시험: 만들기를 붙잡은 채 모두 닫고 만들기를 끝내면 `wt-9` 탭이 없고 자리 0.
- R3 (P2) 머리의 마지막 창을 닫으면 확인을 건너뜀: 타당. `closePane`의 마지막 창 길이 `closeTab` 함수를 바로 불렀다.
  - 수정: 하위가 있는 머리의 마지막 창이면 묻는 닫기는 `askOrch`(같은 확인 창)로 간다. 묻지 않는 닫기(프로그램이 끝남)는 하위를
    단독으로 돌리고(`detach`) 머리를 닫는다. 이때 채팅 이름은 그대로다 (spec에 적음).
  - 시험: lead·reviewer 창을 차례로 ×로 닫으면 확인 창이 뜨고, 취소하면 머리와 창 하나가 남는다.
- R4 (P2) 오케스트레이션을 기본 그룹으로 고르면 머리 없는 탭으로 열림: 타당.
  - 수정:
    - 검증에 `orchestrationDefault`를 더했다. 기본 그룹은 오케스트레이션일 수 없다.
    - 설정 창의 "★ 기본"을 오케스트레이션 그룹에서는 흐린다.
    - i18n 오류 문구를 더했다.
  - 시험: Rust 단위 (`orchestrationDefault`). 설정 창의 흐림은 앱 시험이 없다.
- R5 (P2) 같은 orchId의 머리 둘을 복원하면 하위가 복제됨: 타당.
  - 수정:
    - `fromSaved`가 머리를 탭으로 고른다 (첫 머리 탭만 orchId를 남김).
    - `bundled`도 같은 orchId의 하위를 한 번만 붙인다.
  - 시험: `[10(O), 20(O), 30(parent O)]` → `10:O, 30:parent O, 20`.
- R6 (P2) id가 orchestration인 일반 그룹이 있으면 기본 오케스트레이션이 사라짐: 타당.
  - 수정: `orchestration: true`인 그룹이 없으면 늘 더하고, id가 겹치면 `orchestration-2`처럼 비어 있는 번호를 쓴다.
  - 시험: Rust 단위 (`orchestration`, `orchestration-2`가 있으면 `orchestration-3`).
- R7 (P3) 실제 채팅 이름을 탭에 적지 않음: 계획을 고침. 이름의 기준은 Rust `names.json`이다 (창 키가 같아 다시 띄워도 같은 이름).
  프론트는 채팅 이름을 보이지 않으므로 탭에 적지 않는다. `docs/orchestration-plan.md`를 고쳤다.
- 대조 (수정을 끄고 돌림):
  - R1·R3·R5를 끄면 각 검사가 실패했다. R1은 `once-1,once-1,pg-1,pg-1 used=2`.
  - R2만 끄면 그 검사가 실패했다 (`wt-9` 탭이 생기고 자리 1).
- 확인: cargo test 174개(검증·기본 오케스트레이션 시험 갱신), tsc 통과. `orchestration` 단계의 11개 검사 통과.

## 1차 재리뷰 #682

R2~R7은 해결됐다. 남은 것은 R1 일부와 R8이다.

- R1 (P2) 남은 부분: 타당.
  - 문제: 단독 열기(`openGroup`)가 아직 그리지 않은 하위 열기의 "한 번만" 예약을 보지 않아, `once-1`(하위)과 `once-2`(단독)가
    함께 생겼다.
  - 수정: `openGroup`도 `openingProject`의 그룹 id를 보고, 그 그룹이 열리는 중이면 열지 않는다.
- R8 (P2, R1 수정의 회귀): 타당.
  - 문제: 단독 열기는 고른 이름을 예약하지 않았다. 그래서 하위가 같은 이름을 고르면 리듀서가 그 하위를 거절했는데, `done`은
    `orch_opened`를 보내 자리만 남았다.
  - 수정:
    - 단독 열기도 고른 이름을 `openingProject`에 넣는다.
    - 하위 자리는 그 탭이 실제로 생겼을 때 effect에서 `orch_opened`로 확정한다. 2초 안에 생기지 않으면 `orch_failed`로 돌려준다
      (`confirmChild`·`pendingChildren`).
- 시험: 하위 once를 연 직후(그리기 전) 단독 once를 연다. 하위 pg는 예약을 시작한 뒤 이름 고르기 직전에 멈추고
  (`devHooks.childStartGate`), 같은 틱에 단독 pg를 연다. 결과는 once는 하위 하나, pg는 단독 pg-1과 하위 pg-2, 자리 수는 하위 탭
  수(2)와 같다.
- 대조:
  - R1 수정을 끄면 `once-2:-`가 생겨 실패했다.
  - R8 수정(이름 예약과 생긴 뒤 확정)을 끄면 하위 1개에 자리 2로 실패했다. 리뷰어가 재현한 유령 자리다.

## 2차 재리뷰 #684와 R9 보완 (새 범위)

재리뷰 두 번을 모두 써서 멈췄다. 남은 것은 R9 하나다 (R1·R8 해결). 사용자 결정 (2026-12-12, 터미널): 웹 화면이 다시 읽히면 옛
터미널이 남는 결함을 먼저 고치고 (03b6fcd, `docs/reviews/2026-12-12-page-reload.md`) 그다음 R9를 보완한다.

- R9 (P2) 2초 타이머가 정상으로 열린 하위의 자리를 돌려줄 수 있음: 타당.
  - 근거: `confirmChild`는 2초 안에 탭이 보이지 않으면 거절로 보고 `orch_failed`를 보냈다. 화면 반영이나 effect가 늦으면 정상 탭도
    실패가 되어 자리 수가 탭 수보다 적어졌다. 계획의 "시작한 예약은 시간으로 돌려주지 않는다"와도 어긋났다.
  - 수정:
    - 하위 열기의 `newGroupTab`에 예약 번호(`seat`)를 싣는다. 리듀서가 받으면 붙인 탭의 키, 거절하면(머리 없음·같은 이름) null을
      `seatResults`에 적는다.
    - effect가 그 결과로 `orch_opened` 또는 `orch_failed`를 한 번만 보내고(`seats`에서 뺄 수 있을 때만) 지운다(`seatsDone`).
      타이머, `confirmChild`, `pendingChildren`을 없앴다.
  - 함께 고침: 웹 화면이 다시 읽히면 옛 페이지의 자리 예약(시작한 것 포함)을 돌려준다 (`pty_page` → `Orchs::new_page`). 결과를
    알릴 페이지가 없어 자리만 남는다. 열린 하위 탭은 새 페이지가 복원한 뒤 `orch_sync`로 다시 센다.
- 시험:
  - 자체 테스트: 알리기를 2.5초 붙잡은(`devHooks.seatGate`) 채 하위를 하나 더 열고 풀면, 하위 탭 2개에 자리 2.
  - Rust 단위: `Orchs::new_page`가 시작한 예약까지 돌려주고, 그 예약으로는 탭을 붙이지 못한다.
- 대조: 2초 뒤 돌려주기를 다시 넣으면 `children=2 used=1`로 실패했다.
- 확인: cargo test 176개, tsc 통과. `orchestration` 단계 13개 검사 통과.
- 전체 자체 테스트: restart·corrupt·resume 시나리오 통과. main의 실패는 기준 커밋 비교 목록(배율, 채팅 패널, sessionFollow, Git Graph,
  projects 예외와 그 여파, 채팅 필터 넘침) 안에 있다. projects 여파로 orchestration 3개 검사와 lastExit의 "빈 화면의 기본 작업그룹"도
  실패했는데 (앞 단계가 남긴 탭), projects / groupKinds·sessionCli·cliChip·groupErrorClear·orchestration / lastExit을 따로 돌리면 모두
  통과했다 (36 / 65 / 11개).

## R9 보완 리뷰 #699 (새 범위, 사용자 직접 승인)

R9는 해결로 확인받았다. 보완에서 생긴 R10이 차단이다.

- R10 (P2) 받은 하위가 자리 확정 전에 닫히거나 단독으로 빠져도 늦게 `orch_opened`를 보냄: 타당.
  - 근거: 리듀서는 받은 열기의 탭 키를 `seatResults`에 적지만, 그 뒤의 `closeTabs`·`detachChildren`은 이 결과를 지우지 않았다. effect는
    적힌 키로 `orch_opened`를 보냈다. 닫힘 추적 effect는 본 적 없는 하위에는 `orch_closed`를 보내지 않으므로 자리가 남았다.
    알리기가 늦으면 `orch_closed`가 먼저, `orch_opened`가 나중에 가서 Rust `closed`가 아무 일도 하지 않고 `opened`가 자리를 되살렸다.
    머리는 남으므로 한도(예: 1)에서 정상 열기가 막힌다.
  - 수정:
    - `seatResults`에 머리(`parent`)와 탭 키를 함께 적는다. 알릴 때 그 하위가 아직 그 머리 밑에 있는지 다시 보고, 없으면 `orch_failed`.
    - 자리 알림(`orch_opened`·`orch_failed`·`orch_closed`·`orch_sync`)을 한 줄(`orchSend`, 앞 호출이 끝난 뒤 다음)로 보낸다.
      살아 있음을 본 그 자리에서 확정을 줄에 넣으므로, 그 뒤에 일어난 닫힘의 `orch_closed`는 늘 확정 뒤에 Rust에 닿는다.
  - 남는 점: `orch_reserve`와 `orch_count`는 줄 밖에서 부른다. 줄에 든 돌려줌이 아직 닿기 전이면 잠시 실제보다 많이 세어 열기를
    거절할 수 있다(적게 세지는 않는다). 보수 쪽이라 두었다.
- 시험 (자체 테스트 `orchestration`): 알리기를 붙잡은(`devHooks.seatGate`) 채 하위를 하나 더 열고, 그 하위를 ×로 닫은 뒤 푼다. 머리는
  남는다. 하위 1개에 자리 1.
- 대조: 살아 있음 확인을 빼면 `children=1 used=2`로 실패했다. 이어지는 "자리 확정이 늦어도" 검사도 유령 자리 때문에 한도에 걸려 실패했다.
- 확인: tsc 통과. `orchestration` 단계 14개 검사 통과.

## 1차 재리뷰 #701

R10은 해결로 확인받았다. 줄 보완에서 생긴 R11이 차단이다.

- R11 (P2) 알림 줄이 Workspace 인스턴스마다 있어 프로젝트를 뺐다 다시 넣으면 옛 줄과 새 줄이 따로 돎: 타당.
  - 근거: 줄은 `useRef`였다. 프로젝트를 빼면 App이 Workspace를 내리고, 다시 넣으면 새로 만든다. 옛 줄에 남은 `orch_closed(O, pg-1)`가
    새 줄의 `orch_sync`·`orch_opened(pg-1)`보다 늦게 닿으면, Rust `closed`는 화면 구분 없이 같은 키를 지우므로 새로 연 pg-1의 자리가
    사라졌다. 실제보다 적게 세어 한도를 넘는 열기를 허용한다. 저장 줄(`fileQueues`)이 같은 까닭으로 이미 모듈 전역이다.
  - 수정: 줄을 모듈 전역의 프로젝트별 줄(`orchQueues`, `orchInOrder`)로 옮겼다. 옛 인스턴스가 넣은 알림이 늘 새 인스턴스의 알림보다
    먼저 닿는다.
- 시험 (자체 테스트 `orchestration`): 다른 프로젝트에서 머리와 하위 pg-1을 연다. 알림 줄을 붙잡고(`devHooks.orchSendGate`, 그때 넣은
  알림만) pg-1을 닫은 뒤 프로젝트를 뺀다. 다시 넣어 pg-1을 새로 열고 줄을 푼다. 결과 `removed=true pg-1 children=1 used=1`.
  - 처음 쓴 시험은 빼기의 확인 창(네이티브)에 막혀 프로젝트가 빠지지 않은 채 통과했다. 확인을 자동으로 받게 하고, 빠졌는지도 검사에 넣었다.
- 대조: 줄을 인스턴스마다 따로 두게 되돌리면 `removed=true pg-1 children=1 used=0`으로 실패했다. 리뷰어가 재현한 결과다.
- 확인: tsc 통과. `orchestration` 단계 15개 검사 통과.
