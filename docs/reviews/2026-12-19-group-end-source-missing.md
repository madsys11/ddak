# 작업그룹 끝내기: 원본 폴더가 없을 때와 한 저장소의 확인 실패

사용자 리포트 (2026-12-19, 리얼당구 프로젝트 정리): 프로젝트 폴더의 보조 worktree 3개(`<repo>-android-merge` 등, 내용은 본 저장소에
병합됨)를 `git worktree remove`로 지운 뒤 "작업그룹 끝내기"를 누르자
`<repo>-android-merge: fatal: cannot change to '<project>/<repo>-android-merge': No such file or directory`가 나오고 단추가
꺼졌다. 지운 worktree를 다시 만들자 그제야 다른 막는 항목(다른 항목, 커밋 안 한 변경)이 보였다.

## 판단

- 원본 폴더 문제: 맞음 (결함). 기록(`.ddak-group-<이름>.json`)의 `repo`가 그 보조 worktree 경로라, 점검(`status_of`)과
  지우기(`finish`)가 그 폴더에서 git을 돌렸다. 폴더가 없으면 git이 시작도 못 한다.
- "막는 항목을 하나씩만 보여 줌": 일부 맞음. 창은 한 그룹의 막는 항목(다른 항목, 저장소별 변경 수 등)을 이미 함께 보인다.
  차례로 나온 것은 한 저장소의 git 오류가 점검 전체를 `Err`로 멈춰 나머지가 가려졌기 때문이다. 여러 그룹을 한 화면에 보는 것과
  파일 목록은 설계 변경이라 계획으로 넘긴다 (`docs/group-cleanup-plan.md`).

## 수정 (`worktrees.rs`, `EndGroupDialog.tsx`, i18n)

- `source_dir`: 기록한 원본 폴더가 없으면 그룹 worktree에서 `git worktree list --porcelain`의 첫 항목(주 checkout)을 쓴다. 맨
  저장소(bare)거나 그 폴더도 없으면 기록한 경로 그대로 (git이 오류를 낸다). 점검과 `finish`의 worktree 지우기·브랜치 확인·지우기가
  같은 폴더를 쓴다. 그때 병합 판단의 원본 HEAD는 주 checkout의 HEAD다. 그 HEAD에 있는 커밋만 병합됨으로 보므로 잃는 것은 없다.
- `status_of`: 저장소 하나의 git 오류를 그 줄의 `error`로 남기고 다른 저장소는 계속 본다. `blocked()`가 오류를 맨 먼저(다른 항목
  다음) `git` 코드와 "항목: 오류 문구"로 돌려주므로 끝내기는 전처럼 막힌다 (0으로 보지 않는다는 리뷰 P1 규칙 유지). 다시 쓰기
  (`reuse_one`)도 `blocked()`로 거른다.
- 창: 그 줄에 "확인하지 못함: <오류>"를 빨갛게 보이고 끝내기 단추를 끈다.
- spec "그룹 끝내기"에 두 동작을 적었다.

## 시험

- 새 단위 시험 `end_works_after_source_worktree_removed`: server와 그 worktree web이 있는 프로젝트에서 그룹을 만들고 원본 web을
  지운 뒤, 점검에 오류가 없고 끝내기가 worktree·병합된 브랜치를 모두 지운다.
- `end_stops_when_a_check_fails` 수정: 저장소 a의 확인이 실패해도 b의 변경 수가 보이고, `blocked()`와 끝내기는 `git`으로 멈추고
  worktree를 지우지 않는다.
- 대조: `source_dir`이 늘 기록한 경로를 쓰게 하면 새 시험이 실패, 줄 오류 대신 전체 `Err`로 돌리면 고친 시험이 실패.
- `cargo test --lib worktrees` 19개 통과, tsc 통과.
- 자체 테스트 (`selftest-changed`가 고른 단계: repos·groupWorktree·groupClone·groupEnd·addSession·gitGraph·groupErrorClear):
  154개 통과, 1개 실패 ("Git Graph: 커밋하지 않은 변경은 맨 위 행에 수…"). 이 변경이 닿지 않는 검사라 gitGraph 단계만 다시 돌렸다:
  변경 없는 기준(388cece)에서 1번, 이 변경으로 2번 모두 통과. 가끔 실패하는 검사로 본다.

## 코드 리뷰 #744

- R1 (P2, 주 checkout 경로에 줄바꿈이 있으면 `--porcelain`을 줄로 나눠 경로를 자름): 타당. git은 `-z` 없이는 경로를 그대로 찍는다.
  `git_bytes`로 `worktree list --porcelain -z`를 읽고 NUL로 나눈 첫 묶음(빈 필드까지)에서 `worktree ` 필드를 경로로, `bare`
  필드가 있으면 쓰지 않는다. 경로는 `nul_paths`로 바이트 그대로 (유닉스). `-z`가 없는 옛 git(2.36 전)이면 명령이 실패해 기록
  경로로 돌아가고 그 줄에 오류가 보인다 (지우지 않는 쪽).
- 시험 `end_finds_main_checkout_with_newline_in_path` (유닉스): 주 checkout `ser\nver`와 그 worktree `web`에서 그룹을 만들고 원본
  web을 지운 뒤 점검 오류 없이 끝내고 브랜치를 지운다. 대조: 예전 줄 나누기로 되돌리면 실패. worktree 시험 20개 통과.
- 요청한 두 점(주 checkout HEAD 기준 삭제, error 줄의 끝내기·다시 쓰기 차단)은 리뷰에서 맞다고 확인됐다.
- 1차 재리뷰 #747: R1 해결, 차단 0. 계획(`docs/group-cleanup-plan.md`)은 #745·#747에서 R2–R6을 고쳐 2차 재리뷰 #749에서 차단 0,
  사용자가 계획의 결정 4개를 정했다 (모두 추천안). 사용자 지시("시작해")로 커밋.
