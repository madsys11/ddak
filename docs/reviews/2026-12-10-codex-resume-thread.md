# codex 창이 자기 대화로 이어 가기 (2026-12-10)

## 요청 (사용자)

앱을 다시 켰더니 arcfall 원본 탭의 artist(codex) 창이 "This conversation is open in another app"에서 멈췄다. 확인하고 고친다.

## 원인

- 기본 설정의 codex 이어서 하기는 `resume --last`(그 폴더의 가장 최근 대화)다 (`groups.rs` TEMPLATE의 reviewer·artist,
  spec "한계"). codex는 시작할 때 대화 ID를 정할 수 없어서 이렇게 했다.
- arcfall 원본 폴더(`D:\projects\arcfall`)에 codex 창이 둘(reviewer, artist) 있었다. codex 기록(`~/.codex/state_5.sqlite`
  threads)에서 그 폴더의 최근 대화는 artist `01a255ca-…`(12-10 07:08)와 reviewer `01a255c8-…`(12-10 00:21)였다.
  다시 켜자 두 창 모두 `--last`로 artist 대화를 골랐다. reviewer 창이 먼저 열어 artist 대화를 이어 갔고, artist 창은 잠겨
  멈췄다. 화면에서 두 창의 대화 내용이 같았다.
- reviewer 창은 채팅 이름이 `origin/reviewer`인 채로 artist의 기억과 reviewer 지시를 섞어 가진 상태가 됐다. 사용자가 reviewer를
  끝내고 artist에서 retry해 되살렸다.

## 실험: codex의 대화 ID를 ddak이 알 방법 (codex-cli 0.175.0, Windows)

- 시작할 때 ID나 이름을 정하는 옵션은 없다. `codex resume [SESSION_ID]`는 UUID나 이름을 받는다. 이름은 TUI에서 사용자가
  붙이는 것(`session_index.jsonl`의 thread_name)뿐이다.
- 훅 (`hooks` 기능, stable): SessionStart 입력에 `session_id`가 있다 (공식 문서). 하지만 `-c hooks.SessionStart=…`로 넘긴 훅은
  `codex exec`에서 돌지 않았다. 문서에 따르면 새 훅은 사용자가 `/hooks`에서 신뢰해야 돈다. 창마다 주소가 다르면 정의도 달라
  매번 신뢰해야 한다. 신뢰를 건너뛰는 옵션(`--dangerously-bypass-hook-trust`)은 codex의 안전장치를 끄는 것이라 쓰지 않는다.
- **MCP 요청 (채택)**: 작은 MCP 서버를 띄우고 `codex exec`에 붙였다. codex는 `tools/call`마다
  `params._meta["x-codex-turn-metadata"]`에 `session_id`·`thread_id`(같은 값, `exec`가 머리에 찍은 session id와 같음)와
  `thread_source: "user"`를 보냈다. `initialize`·`tools/list`에는 없고, HTTP 헤더에도 없다.
  - ddak 채팅 서버는 창마다 다른 토큰 주소(`/mcp/<토큰>`)를 준다. 그래서 어느 창의 대화인지 바로 안다.
  - ddak의 codex 세션은 채팅 알림을 받을 때마다 `read_messages`를 부르므로 곧 알게 된다.

## 계획

1. `chat.rs` rpc의 `tools/call`: `_meta["x-codex-turn-metadata"]`의 `thread_id`를 읽는다. `thread_source`가 없거나 `"user"`일 때만
   쓴다 (하위 에이전트의 대화는 창의 대화가 아니다. 그 값은 이번에 실험하지 못해 받지 않는 쪽으로). UUID 모양만 받는다
   (`is_uuid`). 참여자(Member)마다 마지막으로 알린 ID를 두고, 바뀌었을 때만 `session_started(토큰, id, "mcp")`로 알린다.
   그러면 claude 훅과 같은 길(`Change::Session` → 프론트 `session-id` → 그 창의 `cur`)로 저장된다.
   도구 실행 결과는 그대로다.
2. 자리표시자 `{thread}`: 그 창이 알려 온 대화 ID(`cur`). 없으면 `--last`. 프론트 `commandOf`의 vars에 넣는다
   (`{session}`은 그대로 `cur`, 없으면 `sid`. codex는 ddak이 만든 sid로 이어 갈 수 없어서 따로 둔다).
3. 기본 설정의 codex `resume`: `["resume", "--last", …]` → `["resume", "{thread}", …]` (reviewer, artist).
4. 이전 기본 바꾸기: 지금 기본 codex 인자에서 `{thread}`를 `--last`로 바꾼 것과 **정확히 같은** 세션만 새 기본으로 바꾼다
   (`groups.json`은 메모리에서만, 저장된 창은 `upgrade_saved`). claude의 이전 기본 바꾸기와 같은 규칙이고, 고친 인자는 그대로다.
5. spec: "한계"(codex `--last`)와 기본 설정 설명, 디자인 규약 8번의 괄호(artist가 `--last`라 다른 대화를 이어 갈 수 있다)를
   고친다. 디자인 규약 문구(`groups.rs` DESIGN_RULES)에 같은 말이 있으면 함께.

## 남는 한계

- 창의 codex가 ddak 도구를 한 번도 부르지 않았으면 ID를 모른다. 그때는 지금처럼 `--last`다.
- 이어서 하기가 실패해 새로 시작(y)하면, 새 대화가 도구를 부르기 전에는 `cur`가 앞 대화다. 그 사이 다시 켜면 앞 대화를 이어 간다.
- codex가 `x-codex-turn-metadata`를 바꾸거나 없애면, 아직 ID를 받은 적 없는 창은 지금처럼 `--last`다 (오류 없이). 이미 받은
  창은 마지막으로 받은 ID(`cur`)를 계속 쓴다. 그 뒤 대화를 바꿨으면(새로 시작 등) 낡은 ID로 이어 간다 (리뷰 R20).

## 확인 (예정)

- Rust 단위 테스트: tools/call에 메타가 있으면 그 창 키로 `Change::Session`이 한 번 가고, 같은 ID면 다시 가지 않고,
  `thread_source`가 다른 값이거나 UUID가 아니면 가지 않는지. 이전 기본 codex 인자 바꾸기 (정확히 같을 때만).
- 프론트: `commandOf`의 `{thread}` (cur 있음 / 없음).
- 실제 codex로: 이 PC에서 ddak dev 빌드로 같은 폴더에 codex 창 둘을 띄워 각자 도구를 부르게 한 뒤, 다시 켜서 각자 자기 대화로
  돌아오는지 본다.

## 구현

계획 1–5대로. 사용자가 진행을 지시해 계획 리뷰 결과 전에 구현했다 (리뷰 지적이 오면 반영한다).

- `src-tauri/src/chat.rs`: `codex_thread`(메타에서 대화 ID), `Member.thread`(마지막으로 알린 ID), `follow_codex_thread`(tools/call
  처리 전에, 바뀌었을 때만 `session_started(토큰, id, "mcp")`). `Change::Session` 설명에 source `mcp`.
- `src-tauri/src/groups.rs`: TEMPLATE의 reviewer·artist `resume`을 `["resume", "{thread}", …]`로. `codex_upgrade`(지금 기본에서
  `{thread}`를 `--last`로 바꾼 것 → 지금 기본)와 `upgrade_args`가 claude 다음에 codex 쌍을 본다. 주석 고침.
- `src/workspaceState.ts` `commandOf`: vars에 `thread: cur ?? "--last"`.
- `docs/spec.md`: 복원의 codex 설명·한계, 자리표시자 `{thread}`, 기본 설정, 이전 기본 인자 바꾸기, 디자인 규약 8번 괄호.
  디자인 규약 문구(`DESIGN_RULES`)에는 `--last` 언급이 없어 그대로.

## 확인

- `cargo test`: 108개 통과 (Windows, unix 전용 시험 제외). 새 시험 둘:
  - `chat::codex_thread_follows`: codex 0.175가 보낸 모양의 메타로 reviewer·artist 두 창. 창마다 따로, 같은 ID는 한 번, 바뀌면 다시,
    하위 에이전트·UUID 아님·메타 없음은 무시, 도구 결과 그대로. `follow_codex_thread` 호출만 빼면 실패한다 (확인함).
  - `groups::codex_resumes_its_own_thread`: 기본 resume이 `{thread}`, 이전 기본(`--last`) 설정 파일과 저장된 창은 새 기본으로,
    고친 인자와 이미 새 기본은 그대로.
- tsc 통과. 자체 테스트(Windows, Git Bash로 옮긴 main 시나리오) `workspaceStateUnit groups sessionFollow`:
  - 새 검사 "대화 ID (codex): 이어서 하기의 {thread}는 알려 온 대화 ID, 모르면 --last" 통과. 기존 대화 ID 검사도 통과.
  - `projectStart`("없는 폴더 오류")와 `sessionFollow`("대화 ID 설정") 시간 초과는 변경을 빼고(stash) 돌려도 똑같이 난다.
    Windows 쪽 기존 실패다.
- 실제 codex: `codex resume <대화 ID> -s read-only -c …` 모양의 인자를 0.175가 받는다 (TTY가 없다는 오류에서 멈춤, 인자 오류 없음).
  두 codex 창을 띄워 다시 켜는 화면 확인은 이 환경에서 하지 못했다. 설치 뒤 실제 창에서 확인한다.

## 리뷰 (#151) 판단

- R19 P2 타당: 채팅 서버는 요청마다 스레드를 따로 띄운다 (`Chats::start`). `follow_codex_thread`는 `Member.thread`를 바꾼 뒤
  잠금을 놓고 알렸다. 같은 창의 A·B 호출이 겹쳐 B 알림이 먼저 가고 A 알림이 늦게 가면 프론트 `followSession`이 `cur`를 A로
  되돌린다. 그 뒤 B 호출은 캐시가 B라 알리지 않아 A로 남는다. codex는 도구를 나란히 부를 수 있어 생길 수 있는 순서다.
  - 수정: `Chats.session_order` 잠금으로 "마지막 ID 갱신 → 알림"을 묶는다. claude 훅의 `session_started`도 같은 잠금을 잡고,
    안에서 쓰는 알림은 `notify_session`으로 뺐다 (잠금 안에서 다시 잡지 않게). 잠금 차례는 `session_order` → `inner`.
  - 시험 `chat::codex_thread_notices_stay_in_order`: 콜백에서 A 알림을 붙잡아 둔 동안 같은 창의 B 호출을 보내고, A를 놓은 뒤
    B를 다시 부른다. 마지막 알림이 B이고 알림은 [A, B] 차례로 한 번씩. 잠금을 빼면 `[B, A]`로 실패한다 (확인함).
  - `cargo test` 109개 통과 (Windows).
- R20 P3 타당: `commandOf`는 메타가 없어져도 `cur`를 지우지 않는다. "남는 한계"의 문구를 받은 적 없는 창과 이미 받은 창으로
  나눠 고쳤다.
