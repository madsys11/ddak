# 작업그룹 설정 창: 기본 설정의 그룹 더하기 (2026-12-20)

계획: `docs/groups-add-default-plan.md` (계획 리뷰 #808 → #809 차단 0, 사용자 승인 "설정 창 구현 시작해").

## 구현

- `groups.rs` `groups_defaults()`: `edit_doc(default_config())` (원문 그룹과 유효값). `lib.rs` 등록.
- `GroupsDialog.tsx`:
  - `toModel`의 그룹 만들기를 `groupOf(raw, view)`로 뺐다 (원문 그룹 배열은 `groupsOf`).
  - "＋ 그룹"이 `ContextMenu`를 창 안에 연다: 빈 그룹(지금과 같음), "기본 설정에서" 머리글, 기본 설정의 그룹(옆에 여는 곳).
  - 기본 설정의 그룹: 원문을 복사해 `groupOf`로 더한다 (`touched: false`, 원문 그대로 저장). 같은 id면 `<id>-<n>`(2부터)·이름 " n",
    `touched: true`.
  - 화면에 `orchestration: true` 원문 그룹이 있으면(저장 전 더한 것 포함) 오케스트레이션 항목은 흐리고 누를 수 없다.
  - Esc: ContextMenu는 창 캡처로 닫고 전파를 멈추지 않으므로, 창의 Escape 처리는 메뉴가 떠 있으면 창을 닫지 않는다.
- i18n: `groupsEdit.addEmpty`, `groupsEdit.fromDefaults`, `groupsEdit.orchestrationExists`.
- spec: "작업그룹 설정 창"과 "기본 설정의 그룹".

## 시험

- Rust `defaults_for_the_add_menu`: 원문이 `default_config()`와 같고, 유효값이 그룹 수만큼, id가 dev-review·design·orchestration.
- 자체 테스트 groupsDialog (설정: test + id `design` 그룹):
  - 메뉴에 빈 그룹과 기본 설정의 세 그룹, 메뉴에서 Esc → 메뉴만 닫히고 창은 그대로(버릴지 묻지 않음).
  - Design → `design-2`·"Design 2"(세션·규약·결과물·여는 곳은 기본 원문 값), Orchestration → 원문 그대로, 다시 열면 오케스트레이션
    항목 흐림·눌러도 더하지 않음, 빈 그룹 `group-1`, 앞의 두 그룹은 원문 그대로.
  - 대조: 창의 Esc 조건을 빼면 첫 검사 실패(창이 닫힘), id 겹침 처리를 빼면 저장 실패, 오케스트레이션 흐림을 빼면 둘째가 더해져 실패.

## 코드 리뷰 #812

- R1 (P2, 최소 지원 WebKit에 없는 structuredClone): 타당. `tauri.conf.json` minimumSystemVersion 11.0, `vite.config.ts`도
  Safari 14에 맞추는데 structuredClone은 Safari 15.4부터다. 앱의 다른 곳에서는 쓰지 않는다.
  수정: 원문은 Rust가 준 JSON 값이라 `JSON.parse(JSON.stringify(raw))`로 복사한다.
  시험: groupsDialog에서 디자인을 더하는 동안 `globalThis.structuredClone`을 지우고 더한다(design-2·원문 비교 그대로 통과).
  대조: structuredClone으로 되돌리면 더하는 중 예외로 창이 사라져 그 단계가 예외로 실패한다.
  결과: groupsDialog 23 통과·0 실패, tsc 통과.
- 1차 재리뷰 #814: R1 해결, 차단 0.
  사용자 지시("커밋하고 푸시한 뒤 재설치해")로 커밋·푸시.
