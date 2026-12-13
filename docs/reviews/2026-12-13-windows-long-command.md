# Windows: 긴 세션 명령이 잘려 CLI가 뜨지 않음 (2026-12-13)

## 사용자 보고

앱을 다시 켜니 arcfall 오케스트레이션의 lead 창이 되살아나지 않았다. 창에는 다음만 보였다 (Windows).

```
bash: unexpected EOF while looking for matching `''
[세션이 끝났습니다. ↻로 다시 시작하거나 ×로 닫으세요.]
```

같은 탭의 reviewer(codex)는 떴다. 창이 남은 것은 세션 창 유지(e124c9e) 덕분이고, 그 전에는 이 경우에도 창이 닫혔다.

## 원인

- 세션은 `bash -l -i -c "<스크립트>"`로 띄운다 (`pty.rs` shell_command). 이어서 하기는 스크립트에 이어서 하기 명령과, 실패하면
  새로 시작할 명령(fallback)을 함께 넣는다. 역할 글(`--append-system-prompt`/`developer_instructions`)이 두 번 들어간다.
- lead의 역할 글은 3394자다. 인자를 작은따옴표로 감싸고(`'\''`) 훅 설정 JSON 등을 더하면 스크립트가 8천 자를 넘는다.
- Windows에서 msys bash는 8천 자 남짓을 넘는 `-c` 스크립트를 잘린 채 받는다. 잘린 곳이 작은따옴표 안이라 "unexpected EOF
  while looking for matching `''"로 끝났다. Git의 `bin/bash.exe`와 `usr/bin/bash.exe` 모두 같다. 같은 스크립트를 환경 변수로
  넘기면 2만 자도 그대로 받는다 (Python으로 lead의 실제 인자를 같은 규칙으로 감싸 재현함, `x` 8100자는 되고 8160자부터 안 됨).
- 처음 띄울 때(이어서 하기 아님)는 새로 시작 명령이 없어 짧아서 떴다. 이어서 하기에서만 넘는다. 다른 창들은 역할 글이 짧아
  한도 아래였다 (ddak dev 창도 7천 자 남짓). macOS는 이 한도가 없다.

## 수정

- `pty.rs` shell_command: Windows에서는 스크립트를 환경 변수 `DDAK_SCRIPT`로 넘기고, 셸에는
  `ddak_run=$DDAK_SCRIPT; unset DDAK_SCRIPT; export -n ddak_run; eval "$ddak_run"`만 넘긴다. 변수를 읽자마자 지우고 임시 변수의
  export 속성도 지워 CLI와 그 아래 프로세스에는 넘어가지 않는다 (사용자 설정의 `set -a`여도). 임시 변수는 스크립트 끝의
  `exec bash -l`로 사라진다. macOS·리눅스는 그대로.
- 남는 한도: 환경 변수 하나는 32767자까지다. 지금 가장 긴 세션 명령의 네 배쯤이다.

## 확인

- Rust 시험 `pty::windows_tests::long_command_runs` (Windows만): 작은따옴표가 든 5천 자 인자를 이어서 하기·새로 시작 명령에
  넣어 스크립트가 8천 자와 32767자 사이가 되게 하고 실제 PTY로 띄운다. 잘리지 않고 끝까지 실행되는지, 긴 인자가 그대로 가는지,
  CLI에서 `DDAK_SCRIPT`와 임시 변수(미리 export해 둔 `ddak_run`)가 보이지 않는지 본다. 수정을 끄면(스크립트를 `-c`로 직접) 사용자 화면과 같은 "unexpected EOF while looking
  for matching `''"로 실패한다 (확인함).
- `cargo test` 133개 통과.
- 전체 main (Windows): 기준(7eaf184)의 실패 60개에 더해 포커스 검사 5개(`create`·`rename`·`tabRename`의 "다른 곳을 누르면…",
  "탭 이름: 더블클릭하면…", "포커스: 여백 클릭…")가 났다. `create rename tabRename tabsAndSplits`를 지금 코드와, `pty.rs`·`selftest.ts`를
  e124c9e(첫 깨우기·이 수정 전)로 되돌린 코드로 같은 순서로 돌리면 둘 다 같은 9개가 실패한다. 같은 단계가 앞서(c3587ce 확인 때)는
  통과했으므로, 그때그때의 창 포커스 상태에 따른 기존 흔들림이고 이 변경과는 관계없다.

## 코드 리뷰 (#187) 판단

- R24 P3 타당: 임시 셸 변수가 이미 export된 이름이거나 사용자 설정에서 `set -a`를 켰으면 그 복사본이 CLI 환경에 넘어간다. Git Bash로
  `ddak_script=preset bash -c 'ddak_script=X; sh -c "echo [$ddak_script]"'`가 `[X]`, `export -n` 뒤에는 `[]`인 것을 확인했다.
  → `eval` 전에 `export -n`으로 export 속성을 지운다. 시험은 미리 export해 둔 임시 변수가 CLI에 보이지 않는지 본다.
- 시험을 쓰다 알게 된 것: Windows 환경 변수 이름은 대소문자를 가리지 않아, 임시 변수를 `ddak_script`로 두면 미리 넣은 값이
  `DDAK_SCRIPT`와 같은 변수가 되어 덮였다 (그래서 수정을 꺼도 시험이 통과했다). 임시 변수 이름을 `ddak_run`으로 바꿨다. 수정을
  끄면(`export -n`을 빼면) 시험이 "CLI에 스크립트 변수가 넘어감"으로 실패한다 (확인함).
- `cargo test` 133개 통과.
