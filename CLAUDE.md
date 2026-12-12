# ddak

딱 필요한 것만 담은 개인용 AI 작업 도구 (Tauri 2 + React/TypeScript + Rust).

작업 전 `docs/spec.md`를 먼저 읽을 것. 스펙과 결정 사항, 미결정 사항이 정리되어 있다.
결정이 바뀌거나 새로 정해지면 `docs/spec.md`를 갱신한다.
스펙에는 최종 결정과 현재 동작만 둔다. 날짜별 진행 기록·검토 과정·버린 대안은 쓰지 않는다
(변천은 git 기록과 `docs/reviews/`에 있다). 바뀐 결정은 덧붙이지 말고 그 자리를 고친다.

## 규칙

- 화면에 보이는 문구는 직접 쓰지 말고 `src/i18n/en.ts`에 키를 추가한 뒤 `useT()`로 쓴다.
  다른 언어 사전(`ko.ts` 등)에도 같은 키를 넣는다 (빠지면 타입 검사가 실패한다).
- 코드 주석과 `docs/` 문서는 한국어로 쓴다 (앱 문구의 기본 언어는 영어지만 별개).
- 색은 CSS에 직접 쓰지 말고 `src/themes.ts`의 토큰(`--bg` 등)을 쓴다. 새 토큰은 모든 테마에 넣는다.

## 테스트

- Rust 단위 테스트: `cd src-tauri && cargo test`
  (느린 테스트는 `#[ignore]`: `cargo test -- --ignored`. 대소문자 구분 볼륨 rename 등 파일 시스템 동작을 바꿀 때 돌린다)
- 앱 자체 테스트: `scripts/selftest.sh` — 실제 앱을 띄워 `src/selftest.ts` 시나리오를 돌리고
  결과를 출력한 뒤 종료한다 (통과 시 종료 코드 0). 기능을 추가하면 시나리오도 추가한다.
  이 환경에서는 화면 캡처가 안 되므로 UI 확인은 이 방식으로 한다.
  테스트 앱은 다른 앱을 쓰는 중이면 앞으로 나오지 않고(앞으로 나오면 곧바로 원래 앱에 돌려준다), 가려져도 계속 그린다
  (`src-tauri/src/lib.rs` 자체 테스트 부분, `docs/reviews/2026-12-12-selftest-focus.md`). 창 포커스는 시험이 흉내 낸다.
  앱을 다시 켜야 확인되는 것(저장된 상태 불러오기 등)은 `selftest.sh`의 시나리오(`main`, `restart`, `corrupt`)로
  나눠 앱을 따로 띄운다. 시나리오마다 앱 데이터 폴더(`DDAK_DATA_DIR`)를 따로 준비한다.
- 고치는 동안에는 바뀐 파일에 맞는 검사만 돌린다: `node scripts/selftest-changed.mjs`
  (`scripts/selftest-plan.json`의 표로 단계·시나리오를 고르고, TS가 바뀌면 tsc, `src-tauri`가 바뀌면 cargo test도 돈다.
  `--plan`은 고른 결과만 보인다. 표에 없는 파일이나 여러 곳이 쓰는 파일이 바뀌면 전체가 돈다).
  단계를 직접 고르려면 `SELFTEST_SCENARIOS=main SELFTEST_ONLY="addSession" scripts/selftest.sh`
  (기본 단계 `projectStart`·`terminalReady`와, 고른 단계가 기대는 앞 단계도 함께 돈다).
  리뷰를 요청하기 전에는 바뀐 파일에 맞는 단계(`selftest-changed`가 고른 것)를 돌린다. 전체 `scripts/selftest.sh`는 여러 기능에
  걸친 변경이나, 커밋할 단계 묶음(계획의 한 단계 등)을 마칠 때 리뷰 전에 한 번 돌린다. 단계마다 걸린 시간이 `INFO  단계`로 나온다.
- 테스트를 추가하면 수정을 잠시 끄고 돌려서 그 테스트가 실제로 실패하는지 확인한다 (그 단계만 돌리면 된다).
  새 단계는 혼자 돌려 보고, 앞 단계에 기대면 `scripts/selftest-plan.json`의 `deps`에 적는다.
  새 파일을 만들면 그 표의 `rules`(파일 → 단계)에도 넣고, 표를 고치면 `node scripts/selftest-changed.mjs --check`를 돌린다.
- 네이티브 메뉴 동작은 "menu" 이벤트를 직접 보내지 말고 `clickMenu(...제목 경로)`로 실제 메뉴를
  실행해서 확인한다. 이벤트 직접 전송은 muda의 클릭 처리(체크 토글 등)를 건너뛴다.

## 리뷰 대응

리뷰 세션의 지적은 그대로 따르지 말고 소스·실험으로 타당성을 먼저 확인한다.
판단, 근거, 수정, 확인 방법을 `docs/reviews/<날짜>-<주제>.md`에 남긴다.

## 커밋

커밋은 코드 리뷰 후 사용자가 명시적으로 요청했을 때만 한다. 작업이나 테스트가 끝났다고 스스로 커밋하지 않는다.

공개 저장소(github.com/madsys11/ddak)다. 파일·커밋에 개인정보(개인 이메일, 회사 도메인, 로컬 경로 등)를
넣지 않는다. 커밋 작성자는 이 저장소의 로컬 git 설정(GitHub noreply 주소)을 쓴다.

사용자와의 대화는 한국어로 한다.
