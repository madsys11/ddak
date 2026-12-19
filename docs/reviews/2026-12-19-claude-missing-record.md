# claude 기록 없는 대화의 이어서 하기 (2026-12-19)

## 증상

리얼당구 lead 창이 다시 켤 때마다 "Could not continue the previous session … [y/N]"를 물었다.

- 처음 원인은 ddak 밖: lead 대화(d22fe1ad)가 claude 백그라운드 세션으로 떠 있어 `claude --resume`이 실패했다.
  백그라운드 세션에는 ddak 채팅방 설정이 없어 채널도 없었다. 사용자 지시로 `claude stop d22fe1ad`.
- ddak 결함: 물음에 y로 새로 시작한 대화(f2d5fb7b)는 메시지를 보내기 전이라 기록 파일이 없다. 그 ID가 `cur`로 남아
  다시 켤 때마다 `--resume f2d5fb7b`가 실패해 같은 물음이 나왔다. `fresh`(CLI를 바꾼 창)만 기록이 없을 때 새로 시작했다.

## 수정

- `convo.rs` `claude_convo`에 `missing`: 기록 폴더를 읽었는데 그 ID의 기록이 없음 (확인된 없음). 폴더가 없거나, 목록·파일
  확인에 NotFound가 아닌 오류가 있거나, ID가 비면 false (모름).
- `Workspace.tsx` `resolveLaunch`: 기록이 없고 `fresh`이거나 `missing`이면 처음 인자(`--session-id <cur>`)로 새로 시작.
  모르면 지금처럼 `--resume` (실패하면 묻는 길이 있다. 기록이 있는 ID로 `--session-id`를 쓰면 claude가 거절하고 물을 길이 없다).

## 시험

- `cargo test` convo: `claude_convo_in` 있음 / 폴더를 읽었는데 없음(missing) / 폴더 없음(모름) / 빈 ID.
- 자체 테스트 cliChip: fresh가 지워진 창에서 missing이면 `--session-id <cur>`, 모르면 `--resume <cur>`.
  대조: `session.fresh`만 보던 조건으로 되돌리면 실패 (`--resume` 두 번).

## 코드 리뷰 #804

- R1 (P2, 기록 폴더 최상위의 일반 파일 때문에 missing을 정하지 못함): 타당. `.DS_Store` 같은 일반 파일 아래 `<id>.jsonl`의
  metadata는 NotFound가 아니라 NotADirectory라 모름(unsure)이 됐고, 기록 없는 대화가 계속 `--resume`으로 실패했다.
  수정: NotADirectory도 없음으로 본다 (폴더가 아닌 항목 아래에는 기록이 있을 수 없다). 항목 읽기·그 밖의 오류는 그대로 모름.
  시험: convo 시험에 일반 파일을 둔 뒤에도 없는 ID는 missing, 있는 ID는 exists. 대조: NotFound만 보면 실패.
  결과: `cargo test` 203 통과.
- 1차 재리뷰 #806: R1 해결, 차단 0.
  사용자 지시("커밋하고 푸시한 뒤 재설치해")로 커밋·푸시.
