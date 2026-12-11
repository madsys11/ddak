# 세션 CLI 1단계 구현 (2026-12-11)

계획: `docs/session-cli-plan.md` 1단계 (claude·codex 틀과 모델 유지). 0단계 실험: `docs/reviews/2026-12-11-session-cli-stage0.md`.

## 바꾼 것

- `groups.rs`: 세션의 `cli`(claude | codex). `cli_template`(claude는 dev 인자, codex는 읽기 전용이면 reviewer·아니면 artist
  인자)으로 `expand`가 명령·처음·이어서 하기 인자를 만들고, 파일의 `args`는 추가 인자로 붙인다. 기본 설정은 `cli`로 적는다.
  `cli`와 `command`·`resume`을 함께 적음, 모르는 `cli`, 읽기 전용 claude는 `badCli`. 예전 파일과 저장된 창은 틀과 같으면
  (같은 추가 인자가 처음·이어서 하기 둘 다에 붙은 것 포함) 읽을 때 `cli`로 알아본다 (`cli_of`, `upgrade`·`upgrade_saved`).
  이전 기본 인자 바꾸기(`claude_upgrade`·`codex_upgrade`)는 틀 함수에서 만든다.
- `convo.rs` (새 파일): 기록 읽기와 codex 대화 찾기.
  - `claude_model`: 끝에서부터 assistant 줄의 `message.model`·`effort`, `/model` 명령 줄의 인자 (모델은 나중 것).
  - `codex_model`: `turn_context`와 `thread_settings_applied` 중 나중 줄.
  - `resolve_codex`: 근거 A(지금 세대 창 표시 파일 중 만든 시각이 가장 늦은 것)·B(`cur`·`curAt`) 중 늦은 쪽, 설명되지 않는
    기록이 있으면 묻기, 근거가 없으면 새로 시작, 기록 폴더를 읽지 못하면 오류와 함께 묻기.
  - 명령: `codex_resolve`, `codex_model_of`, `claude_convo`. 자체 테스트는 `DDAK_HOME` 아래 기록을 본다.
- `prompts.rs`: 터미널 없는 창 선택 요청(`pane_ask_open`·`pane_ask_close`). 같은 목록·id 공간, `answer`는 요청 종류로 나뉘어
  `pane-ask-answer` 이벤트로 그 창에 알린다.
- 프론트:
  - `workspaceState.ts`: `newPaneSession`(codex면 `codexMark`·`codexSince`), `commandOf(session, launch)`(정한 대화·모델 인자,
    새로 시작, codex 역할 글 끝의 창 표시 `ddak pane: <sid>.<세대>`), `followSession`이 `curAt`도 둔다.
  - `Workspace.tsx`: 잘 아는 CLI의 복원 창은 터미널 세대마다 띄우기 전에 정한다 (`launches`). 정하는 중·묻는 중에는 안내와
    목록, 고르면 그 대화(`chooseConvo`: `cur`·`curAt`) 또는 새 세대 표시로 저장한다. 창이 닫히거나 화면이 내려가면 요청도 닫는다.
  - `Terminal.tsx`: 자체 테스트가 띄울 명령을 바꿔 끼우는 `devHooks.spawnCommand`.
- 계획과 다른 점: 창 표시 글은 계획의 예시(`ddak 창:`) 대신 영어 `ddak pane:`으로 했다 (역할 글이 영어라서).

## 확인

- cargo test 167개 통과. 새 시험: `groups::cli_templates`(기본 설정·추가 인자·`badCli`·예전 파일 알아보기),
  `convo::{iso_times, claude_last_model, codex_finding, codex_cases, codex_last_model}`(A·B·늦은 쪽, 다른 창이 옛 대화를 이어 씀,
  Q가 `/new`로 옮긴 뒤 이 창이 C를 이어 씀, 새 창 근거 없음·기록 있음/없음, 같은 초의 옛 세대, 예전 창 cur 있음/없음, 예전 날짜
  파일 이어 쓰기, 읽기 실패, 큰 기록의 조각 경계), `prompts::pane_asks`.
- 자체 테스트 `sessionCli`: 단위(창 표시, 모델 인자, 새로 시작, `curAt`), Rust 명령(기록 없음 → 새로 시작), 설정의 `cli` 틀, 처음
  인자와 창 표시, claude 복원의 모델·effort, 묻는 창(터미널 없음, 채팅 요청)과 채팅에서 답하기, 새로 시작·모델 없는 이어서 하기,
  창에서 새 대화 고르기(새 세대·cur 지움), 묻는 중 창 닫기.
- 대조: 모델 인자·창 표시·창 닫을 때 요청 닫기를 끄면 해당 검사 6개가 실패. Rust: A를 수정 시각으로 고르고 다른 창의 대화를
  빼지 않으면 `codex_finding` 실패.
- 전체 자체 테스트: restart·corrupt·resume-save·resume-check 시나리오 통과. main은 화면 그리기에 기대는 단계만 실패했다: 트리
  화살표 회전, 폰 이름, 폰 채팅·채팅 필터의 맨 아래로 가기, 배율, terminalContrast 시간 초과. 트리·폰 채팅·채팅 필터 세 단계는
  변경을 stash한 기준 코드에서도 똑같이 실패했다 (따로 돌림). 배율·폰 이름·terminalContrast는 앞선 기록(2026-12-11-group-kinds.md)
  에서 기준 코드도 같았다.

## 코드 리뷰 (#636)

- **R1 (P2): 타당.** `setLaunch`가 `launchesRef`를 바로 바꾸지 않아, 같은 틱에 온 두 답이 둘 다 묻는 중으로 보였다. 모델 조회도 key만
  봐서 늦게 끝난 앞 답이 띄우는 대화를 덮었다. Rust도 여러 답을 받았다.
  - 수정: 모든 바꾸기가 `launchesRef`를 먼저 바꾼다(`putLaunches`). 답을 받으면 바로 `pending`(choice)으로 바꾸고, 모델을 읽어 온 뒤
    그 choice가 지금 것일 때만 띄운다. Rust `ask_answer`는 첫 답만 받고 그 뒤는 `busy`.
  - 시험: 같은 틱에 창의 두 단추 + 채팅 답, 모델 조회는 앞 답이 늦게 끝남 → 띄운 대화 = 저장한 대화 = 첫 답. 대조(답할 때 ref를 바로
    바꾸지 않음): 띄운 A, 저장 B로 실패. Rust `pane_asks`에 두 번째 답 `busy`.
- **R2 (P2): 타당.** 요청 id를 `pane_ask_open`의 응답으로 받기 전에는 묻는 상태에 id가 없어, 그 사이 온 폰의 답을 놓쳤다.
  - 수정: id를 프론트가 정해(16진수 32자) 묻는 상태에 먼저 두고 `pane_ask_open`에 넘긴다. Rust는 모양과 겹침을 검사한다.
  - 시험: 올린 응답을 2초 늦추고(`devHooks.paneAskOpenDelay`) 그 사이 채팅으로 답 → 그 대화로 띄움. Rust: 모양이 틀린 id·겹치는 id 거절.
- **R3 (P2): 타당.** 다른 창의 지금 대화를 이 창의 날짜 범위로 정했다.
  - 수정: `pick`이 창마다 자기 `codexSince`로 날짜 범위를 정한다.
  - 시험: `other_pane_uses_its_own_range` (Q는 11월, P는 12월, P가 C를 이어 씀 → 묻기). 대조(이 창의 범위): 실패.
- **R4 (P2): 타당.** 첫 줄이 깨진 기록을 기록 없음으로 보아 새로 시작할 수 있었다.
  - 수정: 이름이 기록 파일인데 첫 줄이 `session_meta`가 아니면 오류(묻기). 아직 빈 파일만 건너뛴다(만드는 중).
  - 시험: `broken_record_asks` (빈 파일은 새로 시작, 깨진 첫 줄은 오류와 함께 묻기). 대조(Ok(None)): 실패.
- **R5 (P2): 타당.** 추가 인자의 `-m`과 보충한 `-m`이 겹쳐 codex가 끝났다 (리뷰어가 설치된 codex로 확인).
  - 수정: 이어서 하기 인자에 모델(`-m`·`--model`, `=` 형태 포함)이나 effort(claude `--effort`, codex `model_reasoning_effort=`)가 있으면
    그 값은 보충하지 않는다 (설정에 적은 것이 이긴다).
  - 시험: `modelArgs` 단위 네 경우.
- 확인: cargo test 169개, tsc, `sessionCli` 14개 검사 통과.

## 1차 재리뷰 (#638)

R1~R4 해결. R5는 붙임형(`-mold-model`)을 놓쳐 아직 차단, 그리고 모델 충돌 정책을 사용자가 정해야 한다는 지적.

- **R5 (P2): 타당.** `has`가 정확한 이름과 `이름=`만 보았다. 리뷰어가 설치된 codex로 `-mold-model` + `-m chosen` 조합이 exit 2임을 확인했다.
- **정책:** 사용자에게 물었고(#639) 1번 "대화 기록 우선"으로 정했다(#640).
  - 수정: `modelArgs` 대신 `withModel`. 기록에 모델·effort가 있으면 설정의 같은 옵션을 이어서 하기 인자에서 모든 형식으로 빼고 붙인다
    (codex `-m X`·`-mX`·`--model X`·`--model=X`, `-c`/`--config`의 `model_reasoning_effort=`와 `-cX`·`--config=X`, claude `--model`·
    `--effort`의 두 형식). `-c`·`--config`는 값과 짝으로 넘겨 값을 옵션으로 잘못 보지 않는다. 기록에 값이 없으면 설정 그대로.
  - 시험: `withModel` 단위 다섯 경우 (codex 모델 네 형식, effort 네 형식과 다른 `-c`는 남김, 기록에 effort만 있으면 설정의 모델 남김,
    claude 두 형식, claude effort만).

## 2차 재리뷰 (#642)

R1~R5 모두 해결, 차단 없음. 마지막 확인: cargo test 169개, restart·corrupt·resume 시나리오 통과. main의 관련 단계 중 폰 채팅 스크롤과
sessionFollow(`/session` 404 시간 초과)만 실패했고, 둘 다 변경을 stash한 기준 코드에서도 똑같이 실패했다.
