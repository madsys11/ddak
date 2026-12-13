# 창 구분선 더블클릭으로 같은 크기 (2026-12-10)

## 요청 (사용자)

arcfall 원본 탭에 창이 셋(dev, reviewer, artist)인데 artist만 크다. 직접 조절하지 않았다. 파일 트리·채팅 패널처럼 구분선을
더블클릭하면 모두 같은 크기로 맞춰지게 한다.

## 원인 (artist만 큰 이유)

- 저장된 배치: `row(0.5, row(0.5, dev, reviewer), artist)`. dev 25%, reviewer 25%, artist 50%.
- 작업그룹을 처음 열면 `layout.ts` `row`로 1/3씩이다. 아침에 reviewer를 끝내 창이 닫히고(dev·artist 반반), 세션 추가로 reviewer를
  다시 넣었다. 세션 추가는 포커스된 창(dev)을 반으로 나눈다 (`addSession` → `split`, 비율 0.5).
- 세션 추가·분할의 나누는 방식은 이번에 바꾸지 않는다 (사용자가 요청한 것은 더블클릭으로 맞추기).

## 구현

- `src/layout.ts` `equalize`: 탭 전체에서 같은 방향으로 이어 나눈 칸들이 같은 크기가 되게 각 가지의 비율을
  `a쪽 칸 수 / 전체 칸 수`로 고친다. 다른 방향으로 나눈 부분은 한 칸으로 센다 (`cells`). 트리 모양은 그대로 둔다.
  - `[dev|reviewer]|artist` → 세 칸 1/3씩. `[A | (B / C)]` → A 반, B·C 위아래 반반.
- `src/Workspace.tsx`: 구분선(`.divider`)의 `onDoubleClick` → `equalize` 동작(그 탭). 구분선에 안내(`title`, i18n
  `pane.dividerHint`, en·ko). 끌기(`ratio`)와 달리 바로 저장한다 (모아 저장하는 `slowSave`는 끌기만).
- 범위: 더블클릭한 구분선이 속한 묶음이 아니라 그 탭 전체를 맞춘다. 사용자가 "모두 같은 크기"를 요청했고 탭 하나가 작업그룹
  하나라서 설명이 단순하다.
- `docs/spec.md` "탭 · 분할 · 단축키"에 구분선 끌기·더블클릭을 적었다.

## 확인

- tsc 통과.
- 자체 테스트 (Windows, Git Bash로 옮긴 main 시나리오):
  - `workspaceStateUnit` 새 검사 3개 통과: `[A|B]|C` 1/3씩, 다른 방향은 한 칸, 창 하나와 트리 모양 그대로. `equalize`를 아무것도
    하지 않게 바꾸면 앞의 둘이 실패한다 (확인함).
  - `tabsAndSplits` 새 검사 통과: 왼쪽 30% | (오른쪽 위 20% / 아래)로 끈 뒤 구분선을 더블클릭하면 좌우·위아래 모두 반반.
    `onDoubleClick`을 비우면 실패한다 (확인함, `0.30x1.00 0.70x0.20 → 그대로`).
  - 같은 단계의 `projectStart`("없는 폴더 오류"), "탭: 새 탭도 루트에서 시작", "포커스: 여백 클릭이 포커스 상태(테두리)에도
    반영", "⌘1" 시간 초과는 변경을 빼고(stash) 돌려도 똑같이 난다. Windows 쪽 기존 실패다 (앱 창이 앞에 없을 때의 포커스 등).
  - 분할 위치를 바꾸는 검사는 포커스 이동에 기대야 해서 Windows에서 믿을 수 없어 넣지 않았다. 같은 방향으로 이어 나눈 경우는
    단위 검사가 본다.
- 실제 마우스 더블클릭: 합성 `dblclick`으로 확인했다. 구분선은 파일 트리·채팅 막대(`Resizer.tsx`)와 같은 방식(pointerdown에서
  `preventDefault`, `onDoubleClick`)이고 그쪽 더블클릭은 사용자가 쓰고 있다.
