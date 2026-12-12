# 자체 테스트 창이 앞으로 나와 입력을 가져감

사용자 보고 (2026-12-12): 테스트할 때마다 테스트 창이 맨 앞에 떠서 글자를 치다가 입력이 테스트 창으로 가고, 테스트에도 영향을 줄
수 있다. 사용자 지시: "테스트 창을 먼저 고쳐" (오케스트레이션 4단계 리뷰 요청 전에).

## 원인

- `scripts/selftest.sh`가 띄운 개발 빌드는 macOS가 앞으로 가져온다. tao는 앱이 뜰 때 `activateIgnoringOtherApps(YES)`와, 보이는 창마다
  `makeKeyAndOrderFront`를 한다 (`tao/src/platform_impl/macos/app_state.rs` launched, window_activation_hack).
- 테스트 중에도 새 창(폰 화면 시험 등)·대화상자를 열 때마다 다시 앞으로 나왔다. 짧은 실행 한 번에 약 21초 앞에 있었다.

## 수정 (자체 테스트에서만. 평소 앱은 그대로)

- 앱: `DDAK_SELFTEST`이면 `activate_ignoring_other_apps(false)`. 창 설정에 `focus: false` (selftest.sh가 덧붙이는 창 설정).
- 그래도 앞으로 나오므로: `selftest.sh`가 테스트를 시작할 때 앞에 있던 앱의 pid를 `DDAK_SELFTEST_FRONT`로 넘기고, 앱은 0.1초마다
  자기가 앞에 있으면 `yieldActivationToApplication` 뒤 그 앱을 `activateWithOptions`로 앞으로 돌려준다 (`objc2-app-kit`
  `NSRunningApplication`, `libc` 기능 추가).
  - 처음 시도한 `NSApp.deactivate()`는 앞으로 돌려줄 앱을 정하지 않아 오히려 더 오래 앞에 있었다 (약 21초).
- 앞에 나오지 않으면 테스트 창이 다른 앱 창에 가려진다. 그러면 WebKit이 페이지를 숨김(`visibilityState hidden`)으로 보고
  `requestAnimationFrame`을 멈춰, 그리기에 기대는 시험(트리 화살표 회전, WebGL 전환 뒤 그리기, 많은 터미널, 세션 추가)이 멈췄다.
  `backgroundThrottling: disabled`로는 막지 못했다. 자체 테스트의 웹뷰마다(`on_webview_ready`) WKWebView의 가림 감지를 끈다
  (`_setWindowOcclusionDetectionEnabled:`, WebKit SPI. `respondsToSelector`로 있을 때만).
- 창 포커스에 기대는 시험은 이미 `focus`·`blur` 이벤트와 `selftest_set_focused`로 포커스를 흉내 내서 바꾸지 않았다.

## 확인

- 0.5초마다 맨 앞 앱을 기록: 짧은 실행에서 1번(뜨는 순간, 0.25초 이하), 첫 전체 실행(가림 감지를 끄기 전)에서 2번, 가림 감지를 끈 뒤
  전체 실행(약 14분, 1611번 기록)에서 0번. 나머지는 쓰던 앱(ddak·브라우저 등).
- 가림 감지를 끄기 전 전체 실행에서 새로 실패한 그리기 시험(tree·webglLoss·manyTerminals·addSession)은 끈 뒤 모두 통과.
- 함께 고침 (4단계): 사이드바 작업그룹 줄이 `tree-row` 클래스를 같이 써서 파일 행을 세는 시험(`작업그룹 추가: 트리 루트가 바뀔 때
  이전 폴더 항목이 남지 않음`)이 작업그룹 줄을 파일 행으로 셌다. 작업그룹 줄은 `group-row` 클래스만 쓴다.

## 코드 리뷰 #719

- R3 (P2) `yieldActivationToApplication`은 macOS 14부터인데 확인 없이 부름 (지원 하한 11.0): 타당. `respondsToSelector`로 있을 때만
  협력 활성화, 없으면 `activateWithOptions(ActivateIgnoringOtherApps)`만. 이 Mac(macOS 27)에서는 14 이전 경로를 실행해 보지 못했다.
- R4 (P2) 시작 때의 앱만 돌려줘, 테스트 도중 사용자가 옮겨 간 앱 대신 처음 앱을 앞으로 가져옴: 타당. 0.1초마다 테스트 앱이 앞이 아니면
  `NSWorkspace.frontmostApplication`을 돌려줄 앱으로 기억한다 (테스트 앱 자신은 고르지 않는다, `return_target`). 처음 값은
  `DDAK_SELFTEST_FRONT`. 시험: Rust 단위 `selftest_return_target_follows_user` (A → B로 옮기면 B, 자신·모름이면 그대로). 실제로 앞
  앱을 바꾸는 시험은 하지 않았다 (자체 테스트가 사용자의 포커스를 옮기게 되므로).
- Q1 정책: 처음부터 앞 앱을 모르고 그 뒤로도 테스트 앱이 아닌 앱이 앞에 온 적이 없으면 돌려주지 않는다. 돌려줄 앱이 끝났으면 그때는
  돌려주지 않고, 다른 앱이 앞에 오면 그 앱으로 바뀐다. 돌려줄 때마다 stderr에 `selftest: 테스트 앱이 앞으로 나와 pid …에 돌려줌`을
  남긴다 (selftest.sh 기록의 BEGIN~끝 사이에 든다). 0.5초 표본은 짧은 전환을 놓칠 수 있어 "표본 0번"을 "입력 전환 없음"과 같다고 하지
  않는다. 리뷰 대응 뒤 실행(groupWorktree·groupListUnit·orchestration)의 기록에는 돌려줌 줄이 없었다: 0.1초마다 보는 시점에 테스트 앱이
  앞에 있어 돌려주기를 요청한 적이 없다는 뜻이다 (그 사이의 짧은 활성화는 놓칠 수 있고, 줄은 돌려주기를 요청했다는 기록이지 돌아간
  것을 확인한 기록이 아니다. 재리뷰 R7).
