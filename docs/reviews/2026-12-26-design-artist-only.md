# 디자인 그룹을 아티스트 혼자인 그룹으로 — 리뷰 기록

계획: `docs/design-artist-only-plan.md`

## 사용자 결정

- 2026-12-26: 오케스트레이션 → director → artist 3단계가 소통만 어렵게 한다. 디자인 그룹을 아티스트 혼자인 그룹으로
  (오케스트레이션 그룹에 아티스트를 넣는 안 대신, 개발 세션의 권고).
- 같은 날: 아티스트는 claude로. 계획 리뷰 요청(#829) 뒤, 리뷰 시작 전에 계획을 고치고 대상 변경을 알렸다 (#830).

## 계획 리뷰 #831 (대상: c1799d8 + 계획, #830 상태)

### R1 · P2 · 차단 — 읽을 때 자동 바꾸기와 설정 창

- 판단: 타당.
- 근거: `groups.rs` edit_doc은 `upgrade` 뒤 `view_of`로 view를 만든다. `GroupsDialog.tsx` toModel은 원문 세션
  `rawSessions`를 돌며 `view.sessions[j]`를 읽는다. 읽을 때 세션 수를 둘 → 하나로 바꾸면 둘째에서 `sv`가 undefined이고,
  첫째도 원문 director와 바뀐 artist가 짝지어진다.
- 수정: 자동 바꾸기를 넣지 않는 쪽을 추천으로 바꿨다 (계획 5). 사용자가 설정 창에서 디자인 그룹을 지우고 "기본 설정에서"로
  다시 더한다. 설정 창만 빼고 바꾸는 방식은 설정 창(director 보임)과 새 탭(아티스트 혼자)이 어긋나고, 그 그룹을 조금만 고쳐
  저장해도 director가 돌아오는 문제가 남는다. 사용자가 자동 바꾸기를 고를 때의 설계(실제로 쓰는 값에서만 바꾸고 설정 창은
  원문과 안내, 시험 목록)는 계획 5에 남겼다.
- 1판 → 2판 바꾸기는 지금 그대로 두고, 그 조건이 쓰는 2판 글을 상수로 남긴다고 적었다.

### Q1 — director CLI 조건

- 답: 자동 바꾸기를 넣는다면 조건에 넣는다 (director가 claude이고 읽기 전용 아님, artist가 codex이고 추가 인자 없음).
  계획 5의 "사용자가 자동 바꾸기를 고르면"에 적었다. 추천안(자동 바꾸기 없음)에서는 해당하지 않는다.

## 계획 1차 재리뷰 #833

- R1 해결, Q1 답변 확인, 차단 0. 남은 것: 기존 설정 자동 바꾸기를 넣을지 (사용자 결정).
- 사용자 결정: 기존 설정은 그대로 두기(자동 바꾸기 없음), "구현 시작".

## 구현

- `groups.rs`:
  - TEMPLATE의 design 그룹: 세션 artist(cli claude) 하나, 설명 `@DESIGN_DESCRIPTION@`.
  - 새 상수 `DESIGN_RULES`·`ARTIST_ROLE`·`DESIGN_DESCRIPTION` (계획 글 그대로). 2판 글은 `v2_design_rules()`·`v2_director_role()`·
    `V2_ARTIST_ROLE`로 이름을 바꿔 1판 → 2판 upgrade에만 쓴다. 2판 그룹은 읽을 때 바꾸지 않는다.
  - 시험: `design_group`을 아티스트 혼자로 고침(세션·인자·규약 문구·director 없음·CLI 이름 없음·`{output}` 경로),
    `group_kinds`에 2판 그대로 유지 시험, `cli_templates`·`codex_resumes_its_own_thread`는 기본 설정에 쓰기 가능 codex가 없어져
    틀(`codex_template(false)`)로 직접 확인.
- `selftest.ts` 시나리오 corrupt의 기본 설정 검사: 디자인 그룹이 claude artist 하나인지.
- spec: CLI 틀, 기본 설정의 그룹(1판·2판), 디자인 그룹 규약.
- 확인: cargo test 205 통과. 대조: TEMPLATE의 artist를 codex로 되돌리면 `design_group`·`cli_templates`가 실패한다.
- `selftest-changed` (main 12단계 + restart·corrupt·resume): tsc·cargo 통과, 자체 테스트 276 통과·3 실패.
  - sessionFollow curl 시간 초과: 알려진 실패.
  - orchestration "프로젝트를 뺐다 다시 넣어도 … pg-1", "작업그룹 목록: …": 기준 c1799d8(stash)에서 같은 단계 묶음을 돌려도
    같은 "pg-1" 실패와 같은 계열의 "작업그룹 목록" 실패가 났다 (sessionFollow 예외 뒤에 이어 돌 때). orchestration 단계만 따로
    돌리면 지금 변경으로 통과한다. 이 변경과 무관하다.
  - 새 검사 "작업그룹: 디자인 그룹은 claude artist 하나" 통과.

## 코드 리뷰 #838

- 차단 0. 리뷰어가 순수 Rust 검사 6개, tsc, 선택표 --check, git diff --check를 직접 돌려 통과를 확인했다.
- 사용자 지시("커밋하고 푸시한 뒤 재설치해")로 커밋·푸시.
