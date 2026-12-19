# 작업그룹 정리 2단계: 끝내기 창에서 바로 풀기

계획 `docs/group-cleanup-plan.md` 2단계 (계획 리뷰 R2·R3·R6 반영). 사용자 결정 (2026-12-19): 보관한 것은 자동으로 지우지 않는다.
리얼당구 정리 때 lead가 터미널에서 패치·tar로 백업하고 `reset --hard`·`clean`을 돌렸던 일을 창에서 한다.

## 바꾼 것 (`worktrees.rs`)

- `GroupStatus::blocked_unless(allow_dirty)`: 커밋 안 한 변경만 빼고 막는 것을 본다. `blocked()`는 그대로.
- `end(…, archive)`·`finish(…, archive)`: archive면 처음 확인에서 커밋 안 한 변경을 막지 않고, 잠금(`hold`)·세션 끝내기(`stop_under`)
  뒤 `finish`가 다시 확인하고 변경이 있는 저장소를 모두 `archive_repo`로 보관·확인한다. 하나라도 실패하면 `archive` 오류로 멈추고
  아무것도 버리지 않는다. 모두 된 뒤에만 `reset --hard --quiet` + `clean -fd --quiet`, 그다음 상태를 다시 읽어 막는 것이 없을 때만
  지금처럼 지운다. `Ended.archived`에 보관 폴더.
- `archive_dir`: `<DDAK_HOME>/archive/<프로젝트 폴더 이름>/<그룹>-<UTC YYYYMMDD-HHMMSS>`, 있으면 `-2`… (`create_dir`로 확인).
  시각은 의존성 없이 `utc_stamp`(Hinnant civil_from_days).
- `archive_repo`: `head`, `staged.patch`(diff --cached), `unstaged.patch`(diff), `untracked.tar`(`ls-files --others
  --exclude-standard -z`를 `tar -cf … --null -T -`로), `README.txt`. diff는 `--binary --no-ext-diff --no-textconv --no-color
  --src-prefix=a/ --dst-prefix=b/`로 사용자 설정의 영향을 막는다. 빈 것은 만들지 않고 README에도 적지 않는다 (R6).
  확인(`git_index`: `GIT_INDEX_FILE`을 준 git): 임시 인덱스에 `read-tree HEAD` + `apply --cached staged.patch`의 tree = 실제
  `write-tree`, 실제 인덱스를 복사한 임시 인덱스에 `add -u`한 tree = 앞의 임시 인덱스에 `apply --cached unstaged.patch`한 tree,
  `tar -tf` 목록 = 추적 안 하는 파일 목록. 임시 인덱스는 보관 폴더 안에 두고 끝나면 지운다.
- `keep_branch` / 명령 `group_keep_branch(project, group, label)`: 그 줄 worktree의 HEAD에 `ddak-keep/<그룹>-<UTC 시각>`(`-2`…)을
  `update-ref … ""`로 없을 때만 만든다. 기록(`Record.keeps`)이 있으면 적고, `finish`가 아직 있는 것을 `Kept{reason:"keep"}`로 알린다.
- `group_end`에 `archive` 인자 (없으면 false). `lib.rs`에 `group_keep_branch` 등록.

## 창 (`EndGroupDialog.tsx`, i18n, App.css)

- 커밋 안 한 변경만 막으면(다른 막는 것이 없으면) 끝내기 단추 대신 "Archive and End…"(`data-action=archive-end`) → 확인 화면
  (`data-archive-confirm`: 저장소, `~/.ddak/archive/<프로젝트>/`, 실패하면 버리지 않음) → "Save, Discard and End".
  안내 문구는 `endGroup.commitOrArchive`.
- 브랜치에 없는 커밋이 있는 줄에 "Create Branch"(`data-action=keep-branch`). 만들면 안내(`data-made-branch`)와 상태를 다시 읽는다
  (읽는 차례 `loads`로 늦게 온 옛 응답을 버림).
- 끝낸 창: 보관한 폴더(`data-archived`)와 남긴 브랜치 (keep 이유 문구 `endGroup.keptKeep`). `archive` 오류 문구.

## 시험

- Rust `archive_and_end_restores_each_case` (유닉스): 추적 안 하는 파일만(폴더 안 포함)·stage만·고친 파일만·셋 다·stage한 새 파일을
  작업 폴더에서 지움·stage한 뒤 작업 파일을 되돌림(인덱스에만 있는 내용) 여섯 경우. 무시된 파일도 둔다. 보관하고 끝낸 뒤 보관
  폴더의 파일이 그 경우에 맞는지(빈 것 없음), README 순서대로 그 커밋의 새 worktree에 되살린 인덱스 tree·작업 파일 tree·추적 안
  하는 파일(내용)이 원래와 같은지.
- Rust `archive_failure_discards_nothing` (유닉스): 이름에 줄바꿈이 든 추적 안 하는 파일 → `archive` 오류, 파일이 그대로.
- Rust `keep_branch_lets_the_group_end`: 브랜치에 없는 커밋이 있으면 보관하고 끝내기도 `unsaved`로 거부, 브랜치 만들기 뒤 끝내면
  그 브랜치는 남고 `keep`으로 알림.
- 기존 Rust 시험의 `end(…)` 호출에 `false`.
- 자체 테스트 `groupEnd`: 커밋 안 한 변경만 있으면 끝내기 단추 없이 보관하고 끝내기만, 새 작업그룹에서 cloned의 브랜치에 없는 커밋
  → 브랜치 만들기 단추·보관하고 끝내기 없음 → 브랜치 만들기 → 보관하고 끝내기 확인 → 끝낸 창의 보관 폴더(staged.patch·
  untracked.tar·README·head, unstaged.patch 없음)·tar 내용·탭 닫힘·만든 브랜치 남음과 남긴 목록.
- 대조: `diff HEAD` 하나로 보관하면 인덱스만의 경우가 "staged.patch does not reproduce the index"로 실패, 빈 패치도 쓰면 파일 목록
  검사가 실패, tar 목록 확인을 끄면 `archive_failure_discards_nothing`이 실패(끝내 버림).
- 자체 테스트 대조: 예전 창(`EndGroupDialog.tsx` HEAD)에 새 시험을 돌리면 새 검사 둘이 실패하고 브랜치 만들기 단추가 없어 예외.

## 결과

- `cargo test` 통과 (worktree 시험 25개). tsc 통과.
- 전체 자체 테스트(`lib.rs`가 바뀌어 전체가 골라짐): main 시나리오가 `terminalContrast` 시간 초과(300초) 뒤 멈춰 작업그룹 단계가 돌지
  않았다. 그 밖의 실패는 기준 목록과 같은 곳(폰 이름·폰 채팅, 배율)과 트리 화살표 하나. 다른 시나리오(restart·corrupt·resume)는 통과.
  그래서 작업그룹 단계(repos·groupWorktree·groupClone·groupEnd·addSession·gitGraph·groupErrorClear)를 따로 돌렸다.
- 작업그룹 단계에서 새 보관 검사의 `ls` 출력이 열로 나와 실패해 `ls -1`로 고쳤다 (시험 쪽 잘못).
- 열린 질문 (Q): 기존 검사 "세션을 모두 끝내고 … 병합 안 된 브랜치만 남김"이 `late-there`(SIGHUP을 무시하는 백그라운드 작업이
  끝내기 뒤에도 표시를 남김)로 가끔 실패한다. groupEnd 단계만 되풀이해 센 결과:
  - 이 변경 전부(계기 없음): 11번 중 4번 실패. 새 시나리오를 뺀 시험으로 5번 중 1번 실패 (이 수에 포함).
  - 시간을 재는 계기를 넣으면 12번 중 1번 실패. 실패한 판에서도 끝내기는 클릭 뒤 약 3초(6.0초)에 끝나 작업이 표시를 남기는
    8초보다 앞섰다 (시간 문제가 아님).
  - 기준 커밋(d378b22): 14번 모두 통과. Rust 변경만(창·문구·CSS·시험은 HEAD): 6번 모두 통과. Rust·창·문구·CSS 변경에 예전 시험:
    6번 모두 이 검사 통과.
  - 그러니 실패는 새 시험 파일을 쓸 때만 보였다. 그 검사 앞에서 시험이 달라진 곳은 첫 검사의 DOM 읽기(`!endButton()`,
    `archiveButton()`)뿐이고, 실패한 판과 통과한 판의 다른 검사 결과는 모두 같았다. 끝내기가 세션을 끝내는 경로(`stop_under`·
    `terminate`)는 바꾸지 않았다. 원인은 찾지 못했다.

## 코드 리뷰 #775

- R1 (P2, 같은 줄에 변경과 브랜치에 없는 커밋이 함께 있으면 풀 수 없음): 타당. `row()`가 변경을 먼저 돌려줘 브랜치 만들기 단추가 빠지고,
  `blockedOther`(unsaved) 때문에 보관하고 끝내기도 없었다. 수정: 변경 표시와 따로 `keep: r.unsaved > 0`. 브랜치를 만들면 그 줄은
  변경만 남아 보관하고 끝내기가 된다. 자체 테스트를 바꿈: cloned 한 저장소에 브랜치에 없는 커밋과 커밋 안 한 파일 → 변경 표시와
  브랜치 만들기 단추, 보관하고 끝내기 없음 → 브랜치 만들기 → 보관하고 끝내기.
- R2 (P2, 보관·버린 뒤 끝내기가 실패하면 보관 경로를 잃음): 타당. 수정:
  - `finish`가 보관을 모두 확인한 뒤, 버리기 전에 그 폴더를 `archived`에 넣고 작업그룹 기록(`Record.archived`)에 적는다 (적지 못하면
    버리지 않고 멈춘다).
  - 그 뒤 실패하면 `EndError.archived`로 돌려준다. 다시 끝낼 때는 기록의 것을 `Ended.archived`(목록)로 알린다.
  - 창은 실패해도 보관한 곳(`data-archived`)을 보이고 상태를 다시 읽는다. 끝내기 오류 줄에 `data-end-error`.
  - 시험 `archive_path_survives_a_failed_end`: `git worktree lock`한 worktree에서 보관하고 끝내기 → `git` 오류·stopped·보관 폴더
    하나, 파일은 버려짐 → 잠금을 풀고 다시 끝내면 같은 폴더를 알림. 대조: 버리기 전에 적지 않게 하면 `archived: []`로 실패.
  - 자체 테스트: server worktree를 잠그고 보관하고 끝내기 → 오류와 보관 폴더가 보이고, 다시 읽은 상태가 깨끗해 끝내기 단추 → 잠금을
    풀고 끝내면 끝낸 창의 보관 폴더가 같음.
- R3 (P2, tar 오류 출력이 많으면 교착): 타당. 수정: 추적 안 하는 파일 목록을 보관 폴더의 `.untracked-list`에 쓰고 `tar --null -T
  <파일>`로, `output()`이 표준 출력·오류를 함께 읽는다. 목록 파일은 끝나면 지운다. 오류 문구는 앞 2000자만.
  시험 `archive_tar_errors_do_not_hang` (유닉스): 읽을 수 없는 추적 안 하는 파일 3000개 → 60초 안에 `archive` 오류, 파일 그대로.
  대조: 예전 표준 입력 방식으로 되돌리면 60초 제한에 걸려 끝나지 않았다 (perl alarm, rc=142). 남은 tar는 이미 끝나 있었고 임시
  폴더는 지웠다.
- Q1 (late-there): 리뷰가 요청한 자료(표시 파일의 시각·내용, 작업의 PID·SID, `stop_under`가 고른 pty와 끝낸 뒤 세션 구성원)를
  얻으려고 임시 계기(pty.rs eprintln, 시험의 PID·`stat`)를 넣고 되풀이했지만, R1–R3 수정 뒤로는 실패가 한 번도 나오지 않았다
  (계기 있이 6번, 계기 없이 10번, 모두 통과). 계기를 넣은 판에서 `ps -o sess`는 macOS에서 0으로만 나왔고, 앱의 표준 오류는 자체
  테스트 기록에 남지 않아 pty 쪽 자료도 얻지 못했다. 계기는 모두 되돌렸다. 원인은 여전히 찾지 못했다 (수정 전 수치는 위 "결과" 절).
- 결과: `cargo test` 194 통과, tsc 통과, 작업그룹 자체 테스트 단계(repos·groupWorktree·groupClone·groupEnd·addSession·gitGraph·
  groupErrorClear) 157 통과.

## 1차 재리뷰 #777

- R2 (부분 해결): 타당. 보관 폴더를 만든 기록(`Record`)에만 적어, 만든 기록이 없는 옛 그룹은 첫 실패 때만 메모리로 알리고 다시 끝낼 때
  잃었다. 창의 성공 화면도 응답의 목록만 보였다. 수정:
  - 보관 목록을 만든 기록과 따로 `.ddak-archived-<그룹>.json`에 적는다 (`write_archived`, 버리기 전에. 적지 못하면 버리지 않음).
    `Record.archived`는 없앴다. 만든 기록을 새로 만들지 않으므로 "기록 없음 → 브랜치는 모두 남김(noRecord)"은 그대로다.
  - 끝내면 그 파일을 지우고, 같은 이름의 그룹을 새로 만들거나 남은 그룹을 다시 쓸 때도 지운다 (예전 그룹의 보관 목록을 새 그룹에
    알리지 않게).
  - 창의 성공 화면은 이 창에서 앞서 실패가 알린 폴더와 응답의 목록을 합쳐 보인다.
  - 시험 `archive_path_survives_a_failed_end_without_record`: 만든 기록을 지운 그룹 + 변경 + worktree lock → 보관 1개로 실패, 만든
    기록은 새로 생기지 않음 → unlock 뒤 다시 끝내면 같은 폴더, 남긴 브랜치는 둘 다 noRecord, 보관 목록 파일은 지움.
    대조: 만든 기록이 있을 때만 적게 하면 `[]`로 실패.
- 결과: `cargo test` 195 통과, tsc 통과, 작업그룹 자체 테스트 단계 157 통과.
- 2차 재리뷰 #779: R2 해결, 차단 0. Q1(late-there)은 원인 미확인 추적 사항으로 남는다. 사용자 지시(#781 "시작해")로 커밋·푸시.
