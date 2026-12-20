# 오케스트레이션 lead 규약: 작업그룹 파일은 여는 폴더 안에 (계획 리뷰)

계획: `docs/orch-output-rule-plan.md`. 사용자 지시: "lead 규약 계획 작성해".

## 계획 리뷰 #817

- R1 (P2, 타당): 프롬프트는 창을 만들 때 정해 저장되고(`Workspace.tsx` promptOf, `workspaceState.ts` toSaved),
  복원(fromSaved)·세션 다시 시작(restartPane은 resumed만 바꿈)·commandOf가 저장된 `s.prompt`를 쓴다. 소스로 확인.
  → 적용 시점을 "새로 여는 오케스트레이션부터"로 고치고, 지금 lead에는 사용자가 직접 알리는 방법을 적었다.
  열린 창의 프롬프트 갱신은 범위 밖(사용자 결정 사항)으로 명시.
- R2 (P2, 타당): `orch.rs` Kind에 output이 없고 `Workspace.tsx` kindsKey도 output을 보내지 않는다. 소스로 확인.
  → Kind.output·kindsKey 전송을 변경에 넣고, 자체 테스트로 Group.output → list_groups 전체 경로를 확인하도록 했다.
- R3 (P2, 타당): 새 (11)의 "output에만"과 디자인 (9)의 "프로젝트 규칙이 있으면 그것을"이 충돌한다 (`groups.rs` 디자인 규약 (9)).
  → (11)을 "여는 폴더 밖 금지 > 그 폴더 안의 프로젝트 규칙 > output" 순서로 고쳤다.
- 1차 재리뷰 #819: R1·R2·R3 해결, 차단 0.

## 구현

사용자 승인: "구현 시작해".

- `groups.rs` `ORCH_RULES_TAIL`에 (11)을 더했다 (계획의 문구 그대로).
- `orch.rs` `Kind.output`(`#[serde(default)]`)과 `kind_line`: 결과물 폴더 틀이 비어 있지 않으면 `; results go to <틀>`을
  붙이고 `{name}`은 `<work group name>`으로 보인다. `list_groups`가 이 함수로 종류 줄을 만든다.
- `Workspace.tsx` `kindsKey`가 그룹의 `output`을 함께 보낸다.
- `docs/spec.md`: `list_groups` 설명과 오케스트레이션 규약(8~11).

## 시험

- Rust: `kind_lines_show_the_output_folder`(옛 모양 읽기, 결과물 폴더 표시, 빈 틀은 안 보임), `default_is_valid`에 (11) 확인.
  `cargo test` 205 통과.
- 자체 테스트 orchestration: 시험 설정의 wt 그룹에 `output: out/{name}`을 주고, lead의 실제 `list_groups`에
  `- wt (WT): opens in a new git worktree; results go to out/<work group name>.`이 나오고 pg 줄에는 없는지 본다. 통과.
- 대조:
  - `kindsKey`에서 output을 빼면 자체 테스트의 그 검사가 실패한다 (exit 1).
  - `kind_line`에서 결과물 폴더를 빼면 Rust 시험이 실패한다.
- 전체 자체 테스트(Workspace.tsx라 full): 626 통과. main은 예전과 같은 연쇄(projects "첫 프로젝트로" 시간 초과 뒤
  sessionCli·cliChip 시간 초과)로 cliChip에서 멈췄다. 그 앞 실패도 기존 목록(폰·배율·프로젝트 상태·채팅 패널·sessionFollow·Git Graph·
  작업그룹 종류 키보드)과 같고, 새로 본 것은 terminalSearch(검색 막대)·tabsAndSplits(탭 폭 165 vs 160) 둘이다.
  - 두 단계만 따로: 이 변경에서 "검색: 다시 열면 빈 입력, ×로 닫힘" 실패, 탭 폭은 통과.
  - 기준 b6a18d5(변경을 stash로 뺀 상태)에서 같은 두 단계를 두 번: 두 번 모두 같은 검색 실패. 이 변경과 무관하다.

## 코드 리뷰 #822

- R1 (P2, 타당): `kind_line`이 결과물 폴더 틀을 trim해서 보였다. 프롬프트의 `{output}`은 원문 그대로 채우고(`useGroups.ts` outputOf),
  설정 창도 원문을 저장하므로, 틀에 앞뒤 공백이 있으면 lead에게 실제와 다른 경로를 안내한다. 소스로 확인.
  - 수정: trim은 비어 있는지 볼 때만 쓰고, 보이는 경로는 원문이다. 앞뒤에 공백이 있으면 따옴표로 감싸 드러낸다.
  - 시험: `kind_lines_show_the_output_folder`에 `" drafts/{name} "` → `results go to " drafts/<work group name> "`.
    대조: 예전처럼 trim하면 실패한다.
  - 결과: cargo test 205 통과, orchestration 자체 테스트 통과.
- 1차 재리뷰 #824: R1 해결, 차단 0.
  사용자 지시("커밋하고 푸시한 뒤 재설치해")로 커밋·푸시.
