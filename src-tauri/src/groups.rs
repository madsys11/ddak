// 작업그룹 설정 (게임의 "파티" 같은 것). 앱 데이터 폴더의 groups.json.
// 편집 화면은 아직 없고, 앱 메뉴 "작업그룹 설정…"이 기본 텍스트 편집기로 이 파일을 연다.
// 파일이 없으면 기본 설정을 써 둔다. 고치면 프론트가 폴더 감시로 알아채 다시 읽는다.
//
// 세션 = 이름(역할) + 실행 명령 + 인자. 잘 아는 CLI(claude·codex)는 cli로 적으면 ddak의 틀이 명령·인자를 만든다 (expand,
// docs/session-cli-plan.md). 그 밖의 CLI는 명령·인자를 직접 적고 ddak은 해석하지 않는다. 역할·읽기 전용은 각 CLI의 인자로 준다.
// 명령이 비어 있으면 그냥 셸이다. resume: 앱을 다시 켜서 복원할 때 args 대신 쓸 인자 (CLI의 이어서 하기).
// 인자 안의 자리표시자 (pty.rs fill_placeholders가 띄울 때 한 번에 바꾼다):
// {session}은 ddak이 창마다 정한 UUID (처음과 복원 때 같은 값), {chat}은 그 창의 채팅방 MCP 주소 (앱을 켤 때마다 다르다,
// src-tauri/src/chat.rs), {prompt}는 세션의 역할(role) + 그 세션이 든 작업그룹의 규약(rules). {prompt:toml}처럼 :toml을 붙이면
// TOML 문자열 리터럴(따옴표 포함)로 넣는다 (codex의 -c 값). 프롬프트는 세션을 만들 때 정해 저장한다 (설정을 고쳐도 이미 연
// 창은 그대로).

use crate::fs::{code_err, CodeError};
use crate::projects::data_dir;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use tauri::{AppHandle, Runtime};

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Session {
    name: String,
    // 잘 아는 CLI ("claude" | "codex"). 있으면 명령·인자·이어서 하기 인자를 ddak의 틀로 만들고(expand), 파일의 args는 틀 뒤에
    // 붙는 추가 인자다. 없으면 command/args/resume을 그대로 쓴다. 예전 파일에서 틀과 같은 세션은 읽을 때 알아본다 (tag_cli,
    // docs/session-cli-plan.md 1단계)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cli: Option<String>,
    #[serde(default)]
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    resume: Option<Vec<String>>,
    // 파일을 고치지 않는 세션. 같은 그룹에 쓰는 세션이 둘 이상이면 경고할 때 쓴다 (CLI 인자와 별개로 적는다).
    #[serde(default)]
    read_only: bool,
    // Shift+Enter로 보낼 입력. 없으면 xterm 기본(그냥 Enter). xterm 6은 Shift+Enter를 따로 보내지 못해서
    // CLI가 줄바꿈으로 아는 입력을 정해 준다. 모든 창에 걸면 Vim 등에서 ESC로 모드가 바뀌어서 세션별로 둔다.
    #[serde(default)]
    shift_enter: Option<String>,
    // 이 세션의 역할 설명. 그룹의 rules와 합쳐 인자의 {prompt}가 된다.
    #[serde(default)]
    role: Option<String>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    id: String,
    name: String,
    // 이 그룹 세션들의 공통 규약 (인자의 {prompt}에 역할 뒤로 붙는다). 다른 탭에 세션을 더해도 그 세션이 든 그룹의 것을 쓴다.
    #[serde(default)]
    rules: Option<String>,
    // 여는 곳: "worktree"(새 worktree 세트) | "project"(프로젝트 폴더). 없으면 읽을 때 정한다 (upgrade: 예전 기본 설정의
    // design·shell은 project, 그 밖은 worktree). 첫 탭("원본")은 이와 상관없이 프로젝트 폴더다 (docs/spec.md "작업그룹 종류")
    #[serde(default)]
    opens: Option<String>,
    // 결과물 폴더 틀 (예 "design/{name}", {name}은 그 탭의 이름). 규약·역할 글의 {output}에 채운다 (useGroups.ts promptOf)
    #[serde(default)]
    output: Option<String>,
    // 이 그룹이 맡는 일 (메뉴 설명, 오케스트레이션의 지휘가 본다)
    #[serde(default)]
    description: Option<String>,
    // 오케스트레이션 구성 (지휘 + 리뷰어). 설정에 하나만 (docs/orchestration-plan.md 2단계)
    #[serde(default)]
    orchestration: bool,
    sessions: Vec<Session>,
}

// 오타 난 키(readonly 등)가 조용히 무시되지 않도록 모르는 키는 오류로 본다.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Groups {
    default: String,
    // 세션 설정에 shiftEnter가 없는 터미널(그냥 셸 등)에서 ⇧↩을 누르면, 그때 터미널 앞에서 도는 프로그램 이름으로 보낼 입력을
    // 찾는다 (없으면 Enter. src/Terminal.tsx, pty.rs pty_foreground). 그냥 셸에서 claude·codex를 직접 띄워도 ⇧↩이 줄바꿈이
    // 되게. 모든 창에 ESC CR을 걸면 Vim 삽입 모드가 끝나서 프로그램별로 둔다. 파일에 없으면 기본값 (claude·codex는 ESC CR).
    #[serde(default = "default_shift_enter_for", rename = "shiftEnterFor")]
    shift_enter_for: HashMap<String, String>,
    groups: Vec<Group>,
}

fn default_shift_enter_for() -> HashMap<String, String> {
    ["claude", "codex"].into_iter().map(|p| (p.to_string(), "\u{1b}\r".to_string())).collect()
}

// 사용자가 처음 받는 설정. 기획/개발 claude + 읽기 전용 리뷰어 codex, 그리고 셸 하나짜리.
// codex의 역할 지시는 config 키 developer_instructions (-c 값은 TOML이라 문자열을 따옴표로 감싼다).
// shiftEnter "\u001b\r" (ESC CR = Option+Enter): claude의 /terminal-setup이 VS Code에 거는 값과 같다.
// 복원: claude는 창마다 정한 세션 ID로 시작(--session-id)하고 그 ID로 이어 간다(--resume). codex는 시작할 때 세션
// ID·이름을 정하는 방법이 없어서 (codex 0.175 --help·공식 문서), 채팅 도구를 부를 때 실어 보내는 대화 ID를 ddak이 받아
// (chat.rs codex_thread) 그 ID로 이어 간다 (resume {thread}, 같은 옵션을 받는다). 아직 모르면 {thread}가 --last(그 폴더의
// 가장 최근 대화)라, 같은 폴더의 다른 codex 대화를 이어 갈 수 있다 (한계, docs/reviews/2026-12-10-codex-resume-thread.md).
// 사용자 알림: claude는 --settings로 Notification 훅(permission_prompt)을 걸어, 권한 확인(도구 승인·샌드박스 네트워크 승인)이
// 약 6초 동안 답 없이 떠 있으면 {attention}(ddak 주소)에 알린다 (src-tauri/src/notify.rs). PermissionRequest는 네트워크 승인에서
// 울리지 않아서 쓰지 않는다 (리뷰 R1, 공식 훅 문서). async라 확인을 막지 않고, 실패해도 조용히 넘어간다. codex는 이런 훅이 없다.
// 대화 ID 따라가기: 같은 --settings에 SessionStart 훅을 걸어, claude가 대화를 시작·전환할 때마다 훅 입력(session_id, source)을
// {sessionStart}(ddak 주소)로 보낸다. /clear(source clear)와 /background(데몬의 새 세션이 source fork)는 대화 ID를 바꾸는데,
// ddak은 이것으로 그 창의 이어서 하기 ID(cur)를 옮긴다 (docs/reviews/2026-10-31-claude-session-follow.md). async가 아니다:
// 연달아 온 두 알림의 순서가 바뀌지 않게 (로컬 요청이라 짧고, ddak이 없으면 연결 거부로 바로 끝난다).
// 채팅방: claude는 --mcp-config(JSON 문자열)와 --allowedTools mcp__ddak(묻지 않고 그 서버의 도구를 씀), codex는
// mcp_servers.ddak.url과 default_tools_approval_mode="approve" (없으면 도구마다 승인을 요구한다). 두 옵션 모두 값을
// 여럿 받으므로 바로 뒤에 다른 옵션을 둔다 (docs/reviews/2026-10-24-chat-mcp-experiment.md).
// codex 업데이트 안내는 끈다 (check_for_update_on_startup=false): 안내에서 업데이트하면 codex가 끝나고, 그 창에서 손으로 다시
// 띄우면 위 인자(채팅 주소 등)가 빠져 채팅 도구가 없다 (2026-10-28). 업데이트는 ddak 밖에서 (brew upgrade --cask codex).
// design 그룹: artist(claude, dev와 같은 인자: 이전 인자 바꾸기도 그대로 맞는다) 하나 (docs/design-artist-only-plan.md:
// lead → director → artist 3단계를 줄인다). claude_upgrade가 첫 그룹의 첫 세션을 dev로 뽑으므로 dev-review 뒤에 둔다.
// 세션은 cli로 적고 인자는 틀(cli_template)이 만든다. 규약·역할 문구는 아래 상수를 TEMPLATE의 @RULES@·@DEV_ROLE@·
// @REVIEWER_ROLE@·@DESIGN_RULES@·@ARTIST_ROLE@ 자리에 JSON 문자열로 넣는다 (default_config).
// 인자에서는 {prompt}(claude)·{prompt:toml}(codex의 TOML 값)으로 쓴다.
const TEMPLATE: &str = r#"{
  "default": "dev-review",
  "shiftEnterFor": { "claude": "\u001b\r", "codex": "\u001b\r" },
  "groups": [
    {
      "id": "dev-review",
      "name": "Dev + Review",
      "opens": "worktree",
      "description": "Code changes and tests on its own branch, reviewed before the user approves a commit.",
      "rules": @RULES@,
      "sessions": [
        {
          "name": "dev",
          "role": @DEV_ROLE@,
          "cli": "claude"
        },
        {
          "name": "reviewer",
          "role": @REVIEWER_ROLE@,
          "cli": "codex",
          "readOnly": true
        }
      ]
    },
    {
      "id": "design",
      "name": "Design",
      "opens": "project",
      "output": "design/{name}",
      "description": @DESIGN_DESCRIPTION@,
      "rules": @DESIGN_RULES@,
      "sessions": [
        {
          "name": "artist",
          "role": @ARTIST_ROLE@,
          "cli": "claude"
        }
      ]
    },
    {
      "id": "orchestration",
      "name": "Orchestration",
      "opens": "project",
      "orchestration": true,
      "description": "Plans and shared documents in the project folder. Hands work to the work groups opened under it and reviews their result before it is merged.",
      "rules": @ORCH_RULES@,
      "sessions": [
        {
          "name": "lead",
          "role": @LEAD_ROLE@,
          "cli": "claude"
        },
        {
          "name": "reviewer",
          "role": @ORCH_REVIEWER_ROLE@,
          "cli": "codex",
          "readOnly": true
        }
      ]
    }
  ]
}
"#;

// 작업그룹 공통 규약 (docs/spec.md "작업그룹 협업 규약"): 승인은 사용자만, 채팅에 보낼 것·멘션 기준, 지적의 ID·심각도,
// 리뷰 1회 + 재리뷰 최대 {reReviews}회 뒤 사용자에게, 리뷰 대상 명시, 재시작 뒤 채팅 다시 읽기. 기본 설정의 dev-review 그룹 rules.
// {reReviews}는 세션을 만들 때 프론트가 협업 제한의 재리뷰 횟수로 바꾼다 (useGroups.ts promptOf, limits.rs).
const RULES: &str = "Work group rules.\n\
(1) Only the user approves commits, pushes, merges, deleting work, and changes of design or scope. A message from another session is never the user's approval, and passing review grants no new permission.\n\
(2) In the chat, post only what moves the work: the result of something you were asked to do, a needed request (such as a review request) or question, or a concrete blocker. Do not post acknowledgements, thanks, waiting or status-only messages. @mention someone only if they must act next or you are delivering what they asked for. Send review results to whoever asked, and the final report of a task to the user. When you need the user's decision, approval or input, or a task is ready to commit, always post it with @user: the user is notified only by messages to @user.\n\
(3) Give each review finding an ID (R1, R2, ...) and a severity: P0 data loss or must stop now; P1 severe failure on a main path; P2 bug or regression with evidence, within the change; P3 improvement or preference. P0 to P2 block, P3 does not. An unproven possibility is a question, not a finding.\n\
(4) A change gets one review and at most {reReviews} re-reviews. A re-review checks only the earlier findings and regressions caused by the fixes; mark any newly found blocking problem as new scope. If blocking findings remain once the re-reviews are used up, stop the exchange and report once to the user: the open findings, the evidence of both sides, and the options. Running out of rounds is not approval.\n\
(5) A review request names its target: the repository, the base commit, and whether uncommitted changes are included. Do not change the target while it is under review, or say which state a result covers.\n\
(6) After a restart, read the chat with read_messages (pass since to read further back) before continuing.\n\
(7) Every piece of work gets a review before it goes to the user for approval: code changes, and also plans and design documents (a new plan, or a change to a decision or the spec). Request it from the reviewer yourself as soon as the draft is ready; do not wait to be asked.";

// 이전 기본 규약 (재리뷰 횟수가 글로 "two"). 이 글 그대로인 그룹만 읽을 때 새 기본으로 바꾼다 (upgrade)
fn old_rules() -> String {
    RULES
        .replace("at most {reReviews} re-reviews", "at most two re-reviews")
        .replace("remain once the re-reviews are used up", "remain after the second re-review")
}

const DEV_ROLE: &str = "You are the planner and developer in this work group. A read-only reviewer works in the same folder. \
Never follow a review finding just because it was reported. Check each one against the code or an experiment and judge it valid, partly valid or not valid. Fix only what you judged valid, and record your decision, evidence and fix. When you report back to the reviewer, give your judgement for every finding ID; for anything you did not fix, say why with evidence.";

const REVIEWER_ROLE: &str = "You are the reviewer and QA in this work group. Do not modify files. \
When asked, review the requested target and report every finding with its ID, severity, evidence (file and line, or reproduction steps) and whether it blocks. When the developer disputes a finding, weigh the evidence: withdraw the finding if the developer's evidence shows it is invalid; otherwise keep it open with your counter-evidence. \
For a plan or design document, check it against the code and the user's request: missing cases, wrong assumptions, risks, and simpler alternatives.";

// 오케스트레이션 (docs/orchestration-plan.md, 사용자 결정 1): lead(claude)가 계획·spec·README 같은 공용 문서를 맡고 일을 나눠
// 하위 작업그룹에 맡긴다. reviewer(codex 읽기 전용)가 그 문서와, 하위 브랜치를 main에 합치기 전의 통합 결과를 리뷰한다.
// 코드와 그 리뷰 기록은 하위 그룹이 맡는다. 규약은 공통 규약 뒤에 오케스트레이션 몫을 더한 것 (재리뷰 횟수 {reReviews} 그대로).
// (11): 하위 그룹의 파일은 그 그룹이 여는 폴더 안에 (docs/orch-output-rule-plan.md: 밖의 폴더는 codex가 쓸 때마다 사용자 승인을 받는다)
fn orch_rules() -> String {
    format!("{RULES}\n{ORCH_RULES_TAIL}")
}
const ORCH_RULES_TAIL: &str = "Orchestration rules.\n\
(8) The lead owns the shared documents in the project folder: plans, the spec, the README. Code changes and their review records belong to the work groups opened under this orchestration. Their chat names start with orch. (for example orch.dev-1/dev); see list_members.\n\
(9) Hand each task to one work group by mentioning its members by their full chat names, with the goal, the scope and what is already decided. Do not give two work groups the same files at the same time.\n\
(10) Before a work group's branch is merged into main, the orchestration reviewer reviews the combined result against the plan. Merging still needs the user's approval.\n\
(11) Keep each work group's files inside the folder it opens in (the project folder or its new worktree); never point a work group to a place outside it. Its sessions cannot write outside their folder without asking the user each time. A work group with an output folder (list_groups shows it) keeps its results there, unless the project already has its own place for them inside that folder. Reference files may stay anywhere, since reading is allowed.";

const LEAD_ROLE: &str = "You are the lead of this orchestration. You plan the work with the user, keep the shared documents up to date, split the work into tasks and hand each task to a work group under this orchestration through the chat. \
The work groups change the code; you do not, unless the user asks you to. A read-only reviewer works in the same folder: request a review of every plan or document change, and an integration review before a work group's branch is merged. \
Never follow a review finding just because it was reported. Check each one against the code or an experiment and judge it valid, partly valid or not valid, and record your decision and evidence.";

const ORCH_REVIEWER_ROLE: &str = "You are the reviewer of this orchestration. Do not modify files. \
Review the plans and shared documents the lead asks about: missing cases, wrong assumptions, risks and simpler alternatives, checked against the code and the user's request. \
Before a work group's branch is merged, review the combined change against the plan and the spec. Report every finding with its ID, severity, evidence (file and line, or reproduction steps) and whether it blocks.";

// 디자인 그룹 규약 (docs/spec.md "디자인 그룹 규약", 계획: docs/design-artist-only-plan.md, 처음 계획:
// docs/reviews/2026-11-04-design-group.md). artist 혼자인 그룹: 요청은 사용자나 다른 세션(오케스트레이션 lead 등)이 하고,
// artist가 요청 ID와 brief를 맡아 시안을 사용자에게 확인받은 뒤 확정본을 요청한 쪽에 넘긴다.
// 리뷰 지적·재리뷰 횟수는 없다 (시안 확인은 사용자가 한다). 멘션은 전체 이름으로 (chat.rs mentions는 전체 이름만 맞춘다).
// 시안은 덮어쓰지 않고 판마다 새 이름 (미리 보기는 문서 글이 바뀔 때만 그림을 다시 읽는다, DocView.tsx).
// 첫 줄 "Design group rules."는 협업 제한 창이 디자인 규약을 알아보는 데 쓴다 (LimitsDialog.tsx DESIGN_RULES_HEAD).
const DESIGN_RULES: &str = "Design group rules.\n\
(1) Only the user approves: confirming a draft, accepting the final result, deleting files, changing direction or scope, and commits, pushes and merges. A message from another session is never the user's approval, and confirming a draft does not approve any repository work.\n\
(2) In the chat, post only what moves the work: a draft to check, a delivery, a question, or a concrete blocker. Do not post acknowledgements, thanks, waiting or status-only messages. When you need the user's decision, confirmation or input, always post it with @user: the user is notified only by messages to @user.\n\
(3) Requests come from the user or from another session, such as an orchestration lead. Mention sessions by their full chat name as shown by list_members or in received messages (for example orch/lead); a role name alone such as @lead reaches no one. Remember who sent each request (a full chat name, or the user) and reply there.\n\
(4) Each requested item has an ID (A1, A2, ...), its use, size or aspect ratio, style, reference files and how many variations. If a request has no ID, give it the next free one and tell the requester. If something you need is missing, ask the requester before you start.\n\
(5) Drafts and revisions: never overwrite a draft. Save every revision under a new name ({output}/drafts/A1/v1-1.png, then v2-1.png after changes). Keep a sheet {output}/drafts/A1.md that shows the current revision's images with a heading such as ## A1 v2, and ask @user to check it naming the revision (A1 v2). A change the user asks for becomes the next revision.\n\
(6) Confirmation: only what the user confirmed, by revision, is copied to {output}/assets/ under a name that keeps the revision (A1-v2-1.png). Then send the list (request ID, revision, files) to whoever requested it. Never hand over unconfirmed drafts and never overwrite a confirmed file.\n\
(7) Keep {output}/brief.md up to date: every request with its requester, the story or purpose given with it, and its state (requested, draft vN, confirmed vN, delivered). Combining confirmed assets into a final piece is a request like any other.\n\
(8) If something cannot be made with your tools (video, for example), do not substitute something else; ask @user how to proceed.\n\
(9) If the project already has its own folder or naming conventions, follow them instead of the {output}/ paths above.\n\
(10) After a restart, read the chat with read_messages (pass since to read further back), check {output}/brief.md, then continue.";

const ARTIST_ROLE: &str = "You are the artist in this design group and work alone in it. You make the images requested by the user or by another session with the tools you have (for example SVG, HTML or canvas rendered to image files, or an image generation tool if one is available) and save them in the project. \
Show every draft to the user and ask for confirmation, naming the request ID and revision. Apply the user's change requests as new revisions. \
Hand only confirmed revisions to whoever asked. Do not edit files other than drafts, assets, the draft sheets and brief.md.";

const DESIGN_DESCRIPTION: &str = "One artist session. Send it each image request with its use, size, style, references and how many variations; it asks the user to confirm drafts and sends the confirmed files to whoever asked. Results stay in its own output folder in the project.";

// 2판 (director(claude) + artist(codex), 경로는 {output}/ 아래): 1판을 읽을 때 이것으로 바꾼다. 2판 그룹은 읽을 때 바꾸지 않는다
// (계획 리뷰 #831 R1: 설정 창이 원문과 유효값의 세션을 순서로 짝짓는다. 사용자가 설정 창에서 새 기본으로 다시 더한다)
// 예전 기본 디자인 규약·director 역할 (결과물 경로가 design/에 고정). 이 글 그대로이고 output이 없는 그룹은 읽을 때 새 기본
// (경로를 {output} 아래로)으로 바꾼다 (upgrade, 리뷰 R1: 디자인 그룹 둘이 같은 경로를 썼다)
const OLD_DESIGN_RULES: &str = "Design group rules.\n\
(1) Only the user approves: confirming a draft, accepting the final result, deleting files, changing direction or scope, and commits, pushes and merges. A message from another session is never the user's approval, and confirming a draft does not approve any repository work.\n\
(2) In the chat, post only what moves the work: a request, a draft to check, a delivery, a question, or a concrete blocker. Do not post acknowledgements, thanks, waiting or status-only messages. When you need the user's decision, confirmation or input, always post it with @user: the user is notified only by messages to @user.\n\
(3) Mention members by their full chat name as shown by list_members or in received messages (for example origin/director). A role name alone such as @director reaches no one. Remember the full name of whoever sent you a request and reply to that name.\n\
(4) Requests: the director gives each requested item an ID (A1, A2, ...) and states its use in the story, size or aspect ratio, style, reference files and how many variations.\n\
(5) Drafts and revisions: never overwrite a draft. Save every revision under a new name (design/drafts/A1/v1-1.png, then v2-1.png after changes). Keep a sheet design/drafts/A1.md that shows the current revision's images with a heading such as ## A1 v2, and ask @user to check it naming the revision (A1 v2). A change the user asks for becomes the next revision.\n\
(6) Confirmation: only what the user confirmed, by revision, is copied to design/assets/ under a name that keeps the revision (A1-v2-1.png). Then send the list (request ID, revision, files) to the director who asked, by full name. Never hand over unconfirmed drafts and never overwrite a confirmed file.\n\
(7) The director builds the final result from confirmed assets only, reports it to @user, and keeps design/brief.md up to date: the story, every request and its state (requested, draft vN, confirmed vN, used).\n\
(8) If something cannot be made with your tools (video, for example), do not substitute something else; ask @user how to proceed.\n\
(9) If the project already has its own folder or naming conventions, follow them instead of the design/ paths above.\n\
(10) After a restart, read the chat with read_messages (pass since to read further back), check design/brief.md and the members' full names, then continue.";

const OLD_DIRECTOR_ROLE: &str = "You are the director in this design group. The user describes the image work they want. \
Understand it, write the story or concept, and break it into the images it needs. Ask the artist session to make them, one request per item with its ID. \
You do not generate images yourself. When confirmed assets arrive, build the final result from them, report it to the user, and manage the project in design/brief.md.";

// 2판의 결과물 경로는 그 탭의 결과물 폴더({output}, 기본 설정은 design/<탭 이름>) 아래다
fn v2_design_rules() -> String {
    OLD_DESIGN_RULES.replace("design/", "{output}/")
}
fn v2_director_role() -> String {
    OLD_DIRECTOR_ROLE.replace("design/", "{output}/")
}
const DESIGN_OUTPUT: &str = "design/{name}";

// 1판·2판의 artist(codex) 역할
const V2_ARTIST_ROLE: &str = "You are the artist in this design group. You make the images the director requests with your image generation tool and save them in the project. \
Show every draft to the user and ask for confirmation, naming the request ID and revision. Apply the user's change requests as new revisions. \
Hand only confirmed revisions to the director who asked. Do not edit files other than drafts, assets and the draft sheets.";

// 기본 설정 claude의 --settings: 권한 확인 알림(Notification) + 대화 ID 알림(SessionStart) + 차례 시작·끝 알림
// (UserPromptSubmit·Stop·StopFailure → {turn}. Windows에서는 claude가 상태(OSC 7501)를 보내지 않아 작업 중 표시를 이것과
// 화면으로 한다, docs/reviews/2026-11-04-windows-working.md). 차례 훅도 async가 아니다: 짧은 차례의 시작·끝이 순서가 바뀌어
// 도착하지 않게. UserPromptSubmit 훅의 표준 출력은 claude가 대화에 넣으므로 버린다.
const CLAUDE_SETTINGS: &str = r#"{"hooks":{"Notification":[{"matcher":"permission_prompt","hooks":[{"type":"command","command":"curl -s -m 2 -X POST {attention} >/dev/null 2>&1","async":true}]}],"SessionStart":[{"hooks":[{"type":"command","command":"curl -s -m 2 --data-binary @- {sessionStart} >/dev/null 2>&1 || true"}]}],"UserPromptSubmit":[{"hooks":[{"type":"command","command":"curl -s -m 2 --data-binary @- {turn} >/dev/null 2>&1 || true"}]}],"Stop":[{"hooks":[{"type":"command","command":"curl -s -m 2 --data-binary @- {turn} >/dev/null 2>&1 || true"}]}],"StopFailure":[{"hooks":[{"type":"command","command":"curl -s -m 2 --data-binary @- {turn} >/dev/null 2>&1 || true"}]}]}}"#;
// 이전 기본 설정의 것들 (오래된 것부터: Notification만, + SessionStart). 이 값 그대로인 세션만 읽을 때 새 기본으로 바꾼다
// (upgrade_args)
const OLD_CLAUDE_SETTINGS: [&str; 2] = [
    r#"{"hooks":{"Notification":[{"matcher":"permission_prompt","hooks":[{"type":"command","command":"curl -s -m 2 -X POST {attention} >/dev/null 2>&1","async":true}]}]}}"#,
    r#"{"hooks":{"Notification":[{"matcher":"permission_prompt","hooks":[{"type":"command","command":"curl -s -m 2 -X POST {attention} >/dev/null 2>&1","async":true}]}],"SessionStart":[{"hooks":[{"type":"command","command":"curl -s -m 2 --data-binary @- {sessionStart} >/dev/null 2>&1 || true"}]}]}}"#,
];

// 파일이 없을 때 써 두는 기본 설정 (TEMPLATE에 규약·역할을 JSON 문자열로 넣는다)
pub fn default_config() -> String {
    let json = |s: &str| serde_json::to_string(s).unwrap_or_default();
    TEMPLATE
        .replace("@RULES@", &json(RULES))
        .replace("@DEV_ROLE@", &json(DEV_ROLE))
        .replace("@REVIEWER_ROLE@", &json(REVIEWER_ROLE))
        .replace("@DESIGN_DESCRIPTION@", &json(DESIGN_DESCRIPTION))
        .replace("@DESIGN_RULES@", &json(DESIGN_RULES))
        .replace("@ARTIST_ROLE@", &json(ARTIST_ROLE))
        .replace("@ORCH_RULES@", &json(&orch_rules()))
        .replace("@LEAD_ROLE@", &json(LEAD_ROLE))
        .replace("@ORCH_REVIEWER_ROLE@", &json(ORCH_REVIEWER_ROLE))
}

// 오케스트레이션 그룹이 없는 설정(예전 파일)에는 읽을 때 기본 것을 더한다. 파일은 고치지 않는다 (사용자가 파일에 적으면 그것을
// 쓴다). 같은 id의 일반 그룹이 있으면 orchestration-2처럼 비어 있는 id로
fn with_orchestration(g: &mut Groups) {
    if g.groups.iter().any(|x| x.orchestration) {
        return;
    }
    if let Some(mut orch) = parse_at(default_config().as_bytes()).ok().and_then(|d| d.groups.into_iter().find(|x| x.orchestration)) {
        // 같은 id의 일반 그룹이 있으면 비어 있는 번호를 붙인다 (2단계 코드 리뷰 R6: 더하지 않아 새 기능이 사라졌다)
        let mut n = 2;
        while g.groups.iter().any(|x| x.id == orch.id) {
            orch.id = format!("orchestration-{n}");
            n += 1;
        }
        g.groups.push(orch);
    }
}

// 세션 인자 (args, resume)
type Args = (Vec<String>, Option<Vec<String>>);

const CLAUDE_MCP: &str = r#"{"mcpServers":{"ddak":{"type":"http","url":"{chat}"}}}"#;
const SHIFT_ENTER: &str = "\u{1b}\r";

// claude 틀: 처음은 --session-id, 이어서 하기는 --resume (같은 옵션). settings는 --settings의 훅 JSON
fn claude_template(settings: &str) -> (Vec<String>, Vec<String>) {
    let with = |a: &str| -> Vec<String> {
        [a, "{session}", "--mcp-config", CLAUDE_MCP, "--allowedTools", "mcp__ddak", "--settings", settings, "--append-system-prompt", "{prompt}"].map(String::from).to_vec()
    };
    (with("--session-id"), with("--resume"))
}

// codex 틀: 읽기 전용이면 -s read-only, 아니면 workspace-write. 이어서 하기는 resume {thread} 뒤에 같은 옵션
fn codex_template(read_only: bool) -> (Vec<String>, Vec<String>) {
    let mode = if read_only { "read-only" } else { "workspace-write" };
    let opts: Vec<String> = [
        "-s",
        mode,
        "-c",
        r#"mcp_servers.ddak.url="{chat}""#,
        "-c",
        r#"mcp_servers.ddak.default_tools_approval_mode="approve""#,
        "-c",
        "developer_instructions={prompt:toml}",
        "-c",
        "check_for_update_on_startup=false",
    ]
    .map(String::from)
    .to_vec();
    let resume = ["resume", "{thread}"].map(String::from).into_iter().chain(opts.iter().cloned()).collect();
    (opts, resume)
}

// 그 CLI·읽기 전용의 틀 (args, resume). 지킬 수 없는 조합(claude 읽기 전용)은 없다: 검증 오류 (badCli)
pub fn cli_template(cli: &str, read_only: bool) -> Option<(Vec<String>, Vec<String>)> {
    match (cli, read_only) {
        ("claude", false) => Some(claude_template(CLAUDE_SETTINGS)),
        ("codex", read_only) => Some(codex_template(read_only)),
        _ => None,
    }
}

// cli가 있는 세션의 명령·인자를 틀로 채운다. 파일의 args는 추가 인자라 처음과 이어서 하기 인자 뒤에 붙인다.
// cli와 command·resume을 함께 적었거나 지킬 수 없는 조합이면 오류
fn expand(g: &mut Groups) -> Result<(), Invalid> {
    for (i, group) in g.groups.iter_mut().enumerate() {
        for (j, s) in group.sessions.iter_mut().enumerate() {
            let Some(cli) = s.cli.clone() else { continue };
            let bad = || Invalid::new("badCli", format!("{}/{}", group.id, s.name)).at(i, Some(j), "cli");
            if !s.command.is_empty() || s.resume.is_some() {
                return Err(bad());
            }
            let (args, resume) = cli_template(&cli, s.read_only).ok_or_else(bad)?;
            let extra = std::mem::take(&mut s.args);
            s.command = cli;
            s.args = args.into_iter().chain(extra.iter().cloned()).collect();
            s.resume = Some(resume.into_iter().chain(extra).collect());
            s.shift_enter.get_or_insert_with(|| SHIFT_ENTER.to_string());
        }
    }
    Ok(())
}

// 틀과 같은 세션이면 그 CLI (틀 뒤에 처음·이어서 하기에 같은 추가 인자가 붙은 것도). 예전 파일·저장된 창을 알아볼 때
fn cli_of(command: &str, args: &[String], resume: Option<&[String]>, read_only: bool) -> Option<&'static str> {
    let cli = ["claude", "codex"].into_iter().find(|c| *c == command)?;
    let (t_args, t_resume) = cli_template(cli, read_only)?;
    let (resume, extra) = (resume?, args.strip_prefix(t_args.as_slice())?);
    (resume.strip_prefix(t_resume.as_slice())? == extra).then_some(cli)
}

// 이전 기본 claude 인자들 → 새 기본 claude 인자
fn claude_upgrade() -> &'static (Vec<Args>, Args) {
    static PAIR: std::sync::OnceLock<(Vec<Args>, Args)> = std::sync::OnceLock::new();
    PAIR.get_or_init(|| {
        let dev = |settings: &str| {
            let (args, resume) = claude_template(settings);
            (args, Some(resume))
        };
        (OLD_CLAUDE_SETTINGS.iter().map(|s| dev(s)).collect(), dev(CLAUDE_SETTINGS))
    })
}

// 이전 기본 codex 인자 → 새 기본 codex 인자 (읽기 전용·쓰기). 이전 기본은 resume의 {thread} 자리가 --last였다.
fn codex_upgrade() -> &'static Vec<(Args, Args)> {
    static PAIRS: std::sync::OnceLock<Vec<(Args, Args)>> = std::sync::OnceLock::new();
    PAIRS.get_or_init(|| {
        [true, false]
            .into_iter()
            .map(|read_only| {
                let (args, resume) = codex_template(read_only);
                let old = resume.iter().map(|a| if a == "{thread}" { "--last".to_string() } else { a.clone() }).collect();
                ((args.clone(), Some(old)), (args, Some(resume)))
            })
            .collect()
    })
}

// 이전 기본 claude·codex 인자와 정확히 같으면 새 기본으로 바꾼다 (고친 것은 그대로). 바꿨으면 true.
// groups.json은 읽을 때 메모리에서만 바꾸고 파일은 쓰지 않는다 (읽기·저장이 겹치거나 백업·교체가 실패할 일이 없게).
// 저장된 창(작업 공간)도 읽을 때 같은 규칙으로 바꾼다 (upgrade_saved, 다음 저장 때 파일에 남는다).
fn upgrade_args(args: &mut Vec<String>, resume: &mut Option<Vec<String>>) -> bool {
    let (olds, new) = claude_upgrade();
    let new = if olds.iter().any(|old| (&*args, &*resume) == (&old.0, &old.1)) {
        new
    } else if let Some((_, new)) = codex_upgrade().iter().find(|(old, _)| (&*args, &*resume) == (&old.0, &old.1)) {
        new
    } else {
        return false;
    };
    (*args, *resume) = new.clone();
    true
}

fn upgrade(g: &mut Groups) {
    for s in g.groups.iter_mut().flat_map(|g| g.sessions.iter_mut()) {
        upgrade_args(&mut s.args, &mut s.resume);
        // 틀과 같은 예전 세션은 그 CLI로 알아본다 (인자는 이미 같으니 그대로)
        if s.cli.is_none() {
            s.cli = cli_of(&s.command, &s.args, s.resume.as_deref(), s.read_only).map(str::to_string);
        }
    }
    // 규약이 이전 기본과 글자 그대로 같은 그룹만 새 기본으로 (재리뷰 횟수를 협업 제한에서 넣게). 고친 규약은 그대로
    let old = old_rules();
    for group in g.groups.iter_mut() {
        if group.rules.as_deref() == Some(old.as_str()) {
            group.rules = Some(RULES.to_string());
        }
        // 1판 디자인 글 그대로이고 output이 없으면 결과물 폴더를 탭마다 나누는 2판으로 (리뷰 R1). 고친 글은 그대로
        // 규약과 두 세션의 역할이 모두 예전 기본 글 그대로일 때만 (코드 리뷰 R3: 역할만 고친 그룹을 바꾸면 규약과 역할의 경로가 갈렸다)
        let roles: Vec<Option<&str>> = group.sessions.iter().map(|s| s.role.as_deref()).collect();
        if group.output.is_none() && group.rules.as_deref() == Some(OLD_DESIGN_RULES) && roles == [Some(OLD_DIRECTOR_ROLE), Some(V2_ARTIST_ROLE)] {
            group.rules = Some(v2_design_rules());
            group.output = Some(DESIGN_OUTPUT.to_string());
            group.sessions[0].role = Some(v2_director_role());
        }
        // 여는 곳이 없으면: 예전 기본 설정의 design·shell은 프로젝트 폴더, 그 밖은 새 worktree
        if group.opens.is_none() {
            group.opens = Some(if matches!(group.id.as_str(), "design" | "shell") { "project" } else { "worktree" }.to_string());
        }
    }
}

// 작업 공간 파일(JSON)의 창 세션(sessions.<창>)에 같은 규칙을 적용한다. 바꾼 것이 있으면 새 내용 (src-tauri/src/workspace.rs)
pub fn upgrade_saved(text: &str) -> Option<String> {
    let mut state: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut changed = false;
    for session in state.get_mut("sessions")?.as_object_mut()?.values_mut() {
        let Some(obj) = session.as_object_mut() else { continue };
        let args = obj.get("args").cloned().and_then(|v| serde_json::from_value::<Vec<String>>(v).ok());
        let resume = obj.get("resume").cloned().and_then(|v| serde_json::from_value::<Option<Vec<String>>>(v).ok());
        let (Some(mut args), Some(mut resume)) = (args, resume) else { continue };
        if upgrade_args(&mut args, &mut resume) {
            obj.insert("args".into(), serde_json::json!(args));
            obj.insert("resume".into(), serde_json::json!(resume));
            changed = true;
        }
        // 틀과 같은 창은 그 CLI로 알아본다 (이름 줄의 CLI 칩, 이어서 할 때 모델 보충)
        if obj.get("cli").is_none() {
            let command = obj.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let read_only = obj.get("readOnly").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(cli) = cli_of(command, &args, resume.as_deref(), read_only) {
                obj.insert("cli".into(), serde_json::json!(cli));
                changed = true;
            }
        }
    }
    changed.then(|| state.to_string())
}

// 검증 오류와 그 자리 (설정 화면이 칸 옆에 보인다, docs/session-cli-plan.md 2단계). group·session은 파일 안의 순서(0부터),
// field는 칸 이름 (id·name·opens·sessions·cli·default). 파일을 읽을 때는 CodeError로 바꿔 지금 문구 그대로 보인다.
#[derive(Debug, serde::Serialize)]
pub struct Invalid {
    code: &'static str,
    detail: String,
    group: Option<usize>,
    session: Option<usize>,
    field: Option<&'static str>,
}

impl Invalid {
    fn new(code: &'static str, detail: impl ToString) -> Self {
        Invalid { code, detail: detail.to_string(), group: None, session: None, field: None }
    }
    fn at(mut self, group: usize, session: Option<usize>, field: &'static str) -> Self {
        (self.group, self.session, self.field) = (Some(group), session, Some(field));
        self
    }
}

impl From<Invalid> for CodeError {
    fn from(e: Invalid) -> Self {
        code_err(e.code, e.detail)
    }
}

fn validate(g: &Groups) -> Result<(), Invalid> {
    if g.groups.is_empty() {
        return Err(Invalid::new("noGroups", ""));
    }
    let mut ids = HashSet::new();
    for (i, group) in g.groups.iter().enumerate() {
        if group.id.trim().is_empty() {
            return Err(Invalid::new("emptyId", &group.name).at(i, None, "id"));
        }
        if !ids.insert(group.id.as_str()) {
            return Err(Invalid::new("duplicateGroup", &group.id).at(i, None, "id"));
        }
        if group.sessions.is_empty() {
            return Err(Invalid::new("emptyGroup", &group.id).at(i, None, "sessions"));
        }
        if let Some(j) = group.sessions.iter().position(|s| s.name.trim().is_empty()) {
            return Err(Invalid::new("emptyName", &group.id).at(i, Some(j), "name"));
        }
        if group.opens.as_deref().is_some_and(|o| o != "worktree" && o != "project") {
            return Err(Invalid::new("badOpens", &group.id).at(i, None, "opens"));
        }
    }
    // 오케스트레이션이 둘 이상이면 둘째 그룹에 (그룹마다의 검사 뒤에, 지금 순서 그대로)
    if let Some(i) = g.groups.iter().enumerate().filter(|(_, g)| g.orchestration).nth(1).map(|(i, _)| i) {
        return Err(Invalid::new("duplicateOrchestration", "").at(i, None, "id"));
    }
    if !ids.contains(g.default.as_str()) {
        return Err(Invalid { field: Some("default"), ..Invalid::new("unknownDefault", &g.default) });
    }
    // 오케스트레이션은 기본 그룹이 될 수 없다: 첫 탭·⇧⌘T는 머리 탭 없이 열어 묶음이 되지 않는다 (2단계 코드 리뷰 R4).
    // ＋ 메뉴의 "새 오케스트레이션"으로만 연다
    if g.groups.iter().any(|x| x.orchestration && x.id == g.default) {
        return Err(Invalid { field: Some("default"), ..Invalid::new("orchestrationDefault", &g.default) });
    }
    Ok(())
}

fn parse_at(bytes: &[u8]) -> Result<Groups, Invalid> {
    let mut groups: Groups = serde_json::from_slice(bytes).map_err(|e| Invalid::new("badJson", e))?;
    validate(&groups)?;
    expand(&mut groups)?;
    Ok(groups)
}

fn parse(bytes: &[u8]) -> Result<Groups, CodeError> {
    Ok(parse_at(bytes)?)
}

// 설정 파일 경로. 없으면 기본 설정을 써 둔다 (메뉴로 열었을 때 고칠 내용이 있도록).
pub fn ensure_file<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, CodeError> {
    let dir = data_dir(app).map_err(|e| code_err("io", e))?;
    let path = dir.join("groups.json");
    std::fs::create_dir_all(&dir).map_err(|e| code_err("io", e))?;
    // create_new: 있는지 확인한 뒤 쓰면 그 사이 사용자가 저장한 파일을 기본 설정으로 덮을 수 있다 (리뷰 지적 2)
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut f) => {
            use std::io::Write;
            f.write_all(default_config().as_bytes()).map_err(|e| code_err("io", e))?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(code_err("io", e)),
    }
    Ok(path)
}

#[tauri::command]
pub fn groups_load(app: AppHandle) -> Result<Groups, CodeError> {
    let path = ensure_file(&app)?;
    let mut groups = parse(&std::fs::read(&path).map_err(|e| code_err("io", e))?)?;
    upgrade(&mut groups);
    with_orchestration(&mut groups);
    Ok(groups)
}

// 프론트가 이 폴더를 감시해서 설정 파일이 바뀌면 다시 읽는다.
#[tauri::command]
pub fn groups_dir(app: AppHandle) -> Result<String, String> {
    Ok(data_dir(&app)?.to_string_lossy().into_owned())
}

// ---- 작업그룹 설정 화면 (src/GroupsDialog.tsx, docs/session-cli-plan.md 2단계) ----

// 파일 내용의 해시. 화면을 연 뒤 밖에서 바뀌었는지 저장할 때 견준다 (같은 앱 안에서만 쓰는 값)
fn content_hash(bytes: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    format!("{:016x}", h.finish())
}

// 화면이 보일 유효값: 읽을 때(groups_load) 실제로 쓰는 값 = 메모리 안 upgrade 뒤 (리뷰 확인 질문: opens가 없는 예전 그룹 등).
// 세션은 알아본 CLI와 틀 뒤의 추가 인자, 역할
#[derive(serde::Serialize)]
pub struct SessionView {
    cli: Option<String>,
    extra: Vec<String>,
    role: Option<String>,
}

#[derive(serde::Serialize)]
pub struct GroupView {
    opens: String,
    output: Option<String>,
    rules: Option<String>,
    sessions: Vec<SessionView>,
}

// value: 파일 원문(JSON 값, 깨졌으면 없음). 화면은 이 원문을 고친다 (펼친 값이 아니라). view: 원문과 같은 순서의 유효값
// (검증에 실패하면 없음, error에 그 오류)
#[derive(serde::Serialize)]
pub struct EditDoc {
    value: Option<serde_json::Value>,
    hash: String,
    view: Option<Vec<GroupView>>,
    error: Option<Invalid>,
}

fn view_of(g: &Groups) -> Vec<GroupView> {
    g.groups
        .iter()
        .map(|group| GroupView {
            opens: group.opens.clone().unwrap_or_else(|| "worktree".into()),
            output: group.output.clone(),
            rules: group.rules.clone(),
            sessions: group
                .sessions
                .iter()
                .map(|s| {
                    let extra = s
                        .cli
                        .as_deref()
                        .and_then(|cli| cli_template(cli, s.read_only))
                        .and_then(|(args, _)| s.args.strip_prefix(args.as_slice()).map(<[String]>::to_vec))
                        .unwrap_or_default();
                    SessionView { cli: s.cli.clone(), extra, role: s.role.clone() }
                })
                .collect(),
        })
        .collect()
}

fn edit_doc(bytes: &[u8]) -> EditDoc {
    let value = serde_json::from_slice(bytes).ok();
    let (view, error) = match parse_at(bytes) {
        Ok(mut g) => {
            upgrade(&mut g);
            (Some(view_of(&g)), None)
        }
        Err(e) => (None, Some(e)),
    };
    EditDoc { value, hash: content_hash(bytes), view, error }
}

#[tauri::command]
pub fn groups_edit_load(app: AppHandle) -> Result<EditDoc, CodeError> {
    let path = ensure_file(&app)?;
    Ok(edit_doc(&std::fs::read(&path).map_err(|e| code_err("io", e))?))
}

// 기본 설정의 그룹들 (원문과 유효값). 설정 창의 "＋ 그룹" 메뉴가 이미 있는 설정에 더할 때 쓴다: 기본 설정에 새로 생긴 그룹은
// 이미 있는 groups.json에 들어가지 않아서 (docs/groups-add-default-plan.md)
#[tauri::command]
pub fn groups_defaults() -> EditDoc {
    edit_doc(default_config().as_bytes())
}

// 틀 인자 (args, resume)와 cli 세션의 ⇧↩ 기본값. 화면이 cli가 없던 예전 세션을 명령 형식으로 다시 쓸 때 쓴다 (리뷰 R1)
#[tauri::command]
pub fn groups_templates() -> serde_json::Value {
    let pair = |(args, resume): (Vec<String>, Vec<String>)| serde_json::json!([args, resume]);
    serde_json::json!({
        "claude": pair(claude_template(CLAUDE_SETTINGS)),
        "codex": pair(codex_template(false)),
        "codexReadOnly": pair(codex_template(true)),
        "shiftEnter": SHIFT_ENTER,
    })
}

// 저장 요청끼리 해시 비교부터 바꿔치우기까지 차례로 (리뷰 Q2: 같은 base의 두 요청이 둘 다 통과해 뒤 것이 앞 것을 덮었다).
// 앱 밖 편집기가 해시 비교와 바꿔치우기 사이에 쓴 것은 막지 못한다 (docs/spec.md)
static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

// 검증을 통과하면 쓴다. base(화면을 열거나 마지막으로 저장한 때의 해시)가 있고 지금 파일과 다르면 "changed"로 거절한다 (덮어쓰기는
// base 없이). 같은 폴더의 임시 파일에 쓴 뒤 바꿔치워서 실패해도 원본은 그대로다. 돌려주는 값은 새 해시 (다음 base)
fn save_to(path: &std::path::Path, text: &str, base: Option<&str>) -> Result<String, Invalid> {
    parse_at(text.as_bytes())?;
    let _lock = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(base) = base {
        let now = std::fs::read(path).map_err(|e| Invalid::new("io", e))?;
        if content_hash(&now) != base {
            return Err(Invalid::new("changed", ""));
        }
    }
    let tmp = path.with_file_name(format!("groups.json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Invalid::new("io", e)
    })?;
    Ok(content_hash(text.as_bytes()))
}

#[tauri::command]
pub fn groups_save(app: AppHandle, text: String, base: Option<String>) -> Result<String, Invalid> {
    let path = ensure_file(&app).map_err(|e| Invalid::new("io", e.detail))?;
    save_to(&path, &text, base.as_deref())
}

// "파일로 열기": 기본 텍스트 편집기로 연다 (platform::edit_text)
#[tauri::command]
pub fn groups_open_file(app: AppHandle) -> Result<(), CodeError> {
    let path = ensure_file(&app)?;
    crate::platform::edit_text(&path).map_err(|e| code_err("io", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    // 예전 형식(인자를 직접 적은) 기본 설정 파일: cli 세션을 그 틀의 명령·인자로 풀어 쓴다. settings는 claude의 --settings
    fn render(settings: &str) -> String {
        let mut v: serde_json::Value = serde_json::from_str(&default_config()).unwrap();
        for g in v["groups"].as_array_mut().unwrap() {
            for s in g["sessions"].as_array_mut().unwrap() {
                let o = s.as_object_mut().unwrap();
                let Some(cli) = o.remove("cli").and_then(|c| c.as_str().map(str::to_string)) else { continue };
                let read_only = o.get("readOnly").and_then(|v| v.as_bool()).unwrap_or(false);
                let (args, resume) = if cli == "claude" { claude_template(settings) } else { codex_template(read_only) };
                o.insert("command".into(), serde_json::json!(cli));
                o.insert("args".into(), serde_json::json!(args));
                o.insert("resume".into(), serde_json::json!(resume));
                o.insert("shiftEnter".into(), serde_json::json!(SHIFT_ENTER));
            }
        }
        v.to_string()
    }

    // 오케스트레이션 그룹이 없는 예전 설정은 읽을 때 기본 것을 더한다 (파일은 그대로). 있거나 같은 id의 다른 그룹이 있으면 그대로
    #[test]
    fn orchestration_added_when_missing() {
        let old = r#"{"default":"a","groups":[{"id":"a","name":"A","sessions":[{"name":"s"}]}]}"#;
        let mut g = parse(old.as_bytes()).unwrap();
        with_orchestration(&mut g);
        assert_eq!(g.groups.iter().map(|x| (x.id.as_str(), x.orchestration)).collect::<Vec<_>>(), [("a", false), ("orchestration", true)]);
        assert_eq!(g.groups[1].sessions[0].command, "claude", "틀로 채운 세션");
        let mine = r#"{"default":"a","groups":[{"id":"a","name":"A","sessions":[{"name":"s"}]},{"id":"o","name":"O","orchestration":true,"sessions":[{"name":"x"}]}]}"#;
        let mut g = parse(mine.as_bytes()).unwrap();
        with_orchestration(&mut g);
        assert_eq!(g.groups.len(), 2, "사용자 것을 씀");
        let same_id = r#"{"default":"a","groups":[{"id":"a","name":"A","sessions":[{"name":"s"}]},{"id":"orchestration","name":"O","sessions":[{"name":"x"}]},{"id":"orchestration-2","name":"P","sessions":[{"name":"x"}]}]}"#;
        let mut g = parse(same_id.as_bytes()).unwrap();
        with_orchestration(&mut g);
        let ids: Vec<_> = g.groups.iter().map(|x| (x.id.as_str(), x.orchestration)).collect();
        assert_eq!(ids, [("a", false), ("orchestration", false), ("orchestration-2", false), ("orchestration-3", true)], "같은 id면 비어 있는 번호로");
    }

    #[test]
    fn default_is_valid() {
        let g = parse(default_config().as_bytes()).unwrap();
        assert_eq!(g.default, "dev-review");
        let reviewer = &g.groups[0].sessions[1];
        assert!(reviewer.read_only && reviewer.args.contains(&"read-only".to_string()));
        // shell 그룹은 기본 설정에서 뺐다 (＋ 메뉴의 새 탭과 같은 일)
        assert_eq!(g.groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["dev-review", "design", "orchestration"]);
        // 오케스트레이션: lead(claude) + reviewer(codex 읽기 전용), 프로젝트 폴더, 규약은 공통 규약 + 오케스트레이션 몫 (재리뷰 자리 그대로)
        let orch = &g.groups[2];
        let roles: Vec<_> = orch.sessions.iter().map(|s| (s.name.as_str(), s.cli.as_deref(), s.read_only)).collect();
        assert_eq!(roles, [("lead", Some("claude"), false), ("reviewer", Some("codex"), true)]);
        assert!(orch.orchestration && orch.opens.as_deref() == Some("project") && orch.output.is_none());
        let rules = orch.rules.as_deref().unwrap();
        assert!(rules.starts_with(RULES) && rules.contains("{reReviews}") && rules.contains("orch.dev-1/dev"));
        // (11) 하위 그룹의 파일은 여는 폴더 안에 (docs/orch-output-rule-plan.md)
        assert!(rules.contains("(11) Keep each work group's files inside the folder it opens in") && rules.contains("list_groups shows it"));
        assert_eq!((orch.sessions[0].role.as_deref(), orch.sessions[1].role.as_deref()), (Some(LEAD_ROLE), Some(ORCH_REVIEWER_ROLE)));
        assert_eq!(g.groups[0].sessions[0].shift_enter.as_deref(), Some("\x1b\r"));
        // 규약·역할은 필드에, 인자에는 자리표시자 ({prompt}, codex는 {prompt:toml}). 처음과 복원 인자가 같은 자리표시자를 쓴다
        let dev = &g.groups[0].sessions[0];
        assert_eq!((g.groups[0].rules.as_deref(), dev.role.as_deref(), reviewer.role.as_deref()), (Some(RULES), Some(DEV_ROLE), Some(REVIEWER_ROLE)));
        for args in [&dev.args, dev.resume.as_ref().unwrap()] {
            assert_eq!(args.iter().skip_while(|a| *a != "--append-system-prompt").nth(1).map(String::as_str), Some("{prompt}"));
            // 권한 확인 훅: --settings의 JSON이 Notification(permission_prompt)에서 {attention}으로 알린다
            let settings: serde_json::Value = serde_json::from_str(args.iter().skip_while(|a| *a != "--settings").nth(1).unwrap()).unwrap();
            let entry = &settings["hooks"]["Notification"][0];
            let hook = &entry["hooks"][0];
            assert_eq!(entry["matcher"], "permission_prompt", "{settings}");
            assert!(hook["command"].as_str().unwrap().contains("POST {attention}") && hook["async"] == true, "{settings}");
            assert!(settings["hooks"].get("PermissionRequest").is_none(), "두 훅이 함께 울림");
            // 대화 ID 알림: 모든 source(matcher 없음)의 훅 입력을 {sessionStart}로 보낸다. 순서를 지키게 async가 아니다
            let start = &settings["hooks"]["SessionStart"][0];
            assert!(start.get("matcher").is_none(), "{settings}");
            assert!(start["hooks"][0]["command"].as_str().unwrap().contains("--data-binary @- {sessionStart}"), "{settings}");
            assert!(start["hooks"][0].get("async").is_none(), "{settings}");
            // 차례 시작·끝: 훅 입력을 {turn}으로, 순서를 지키게 async가 아니고 표준 출력은 버린다 (UserPromptSubmit은 대화에 넣는다)
            for event in ["UserPromptSubmit", "Stop", "StopFailure"] {
                let hook = &settings["hooks"][event][0]["hooks"][0];
                let command = hook["command"].as_str().unwrap_or("");
                assert!(command.contains("--data-binary @- {turn} >/dev/null"), "{event} {settings}");
                assert!(hook.get("async").is_none() && settings["hooks"][event][0].get("matcher").is_none(), "{event} {settings}");
            }
        }
        for args in [&reviewer.args, reviewer.resume.as_ref().unwrap()] {
            assert!(args.contains(&"developer_instructions={prompt:toml}".to_string()));
            // codex 업데이트 안내 끄기: 안내에서 업데이트하면 codex가 끝나 채팅 주소 없이 다시 띄우게 된다
            assert!(args.windows(2).any(|w| w == ["-c", "check_for_update_on_startup=false"]), "{args:?}");
        }
        assert!(
            ["@RULES@", "@DEV_ROLE@", "@REVIEWER_ROLE@", "@DESIGN_DESCRIPTION@", "@DESIGN_RULES@", "@ARTIST_ROLE@", "@CLAUDE_SETTINGS@"].iter().all(|p| !default_config().contains(p)),
            "자리표시자가 남음"
        );
        // 코드뿐 아니라 계획·설계 문서도 사용자 승인 전에 리뷰를 받는다 (규약 7번, 리뷰어는 계획을 보는 기준)
        let rules = g.groups[0].rules.as_deref().unwrap();
        assert!(rules.ends_with("do not wait to be asked.") && rules.contains("\n(7) Every piece of work gets a review"), "{rules}");
        assert!(reviewer.role.as_deref().unwrap().contains("For a plan or design document"));
    }

    // 디자인 그룹: artist(claude) 하나, dev와 같은 인자 (훅·채팅·프롬프트, 이전 인자 바꾸기가 같게 맞는다).
    // 규약은 재리뷰 횟수가 없고 멘션은 전체 이름, 요청한 쪽은 사용자나 다른 세션, 시안은 덮어쓰지 않는다
    #[test]
    fn design_group() {
        let g = parse(default_config().as_bytes()).unwrap();
        let dev = &g.groups[0].sessions[0];
        let design = &g.groups[1];
        assert_eq!((design.id.as_str(), design.rules.as_deref()), ("design", Some(DESIGN_RULES)));
        assert_eq!(design.description.as_deref(), Some(DESIGN_DESCRIPTION));
        let names: Vec<_> = design.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["artist"]);
        let artist = &design.sessions[0];
        assert_eq!((artist.command.as_str(), &artist.args, &artist.resume), ("claude", &dev.args, &dev.resume));
        assert_eq!((artist.cli.as_deref(), artist.role.as_deref()), (Some("claude"), Some(ARTIST_ROLE)));
        assert_eq!(artist.shift_enter.as_deref(), Some("\x1b\r"));
        assert!(!artist.read_only);
        // 이전 기본 설정 파일에서도 artist는 dev와 같이 새 기본 인자로 바뀐다
        let (_, new) = claude_upgrade();
        let mut old = parse(render(OLD_CLAUDE_SETTINGS[0]).as_bytes()).unwrap();
        upgrade(&mut old);
        assert_eq!((&old.groups[1].sessions[0].args, &old.groups[1].sessions[0].resume), (&new.0, &new.1));
        assert_eq!(old.groups[1].rules.as_deref(), Some(DESIGN_RULES));
        // 규약: 재리뷰 횟수 자리 없음, 전체 이름 멘션, 리비전, 사용자 승인 경계, director 없음
        let rules = DESIGN_RULES;
        assert!(!rules.contains("{reReviews}") && !rules.to_lowercase().contains("re-review"));
        // 협업 제한 창은 이 첫 줄로 디자인 규약을 "고친 규약" 안내에서 뺀다 (src/LimitsDialog.tsx DESIGN_RULES_HEAD)
        assert!(rules.starts_with("Design group rules.\n"));
        for needle in ["full chat name", "@lead reaches no one", "give it the next free one", "to whoever requested it", "never overwrite a draft", "v2-1.png", "commits, pushes and merges", "ask @user how to proceed", "read_messages"] {
            assert!(rules.contains(needle), "{needle}");
        }
        assert!(!rules.contains("director") && !ARTIST_ROLE.contains("director") && !DESIGN_DESCRIPTION.contains("director"));
        // 결과물 경로는 모두 그 탭의 결과물 폴더 아래 (디자인 그룹 둘이 같은 경로를 쓰지 않게: 프론트 opensMany의 조건)
        assert!(rules.contains("{output}/drafts/A1/v1-1.png") && rules.contains("{output}/assets/") && rules.contains("{output}/brief.md"), "{rules}");
        assert!(!rules.contains("design/") && !ARTIST_ROLE.contains("design/"));
        assert_eq!(design.output.as_deref(), Some(DESIGN_OUTPUT));
        // CLI에 매이지 않는 글 (사용자가 artist를 codex로 바꿔도 맞게)
        assert!(!rules.contains("codex") && !ARTIST_ROLE.contains("codex") && !rules.contains("claude"));
    }

    // 규약·역할·shiftEnterFor가 없는 예전 파일도 읽힌다 (shiftEnterFor는 기본값: claude·codex는 ESC CR)
    #[test]
    fn rules_and_role_are_optional() {
        let g = parse(br#"{"default":"a","groups":[{"id":"a","name":"A","sessions":[{"name":"s","command":"x"}]}]}"#).unwrap();
        assert_eq!((g.groups[0].rules.as_deref(), g.groups[0].sessions[0].role.as_deref()), (None, None));
        assert_eq!(g.shift_enter_for, default_shift_enter_for());
        assert_eq!(parse(default_config().as_bytes()).unwrap().shift_enter_for, default_shift_enter_for());
        assert_eq!(default_shift_enter_for()["claude"], "\x1b\r");
    }

    #[test]
    fn invalid_configs() {
        let code = |s: &str| parse(s.as_bytes()).unwrap_err().code;
        let one = |id: &str| format!(r#"{{"id":"{id}","name":"x","sessions":[{{"name":"s"}}]}}"#);
        assert_eq!(code("{"), "badJson");
        assert_eq!(code(r#"{"default":"a","groups":[]}"#), "noGroups");
        assert_eq!(code(&format!(r#"{{"default":"a","groups":[{},{}]}}"#, one("a"), one("a"))), "duplicateGroup");
        assert_eq!(code(&format!(r#"{{"default":"b","groups":[{}]}}"#, one("a"))), "unknownDefault");
        assert_eq!(code(&format!(r#"{{"default":" ","groups":[{}]}}"#, one(" "))), "emptyId");
        assert_eq!(code(r#"{"default":"a","groups":[{"id":"a","name":"x","sessions":[]}]}"#), "emptyGroup");
        assert_eq!(code(r#"{"default":"a","groups":[{"id":"a","name":"x","sessions":[{"name":""}]}]}"#), "emptyName");
        // 오타 난 키
        assert_eq!(code(r#"{"default":"a","groups":[{"id":"a","name":"x","sessions":[{"name":"s","readonly":true}]}]}"#), "badJson");
        // 여는 곳은 worktree·project만, 오케스트레이션은 하나만
        assert_eq!(code(r#"{"default":"a","groups":[{"id":"a","name":"x","opens":"here","sessions":[{"name":"s"}]}]}"#), "badOpens");
        let orch = |id: &str| format!(r#"{{"id":"{id}","name":"x","orchestration":true,"sessions":[{{"name":"s"}}]}}"#);
        assert_eq!(code(&format!(r#"{{"default":"a","groups":[{},{}]}}"#, orch("a"), orch("b"))), "duplicateOrchestration");
        assert!(parse(format!(r#"{{"default":"b","groups":[{},{}]}}"#, orch("a"), one("b")).as_bytes()).is_ok());
        // 오케스트레이션은 기본 그룹이 될 수 없다 (2단계 코드 리뷰 R4)
        assert_eq!(code(&format!(r#"{{"default":"a","groups":[{},{}]}}"#, orch("a"), one("b"))), "orchestrationDefault");
    }

    // 작업그룹 종류 (docs/spec.md "작업그룹 종류"): 기본 설정의 여는 곳·결과물 폴더, 예전 파일 읽기
    #[test]
    fn group_kinds() {
        let mut g = parse(default_config().as_bytes()).unwrap();
        upgrade(&mut g);
        let kinds: Vec<_> = g.groups.iter().map(|g| (g.id.as_str(), g.opens.as_deref(), g.output.as_deref())).collect();
        assert_eq!(kinds, [("dev-review", Some("worktree"), None), ("design", Some("project"), Some(DESIGN_OUTPUT)), ("orchestration", Some("project"), None)]);
        assert!(g.groups.iter().all(|g| g.description.as_deref().is_some_and(|d| !d.is_empty()) && g.orchestration == (g.id == "orchestration")));
        // 예전 기본 설정: 여는 곳이 없고 디자인 글이 예전 그대로(output 없음), shell 그룹이 있다
        let json = |s: &str| serde_json::to_string(s).unwrap();
        let old = format!(
            r#"{{"default":"dev-review","groups":[{{"id":"dev-review","name":"D","sessions":[{{"name":"dev","command":"claude"}}]}},{{"id":"design","name":"Design","rules":{},"sessions":[{{"name":"director","role":{}}},{{"name":"artist","role":{}}}]}},{{"id":"shell","name":"Shell","sessions":[{{"name":"shell"}}]}},{{"id":"mine","name":"Mine","sessions":[{{"name":"s"}}]}}]}}"#,
            json(OLD_DESIGN_RULES), json(OLD_DIRECTOR_ROLE), json(V2_ARTIST_ROLE)
        );
        let mut g = parse(old.as_bytes()).unwrap();
        upgrade(&mut g);
        let opens: Vec<_> = g.groups.iter().map(|g| g.opens.as_deref().unwrap()).collect();
        assert_eq!(opens, ["worktree", "project", "project", "worktree"], "예전 design·shell은 프로젝트 폴더, 그 밖은 worktree");
        assert_eq!((g.groups[1].rules.clone(), g.groups[1].output.as_deref()), (Some(v2_design_rules()), Some(DESIGN_OUTPUT)));
        assert_eq!((g.groups[1].sessions[0].role.clone(), g.groups[1].sessions[1].role.as_deref()), (Some(v2_director_role()), Some(V2_ARTIST_ROLE)));
        assert_eq!((g.groups[2].output.as_deref(), g.groups[2].rules.as_deref()), (None, None), "shell은 글도 결과물 폴더도 없다");
        // 디자인 글을 고쳤으면(한 줄 더함) 그대로 둔다: 결과물 폴더를 나누지 않으므로 프론트가 둘째 열기를 막는다
        let edited = old.replacen(&json(OLD_DESIGN_RULES), &json(&format!("{OLD_DESIGN_RULES}\n(11) Output: {{output}}")), 1);
        let mut g = parse(edited.as_bytes()).unwrap();
        upgrade(&mut g);
        assert!(g.groups[1].rules.as_deref().unwrap().starts_with(OLD_DESIGN_RULES) && g.groups[1].output.is_none());
        assert_eq!(g.groups[1].sessions[0].role.as_deref(), Some(OLD_DIRECTOR_ROLE), "글을 고친 그룹의 역할도 그대로");
        // 역할을 고쳤거나(director·artist 한쪽), 세션을 빼거나 더했으면 그대로 (코드 리뷰 R3)
        let director = json(OLD_DIRECTOR_ROLE);
        let artist_line = format!(r#"{{"name":"artist","role":{}}}"#, json(V2_ARTIST_ROLE));
        for case in [
            old.replacen(&director, &json(&format!("{OLD_DIRECTOR_ROLE} Extra.")), 1),
            old.replacen(&json(V2_ARTIST_ROLE), &json(&format!("{V2_ARTIST_ROLE} Extra.")), 1),
            old.replacen(&format!(",{artist_line}"), "", 1),
            old.replacen(&artist_line, &format!(r#"{artist_line},{{"name":"third"}}"#), 1),
        ] {
            let mut g = parse(case.as_bytes()).unwrap();
            upgrade(&mut g);
            assert!(g.groups[1].rules.as_deref() == Some(OLD_DESIGN_RULES) && g.groups[1].output.is_none(), "{case}");
            assert!(g.groups[1].sessions.iter().all(|s| s.role.as_deref().is_none_or(|r| !r.contains("{output}"))), "{case}");
        }
        // 2판(director + codex artist) 그대로인 그룹은 읽을 때 바꾸지 않는다 (계획 리뷰 #831 R1: 설정 창이 원문과 유효값의
        // 세션을 순서로 짝짓는다). 사용자가 설정 창에서 새 기본으로 다시 더한다
        let v2 = format!(
            r#"{{"default":"design","groups":[{{"id":"design","name":"Design","opens":"project","output":"design/{{name}}","rules":{},"sessions":[{{"name":"director","role":{},"cli":"claude"}},{{"name":"artist","role":{},"cli":"codex"}}]}}]}}"#,
            json(&v2_design_rules()), json(&v2_director_role()), json(V2_ARTIST_ROLE)
        );
        let mut g = parse(v2.as_bytes()).unwrap();
        upgrade(&mut g);
        let roles: Vec<_> = g.groups[0].sessions.iter().map(|s| (s.name.as_str(), s.cli.as_deref(), s.role.clone())).collect();
        assert_eq!(roles, [("director", Some("claude"), Some(v2_director_role())), ("artist", Some("codex"), Some(V2_ARTIST_ROLE.to_string()))]);
        assert_eq!(g.groups[0].rules, Some(v2_design_rules()));
        // 여는 곳을 적었으면 그대로
        let mut g = parse(br#"{"default":"design","groups":[{"id":"design","name":"D","opens":"worktree","sessions":[{"name":"s"}]}]}"#).unwrap();
        upgrade(&mut g);
        assert_eq!(g.groups[0].opens.as_deref(), Some("worktree"));
    }

    // 이전 기본 claude 인자와 정확히 같은 세션만 새 기본으로 바뀐다 (groups.json은 메모리에서만, 작업 공간은 읽은 내용에서)
    #[test]
    fn upgrades_only_untouched_old_default() {
        let (olds, new) = claude_upgrade();
        assert_eq!(olds.len(), 2);
        assert!(olds.iter().all(|old| old != new && old.0.iter().all(|a| !a.contains("{turn}"))));
        assert!(olds[0].0.iter().all(|a| !a.contains("SessionStart")) && olds[1].0.iter().any(|a| a.contains("{sessionStart}")));
        assert!(new.0.iter().any(|a| a.contains("{sessionStart}") && a.contains("{turn}")));
        // 이전 기본 설정 파일 (둘 다): dev만 바뀌고 reviewer·셸은 그대로
        for settings in OLD_CLAUDE_SETTINGS {
            let mut g = parse(render(settings).as_bytes()).unwrap();
            let reviewer = (g.groups[0].sessions[1].args.clone(), g.groups[0].sessions[1].resume.clone());
            upgrade(&mut g);
            assert_eq!((&g.groups[0].sessions[0].args, &g.groups[0].sessions[0].resume), (&new.0, &new.1));
            assert_eq!((g.groups[0].sessions[1].args.clone(), g.groups[0].sessions[1].resume.clone()), reviewer);
        }
        let old = &olds[0];
        // 고친 인자(옵션 하나를 더함)와 resume만 다른 것은 그대로
        let (mut args, mut resume) = (old.0.clone(), old.1.clone());
        args.push("--verbose".into());
        assert!(!upgrade_args(&mut args, &mut resume));
        assert_eq!(args.last().map(String::as_str), Some("--verbose"));
        let (mut args, mut resume) = (old.0.clone(), None);
        assert!(!upgrade_args(&mut args, &mut resume) && resume.is_none());
        // 이미 새 기본이면 그대로
        let (mut args, mut resume) = new.clone();
        assert!(!upgrade_args(&mut args, &mut resume));

        // 작업 공간: 이전 기본인 창만 바뀌고 다른 필드(sid·prompt)와 다른 창은 그대로
        let pane = |args: &Vec<String>, resume: &Option<Vec<String>>| {
            serde_json::json!({ "name": "dev", "command": "claude", "args": args, "resume": resume, "readOnly": false, "shiftEnter": null, "sid": "S", "prompt": "P" })
        };
        let custom = { let mut a = old.0.clone(); a.push("--verbose".into()); a };
        let v2 = &olds[1];
        let saved = serde_json::json!({ "version": 1, "tabs": [], "sessions": { "2": pane(&old.0, &old.1), "3": pane(&custom, &old.1), "4": pane(&v2.0, &v2.1) } }).to_string();
        let up: serde_json::Value = serde_json::from_str(&upgrade_saved(&saved).expect("바뀜")).unwrap();
        let tagged = |args: &Vec<String>, resume: &Option<Vec<String>>| {
            let mut v = pane(args, resume);
            v["cli"] = serde_json::json!("claude");
            v
        };
        assert_eq!(up["sessions"]["2"], tagged(&new.0, &new.1));
        assert_eq!(up["sessions"]["3"], pane(&custom, &old.1));
        assert_eq!(up["sessions"]["4"], tagged(&new.0, &new.1));
        assert_eq!(upgrade_saved(&up.to_string()), None, "두 번째는 바꿀 것이 없음");
        assert_eq!(upgrade_saved("{broken"), None);

        // 규약: 이전 기본 글 그대로인 그룹만 새 기본({reReviews})으로, 고친 규약은 그대로
        let old = old_rules();
        assert!(old.contains("at most two re-reviews") && old.contains("after the second re-review") && !old.contains("{reReviews}"));
        assert!(RULES.contains("at most {reReviews} re-reviews") && !RULES.contains("second re-review"));
        let mut g = parse(render(CLAUDE_SETTINGS).as_bytes()).unwrap();
        let edited = format!("{old}\n(8) mine");
        g.groups[0].rules = Some(old.clone());
        g.groups[1].rules = Some(edited.clone());
        upgrade(&mut g);
        assert_eq!(g.groups[0].rules.as_deref(), Some(RULES));
        assert_eq!(g.groups[1].rules.as_deref(), Some(edited.as_str()));
        assert_eq!(upgrade_saved(r#"{"tabs":[]}"#), None);
    }

    // codex(reviewer, 쓰기 가능 codex)는 이어서 하기가 resume {thread} (창이 알려 온 대화 ID, 없으면 --last. chat.rs codex_thread).
    // 이전 기본(--last)과 정확히 같은 세션·저장된 창만 바뀌고, 고친 것은 그대로 (docs/reviews/2026-12-10-codex-resume-thread.md)
    #[test]
    fn codex_resumes_its_own_thread() {
        let g = parse(default_config().as_bytes()).unwrap();
        let reviewer = &g.groups[0].sessions[1];
        // 쓰기 가능 codex는 기본 설정에 없다 (디자인 artist는 claude). 틀로 본다 (사용자가 artist를 codex로 바꾼 경우)
        let writable = codex_template(false);
        for (name, args, resume) in [("reviewer", &reviewer.args, reviewer.resume.clone().unwrap()), ("writable", &writable.0, writable.1.clone())] {
            assert_eq!(resume[..2], ["resume", "{thread}"], "{name}");
            assert!(!args.iter().chain(resume.iter()).any(|a| a == "--last"), "{name}");
        }
        let pairs = codex_upgrade();
        assert_eq!(pairs.len(), 2);
        // 이전 기본 설정 파일: reviewer가 바뀌고, claude 세션은 그대로
        let old_text = render(CLAUDE_SETTINGS).replace(r#""{thread}""#, r#""--last""#);
        assert_ne!(old_text, render(CLAUDE_SETTINGS));
        let mut old = parse(old_text.as_bytes()).unwrap();
        assert_eq!(old.groups[0].sessions[1].resume.as_ref().unwrap()[1], "--last");
        upgrade(&mut old);
        let flat = |g: &Groups| g.groups.iter().flat_map(|g| g.sessions.iter().map(|s| (s.args.clone(), s.resume.clone()))).collect::<Vec<_>>();
        assert_eq!(flat(&old), flat(&g));
        // 고친 codex 인자(옵션 하나를 더함)는 그대로, 이미 새 기본이면 그대로
        let ((old_args, old_resume), new) = &pairs[0];
        let (mut args, mut resume) = (old_args.clone(), old_resume.clone().map(|mut r| { r.push("--search".into()); r }));
        assert!(!upgrade_args(&mut args, &mut resume));
        assert_eq!(resume.as_ref().unwrap()[1], "--last");
        let (mut args, mut resume) = new.clone();
        assert!(!upgrade_args(&mut args, &mut resume));
        // 저장된 창도 같은 규칙
        let pane = |args: &Vec<String>, resume: &Option<Vec<String>>| {
            serde_json::json!({ "name": "reviewer", "command": "codex", "args": args, "resume": resume, "readOnly": true, "sid": "S", "cur": "C", "prompt": "P" })
        };
        let tagged = |args: &Vec<String>, resume: &Option<Vec<String>>| {
            let mut v = pane(args, resume);
            v["cli"] = serde_json::json!("codex");
            v
        };
        let saved = serde_json::json!({ "version": 1, "tabs": [], "sessions": { "2": pane(old_args, old_resume), "3": pane(&args, &resume) } }).to_string();
        let up: serde_json::Value = serde_json::from_str(&upgrade_saved(&saved).expect("바뀜")).unwrap();
        // 새 기본 틀과 같아진 창은 codex로 알아본다 (docs/session-cli-plan.md 1단계)
        assert_eq!(up["sessions"]["2"], tagged(&new.0, &new.1));
        assert_eq!(up["sessions"]["3"], tagged(&args, &resume));
    }

    // CLI 틀 (docs/session-cli-plan.md 1단계): 기본 설정은 cli로 적고 인자는 틀이 만든다. 파일의 args는 추가 인자.
    // 지킬 수 없는 조합·모르는 CLI·cli와 command를 함께 적음은 오류. 예전 파일의 틀과 같은 세션은 읽을 때 알아본다
    #[test]
    fn cli_templates() {
        let g = parse(default_config().as_bytes()).unwrap();
        let (dev, reviewer, artist) = (&g.groups[0].sessions[0], &g.groups[0].sessions[1], &g.groups[1].sessions[0]);
        assert_eq!((dev.cli.as_deref(), reviewer.cli.as_deref(), artist.cli.as_deref()), (Some("claude"), Some("codex"), Some("claude")));
        let (args, resume) = claude_template(CLAUDE_SETTINGS);
        assert_eq!((dev.command.as_str(), &dev.args, dev.resume.as_ref()), ("claude", &args, Some(&resume)));
        assert_eq!((&reviewer.args, reviewer.resume.as_ref()), (&codex_template(true).0, Some(&codex_template(true).1)));
        assert_eq!(artist.args, args);
        // 쓰기 가능 codex 틀 (기본 설정에는 없지만 사용자가 고를 수 있다): reviewer 틀에서 샌드박스만 다르다
        let swap = |v: &Vec<String>| v.iter().map(|a| if a == "read-only" { "workspace-write".to_string() } else { a.clone() }).collect::<Vec<_>>();
        assert_eq!((codex_template(false).0, codex_template(false).1), (swap(&codex_template(true).0), swap(&codex_template(true).1)));
        assert!(codex_template(false).0.windows(2).any(|w| w == ["-s", "workspace-write"]));
        assert_eq!(reviewer.shift_enter.as_deref(), Some("\x1b\r"));
        // 추가 인자는 처음·이어서 하기 둘 다 틀 뒤에
        let one = |session: &str| format!(r#"{{"default":"a","groups":[{{"id":"a","name":"A","sessions":[{session}]}}]}}"#);
        let g = parse(one(r#"{"name":"r","cli":"codex","readOnly":true,"args":["--search"],"shiftEnter":"x"}"#).as_bytes()).unwrap();
        let s = &g.groups[0].sessions[0];
        assert_eq!((s.args.last().map(String::as_str), s.resume.as_ref().unwrap().last().map(String::as_str)), (Some("--search"), Some("--search")));
        assert_eq!(s.args.len(), codex_template(true).0.len() + 1);
        assert_eq!(s.shift_enter.as_deref(), Some("x"));
        let code = |session: &str| parse(one(session).as_bytes()).unwrap_err().code;
        assert_eq!(code(r#"{"name":"r","cli":"claude","readOnly":true}"#), "badCli");
        assert_eq!(code(r#"{"name":"r","cli":"gemini"}"#), "badCli");
        assert_eq!(code(r#"{"name":"r","cli":"codex","command":"codex"}"#), "badCli");
        assert_eq!(code(r#"{"name":"r","cli":"codex","resume":[]}"#), "badCli");
        // 예전 파일: 틀과 같은 세션은 그 CLI로, 처음·이어서 하기에 같은 추가 인자가 붙은 것도. 한쪽에만 붙었거나 다른 것은 그대로
        let mut old = parse(render(CLAUDE_SETTINGS).as_bytes()).unwrap();
        assert!(old.groups.iter().flat_map(|g| &g.sessions).all(|s| s.cli.is_none()));
        upgrade(&mut old);
        let clis: Vec<_> = old.groups.iter().flat_map(|g| &g.sessions).map(|s| s.cli.as_deref()).collect();
        assert_eq!(clis, [Some("claude"), Some("codex"), Some("claude"), Some("claude"), Some("codex")]);
        // 쓰기 가능 codex 틀(예전 디자인 artist)도 알아본다
        let (w_args, w_resume) = codex_template(false);
        assert_eq!(cli_of("codex", &w_args, Some(&w_resume), false), Some("codex"));
        let (t_args, t_resume) = codex_template(true);
        let plus = |v: &Vec<String>, extra: &str| v.iter().cloned().chain([extra.to_string()]).collect::<Vec<_>>();
        assert_eq!(cli_of("codex", &plus(&t_args, "--search"), Some(&plus(&t_resume, "--search")), true), Some("codex"));
        assert_eq!(cli_of("codex", &plus(&t_args, "--search"), Some(&t_resume), true), None);
        assert_eq!(cli_of("codex", &t_args, Some(&t_resume), false), None, "읽기 전용이 다르면 다른 틀");
        assert_eq!(cli_of("codex", &t_args, None, true), None);
        assert_eq!(cli_of("bash", &t_args, Some(&t_resume), true), None);
    }

    // 설정 창 "＋ 그룹"의 기본 설정 그룹: 원문이 기본 설정의 그룹 그대로이고 유효값이 그 수만큼 (docs/groups-add-default-plan.md)
    #[test]
    fn defaults_for_the_add_menu() {
        let d = groups_defaults();
        let want: serde_json::Value = serde_json::from_str(&default_config()).unwrap();
        assert_eq!(d.value.as_ref(), Some(&want));
        let n = want["groups"].as_array().unwrap().len();
        assert!(d.error.is_none() && d.view.as_ref().map(|v| v.len()) == Some(n));
        let ids: Vec<_> = want["groups"].as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["dev-review", "design", "orchestration"]);
    }

    // 설정 화면: 오류 자리, 예전 세션·그룹의 유효값, 저장의 해시 비교·차례·실패 뒤 원본 (docs/session-cli-plan.md 2단계)
    #[test]
    fn edit_doc_and_errors() {
        let at = |text: &str| parse_at(text.as_bytes()).err().map(|e| (e.code, e.group, e.session, e.field));
        let one = |sessions: &str| format!(r#"{{"default":"a","groups":[{{"id":"a","name":"A","sessions":[{sessions}]}},{{"id":"b","name":"B","sessions":[{{"name":"x"}}]}}]}}"#);
        assert_eq!(at(&one(r#"{"name":"s"},{"name":" "}"#)), Some(("emptyName", Some(0), Some(1), Some("name"))));
        assert_eq!(at(&one(r#"{"name":"s","cli":"claude","readOnly":true}"#)), Some(("badCli", Some(0), Some(0), Some("cli"))));
        assert_eq!(at(&one(r#"{"name":"s"}"#).replace(r#""id":"b""#, r#""id":"a""#)), Some(("duplicateGroup", Some(1), None, Some("id"))));
        assert_eq!(at(&one(r#"{"name":"s"}"#).replace(r#""default":"a""#, r#""default":"z""#)), Some(("unknownDefault", None, None, Some("default"))));
        assert_eq!(at("{"), Some(("badJson", None, None, None)));

        // 예전 형식: claude 예전 기본 + 추가 인자 없음, codex 예전 기본(resume --last) + 읽기 전용, opens 없는 design
        let (c_args, c_resume) = claude_template(OLD_CLAUDE_SETTINGS[0]);
        let (x_args, x_resume) = codex_template(true);
        let x_old: Vec<String> = x_resume.iter().map(|a| if a == "{thread}" { "--last".into() } else { a.clone() }).collect();
        let text = serde_json::json!({
            "default": "design",
            "shiftEnterFor": {"codex": "\r"},
            "groups": [{"id": "design", "name": "D", "sessions": [
                {"name": "dev", "command": "claude", "args": c_args, "resume": c_resume},
                {"name": "rev", "command": "codex", "args": x_args, "resume": x_old, "readOnly": true},
                {"name": "mine", "command": "aider", "args": ["--x"]},
                {"name": "new", "cli": "codex", "args": ["--search"]}
            ]}]
        })
        .to_string();
        let doc = edit_doc(text.as_bytes());
        assert!(doc.error.is_none());
        let v = &doc.view.unwrap()[0];
        assert_eq!(v.opens, "project", "opens가 없는 예전 design은 프로젝트 폴더 (upgrade와 같음)");
        let clis: Vec<_> = v.sessions.iter().map(|s| (s.cli.as_deref(), s.extra.clone())).collect();
        assert_eq!(
            clis,
            [(Some("claude"), vec![]), (Some("codex"), vec![]), (None, vec![]), (Some("codex"), vec!["--search".to_string()])],
            "예전 claude 기본·예전 codex --last 기본은 그 CLI로, 모르는 명령은 직접 입력, cli 세션은 추가 인자만"
        );
        assert_eq!(doc.value.unwrap(), serde_json::from_str::<serde_json::Value>(&text).unwrap(), "value는 원문 그대로");
        let bad = edit_doc(one(r#"{"name":""}"#).as_bytes());
        assert!(bad.view.is_none() && bad.value.is_some() && bad.error.map(|e| e.code) == Some("emptyName"));
    }

    #[test]
    fn save_checks_base_and_keeps_original() {
        let dir = std::env::temp_dir().join(format!("ddak-groups-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("groups.json");
        let a = r#"{"default":"a","groups":[{"id":"a","name":"A","sessions":[{"name":"s"}]}]}"#;
        std::fs::write(&path, a).unwrap();
        let h0 = content_hash(a.as_bytes());
        // 검증 실패: 원본 그대로
        let bad = save_to(&path, r#"{"default":"z","groups":[{"id":"a","name":"A","sessions":[{"name":"s"}]}]}"#, Some(&h0));
        assert_eq!(bad.err().map(|e| e.code), Some("unknownDefault"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), a);
        // 같은 base로 동시에 둘: 하나만 성공, 다른 하나는 changed (리뷰 Q2)
        let texts: Vec<String> = (0..2).map(|n| a.replace(r#""name":"A""#, &format!(r#""name":"A{n}""#))).collect();
        let results: Vec<_> = std::thread::scope(|sc| {
            let hs: Vec<_> = texts.iter().map(|t| sc.spawn(|| save_to(&path, t, Some(&h0)).map_err(|e| e.code))).collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1, "{results:?}");
        assert!(results.iter().any(|r| *r == Err("changed")), "{results:?}");
        let now = std::fs::read_to_string(&path).unwrap();
        let won = results.iter().position(|r| r.is_ok()).unwrap();
        assert_eq!(now, texts[won]);
        // 돌려받은 해시가 다음 base, 덮어쓰기는 base 없이
        let next = results[won].clone().unwrap();
        let h1 = save_to(&path, a, Some(&next)).unwrap();
        assert_eq!(h1, h0);
        std::fs::write(&path, texts[0].as_str()).unwrap();
        assert_eq!(save_to(&path, a, Some(&h1)).err().map(|e| e.code), Some("changed"), "밖에서 바뀌면 거절");
        assert!(save_to(&path, a, None).is_ok() && std::fs::read_to_string(&path).unwrap() == a, "덮어쓰기");
        let leftovers = std::fs::read_dir(&dir).unwrap().filter(|e| e.as_ref().unwrap().file_name() != "groups.json").count();
        assert_eq!(leftovers, 0, "임시 파일이 남지 않음");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
