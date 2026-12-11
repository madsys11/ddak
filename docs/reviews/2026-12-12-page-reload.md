# 웹 화면이 다시 읽히면 옛 터미널이 남는 결함

## 증상 (2026-12-11)

- ddak 프로젝트의 dev 창이 20:00에 새로 떴는데, 07:29부터 돌던 옛 dev(같은 대화를 이어 쓰는 claude)가 끝나지 않고 화면 밖에서
  계속 돌았다. reviewer도 20:14에 새로 뜬 뒤 옛 것이 남았다.
- 옛 세션도 같은 창 키라 채팅 이름이 같아 (`origin/dev-2`) 채팅 알림을 받았다. 그래서 화면에 없는 옛 dev가 오케스트레이션
  2단계를 진행했다 (#678~#685). 새 dev도 같은 파일을 고쳐 두 세션의 편집이 섞였다.
- 00:00에는 realbilliards-battle의 세션 6개가 새로 떴고, 옛 6개가 남았다.
- 채팅에 다시 시작 기록이 없고 ddak 앱 프로세스도 그대로였다. 저장된 화면 상태에는 창이 하나씩뿐이었다.

## 원인

- 프론트가 터미널을 닫는 길(`Terminal.tsx` 정리 → `pty_kill`)은 세션 전체를 끝낸다 (`pty.rs` close·terminate). 컴포넌트를 다시
  만든 것이라면 옛 프로세스가 끝났어야 한다.
- 남았다는 것은 정리 코드가 돌지 않았다는 뜻이다. Tauri(`tauri-runtime-wry` 2.12.3)는 WebKit 내용 프로세스가 끝나면 웹 화면을
  다시 읽는다 (`with_on_web_content_process_terminate_handler` 기본 처리: `webview.reload()`). 그러면 JS 상태가 정리 없이 사라지고,
  Rust의 터미널은 그대로 둔 채 새 화면이 저장된 상태로 세션을 새로 띄운다. 프로젝트 화면은 보일 때 터미널을 띄우므로,
  realbilliards-battle은 화면이 다시 읽힌 뒤 처음 그 프로젝트를 열었을 때(00:00) 겹쳤다.
- 확인하지 못한 것: 20:00에 내용 프로세스가 실제로 끝났다는 기록. `log show`가 이 환경에서 아무것도 돌려주지 않았고,
  DiagnosticReports에도 그때의 보고가 없다. 그래서 다시 읽힌 것은 증상으로 판단했다.

## 고침

- 페이지가 읽힐 때마다 새 ID를 정한다 (`src/page.ts`). 터미널을 띄울 때 함께 보내 Rust가 세션에 적는다 (`pty_spawn` page).
- 페이지가 뜨면, 터미널을 띄우기 전에 `pty_page(page)`를 부른다 (`main.tsx`). Rust는 지금 페이지를 바꾸고, 다른 페이지나 페이지를
  모르는 터미널을 일반 닫기(close)로 끝낸다. 열린 선택 창도 `pty_gone`으로 닫는다.
- 앱을 새로 켠 경우에는 닫을 것이 없다. 다시 읽힌 경우 닫힌 세션은 새 화면이 이어서 하기로 다시 띄운다.

## 확인

- Rust 단위 `new_page_closes_terminals_of_old_pages`: 옛 페이지와 페이지를 모르는 터미널은 프로세스까지 끝나고, 새 페이지의 것은
  그대로이며, 같은 페이지를 다시 알려도 닫지 않는다.
- 자체 테스트 `pageReload`: 다른 페이지 ID로 터미널을 띄우고 `pty_page`를 다시 부르면 그 하나만 닫히고 프로세스도 없다. 첫
  터미널은 그대로 명령을 받는다.
- 대조: 닫기를 빼면 두 시험이 모두 실패했다 (자체 테스트는 `ended=false after=true`).
- cargo test 172개, tsc, `selftest-changed --check` 통과.
- 전체 자체 테스트: restart·corrupt·resume 시나리오 통과. main의 실패는 세션 CLI 3단계 때 기준 커밋과 비교한 목록 안에 있다
  (폰 이름, 배율, 검색 다시 열기·×, 채팅 패널, sessionFollow 예외, Git Graph, projects 예외와 그 여파(groupKinds 메뉴 키보드,
  sessionCli, cliChip, groupErrorClear), 채팅 필터 넘침, lastExit 예외). 이번에는 `terminalContrast` 시간 초과 없이 끝까지 돌았다.

## 코드 리뷰 #691

- R1 (P2) `pty_page`가 옛 프로세스가 끝나기 전에 돌아옴: 타당.
  - 근거: `close`는 끝내기(`terminate`, SIGHUP 뒤 유예와 SIGKILL 뒤 최대 3초)를 따로 된 스레드에서 돌린다. 그래서 `pty_page`는
    바로 돌아오고 `main.tsx`가 화면을 그렸다. 세션 다시 시작이 `pty_wait_closed`를 기다리는 것과 같은 이유로, SIGHUP을 받고
    늦게 끝나는 옛 CLI가 대화를 쥔 동안 같은 대화로 새 CLI가 뜰 수 있었다. 처음 시험들은 부른 뒤 따로 기다려서 이것을 가렸다.
  - 수정:
    - `pty_page`(비동기)는 옛 터미널을 닫은 뒤, 닫는 중인 터미널이 다 끝날 때까지 기다린다 (`wait_all_closed`, 8초).
      `{ closed, ended }`를 돌려준다.
    - `main.tsx`의 `settlePage`: `ended`가 false면 화면을 그리지 않고 알림과 "다시 해 보기"를 보인다 (다시 기다림).
  - 리뷰어가 적은 미확정 사항도 막았다: 지금 페이지가 아닌 페이지 ID로 온 띄우기는 `open`이 거절한다 (늦게 온 옛 페이지 IPC).
- 시험:
  - Rust 단위: SIGHUP 뒤 0.2초에 끝나는 터미널로, 닫은 직후 닫는 중에 남아 있고 `wait_all_closed`가 끝까지 기다림.
    옛 페이지 ID의 띄우기는 거절.
  - 자체 테스트 `pageReload`: SIGHUP 뒤 1초에 끝나는 페이지 없는 터미널을 띄우고, `pty_page`가 돌아온 바로 그때
    `pty_wait_closed(0)`이 true인지 본다 (따로 기다리지 않음). 옛 페이지 ID의 띄우기 거절도 본다.
  - 대조: 기다림과 거절을 빼면 `gone=false`, `stale=spawned`로 실패했다.
  - 끝나지 않을 때의 알림 화면은 앱 시험이 없다 (SIGKILL 뒤에도 남는 프로세스를 만들 수 없다).
- 확인: cargo test 172개(대조 뒤 다시 빌드), tsc 통과. `pageReload` 통과.

## 1차 재리뷰 #693

- R1 (P2) 남은 부분: `pty_page` 부르기가 실패하면 `{ ended: true }`로 보고 화면을 그렸다. 타당.
  - 수정: `settlePage`를 `src/page.ts`로 옮겼다. 부르기가 실패해도 (끝났는지 확인하지 못함) 끝나지 않은 것과 같이 알림과 다시
    해 보기를 보이고, 끝났다고 확인할 때까지 돌아오지 않는다.
  - 시험: 자체 테스트 `pageReload`의 단위 검사. 부르기를 바꿔 끼워 실패 → 끝나지 않음 → 끝남 순서로 답하게 하면, 앞의 둘에서는
    알림이 보이고 돌아오지 않으며 세 번째에 돌아온다. 대조: 실패를 끝남으로 보게 되돌리면 `error=false`로 실패했다.
- R2 (P2, 새 범위) 확인과 등록 사이에 페이지가 바뀌면 옛 페이지 터미널을 놓침: 타당.
  - 근거: `open`이 페이지 잠금을 확인하는 그 문장에서 놓고 띄운 뒤 등록했다. `pty_page`는 따로 된 작업에서 페이지를 바꾸고
    목록을 모으므로, 그 사이에 바뀌면 아직 목록에 없는 터미널을 놓쳤다.
  - 수정: 페이지를 `RwLock`으로 바꿨다. 띄우기는 읽기로 잡은 채 확인·띄우기·등록을 하고, `new_page`는 쓰기로 잡고 바꾼 뒤
    모은다 (`ending`과 같은 방식).
  - 시험: Rust 단위 `new_page_waits_for_spawns_in_flight`. 시험용 지연(`OPEN_DELAY_MS`)으로 띄우기가 확인 뒤 등록 전에 멈춘 사이에
    `new_page`를 부르면, 그 터미널을 모아 닫는다. 대조: 확인 뒤 바로 잠금을 놓게 되돌리면 실패했다.
- 확인: cargo test 173개, tsc, `git diff --check` 통과. `pageReload`(검사 2개) 통과.
- 2차 재리뷰 #695: R1·R2 해결, 차단 없음.
