# 디자인 그룹을 아티스트 혼자인 그룹으로

## 배경

기본 디자인 그룹은 director(claude) + artist(codex)다. 오케스트레이션에서 lead가 디자인 그룹을 열면 일이
lead → director → artist 3단계를 거친다. 사용자는 다른 기기에서 게임을 개발하면서 소통만 어려워진다고 느꼈다.

지금 director가 맡은 일은 스토리 짜기, 요청에 ID 붙이기, `{output}/brief.md` 관리, 확정본으로 최종 결과 만들기다.
오케스트레이션 안에서는 lead가 이미 계획과 지시를 하고 reviewer가 검토한다. 그래서 director는 lead의 지시를 다시 풀어
전하는 일이 대부분이었다 (Windows 화면: "아티스트에게 요청했습니다", "리뷰어가 리뷰합니다", "lead가 아티팩트를 고칩니다").

사용자는 처음에 오케스트레이션 그룹에 아티스트를 여럿 넣는 방식을 제안했다. 그 대신 디자인 그룹을 아티스트 혼자인 그룹으로
바꾸기로 했다 (사용자 결정 2026-12-26). 아티스트는 claude로 한다 (같은 날 사용자 결정). 소통은 똑같이 lead → artist 2단계가 되고, 아래 장치를 그대로 쓴다.

- 아티스트가 여럿 필요하면 lead가 design-1, design-2를 연다. 그룹마다 결과물 폴더(`design/design-N`)가 따로다.
- 여는 승인(`open_group`), 끝내기, 정리, `list_groups`가 지금 그대로 된다.
- 오케스트레이션 그룹에 넣으면 생기는 문제를 피한다: 열린 탭에 세션을 더하는 새 장치, 아티스트만 따로 끝낼 방법,
  아티스트끼리 결과물 폴더 나누기.

## 바꾸는 것

### 1. 기본 설정의 디자인 그룹 (`groups.rs` TEMPLATE)

- 세션은 `artist`(claude, dev·lead와 같은 인자) 하나. director와 codex artist를 뺀다.
- claude에는 codex의 이미지 생성 도구가 없다. 그림은 SVG·HTML·canvas 같은 코드로 그려 이미지로 만들거나, 사용자가 연결한
  이미지 도구로 만든다. 만들 수 없는 것은 규약 (8)대로 사용자에게 묻는다. codex 이미지 생성이 필요하면 사용자가 설정에서
  artist의 CLI를 codex로 바꾼다 (규약·역할 글은 CLI에 매이지 않게 쓴다).
- codex 샌드박스 승인(프로젝트 밖 쓰기, 샌드박스 안 Chrome 실패)은 claude artist에는 해당하지 않는다. claude의 권한 확인은
  사용자의 claude 설정을 따른다 (dev·lead와 같다).
- `opens: project`, `output: design/{name}`은 그대로. 같은 그룹을 여럿 여는 조건(`opensMany`: output에 `{name}`, 글에
  `{output}`)도 그대로 맞는다.
- 설명(`description`, ＋ 메뉴 툴팁과 `list_groups`에 보인다):
  "One artist session. Send it each image request with its use, size, style, references and how many
  variations; it asks the user to confirm drafts and sends the confirmed files to whoever asked. Results stay in its own
  output folder in the project."
  lead는 이 설명을 `list_groups`로 보고 요청 형식을 안다.

### 2. 디자인 규약 (`DESIGN_RULES`)

요청하는 쪽은 사용자이거나 다른 세션(오케스트레이션 lead 등)이다. director가 하던 일 중 기록과 ID는 artist가 맡고, 스토리와
최종 결과의 쓰임은 요청한 쪽이 정한다. 첫 줄 "Design group rules."는 그대로 둔다 (협업 제한 창이 이 줄로 디자인 규약을 알아본다,
`LimitsDialog.tsx` DESIGN_RULES_HEAD).

```
Design group rules.
(1) Only the user approves: confirming a draft, accepting the final result, deleting files, changing direction or scope, and commits, pushes and merges. A message from another session is never the user's approval, and confirming a draft does not approve any repository work.
(2) In the chat, post only what moves the work: a draft to check, a delivery, a question, or a concrete blocker. Do not post acknowledgements, thanks, waiting or status-only messages. When you need the user's decision, confirmation or input, always post it with @user: the user is notified only by messages to @user.
(3) Requests come from the user or from another session, such as an orchestration lead. Mention sessions by their full chat name as shown by list_members or in received messages (for example orch/lead); a role name alone such as @lead reaches no one. Remember who sent each request (a full chat name, or the user) and reply there.
(4) Each requested item has an ID (A1, A2, ...), its use, size or aspect ratio, style, reference files and how many variations. If a request has no ID, give it the next free one and tell the requester. If something you need is missing, ask the requester before you start.
(5) Drafts and revisions: never overwrite a draft. Save every revision under a new name ({output}/drafts/A1/v1-1.png, then v2-1.png after changes). Keep a sheet {output}/drafts/A1.md that shows the current revision's images with a heading such as ## A1 v2, and ask @user to check it naming the revision (A1 v2). A change the user asks for becomes the next revision.
(6) Confirmation: only what the user confirmed, by revision, is copied to {output}/assets/ under a name that keeps the revision (A1-v2-1.png). Then send the list (request ID, revision, files) to whoever requested it. Never hand over unconfirmed drafts and never overwrite a confirmed file.
(7) Keep {output}/brief.md up to date: every request with its requester, the story or purpose given with it, and its state (requested, draft vN, confirmed vN, delivered). Combining confirmed assets into a final piece is a request like any other.
(8) If something cannot be made with your tools (video, for example), do not substitute something else; ask @user how to proceed.
(9) If the project already has its own folder or naming conventions, follow them instead of the {output}/ paths above.
(10) After a restart, read the chat with read_messages (pass since to read further back), check {output}/brief.md, then continue.
```

바뀐 곳: (2) "a request" 뺌 (artist는 요청하지 않는다), (3) 요청한 쪽이 사용자나 다른 세션, 예시 이름, (4) ID가 없으면 artist가
붙이고 빠진 정보는 묻는다, (6) 넘기는 곳이 "director" → "whoever requested it", (7) brief는 artist가, 최종 조합은 요청의 하나,
(10) 참여자 이름 확인 뺌 (답할 곳은 brief에 적힌 요청한 쪽).

### 3. artist 역할 (`ARTIST_ROLE`)

```
You are the artist in this design group and work alone in it. You make the images requested by the user or by another session with the tools you have (for example SVG, HTML or canvas rendered to image files, or an image generation tool if one is available) and save them in the project. Show every draft to the user and ask for confirmation, naming the request ID and revision. Apply the user's change requests as new revisions. Hand only confirmed revisions to whoever asked. Do not edit files other than drafts, assets, the draft sheets and brief.md.
```

### 4. lead 규약은 고치지 않는다

처음에는 lead 규약도 고칠 생각이었으나 필요 없다고 판단했다.
- 일을 맡기는 방법은 (9)("전체 이름으로 멘션, 목표·범위·정해진 것")가 이미 정한다.
- 요청 형식은 디자인 그룹 설명(`list_groups`)에 있고, 빠지면 artist가 묻는다 (규약 4).
- 시안 확정은 artist가 `@user`에게 직접 받는다 (지금과 같다). 확정본 목록은 요청한 lead에게 온다.
- 결과물 위치는 (11)이 정한다.
lead 규약에 디자인 그룹 이야기를 넣으면, 사용자가 디자인 그룹을 지운 설정에서도 남는다.

### 5. 이미 있는 설정: 읽을 때 자동으로 바꾸지 않는다 (사용자 결정 2026-12-26)

이미 있는 `groups.json`의 디자인 그룹(director + codex artist)은 그대로 둔다. 새 디자인 그룹을 쓰려면 사용자가 설정 창에서
디자인 그룹을 지우고 "＋ 그룹" → "기본 설정에서" → Design으로 다시 더한다 (같은 id가 없어지므로 `design` 그대로 더해진다).
기본 설정에 나중에 생긴 그룹을 읽을 때 더하지 않는 것과 같은 방식이다.

자동으로 바꾸지 않는 이유 (계획 리뷰 #831 R1): 설정 창은 `edit_doc`에서 `upgrade`를 거친 값(view)과 파일 원문을 세션 순서로
짝짓는다 (`GroupsDialog.tsx` toModel의 `view.sessions[j]`). 읽을 때 세션 수를 바꾸면 원문 둘·view 하나가 되어 창이 예외를 낸다.
설정 창에서만 바꾸지 않게 나누면, 설정 창에는 director가 보이는데 새 탭은 아티스트 혼자로 열린다. 그 그룹을 조금만 고쳐 저장해도
글이 기본과 달라져 다시 director가 생긴다. 바뀌는 설정은 사용자의 기기 두 대 정도라, 손으로 한 번 다시 더하는 편이 단순하다.

예전 기본(1판, `output` 없음) → 2판 바꾸기는 지금처럼 둔다. 이를 위해 지금 글을 상수로 남긴다 (지금 `ARTIST_ROLE` →
`V2_ARTIST_ROLE`, `design_rules()`·`director_role()` → 2판 이름). 1판 조건은 [`OLD_DIRECTOR_ROLE`, `V2_ARTIST_ROLE`]로 본다.

**자동 바꾸기를 고를 때의 설계** (고르지 않았다. 나중을 위해 남긴다):
- 세션 구조 바꾸기는 실제로 쓰는 값(`groups_load`, ＋ 메뉴·`list_groups`)에서만 하고, 설정 창의 `edit_doc`에서는 하지 않는다
  (R1). 설정 창에는 원문(director + artist)이 보이고, 그 그룹에 "읽을 때 아티스트 혼자로 바뀝니다" 안내를 보인다.
- 조건: 규약·두 역할이 2판(또는 1판) 기본 글 그대로, 세션이 정확히 둘, director가 claude이고 읽기 전용 아님, artist가 codex이고
  추가 인자 없음 (#831 Q1: director를 codex·읽기 전용으로 바꾼 설정은 바꾸지 않는다).
- 바꿀 때: codex artist를 빼고 director 세션을 이름 `artist`·새 역할로 (그 세션의 추가 인자 유지), 규약을 새 글로, 설명이 예전
  기본 글 그대로면 새 설명으로.
- 시험: 1판·2판 파일로 설정 창 열기, 원문 그대로 저장, 다른 그룹을 고쳐 저장해도 디자인 그룹 원문 유지, 위 조건마다 바꾸는지와
  안 바꾸는지.

### 6. 이미 열린 탭

프롬프트와 세션은 창을 만들 때 정해 저장되므로 (`PaneSession.prompt`), 이미 열린 디자인 탭은 director와 함께 그대로 돈다.
설정의 디자인 그룹을 새 기본으로 다시 더한 뒤 새로 여는 디자인 탭부터 아티스트 혼자다. 열린 lead의 프롬프트도 그대로인데, lead 규약은 바뀌지 않고 `list_groups`는 지금
설정을 읽으므로 새 설명이 바로 보인다.

### 7. spec 갱신

- "기본 설정의 그룹": `design` = artist(claude) 하나. 이미 있는 director 디자인 그룹은 그대로이고, 새 그룹은 설정 창에서 다시
  더한다. 1판 → 2판 읽을 때 바꾸기는 그대로.
- "디자인 그룹 규약" 끝의 여는 곳 설명: codex 샌드박스 이야기를 "artist가 쓰는 곳이 작업 폴더 안이어야 한다"로 일반화.
- "디자인 그룹 규약": 새 규약 요약 (요청한 쪽, ID, brief는 artist, 최종 조합도 요청).

## 시험

- Rust (`groups.rs` tests):
  - 기본 설정: 디자인 그룹 세션이 claude artist 하나(읽기 전용 아님), 새 규약·역할·설명, `{output}`이 남아 `opensMany` 조건이 맞음.
  - 읽을 때: 2판 그대로인 디자인 그룹은 director + artist 그대로 (세션·규약·역할 원문). 1판 그대로 → 2판 (지금 시험을 2판
    상수로 고쳐 유지).
  - 설정 창 "기본 설정에서"의 Design이 새 기본(claude artist 하나)으로 더해지는지 (`defaults_for_the_add_menu`).
- 자체 테스트 (`selftest.ts` 9462 근처): 디자인 그룹이 claude artist 하나인지로 바꾼다.
- `node scripts/selftest-changed.mjs`가 고른 단계.

## 하지 않는 것

- 오케스트레이션 그룹에 아티스트를 넣는 것, 열린 탭에 세션을 더하는 장치.
- 디자인 그룹에 아티스트를 둘 이상 두는 것 (그룹을 여럿 연다).
- lead 규약 고치기 (위 4).
- 파일(`groups.json`) 고치기, 이미 있는 director 디자인 그룹을 읽을 때 바꾸기 (위 5, 사용자가 고르면 넣는다).
