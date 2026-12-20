# 오케스트레이션 lead 규약: 작업그룹 파일은 그 그룹이 여는 폴더 안에

## 배경

리얼당구 오케스트레이션에서 lead가 디자인 그룹을 열면서(채팅 #3618) 산출물 폴더를 프로젝트 밖
(`~/rbb-wip/design-sns-20261220/`)으로 정했다. artist(codex)는 `-s workspace-write`로 떠서 프로젝트 폴더
(`/tmp`·TMPDIR 포함) 밖에는 쓸 수 없으므로, 시안을 `drafts`에 복사할 때마다 codex가 사용자 승인을 받았다.

- 2026-12-20 artist 세션(01a29176): 승인 요청 2번, 둘 다 프로젝트 밖 `drafts`로 복사 (23분, 8분 멈춤).
  codex 로그(12/16부터)의 승인 기록은 이 2건뿐이다. 이미지 생성·읽기·`/tmp` 쓰기·채팅 도구는 승인 없이 돌았다.
- 복사할 파일 이름이 매번 달라서 codex의 "항상 허용"(명령 앞부분 규칙)으로도 다음 요청을 막지 못한다.
- 디자인 그룹의 기본 산출물 폴더(`output: design/{name}` → 프로젝트 안 `design/design-1`)를 썼다면 승인이 필요 없었다.
- lead는 그 기본 폴더를 알 길이 없다: `list_groups`는 종류마다 id·이름·여는 곳·설명만 보인다 (`orch.rs` list_groups).

## 바꾸는 것

1. 오케스트레이션 규약(`groups.rs` `ORCH_RULES_TAIL`)에 한 줄을 더한다 (lead와 오케스트레이션 reviewer가 받는다).
   > (11) Keep each work group's files inside the folder it opens in (the project folder or its new worktree); never
   > point a work group to a place outside it. Its sessions cannot write outside their folder without asking the user
   > each time. A work group with an output folder (list_groups shows it) keeps its results there, unless the project
   > already has its own place for them inside that folder. Reference files may stay anywhere, since reading is allowed.
   - 하위 그룹의 규약(디자인 (9) "프로젝트에 이미 폴더 규칙이 있으면 기본 경로 대신 따른다")과 맞춘다 (리뷰 #817 R3):
     우선순위는 "여는 폴더 밖 금지" > "그 폴더 안의 프로젝트 자체 규칙" > "결과물 폴더(output)"다.
     디자인 (9)는 그대로 둔다. 프로젝트 규칙도 여는 폴더 안이면 (11)과 함께 지켜진다.
2. 결과물 폴더(`output`)를 lead에게 보인다 (리뷰 #817 R2: 지금은 이 값이 lead 도구까지 오지 않는다).
   - `orch.rs` `Kind`에 `output: Option<String>`(없으면 None, `#[serde(default)]`)을 더한다.
   - `Workspace.tsx` `kindsKey`가 그룹의 `output`을 함께 보낸다 (`orch_state`의 kinds).
   - `list_groups`의 종류 줄에, 결과물 폴더가 있는 종류는 그 틀을 덧붙인다.
     예: `- design (Design): opens in the project folder; results go to design/<work group name>. …`
     (`{name}`은 그 그룹의 이름, 예 `design-1`. 열기 전에는 이름을 모르므로 틀을 보인다.)
3. `docs/spec.md`의 오케스트레이션 규약 항목과 `list_groups` 설명을 같이 고친다.

## 하지 않는 것

- codex에 `--add-dir`로 밖의 폴더를 쓰게 하는 것 (작업그룹 열기 요청에 쓰기 폴더 더하기): 이번 원인은 lead가 밖을
  고른 것이라 규약으로 막는다. 밖의 폴더가 꼭 필요해지면 따로 계획한다.
- 디자인 그룹이 아닌 그룹(`opens: worktree`)의 쓰기 범위 바꾸기: 지금처럼 그 worktree 안이다. 규약 (11)이 같이 적용된다.
- 이미 `groups.json`에 저장된 오케스트레이션 그룹의 규약 고치기: 저장된 글은 그대로 둔다 (다른 기본 글 변경과 같다).
  파일에 오케스트레이션 그룹이 없으면 읽을 때 기본 설정에서 더하므로(`with_orchestration`) 새 규약이 바로 들어간다.
  지금 사용자의 파일이 이 경우다.

## 적용 시점

규약은 창을 만들 때 프롬프트로 정해 그 창의 저장 상태에 함께 저장하고, 복원·이어서 하기·세션 다시 시작도 저장된
프롬프트를 쓴다 (`Workspace.tsx` promptOf → `workspaceState.ts` toSaved/fromSaved → commandOf. 리뷰 #817 R1).
그래서 새 규약은 **이 변경 뒤 새로 여는 오케스트레이션부터** 적용된다. 이미 열린 창의 프롬프트는 바꾸지 않는다.

- 지금 열린 리얼당구 lead에는 사용자가 채팅이나 그 창에서 같은 내용을 직접 알린다
  (예: "하위 작업그룹의 파일은 그 그룹이 여는 폴더 안에 두고, 디자인 그룹 산출물은 기본 폴더 design/<이름>에 둔다").
  오케스트레이션을 닫고 다시 열어도 새 규약을 받는다.
- 이미 열린 창의 저장된 프롬프트를 새 설정으로 갱신하는 것은 이번 범위가 아니다 (따로 설계한다면 사용자 결정).

## 시험

- Rust 단위 테스트
  - 기본 설정 오케스트레이션 그룹의 규약에 (11)이 있다.
  - `Kind`가 `output` 없는 옛 모양도 읽는다 (serde 기본값).
  - `list_groups` 종류 줄: output이 있는 종류는 `results go to design/<work group name>`이 붙고, 없는 종류(dev-review)는 붙지 않는다.
- 앱 자체 테스트 orchestration: 화면이 알린 종류로 lead의 실제 `list_groups` 도구를 불러, 결과물 폴더가 있는 그룹 종류의 줄에
  그 틀이 나오는지 본다 (Group.output → kindsKey → orch_state → Kind → list_groups 전체 경로. 리뷰 #817 R2).
  시험 설정에 결과물 폴더가 있는 종류가 없으면 그 시험의 groups.json에 하나 더한다.
- 대조: `kindsKey`에서 output을 빼면 자체 테스트가, 덧붙이는 코드를 끄면 Rust 시험이 실패한다.
- `selftest-changed`가 고른 단계도 돌린다.
