# 작업그룹 정리 3단계: 남은 작업그룹·브랜치 정리 창

계획 `docs/group-cleanup-plan.md` 3단계 (계획 리뷰 R4 반영). 사용자 결정 (2026-12-19): 병합 안 된 남은 브랜치에 "보관 태그 달고
지우기"를 넣는다. 사용자 요청(2026-12-19): 작업그룹을 새로 추가하면 늘 마지막 번호 다음이 생겼다 → 남은 폴더·브랜치가 번호를 쥐고
있었다 (번호 규칙은 이미 1번부터 처음 쓸 수 있는 번호). 정리할 곳이 없었다.

## 바꾼 것

- `worktrees.rs`:
  - `leftovers(home, project, open, busy, full)`: 작업공간 폴더 아래 작업그룹 폴더 중 탭이 쓰는 폴더(`open`, 그 안 포함)와 터미널이
    도는 폴더(`busy` = `pty::running_under`)를 뺀 것 (full이면 `status` 점검). `group_repos`의 저장소마다 `refs/heads/ddak/` 브랜치 중
    작업그룹 폴더의 것(`branch_of_group`: `ddak/<폴더>` 또는 `ddak/<폴더>-…`)을 뺀 것 (full이면 HEAD..sha 커밋 수, `--contains`로
    `ddak/*` 말고 다른 로컬 브랜치에 있는지, `branch_in_use`).
  - `cleanup_branch(…, sha, archive)`: 프로젝트 저장소·`ddak/` 브랜치만, 그 이름의 폴더가 있으면 `inGroup`, 쓰는 중이면 `inUse`·확인
    못하면 `unchecked`. archive면 `archive/<브랜치>-<UTC>`(-2…) 태그를 sha에 `update-ref … ""`로 (못 달면 지우지 않음), 아니면 sha가
    HEAD의 조상이거나 다른 브랜치에 있어야(`unmerged`). 지우기는 `update-ref -d <ref> <sha>` (실패 `changed`).
  - 명령 `group_leftovers`, `group_leftover_count`(점검 없이 수), `group_branch_cleanup`, `group_cleanup_empty`(`remove_if_empty`:
    `.DS_Store`만 있으면 빈 것). `lib.rs`에 등록.
- `CleanupDialog.tsx` (새 파일): 남은 작업그룹 폴더(상태 한 줄, "End Work Group…" → `EndGroupDialog`, 닫으면 다시 읽음)와 남은
  브랜치(상태, "Delete" 또는 "Tag and Delete", 쓰는 중이면 단추 끔). 한 일·오류 줄. 닫을 때 `group_cleanup_empty`.
  `tabFolders`: 떠 있는 Workspace의 작업그룹 줄 폴더, 없으면 저장된 탭(`workspace_load`)의 폴더.
- `Sidebar.tsx`: 프로젝트 메뉴 "Clean Up Leftover Work Groups…", 펼친 프로젝트에 남은 것이 있으면 "N left" 표시(누르면 창). 수는
  펼칠 때·작업그룹 줄이 바뀔 때·창을 닫을 때 다시 센다.
- i18n(en·ko), App.css(`.project-chip.leftover`, `.cleanup-section`), spec "남은 작업그룹 정리".
- `selftest-plan.json`: 새 단계 `groupCleanup`(deps groupEnd), `CleanupDialog.tsx` 규칙, worktrees 묶음·EndGroupDialog 규칙에 더함.

## 시험

- Rust `leftovers_list_and_cleanup`: 탭이 쓰는 g-1은 빠지고 폴더 없는 ddak/g-2(병합 안 된 커밋 1)만 → 탭이 없으면 g-1도 (점검과
  함께), busy면 빠짐 → 그냥 지우기는 `unmerged` → 보관 태그 달고 지우기(태그가 그 sha) → 번호가 비어 새 작업그룹이 g-2 → 병합된
  ddak/x-9·다른 브랜치에 있는 ddak/y-1은 그냥 지움 → 움직인 브랜치 `changed`, 다른 worktree에 체크아웃된 브랜치 `inUse`, 폴더가 있는
  브랜치 `inGroup`은 남음 → 프로젝트 밖 저장소·ddak/ 아닌 브랜치 거부.
- Rust `removes_only_empty_workspace_folder`.
- 자체 테스트 `groupCleanup` (단계 목록에서 groupErrorClear 뒤: gitGraph가 groupEnd가 남긴 ddak/test-1에 기대므로 그 뒤에 지운다):
  프로젝트 줄의 수 → 프로젝트 메뉴로 창 → 탭 없는 작업그룹 폴더와 server의 ddak/test-1(병합 안 된 커밋 1) → Tag and Delete(태그
  남고 브랜치 없음) → 그 폴더를 끝내기 창으로 끝냄(폴더 없음, 목록에서 빠짐) → 창을 닫으면 수를 다시 세어 다시 연 창의 줄 수와
  같고 정리한 것은 없음 (끝내며 남긴 브랜치는 새로 남은 것이 될 수 있어 수는 맞춰 보지 않는다) → 새 작업그룹이 비어 있는 가장
  작은 번호(test-1).
- 기존 검사 "만들기: 프로젝트 오른쪽 클릭 메뉴"의 기대 목록에 새 항목을 더했다.
- 대조: 사용 중 검사를 끄면 inUse 경우가, 병합 검사를 끄면 unmerged 경우가, 폴더의 브랜치를 빼지 않으면 목록 검사가 실패.
  자체 테스트는 창이 Tag and Delete에서도 그냥 지우기를 부르게 하면 "보관 태그 달고 지움" 대기에서 실패.

## 결과

- `cargo test` 197 통과, tsc 통과, `selftest-changed --check` 통과.
- 전체 자체 테스트(고르기 표가 바뀌어 전체): main이 `terminalContrast` 시간 초과(300초) 뒤 멈춤. 그 전의 실패는 기준 목록 쪽(폰
  이름·폰 채팅, 배율), 트리 화살표, 그리고 이 변경의 "만들기: 프로젝트 오른쪽 클릭 메뉴"(새 항목, 기대 목록을 고침). restart·
  corrupt·resume 시나리오는 통과.
- 그래서 create·작업그룹 단계(repos·groupWorktree·groupClone·groupEnd·addSession·gitGraph·groupErrorClear·groupCleanup)를 따로
  돌렸다. 처음에 groupCleanup이 gitGraph 앞에 있어 gitGraph 검사가 기대는 ddak/test-1을 지워 실패해 순서를 옮겼다. 마지막 실행 178
  통과·실패 0, groupCleanup만(앞 단계와) 따로도 통과.
- 2단계의 Q1(late-there, 원인 미확인): 이 단계를 고치는 중 작업그룹 단계를 돌린 4번 중 1번 다시 실패했다 (끝내기 경로는 이
  단계에서 바꾸지 않았다). 수정 전 수치와 함께 추적 사항으로 남긴다.

## 코드 리뷰 #783

- R1 (P2, 저장된 탭을 읽지 못한 것을 "탭 없음"으로): 타당. `tabFolders`가 `workspace_load` 거부와 읽지 못한 내용을 `[]`로 돌려줬다.
  수정: 저장 파일이 없을 때(`null`)만 `[]`, 거부는 그대로 오류, 비어 있지 않은 내용을 `fromSaved`가 읽지 못하면 오류. 정리 창은
  오류면 목록을 비우고 "어떤 탭·폴더를 쓰는지 읽지 못해 목록을 보이지 않습니다"를 보인다 (그 분류로 정리할 단추가 없다). 프로젝트
  줄의 수는 오류면 0(표시 없음).
- R2 (P2, 폴더·브랜치 열거 오류를 빈 목록으로): 타당. 수정: `group_dirs`가 `Result`: ddak 폴더가 없을 때(NotFound)만 빈 목록, 폴더·
  항목·종류를 읽지 못하면 오류. `leftovers`·`cleanup_branch`가 그 오류를 그대로 돌려준다 (지우지 않음). 저장소의 `for-each-ref`
  실패도 건너뛰지 않고 오류.
  시험 `leftovers_stop_when_folders_cannot_be_read` (유닉스): 작업공간 폴더를 `chmod 000` → 목록 오류, 그 폴더의 브랜치(다른 브랜치로
  바꿔 쓰는 중 아님) 보관 태그 달고 지우기도 오류, 브랜치 남음. 대조: 읽기 오류를 빈 목록으로 되돌리면 실패.
- R3 (P2, 창을 연 뒤 다시 쓰게 된 그룹을 오래된 목록에서 끝냄): 타당. 수정:
  - 창이 탭(live)이 바뀌면 다시 읽는다. "End Work Group…"을 누르면 지금 탭 폴더를 다시 읽어 쓰는 그룹이면 들어가지 않고 알린다.
  - `EndGroupDialog`의 `leftover`(지금 탭 폴더를 읽는 함수): 끝낼 때 다시 읽어 `group_end(…, leftover)`로 넘긴다.
  - `end_with(…, leftover)`: 그 목록이 그 폴더(나 그 안)를 쓰면, 잠근(`hold`) 뒤 그 안에서 터미널이 돌면(`running_under`) 세션을
    끝내지 않고 `inUse`로 거절한다 (stopped false). 잠근 뒤라 그 사이 새 터미널은 뜨지 못한다. 거절 문구 `endGroup.inUseError`.
  - 시험 `leftover_end_refuses_groups_in_use` (유닉스, `pty::test_open`으로 그 폴더에 터미널을 띄움): 탭 폴더 목록에 있으면 inUse,
    터미널이 돌면 inUse이고 그 터미널은 그대로·폴더도 그대로, 터미널을 끝낸 뒤에는 끝냄. 대조: 터미널 확인을 끄면 끝내 버려 실패.
  - 남는 틈: 프론트가 탭 폴더를 읽은 뒤 `group_end`가 잠그기 전에 새 탭이 생기고 아직 터미널을 띄우지 않았으면 거르지 못한다
    (잠근 뒤에는 그 터미널이 뜨지 못한다). 앱 수준 시험(창을 연 채 새 작업그룹이 남은 폴더를 다시 쓰는 흐름)은 넣지 않았다.
- Q1: 이번 수정 뒤 groupEnd를 1번 돌려 통과했다. 실패한 판이 없어 표시 파일·PID 자료는 새로 얻지 못했다.
- 결과: `cargo test` 199 통과, tsc 통과, 자체 테스트 groupEnd·groupCleanup 70 통과.

## 1차 재리뷰 #785

- R3 (부분 해결): 타당. 정리 창이 탭 목록을 읽은 뒤 생긴 새 탭(아직 터미널 없음)과, 끝내는 중(hold) 폴더를 새 작업그룹이 다시 쓰는
  겹침이 남았다. 문서에 틈을 적는 것으로는 풀리지 않는다. 수정:
  - `Claims`(앱 상태): 작업그룹 만들기가 탭에 넘긴 폴더의 실제 경로. `create_claimed`(group_create 몸통)가 잠근 채 고르고 적는다.
    고르기의 busy에 `pty::ending_under`(끝내는 중인 폴더)를 더해 잠근 폴더는 다시 쓰지 않는다 (다음 번호로).
  - `end_claimed`(group_end 몸통): 남은 작업그룹이면 hold를 잡은 뒤 Claims를 보고, 적힌 폴더면 세션을 끝내지 않고 `inUse`.
    끝내면 그 폴더 표시를 뺀다. 만들기는 Claims를 잠근 채 고르므로, 끝내기의 확인은 만들기가 고르고 적을 때까지 기다리고, hold
    뒤에 시작한 만들기는 그 폴더를 고르지 않는다.
  - 프론트 `group_release`: Workspace가 작업그룹 탭 폴더가 그 화면에서 모두 없어지면(탭 닫기·끝내기) 알리고, 화면이 내려갈 때
    모두 알린다. 하위 그룹을 만들었지만 머리가 닫혀 탭을 붙이지 않을 때도 알린다. 알림을 놓치면 그 폴더는 앱을 다시 켤 때까지
    정리하지 못한다 (지우는 쪽이 아니다).
  - 시험 `leftover_end_respects_folders_handed_to_new_tabs`: 남은 g-1 → 정리 창의 탭 목록([]) → 그 뒤 새 작업그룹이 g-1을 다시 씀
    (탭은 생겼지만 목록에 없음) → 오래된 목록으로 끝내기는 `inUse`, 폴더 그대로 → 그 탭을 닫으면(release) 끝냄.
    `create_skips_folders_being_ended`: g-1에 hold를 잡은 동안 새 작업그룹은 g-2, 놓으면 g-1을 다시 씀.
    대조: Claims 확인을 끄면 앞 시험이, ending_under를 끄면 뒤 시험이 실패.
- 자체 테스트 groupCleanup 순서: 이 단계가 만든 새 작업그룹 탭은 확인 뒤 끝낸다. 단계 목록에서 lastExit 앞으로 옮겼다 (lastExit는
  마지막 터미널을 닫는다). orchestration의 "보지 않는 프로젝트의 줄은 강조하지 않음"·"pg-1 늦은 닫힘" 실패는 groupEnd가 앞에
  돌면 기준 커밋(bc31cc6)에서도 나는 것을 확인했다 (groupEnd+orchestration: 기준 두 번 각각 하나씩 실패, 이 변경도 같음).
- 결과: `cargo test` 201 통과, tsc·plan --check 통과. 자체 테스트 create·작업그룹·groupsDialog·groupCleanup 191 통과·1 실패
  ("Git Graph: 커밋하지 않은 변경…", 2단계에서 기준에서도 가끔 실패한 것). orchestration만 따로 통과.

## 2차 재리뷰 #791과 새 범위 (R4·R5)

2차 재리뷰 #791에서 보완이 만든 R4·R5(P2, 새 범위)가 남아 리뷰 교환이 멈췄고, 사용자에게 선택지를 올렸다(#792). 사용자 결정
(2026-12-19, 터미널): "R4·R5 보완 승인할게, 고치고 다시 리뷰받아" → 새 리뷰 범위로 고친다. 리뷰 중 #787·#789의 질문에는 대상을
바꾸지 않고 설명만 했다(#788·#790: 둘 다 막는 보장이 없음을 인정).

- R4 (경로만으로 표시를 지움): 타당. 끝내기가 잠금을 놓은 뒤 지워 그 사이 같은 이름으로 새로 만든 그룹의 표시를 지울 수 있었고,
  `group_release`가 경로만 받아 옛 탭의 늦은 알림이 같은 폴더를 다시 쓰는 새 탭의 표시를 지울 수 있었다. 수정:
  - `Claims`를 경로 → 세대 번호(`ClaimSet { by_path, next }`)로. `create_claimed`가 새 번호를 매겨 `Created.claim`으로 돌려준다.
  - `group_release(items: [{path, claim}])`는 번호가 같을 때만 지운다. Workspace는 만들 때 받은 번호를 폴더별로 기억해(`claimIds`)
    그 폴더의 탭이 모두 없어질 때·화면이 내려갈 때·하위 그룹 탭을 붙이지 않을 때 그 번호로 푼다. 저장에서 복원한 탭은 번호가 없다.
  - 끝내기의 표시 지우기는 `end_with`의 `on_done`(끝낸 뒤, hold를 놓기 전)에서 한다 (`end_claimed`의 forget).
- R5 (폴더가 없으면 끝내는 중인지 보지 않음): 타당. 수정: `create_with(…, ending)`가 번호마다 폴더가 있든 없든 먼저
  `ending(dest)`(= `pty::ending_under`)를 보고 끝내는 중이면 다음 번호. 없는 폴더의 경로는 `real_path`(부모를 실제 경로로 바꾸고
  이름을 붙임)로 잠근 목록(/private/var…)과 같은 모양으로 비교한다. `create`(시험·기존 호출)는 ending 없이 그대로.
- 시험:
  - `leftover_end_respects_folders_handed_to_new_tabs`에 더함: 다시 쓴 새 탭의 번호는 다르고, 옛 번호의 늦은 release는 새 표시를
    지우지 않는다. 대조: 번호를 보지 않고 지우면 "늦은 알림이 새 표시를 지움"으로 실패.
  - `end_forgets_claim_inside_hold_and_create_waits_for_it` (새로): 끝낸 뒤·잠금을 놓기 전(on_done 안, 폴더·브랜치가 이미 없음)에
    새 작업그룹은 g-2이고 그때 ending_under가 참 → 잠금을 놓은 뒤에는 g-1을 다시 쓰고 그 표시가 남음. 대조: 폴더가 없을 때 ending을
    건너뛰면 g-1로 실패, 없는 폴더를 부모 실제 경로로 바꾸지 않으면(/var와 /private/var) g-1로 실패.
- 결과: `cargo test` 202 통과, tsc 통과. 자체 테스트 create·작업그룹·groupsDialog·groupCleanup 192 통과·0 실패, orchestration만
  따로 통과.

## 새 범위 리뷰 #794

- R5: 해결 (리뷰 확인).
- R4 (프런트에서 미해결): 타당. Workspace가 폴더별 Map(`claimIds`)에 마지막 번호를 두고, 탭이 없어진 effect가 돌 때 그 Map을 읽었다.
  옛 탭을 닫은 렌더의 effect가 돌기 전에 같은 폴더를 다시 쓴 새 생성 결과가 Map을 새 번호로 덮으면, 옛 effect가 새 번호를 보내
  네이티브의 번호 검사까지 통과해 새 표시를 지웠다. 수정:
  - 번호를 탭에 붙인다 (`Tab.claim`, `addGroupTab`이 `made.claim`을 넣음). 이번 실행에서만 뜻이 있어 `toSaved`가 빼고 저장한다.
  - `claimsGone(before, now)`(workspaceState.ts): 앞 상태에서 표시를 가진 탭 중 지금 없는 탭의 (폴더, 그 탭의 번호). Workspace의
    effect는 렌더한 상태의 탭(`s.tabs`)과 앞서 본 탭 목록으로 계산하므로, 늦게 돌아도 그 렌더의 옛 탭 번호만 보낸다. 화면이 내려가면
    남은 탭의 번호를 모두 푼다. 폴더별 Map은 없앴다.
  - 시험 (workspaceStateUnit): 옛 탭(11)을 닫고 같은 폴더의 새 탭(12)이 생긴 상태를 한 번에 보든 따로 보든 푸는 것은 11뿐, 새 탭만
    생기면 없음, 번호 없는 탭은 풀 것 없음, 저장한 문자열에 claim 없음. 대조: 같은 폴더의 지금 번호를 쓰게 하면 `claim:12`로 실패.
  - 남는 것: 리듀서가 새 탭을 붙이지 않는 드문 경우(같은 오케스트레이션 머리가 이미 있음 등)에는 그 표시가 풀리지 않아 앱을 다시 켤
    때까지 그 폴더를 정리하지 못한다 (지우는 쪽이 아니다). 하위 그룹의 머리가 닫힌 경우는 앞서처럼 바로 푼다.
- 결과: 자체 테스트 workspaceStateUnit·create·작업그룹·groupsDialog·groupCleanup 209 통과·0 실패, orchestration만 따로 통과.
  `cargo test` 202 통과 (Rust는 이번에 바꾸지 않음), tsc 통과.
- 새 범위 1차 재리뷰 #796: R4 해결, R5 해결 유지, 차단 0. Q1(late-there)은 원인 미확인 추적 사항. 사용자 지시("시작해")로 커밋·푸시.
