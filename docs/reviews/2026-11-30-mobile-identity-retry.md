# OS 업데이트 뒤 Tailscale을 켜도 폰이 붙지 않음: 신원 다시 읽기 (2026-11-30)

## 요청 (사용자)

macOS 업데이트 뒤 Tailscale을 연결해도 폰에서 ddak에 붙지 않는다. 원인을 설명했고, 요청이 올 때 신원을 다시 읽도록 고치기로 했다.

## 확인한 것 (수정 전)

- Tailscale은 정상: `tailscale status`에서 폰(z-fold7) active·direct, `tailscale ping` 응답, `serve status`는
  `https://<맥>.ts.net/ → http://127.0.0.1:47320`.
- 맥에서 `https://<맥>.ts.net/`로 요청하면 `server: tiny-http`가 421로 답한다: ddak의 Host 검사에서 걸림 (Tailscale은 지나감).
- 신원은 켤 때(`install`의 `refresh`)와 폰 연결 창을 열 때(`mobile_status` 등)만 읽는다. 설치판 ddak은 18:21에, Tailscale은
  23:59에 켜졌다 (`ps lstart`). 켤 때 Tailscale이 꺼져 있어 이름이 비었고, 창을 열지 않아 그대로 남아 모든 폰 요청이 421.
- Dock·로그인과 같은 환경(`env -i … TAILSCALE_BE_CLI=1`)에서 지금 `status --json`은 바르게 읽힌다 (Running, 이름, 인증서).

## 판단

- 요청의 Host가 아는 이름이 아니거나 로그인을 모르면 그 자리에서 `status --json`만 다시 읽고 검사한다. CLI를 띄우므로 10초에
  한 번까지 (`IDENTITY_RETRY`). 모르는 이름의 요청(DNS 리바인딩 시도 등)도 다시 읽기를 부르지만 같은 한도 안이고, 검사 자체는
  그대로라 받는 것이 늘지 않는다.
- 다시 읽은 이름이 없으면 (Tailscale 꺼짐, CLI 실패) 알던 신원을 그대로 둔다: 한 번의 CLI 실패나 이상한 Host 요청이 맞는
  신원을 지워 정상 요청까지 막지 않게.
- funnel 검사·서버 켜기는 다시 읽기에 넣지 않았다 (요청 처리 중에 서버를 멈추지 않게. 예전처럼 켤 때·창을 열 때).

## 수정

- `src-tauri/src/mobile.rs`: `Ctx.identity`(지금 신원 읽기, 앱은 `read_identity`), `State.identity_read`, `reread_identity`,
  `respond`의 Host·로그인 검사 앞에서 다시 읽기. 테스트 대역은 `fixture_full`.
- spec "폰 연결": 신원 다시 읽기.

## 확인

- `cargo test rereads_identity_when_unknown`: 켤 때 신원이 빔 → Tailscale 꺼짐이면 421, 10초 안 두 번째 요청은 다시 읽지 않음
  (읽은 수 1) → Tailscale이 켜지고 10초가 지나면 다음 요청이 검사를 지남(토큰이 없어 401) → 아는 이름이면 다시 읽지 않음 →
  모르는 이름은 다시 읽고도 421, 그때 Tailscale을 못 읽어도 알던 신원으로 계속 받음.
- 대조: 다시 읽기 조건을 `false`로 바꾸면 이 테스트가 실패(읽은 수 0), 되돌리면 통과 (실제로 돌림).
- 전체 `cargo test` 144개 통과.
- 전체 `scripts/selftest.sh` (macOS 27.2.1, 화면 켜짐): `main` 말고 모든 시나리오 통과. `main`은 끝까지 돌았다. 실패:
  - 앞 기록의 기존 실패: `addSession` 첫 메시지, `sessionFollow` 예외(훅 curl `CODE404`)와 그 뒤 `gitGraph`·`projects`·
    `groupPick`·`groupErrorClear`·`lastExit`, `chatFilter` 탭 줄바꿈.
  - 처음 본 것: 폰 `mobilePushUnit`의 "컴퓨터 목록·프로젝트 목록이 맥이 알려 준 이름으로 저장한 이름을 맞춤"(컴퓨터 목록 쪽이
    빔), `zoom`의 배율 3개(실제 화면 비율 2.2 대 dpr 2.42, 몇 단계에서 캔버스가 화면 픽셀에서 0.01~0.03 어긋남).
    폰 단계 전부와 `zoom`만 돌려도 같고, 변경을 stash한 HEAD(89e21af)에서도 같은 4개가 같은 값으로 실패한다 (실제로 돌림).
    이번 변경과 무관하다 (폰 검사는 가짜 API를 쓰는 화면 단위 검사, 배율은 Rust 폰 서버를 쓰지 않음). OS 업데이트 뒤의
    WebView 차이로 보이지만 원인은 찾지 않았고 고치지 않았다.

## 리뷰 1회 (origin/reviewer-2, #494)

통과, 차단 지적 없음. 리뷰어가 `rereads_identity_when_unknown`을 직접 돌려 통과했다 (샌드박스 임시 폴더 제한으로 사용자 승인 뒤
밖에서 실행, 새로 컴파일하지는 않음). 한계: 전체 `cargo test`·대조·자체 테스트와 HEAD에서 같은 main 실패는 개발자 보고이고,
실제 설치판을 Tailscale보다 먼저 켜고 폰으로 붙는 확인은 하지 않았다.
