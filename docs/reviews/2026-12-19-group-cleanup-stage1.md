# 작업그룹 정리 1단계: 같은 저장소의 worktree는 하나만

계획 `docs/group-cleanup-plan.md` 1단계. 사용자 결정 (2026-12-19): 중복만 빼고, 넣을 저장소를 고르는 설정은 넣지 않는다.
리얼당구 프로젝트는 저장소 4개 + 보조 worktree 3개라 그룹마다 worktree 7개(그중 3개 중복), 그룹당 1.6~2.2GB였고, 지운 보조
worktree가 끝내기를 막았다 (결함은 fe926b2에서 고침).

## 바꾼 것

- `worktrees.rs` `group_repos`: `project_repos` 결과를 git common dir로 묶어 묶음마다 하나만 둔다. 주 checkout(`git_kind`가 "repo",
  `.git`이 폴더)이 있으면 그것, 없으면 이름순 첫째. common dir을 읽지 못하면 묶지 않는다. 빠진 보조 worktree는 `others`(링크할
  항목)에도 넣지 않는다.
- 쓰는 곳 (계획 리뷰 Q1에 적은 대로):
  - `create` (그 `repos`를 받는 `plan`·`reuse_one` 포함): `group_repos`.
  - `setup.rs` `setup_load` (준비 창 후보): `group_repos`.
  - `git.rs` `git_repos` (Git Graph 저장소 고르기), `members` (기록 없는 옛 그룹 짐작): `project_repos` 그대로.
- `prepare.rs` `repo_left_out`: 저장한 준비 항목(가져오기·설치)이 든 저장소 폴더가 작업그룹에 없고 원본에서는 git 폴더면,
  실패하지 않고 "skipped …: <폴더> is not in the work group (another folder has the same repository)"를 준비 창에 찍고 건너뛴다.
  원본에서도 저장소가 아닌 폴더는 전처럼 실패.
- 옛 그룹: 기록의 저장소 구성(보조 worktree 포함)이 새 목록과 달라 `reuse_one`이 다시 쓰지 않는다. 끝내기는 기록대로 된다.
- `plan`의 같은 common dir 브랜치 이름 붙이기(`ddak/<이름>-web`)는 common dir을 읽지 못한 저장소들이 겹칠 때를 위해 둔다.
- spec "작업그룹 · worktree"와 "작업그룹 준비"를 고쳤다.

## 시험

- Rust `one_worktree_per_repository` (새로, 예전 `derived_branches_are_checked_and_unique`를 바꿈): server + 그 worktree web·z.lock·
  리뷰가 있는 프로젝트에서 그룹 폴더에는 server 하나만, 브랜치는 ddak/dev-2 하나 (ddak/dev-1이 이미 있어 1번 건너뜀). 주 checkout이
  프로젝트 밖이면 프로젝트 안 worktree api·web 중 api 하나.
- Rust `skips_items_in_a_repo_left_out_of_the_group` (새로): 그룹에 없는 저장소 폴더 web-aux 안의 node_modules·.env 가져오기와
  설치는 성공으로 건너뛰고 아무것도 만들거나 돌리지 않는다. 원본에서도 저장소가 아닌 missing의 설치는 실패.
- 바꾼 Rust 시험: `failed_add_cleans_up_its_own_branch`는 같은 저장소의 두 번째 항목 대신 따로 된 저장소 두 개(a, web, web에서 훅
  실패)로 앞서 만든 a의 브랜치·worktree까지 지우는지 본다. `end_works_after_source_worktree_removed`·`end_finds_main_checkout_with_newline_in_path`는
  주 checkout을 프로젝트 밖에 둬서 (프로젝트 안이면 이제 보조 worktree를 만들지 않음) 원본 폴더가 없는 경우를 그대로 본다.
- 자체 테스트 `groupWorktree`의 브랜치 검사: server·cloned·linked는 ddak/test-1, web은 그룹에 없음.
- 대조: 묶지 않게(`main == i || true`) 하면 `one_worktree_per_repository`와 자체 테스트 검사가 실패 (`…|web-there`),
  `repo_left_out`을 끄면 `skips_items…`가 실패.
- 결과: `cargo test` 187 통과, tsc 통과, `selftest-changed`가 고른 단계(repos·groupWorktree·groupClone·groupEnd·addSession·gitGraph·
  groupErrorClear) 156 통과.

## 코드 리뷰 #767

- R1 (P2, 주 checkout을 `git_kind`로 판정): 타당. `git_kind`는 gitdir의 부모가 `.git/worktrees`일 때만 worktree로 보므로 별도 git
  폴더(`--separate-git-dir`)의 보조 worktree(`<meta>/worktrees/<이름>`)나 서브모듈(`.git/modules/<이름>/worktrees/…`)의 것도
  "repo"가 된다. 그러면 이름이 앞선 보조 worktree를 고른다. 수정: `is_main_checkout`이 `rev-parse --path-format=absolute --git-dir
  --git-common-dir`의 두 값이 같은지로 본다 (보조 worktree의 git dir은 `<common>/worktrees/<이름>`). 읽지 못하면 주 checkout 아님.
  시험 `main_checkout_of_separate_git_dir`: 별도 git 폴더와 서브모듈 모양(git 폴더가 `outer/.git/modules/z-main`) 두 경우에서
  주 checkout z-main(이름순 뒤)과 다른 커밋의 보조 worktree a-aux가 있을 때 그룹은 z-main 하나, z-main의 커밋에서 시작, 기록의
  `left_out`은 a-aux. 대조: `git_kind`로 되돌리면 `["a-aux"]`로 실패.
- R2 (P2, 준비가 "일부러 뺀 것"과 "없어진 것"을 구분하지 않음): 타당. 그룹 폴더에 없고 원본에서 저장소면 무엇이든 건너뛰어, 만들어야
  했던 저장소가 없어져도 준비가 성공했다. 수정: `group_repos`가 뺀 항목 이름(`Layout.left_out`)을 돌려주고 `create`·`reuse_one`이
  작업그룹 기록(`Record.left_out`, 예전 기록은 빈 목록)에 적는다. 준비 도우미는 `worktrees::left_out_of(group)`로 기록을 읽어 그
  목록에 있는 저장소 폴더 안의 항목만 건너뛴다. 기록이 없거나 읽지 못하면 빈 목록이라 전처럼 실패한다. 메타데이터 읽기는 쓰지 않는다.
  시험 `skips_items_in_a_repo_left_out_of_the_group`을 바꿈: 기록의 web-aux 안은 건너뜀, 원본에 저장소가 있어도 기록에 없는 api는
  가져오기·설치 모두 실패. 대조: 기록과 상관없이 건너뛰게 하면 "만들어야 했던 저장소가 없는데 건너뜀"으로 실패.
- 결과: `cargo test` 188 통과, tsc 통과, 고른 자체 테스트 단계 156 통과.

## 1차 재리뷰 #769

- R3 (P2, 새 범위: `is_main_checkout`이 두 경로를 한 번에 받아 줄로 나눔): 타당. git은 경로를 이스케이프하지 않으므로 경로에 줄바꿈이
  있으면 주 checkout도 아닌 것으로 보고, 이름순 앞인 보조 worktree를 골랐다. 수정: `--git-dir`과 `--git-common-dir`을 따로
  `git_bytes`로 읽어 끝의 줄바꿈 하나만 떼고 바이트 그대로 비교한다.
  시험 `main_checkout_with_newline_in_path` (유닉스): 프로젝트 안 주 checkout `z-ma\nin`과 다른 커밋의 보조 worktree a-aux에서
  그룹은 `z-ma\nin` 하나, 그 커밋에서 시작, `left_out`은 a-aux. 대조: 한 번에 받아 줄로 나누면 `["a-aux"]`로 실패.
- 결과: `cargo test` 189 통과. 고른 자체 테스트 단계는 154 통과·1 실패("세션 다시 시작: 확인을 받고…", addSession 단계). 이 변경이
  닿지 않는 검사라 addSession만 이 변경으로 두 번 다시 돌려 모두 통과했다. 가끔 실패하는 검사로 본다.
- 2차 재리뷰 #771: R3 해결, 차단 0. 사용자 지시("푸시하고 진행해")로 커밋·푸시.
