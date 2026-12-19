# 작업그룹 정리 4단계: lead가 하위 그룹을 점검·닫기

계획 `docs/group-cleanup-plan.md` 4단계 (계획 리뷰 R5 반영). 사용자 결정 (2026-12-19): `close_group`은 `tab`·`end` 모두 매번 사용자
승인을 받는다. 리얼당구 정리 때 lead는 그룹을 닫는 도구가 없어 정리를 다 하고도 사용자 클릭을 기다렸다 (리포트 4번).

## 바꾼 것

- `orch.rs`:
  - `Child { tab, cwd, worktree }`: `orch_state`가 `children`(선택, 예전 호출은 빈 목록)도 받아 `Head`에 둔다. `child(…)`.
  - 요청에 `close: Option<(탭, mode)>`. `request_close`: 지금 열린 오케스트레이션의 하위 탭만, mode는 `tab`·`end`, 프로젝트 폴더
    하위(`worktree` 아님)에 `end`면 요청을 만들지 않고 오류. 요청 내용 글(`Request::subject`)로 기록 문구를 만든다.
  - `answer`: 닫기 요청을 승인하면 그 하위 탭이 아직 있으면 `Stage::Closing { started: false }`와 `Answered::Close`(없으면
    `failed`(gone)). 자리는 쓰지 않는다. `close_start`(한 번), `close_timeout`(받지 않았으면 `failed`(timeout)),
    `close_done`(closed·ended·failed). `new_page`가 하던 닫기를 `failed`(reload)로.
  - `Finished`에 자세한 까닭(`detail`)을 더했고, 넷째 칸은 종류 대신 요청 내용 글. `finished`의 문구에 closed·ended·gone·blocked.
  - lead 도구 `group_status`(승인 없이 `worktrees::status_report`, 프로젝트 폴더 하위는 그 말만)와 `close_group`(요청 기록
    `action: close`, 탭, mode를 채팅에 `@user`로). `answer_request`가 닫기를 승인하면 `orch-close`를 보내고 15초 뒤 확인한다.
  - 명령 `orch_close_start`, `orch_close_done`.
- `chat.rs`: `RequestRecord`에 `action`·`tab`·`mode`(선택), `RequestResult`에 `detail`(선택). lead 도구 목록·설명에 둘을 더함.
- `worktrees.rs` `status_report`: 끝내기 점검을 글로 (저장소마다 상태, 다른 항목, 기록 없음, 막는 것). `create`를 시험 전용으로
  (3단계 뒤 앱은 `create_claimed`만 써서 경고가 났다).
- `Workspace.tsx`: `orch_state`에 하위 탭(키·폴더·worktree인지). `orch-close`를 받으면 그 오케스트레이션이 이 화면에 있을 때
  `orch_close_start` 뒤, `tab`이면(또는 worktree가 아니면) 탭을 닫고 `closed`, `end`면 끝내기 창과 같이 그 폴더 탭들의 세션을
  끝내는 중으로 표시하고 `group_end` → 성공이면 그 폴더의 탭을 닫고 `ended`(남긴 브랜치), 실패면 세션을 끝낸 뒤였으면 다시 띄우고
  `failed`(blocked, 코드와 까닭).
- `orchRequest.tsx`: 닫기 요청 카드(묻는 글, 하는 일, 승인 단추 "Close Tab"·"End", 폰의 확인 글), 결과 글(closed·ended·gone·
  blocked). 맥 채팅 패널과 폰이 같은 컴포넌트.
- i18n(en·ko), spec "lead가 하위 그룹 점검·닫기".

## 시험

- Rust `close_requests_follow_answers` (orch.rs): 하위가 아님·프로젝트 폴더 하위의 end·모르는 mode·다른 오케스트레이션 거절 →
  승인하면 `Answered::Close`(자리를 쓰지 않음), 한 번만 받음, 받았으면 시간으로 끝내지 않음, `ended`와 detail → 거절 → 받지 않으면
  timeout → 승인할 때 하위가 없어졌으면 gone → 하던 닫기는 새로 고침으로 reload.
- chat.rs 도구 목록 시험에 두 도구.
- 자체 테스트 `orchestration`(4단계 묶음 뒤): pg(프로젝트 폴더)·wt(worktree) 하위에서 lead의 group_status(pg는 끝낼 것 없음, wt는
  저장소별 상태와 "Ending it is not blocked"), pg에 end는 요청 없이 거절 → pg에 tab 요청 → 카드가 `close-tab`·"Close Tab", 승인하면
  탭이 닫히고 결과 closed → wt에 end 요청 → 승인하면 결과 ended, 탭이 닫히고 worktree 폴더가 없어짐.
- 대조: 화면의 `orch-close` 처리를 끄면 두 승인 검사가 실패 (tab은 결과 없음, end는 15초 뒤 `failed`(timeout)).
- 결과: `cargo test` 203 통과, tsc 통과, orchestration 단계 40 통과.
- 전체 자체 테스트(단계 묶음을 마침): main이 `terminalContrast` 시간 초과(300초) 뒤 멈춤. 그 앞의 실패는 3단계 때와 같다(트리 화살표,
  폰 이름·폰 채팅, 배율). restart·corrupt·resume 시나리오는 통과. 작업그룹·orchestration 단계는 그 뒤라 따로 돌렸다 (위 결과).

## 코드 리뷰 #799

- R1 (P2, 옛 닫기 요청이 같은 이름의 새 하위 탭에 적용됨): 타당. 요청이 이름·mode만 가져, 그 탭을 닫고 같은 이름(빈 번호를 다시
  씀)으로 새로 연 탭이나 끝낸 뒤 같은 이름으로 새로 만든 worktree 그룹을 승인한 옛 요청이 닫거나 끝낼 수 있었다. 경로도 다시 쓰인다.
  수정: 하위 탭마다 `uid`(Workspace 모듈의 화면별 무작위 값 + 탭 번호. 탭 번호는 한 화면 안에서 다시 쓰지 않고, 화면이 다시 읽히면
  값이 달라진다)를 `orch_state`의 `Child.uid`로 알린다. `request_close`가 그때의 uid를 요청에 고정하고, `answer`는 같은 이름이면서
  같은 uid인 하위만 찾는다(아니면 `failed`(gone)). `orch-close`에 uid를 실어 보내고, 화면도 uid가 같은 탭만 닫거나 끝낸다.
  시험: Rust `close_requests_follow_answers`에 "요청 뒤 같은 이름의 새 탭(uid가 다름)으로 바뀌면 승인해도 gone". 자체 테스트
  orchestration에 "pg 닫기 요청 → 그 탭을 직접 닫고 pg를 다시 엶(pg-1) → 옛 요청 승인 → failed·gone, 새 pg-1은 남음".
  대조: Rust가 uid를 보지 않게 하면 Rust 시험이 실패.
- R2 (P2, 앞서 보관한 곳이 lead의 끝내기 결과에서 빠짐): 타당. 성공 응답의 `archived`와 실패 응답(`EndError.archived`)을 버렸고,
  성공하면 보관 목록 파일도 지워져 채팅 결과에만 남길 수 있었다. 수정: `orchRequest.tsx` `endDetail(kept, archived)`(남긴 브랜치와
  "Uncommitted changes were saved to: …")로 ended의 detail을, 실패(blocked)는 "코드: 까닭"에 보관한 곳을 붙인다.
  시험: workspaceStateUnit에 endDetail(둘 다, 보관만, 없음). 대조: 보관한 곳을 빼면 실패.
- 결과: `cargo test` 203 통과, tsc 통과, 자체 테스트 workspaceStateUnit·orchestration 59 통과.
- 1차 재리뷰 #801: R1·R2 해결, 차단 0. 사용자 지시("커밋하고 푸시한 뒤 재설치해")로 커밋·푸시.
