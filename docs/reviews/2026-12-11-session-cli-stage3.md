# 세션 CLI 3단계: 이름 줄의 CLI 칩 (구현)

계획: `docs/session-cli-plan.md` "3단계: 이름 줄에서 CLI 바꾸기". 시안 https://claude.ai/artifact/MgDL6hySG5j6y95rJaB3G9,
사용자 결정 #667 (칩은 늘 보이기, 읽기 전용 세션은 claude를 고를 수 없게). 계획 리뷰 #671 (차단 없음, 기록은
`2026-12-11-session-cli-plan.md` "3단계 계획").

## 구현

- `workspaceState.ts`
  - `PaneSession.fresh`: 저장·검사(`isSession`)에 넣었다.
  - `switchedSession`: 새 틀 인자, 추가 인자 지움, ⇧↩ 틀 값, `resumed: false`. claude는 새 `cur`, codex는 새 세대 표시이고
    `cur`·`curAt`을 지운다.
  - `followSession`: `fresh`면 같은 ID 분기보다 먼저 지운다.
  - `restartReleasedBy`: 잠금 풀기 판단.
- `Workspace.tsx`
  - 동작 `switchCli`. `chooseConvo`도 `fresh`를 지운다.
  - `resolveLaunch` claude: `fresh`이고 `claude_convo(cur).exists`가 false면 `Launch.fresh`.
  - 다시 시작 잠금: `restartBusy`를 Map(창 → 기다리는 창 실행 번호)으로 바꿨다. 넘긴 뒤에는 새 세대의 `onPty`/`onSpawnError`에서
    `releaseRestart`로 풀고, 닫힌 창은 effect에서 지운다. 넘기기 전 실패·취소는 `finally`에서 푼다.
  - `restartPane(…, { switchTo })`: 확인 문구(추가 인자 수 포함), 틀은 `groups_templates`를 한 번 읽어 둔다.
  - `codexResolve`를 띄우기와 툴팁이 함께 쓰도록 뺐다.
  - 툴팁 `showCliTip`: 5초 보관, 서명(cli, cur, codexMark, 터미널 key)이 바뀌면 버린다. 늦은 결과도 서명으로 버린다.
  - 칩·메뉴(`ContextMenu`). "기본값은 작업그룹 설정…"은 `ddak-edit-groups` 창 이벤트로 `App.tsx`의 설정 창을 연다.
- `App.css`(토큰만), `i18n` en·ko, `docs/spec.md` (이름 줄 CLI 칩, 세션 다시 시작의 잠금).
- 시험용 연결: `devHooks.restartPane`, `devHooks.afterRestartHandoff` (넘긴 바로 뒤 그리기 전에 같은 창의 다른 다시 시작).

## 확인

- 자체 테스트 `cliChip` 16개 검사 통과. 단위(바꾼 세션, 같은 ID의 fresh 지움, 잠금 풀기)와 앱:
  - 칩 표시(직접 입력 없음)
  - 읽기 전용 메뉴·같은 CLI
  - 확인과 취소
  - 툴팁(codex resume·5초 보관·ask는 선택 요청 없음, claude 모델, 바꾼 뒤 옛 결과 버림)
  - codex→claude 새 시작
  - 다시 켜기(기록 없음 `--session-id <cur>` / 있음 `--resume <cur>` + 모델)
  - 훅의 fresh 지움
  - claude→codex→claude→codex 새 세대
  - codex 바꾼 뒤 다시 켜기
  - 잠금(넘긴 직후 업데이트 재시작을 넣어도 한 번만)
- 띄운 횟수는 뜬 프로세스가 파일에 남긴 줄로 센다. `spawnCommand`는 StrictMode가 띄우기 전에 거두는 터미널에도 불려
  처음에 2로 셌다.
- 다시 켜기 검사는 새 터미널이 실제로 뜬 뒤의 인자를 읽는다. 처음에는 앞 터미널 화면을 읽어 수정을 꺼도 통과했다.
- 대조 (수정을 끄고 돌림):
  - `followSession` 순서를 되돌리면 단위·훅 검사 2개가 실패했다.
  - 읽기 전용 막기를 빼면 메뉴 검사가 실패했다.
  - 잠금을 예전처럼 `finally`에서 풀면 잠금 검사가 실패했다 (두 번째 다시 시작이 들어감, injected 2).
  - `resolveLaunch`의 fresh 처리를 빼면 다시 켜기 검사가 실패했다 (`--resume <cur>`).
- tsc 통과, `git diff --check` 통과, `selftest-changed --check` 통과. Rust는 바꾸지 않았다.
- 전체 자체 테스트:
  - main은 `terminalContrast` 300초 시간 초과로 멈췄다. 그 전의 실패는 변경 전부터 있던 것이다 (트리 화살표, 폰 이름, 폰 채팅·필터, 배율).
  - restart·corrupt·resume 시나리오는 통과했다.
  - 멈춘 뒤의 단계를 따로 돌렸고, 같은 단계를 변경을 잠시 뺀 기준 6343a82에서도 돌려 비교했다. 실패 목록이 같다:
    검색 ⌘F, 아틀라스·WebGL, 채팅 패널, sessionFollow 예외, Git Graph 첫 검사, projects 예외와 그 여파(groupKinds 메뉴 키보드,
    sessionCli, groupErrorClear), 채팅 필터 넘침, lastExit 예외.
  - 다른 점 1: 이 변경에서만 `cliChip`이 projects 여파로 실패했다 (기준에는 이 단계가 없다).
  - 다른 점 2: Git Graph 둘째 검사가 한 번 실패했다. `gitGraph`만 두 번 돌리니 둘 다 통과했다.
  - projects·groupKinds·sessionCli·cliChip·groupErrorClear·lastExit은 따로 돌리면 모두 통과했다.

## 코드 리뷰 #673

- R1 (P2) 떠 있는 툴팁에 옛 대화의 모델이 남음: 타당.
  - 근거: `cliTip`에 서명이 없었다. 늦은 결과만 서명으로 걸렀고, 이미 보이는 값은 창만 맞으면 그렸다.
  - 수정:
    - `cliTip`에 읽은 때의 서명(`sig`)을 두고, 그릴 때 지금 서명과 같을 때만 보인다.
    - 서명이 바뀌면 effect가 다시 읽는다. 창이 없어지거나 잘 아는 CLI가 아니면 닫는다.
    - 늦은 결과는 서명이 같을 때만 넣는다.
  - 시험: 마우스를 올린 채 같은 claude 창에 `session-id`로 새 대화를 알리면 툴팁이 새 대화의 모델로 바뀐다.
- R2 (P3) 기다리는 동안 창이 닫히면 잠금이 다시 생김: 타당.
  - 근거: 대기 뒤 프로젝트가 열려 있는지만 봤다. 닫힘 effect가 지운 뒤 대기가 끝나면, 없는 창으로 dispatch하고 새 잠금을 넣었다.
  - 수정: 대기 뒤 창이 아직 탭에 있는지 보고, 없으면 띄우지 않고 실패로 알린다. 넘기지 않았으므로 `finally`가 잠금을 푼다.
  - 시험: 대기를 붙잡은 채 창을 닫고 대기를 끝내면 창이 없고 잠금도 없다. 시험용 `devHooks.restartLocks`를 추가했다.
- 대조: 두 수정을 끄면 새 검사 2개가 실패했다. 툴팁은 `claude-haiku-5-5 → claude-haiku-5-5`, 잠금은 `[4]`가 남았다.
- 확인:
  - tsc, `git diff --check` 통과.
  - `cliChip` 18개 검사 통과.
  - `sessionRestart`·`sessionCli`·`cliChip`을 함께 돌려 45개 검사 통과.
- 1차 재리뷰 #675: R1·R2 해결. 차단 지적 없음.
