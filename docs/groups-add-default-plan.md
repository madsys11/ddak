# 작업그룹 설정 창: 기본 설정의 그룹 더하기 (계획)

## 배경

- 기본 설정(`groups.rs` TEMPLATE)에 새 그룹이 생겨도 이미 있는 `groups.json`은 바뀌지 않는다 (docs/spec.md "기본 설정의 그룹").
  오케스트레이션 그룹만 읽을 때 끝에 더한다 (`with_orchestration`).
- 그래서 디자인 그룹(11-04)보다 먼저 만든 설정에는 디자인 그룹이 없고, ＋ 메뉴·lead의 `list_groups` 어디에도 나오지 않는다
  (2026-12-20 리얼당구 오케스트레이션에서 확인).
- 설정 창의 "＋ 그룹"은 빈 그룹(세션 dev 하나)만 만든다. 디자인 그룹을 손으로 만들려면 규약·두 역할 글·결과물 폴더를 모두 넣어야 한다.
- 이번 사용자 설정은 파일에 기본 `design` 그룹을 직접 더해 풀었다 (백업 `groups.json.bak-20261220-before-design`).
  이 계획은 같은 일을 앱 안에서 하게 한다.

## 동작

- "＋ 그룹"을 누르면 메뉴:
  - "빈 그룹": 지금과 같다.
  - 구분선 아래 "기본 설정에서" 머리글과 기본 설정의 그룹들(기본 설정 순서: Dev + Review, Design, Orchestration).
    항목 옆에 여는 곳(새 worktree / 프로젝트 폴더)을 흐린 글로 보인다 (＋ 메뉴의 작업그룹 항목과 같은 모양).
- 기본 설정의 그룹을 고르면 그 그룹을 목록 끝에 더하고 고른다. 저장하기 전에는 파일이 바뀌지 않는다 (다른 편집과 같다).
- 더한 그룹은 고치지 않으면 기본 설정의 원문 그대로 쓴다 (`cli` 형식, 규약·역할 글, `opens`·`output`·`description`). 그래서
  나중에 틀 인자가 바뀌어도 따라간다. 칸을 고치면 지금처럼 그 유효값으로 쓴다.
- id가 겹치면: 같은 id의 그룹이 이미 있으면 `design-2`처럼 비어 있는 id로 더한다 (고친 그룹으로 보아 유효값으로 쓴다). 이름은
  그대로라 목록에서 구분되게 이름 뒤에도 " 2"를 붙인다.
- 오케스트레이션: 파일에 `orchestration: true`인 그룹이 있으면 그 항목은 흐리고 누를 수 없다 (`duplicateOrchestration`, 하나만).
  없으면 더할 수 있다. 더해 저장하면 읽을 때 더하던 것(`with_orchestration`) 대신 파일의 것을 쓴다.

## 구현

- Rust `groups.rs`: 명령 `groups_defaults()` → `edit_doc(default_config())`의 결과(원문 그룹 배열과 유효값 view)를 돌려준다.
  `lib.rs`에 등록.
- `GroupsDialog.tsx`:
  - `toModel`의 그룹 하나 만들기(원문 + view → EGroup)를 함수로 빼서 기본 설정의 그룹에도 쓴다. 더한 그룹은 `raw`가 원문,
    `touched: false` (원문 그대로 저장). id가 겹쳐 바꾼 경우만 `touched: true`.
  - "＋ 그룹"이 메뉴를 연다 (`ContextMenu.tsx`, 키보드 포함. 설정 창은 아직 메뉴를 쓰지 않으므로 창 위에 뜨고 Esc가 메뉴만 닫는지
    확인한다. ContextMenu의 Escape 캡처는 전파를 멈추지 않으므로 메뉴가 떠 있으면 GroupsDialog의 Escape 처리가 메뉴만 닫게 잇는다,
    계획 리뷰 #809). 창을 열 때 `groups_defaults`를 한 번 읽는다. 읽지 못하면
    메뉴에 "빈 그룹"만.
- i18n(en·ko): `groupsEdit.addEmpty`, `groupsEdit.fromDefaults`, `groupsEdit.orchestrationExists`.
- spec: "작업그룹 설정 창"에 위 동작, "기본 설정의 그룹"에 이미 있는 설정은 설정 창에서 더할 수 있다는 줄.

## 시험

- Rust: `groups_defaults`의 그룹 원문이 `default_config()`의 그룹과 같고 view가 그 수만큼 있음.
- 자체 테스트 groupsDialog:
  - 디자인 그룹이 없는 설정에서 ＋ 그룹 → Design → 저장 → 파일의 끝 그룹이 기본 설정의 `design` 원문과 같음, 다른 그룹 그대로.
  - 다시 Design을 더하면 id `design-2`, 저장한 파일에서 검증 통과.
  - 파일에 오케스트레이션 그룹이 있으면 그 항목이 흐리고 눌러도 더하지 않음.
  - "빈 그룹"은 지금과 같음 (기존 검사).
  - 대조: 더한 그룹을 touched로 만들면 원문 비교가 실패.

## 범위 밖

- 이미 있는 그룹을 기본 설정으로 되돌리기, 기본 설정이 바뀌었을 때 알리기.
- 읽을 때 디자인 그룹을 자동으로 더하기: 일부러 지운 사용자와 구분할 수 없어 하지 않는다.

## 리뷰

- 계획 리뷰 #808 → #809: 차단 0. 메뉴 Esc 연결을 구현 조건으로 적었다.
