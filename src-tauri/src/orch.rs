// 오케스트레이션 하위 그룹의 자리 (docs/orchestration-plan.md 2단계, 리뷰 R3·재리뷰 R3).
// 오케스트레이션(프로젝트, orchId)마다 열린 하위 탭 수 + 예약 수를 한 잠금에서 센다. 한도는 협업 제한의 maxChildren (limits.rs).
// 하위를 열기 전에 자리를 예약하고 (orch_reserve), 만들기를 시작하기 바로 전에 시작으로 바꾼다 (orch_start).
// - 대기 예약: 15초 안에 시작하지 않으면 돌려준다 (그 뒤 시작은 거절, 프론트는 만들지 않는다).
// - 시작한 예약: 시간으로 돌려주지 않는다. 결과(orch_opened 또는 orch_failed)가 올 때까지 자리를 쥔다. 그 프로젝트 화면이 내려가면
//   프론트가 orch_failed를 보낸다.
// 하위 탭이 닫히거나 단독으로 빠지면 orch_closed, 다시 켜면 복원한 하위 탭으로 orch_sync. 메뉴는 orch_count로 미리 흐린다.
// 탭은 프론트가 정한 문자열 키로 센다 (다시 켜면 탭 번호가 바뀔 수 있어 orch_sync로 다시 맞춘다).
//
// 3단계: 지휘(lead)의 하위 그룹 열기 요청 (docs/orchestration-plan.md 3단계). 같은 잠금에서 요청과 자리를 다룬다.
// - 프론트가 프로젝트마다 지금 열린 오케스트레이션과 열 수 있는 그룹 종류를 알려 둔다 (orch_state). lead의 open_group이 요청을
//   만들면 (열림) 채팅에 요청 기록을 올리고, 사용자가 승인하면 같은 잠금에서 자리를 예약하며 처리 중으로 바꾼다. 결과는 열림·거절·
//   실패·취소 기록으로 남긴다. 요청 상태는 메모리에만 둔다 (다시 켜면 옛 요청에는 답할 수 없다).
// - 승인 뒤 프론트가 15초 안에 만들기를 시작하지 않으면 실패로 끝내고 예약을 돌려준다. 시작한 뒤에는 결과까지 기다린다.
// - 맡길 일은 그 하위 탭의 세션이 모두 채팅에 들어온 뒤 한 번 보낸다 (orch_deliver).
//
// 작업그룹 정리 4단계 (docs/group-cleanup-plan.md): lead의 group_status(하위 탭의 끝내기 점검, 승인 없이)와 close_group(탭만 닫기·
// 작업그룹 끝내기, 사용자 승인 뒤). 프론트가 orch_state로 하위 탭(키, 폴더, 새 worktree인지)도 알린다. 닫기 요청은 같은 요청 목록에
// 두고, 승인하면 화면이 닫기·끝내기를 하고 결과를 알린다 (orch_close_start·orch_close_done). 프로젝트 폴더에서 연 하위는 끝낼
// worktree가 없어 tab만 받는다 (원본 폴더를 점검·지우기에 넘기지 않는다)

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::json;
use tauri::{Emitter, Manager};

use crate::chat::{Record, RequestRecord, RequestResult, USER};

pub const WAIT: Duration = Duration::from_secs(15);

struct Reservation {
    key: (PathBuf, String),
    started: bool,
    at: Instant,
}

// 하위로 열 수 있는 그룹 종류 (프론트가 알린다, list_groups·open_group)
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Kind {
    pub id: String,
    pub name: String,
    // worktree 또는 project
    pub opens: String,
    // 맡는 일 (그룹 설정의 description)
    #[serde(default)]
    pub description: Option<String>,
    // 결과물 폴더 틀 (그룹 설정의 output, 예 design/{name}). lead가 하위 그룹의 결과물을 둘 곳 (docs/orch-output-rule-plan.md)
    #[serde(default)]
    pub output: Option<String>,
}

// list_groups의 종류 한 줄: id (이름): 여는 곳[; 결과물 폴더]. 맡는 일.
// 결과물 폴더는 세션 프롬프트({output}, useGroups.ts outputOf)와 같은 원문을 보인다. 공백만이면 없는 것으로 보고, 앞뒤에 공백이
// 있으면 그것도 경로이므로 따옴표로 감싸 드러낸다 (코드 리뷰 #822 R1)
fn kind_line(k: &Kind) -> String {
    let place = if k.opens == "project" { "opens in the project folder" } else { "opens in a new git worktree" };
    let output = match k.output.as_deref() {
        Some(o) if !o.trim().is_empty() => {
            let shown = o.replace("{name}", "<work group name>");
            format!("; results go to {}", if o.trim() == o { shown } else { format!("\"{shown}\"") })
        }
        _ => String::new(),
    };
    format!("- {} ({}): {place}{output}.{}", k.id, k.name, k.description.as_deref().map(|d| format!(" {d}")).unwrap_or_default())
}

// 하위 탭 (프론트가 알린다, group_status·close_group). tab: 채팅 이름의 탭 키 (list_groups의 하위 이름), worktree: 새 worktree로 연 것
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Child {
    pub tab: String,
    pub cwd: String,
    pub worktree: bool,
    // 그 탭만의 표시 (화면마다 다른 값 + 탭 번호). 같은 이름을 다시 쓴 새 탭과 가른다: 닫기 요청은 만들 때의 이것으로만 한다 (리뷰 R1)
    #[serde(default)]
    pub uid: String,
}

// 프로젝트에 지금 열린 오케스트레이션
struct Head {
    orch: String,
    kinds: Vec<Kind>,
    children: Vec<Child>,
}

#[derive(Debug, Clone, PartialEq)]
enum Stage {
    // 사용자의 답을 기다림
    Open,
    // 승인해 자리를 예약함 (예약 번호)
    Busy(u64),
    // 하위 탭을 열었다 (탭 키)
    Opened(String),
    // 닫기 요청을 승인해 화면이 하는 중 (started: 화면이 받았다. 받지 않으면 15초 뒤 실패)
    Closing { started: bool },
    Done,
}

struct Request {
    project: PathBuf,
    orch: String,
    // 요청한 lead의 채팅 이름
    lead: String,
    kind: String,
    task: String,
    stage: Stage,
    delivered: bool,
    // 준비 실패를 기록했다 (한 번만)
    setup_failed: bool,
    // 닫기 요청이면 (하위 탭 키, "tab" 또는 "end", 그 탭의 uid). 아니면 열기 요청
    close: Option<(String, String, String)>,
}

impl Request {
    // 기록에 쓸 요청 내용 ("Request <id> to …")
    fn subject(&self) -> String {
        match &self.close {
            Some((tab, mode, _)) if mode == "end" => format!("end the {tab} work group"),
            Some((tab, _, _)) => format!("close the tab of {tab}"),
            None => format!("open a {} work group", self.kind),
        }
    }
}

// 요청에 답한 결과
#[derive(Debug, PartialEq)]
pub enum Answered {
    Rejected,
    // 그 오케스트레이션이 이제 없다
    Cancelled,
    // 한도
    Full,
    // 자리를 예약했다: 프론트가 열게 한다
    Reserved { reservation: u64, orch: String, kind: String },
    // 닫기 요청을 승인했다: 프론트가 그 하위 탭을 닫거나 끝낸다
    Close { orch: String, tab: String, mode: String, cwd: String, uid: String },
}

// 요청이 끝난 것을 채팅에 기록할 내용: (프로젝트, 요청 번호, lead, 요청 내용, 결과, 오류 또는 연 탭, 자세한 까닭)
pub type Finished = (PathBuf, String, String, String, &'static str, Option<String>, Option<String>);

#[derive(Default)]
struct Inner {
    // (프로젝트, orchId) → 열린 하위 탭 키
    open: HashMap<(PathBuf, String), HashSet<String>>,
    reservations: HashMap<u64, Reservation>,
    next: u64,
    heads: HashMap<PathBuf, Head>,
    // 요청 id → 요청. id는 무작위라 앱을 다시 켜도 옛 기록의 id와 겹치지 않는다 (3단계 리뷰 R1)
    requests: HashMap<String, Request>,
}

#[derive(Default)]
pub struct Orchs(Mutex<Inner>);

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Count {
    pub used: u32,
    pub max: u32,
}

impl Inner {
    // 이 예약으로 처리 중인 요청
    fn request_of(&self, reservation: u64) -> Option<String> {
        self.requests.iter().find(|(_, q)| q.stage == Stage::Busy(reservation)).map(|(n, _)| n.clone())
    }
    fn finish(&mut self, n: &str, result: &'static str, error: Option<String>) -> Finished {
        self.finish_with(n, result, error, None)
    }
    fn finish_with(&mut self, n: &str, result: &'static str, error: Option<String>, detail: Option<String>) -> Finished {
        let q = self.requests.get_mut(n).unwrap();
        q.stage = Stage::Done;
        (q.project.clone(), n.to_string(), q.lead.clone(), q.subject(), result, error, detail)
    }
    fn finish_busy(&mut self, reservation: u64, result: &'static str, error: Option<String>) -> Option<Finished> {
        let n = self.request_of(reservation)?;
        Some(self.finish(&n, result, error))
    }
    // 열었지만 맡길 일을 아직 보내지 못한 요청 중 고른 것을 실패로 끝낸다 (3단계 리뷰 R3: 보낼 화면이 없어진 채 남지 않게)
    fn fail_undelivered(&mut self, pick: impl Fn(&Request) -> bool, error: &str) -> Vec<Finished> {
        let gone: Vec<String> = self.requests.iter().filter(|(_, q)| matches!(q.stage, Stage::Opened(_)) && !q.delivered && pick(q)).map(|(n, _)| n.clone()).collect();
        gone.into_iter().map(|n| self.finish(&n, "failed", Some(error.into()))).collect()
    }
    // 지난 대기 예약을 돌려준다
    fn expire(&mut self, now: Instant) {
        self.reservations.retain(|_, r| r.started || now.duration_since(r.at) < WAIT);
    }
    fn used(&self, key: &(PathBuf, String)) -> u32 {
        let open = self.open.get(key).map_or(0, HashSet::len);
        let held = self.reservations.values().filter(|r| &r.key == key).count();
        (open + held) as u32
    }
}

impl Orchs {
    pub fn count(&self, project: &Path, orch: &str, max: u32, now: Instant) -> Count {
        let mut inner = self.0.lock().unwrap();
        inner.expire(now);
        Count { used: inner.used(&(project.to_path_buf(), orch.to_string())), max }
    }

    // 자리를 잡는다: 예약 번호. 한도면 "full"
    pub fn reserve(&self, project: &Path, orch: &str, max: u32, now: Instant) -> Result<u64, String> {
        let mut inner = self.0.lock().unwrap();
        inner.expire(now);
        let key = (project.to_path_buf(), orch.to_string());
        if inner.used(&key) >= max {
            return Err("full".into());
        }
        inner.next += 1;
        let id = inner.next;
        inner.reservations.insert(id, Reservation { key, started: false, at: now });
        Ok(id)
    }

    // 만들기를 시작한다: 대기 예약만 시작으로. 지났거나 모르는 예약이면 "expired" (프론트는 만들지 않는다)
    pub fn start(&self, id: u64, now: Instant) -> Result<(), String> {
        let mut inner = self.0.lock().unwrap();
        inner.expire(now);
        match inner.reservations.get_mut(&id) {
            Some(r) if !r.started => {
                r.started = true;
                Ok(())
            }
            _ => Err("expired".into()),
        }
    }

    // 만들었다: 예약을 그 탭의 자리로 바꾼다 (시작한 예약만). 그 예약이 lead의 요청이면 요청을 열림으로 (기록할 내용)
    pub fn opened(&self, id: u64, tab: &str) -> Result<Option<Finished>, String> {
        let mut inner = self.0.lock().unwrap();
        match inner.reservations.remove(&id) {
            Some(r) if r.started => {
                inner.open.entry(r.key).or_default().insert(tab.to_string());
                Ok(inner.request_of(id).map(|n| {
                    let q = inner.requests.get_mut(&n).unwrap();
                    q.stage = Stage::Opened(tab.to_string());
                    (q.project.clone(), n.clone(), q.lead.clone(), q.subject(), "opened", Some(tab.to_string()), None)
                }))
            }
            Some(r) => {
                inner.reservations.insert(id, r);
                Err("not started".into())
            }
            None => Err("expired".into()),
        }
    }

    // 만들지 못했다 (또는 그 프로젝트 화면이 내려감): 예약을 돌려준다. 그 예약이 lead의 요청이면 요청을 실패로
    pub fn failed(&self, id: u64) -> Option<Finished> {
        let mut inner = self.0.lock().unwrap();
        inner.reservations.remove(&id);
        inner.finish_busy(id, "failed", None)
    }

    // 하위 탭이 닫혔거나 단독으로 빠졌다. 그 탭에 아직 보내지 못한 맡길 일은 버린다 (계획: 보내기 전에 닫으면 버린다. 3단계
    // 리뷰 Q1: 늦은 전달이 같은 이름으로 새로 연 탭에 가지 않게)
    pub fn closed(&self, project: &Path, orch: &str, tab: &str) {
        let mut inner = self.0.lock().unwrap();
        if let Some(set) = inner.open.get_mut(&(project.to_path_buf(), orch.to_string())) {
            set.remove(tab);
        }
        for q in inner.requests.values_mut() {
            if q.project == project && q.orch == orch && q.stage == Stage::Opened(tab.to_string()) && !q.delivered {
                q.stage = Stage::Done;
            }
        }
    }

    // 웹 화면이 다시 읽혔다 (pty.rs pty_page): 옛 페이지의 예약은 결과를 알릴 곳이 없으므로 모두 돌려준다. 열린 하위 탭은 새 페이지가
    // 복원한 뒤 orch_sync로 다시 센다. 처리 중인 요청은 실패로 끝낸다 (기록할 내용)
    // 맡길 일을 아직 보내지 못한 열린 요청도 실패로 끝낸다 (새 페이지는 그 연결을 모른다, 3단계 리뷰 R3)
    pub fn new_page(&self) -> Vec<Finished> {
        let mut inner = self.0.lock().unwrap();
        let ids: Vec<u64> = inner.reservations.keys().copied().collect();
        inner.reservations.clear();
        let mut done: Vec<Finished> = ids.into_iter().filter_map(|id| inner.finish_busy(id, "failed", Some("reload".into()))).collect();
        done.extend(inner.fail_undelivered(|_| true, "reload"));
        // 닫기를 하던 화면도 없어졌다
        let closing: Vec<String> = inner.requests.iter().filter(|(_, q)| matches!(q.stage, Stage::Closing { .. })).map(|(n, _)| n.clone()).collect();
        done.extend(closing.into_iter().map(|n| inner.finish(&n, "failed", Some("reload".into()))));
        done
    }

    // 프로젝트에 지금 열린 오케스트레이션과 열 수 있는 종류 (없으면 None). 오케스트레이션이 바뀌거나 없어지면 그 전 오케스트레이션의
    // 답을 기다리는 요청을 취소로 끝낸다 (기록할 내용)
    pub fn set_head(&self, project: &Path, head: Option<(String, Vec<Kind>, Vec<Child>)>) -> Vec<Finished> {
        let mut inner = self.0.lock().unwrap();
        let orch = head.as_ref().map(|(o, _, _)| o.clone());
        match head {
            Some((orch, kinds, children)) => inner.heads.insert(project.to_path_buf(), Head { orch, kinds, children }),
            None => inner.heads.remove(project),
        };
        let gone: Vec<String> = inner.requests.iter().filter(|(_, q)| q.project == project && q.stage == Stage::Open && Some(&q.orch) != orch.as_ref()).map(|(n, _)| n.clone()).collect();
        let mut done: Vec<Finished> = gone.into_iter().map(|n| inner.finish(&n, "cancelled", None)).collect();
        // 그 오케스트레이션이 없어졌거나 그 화면이 내려갔다: 아직 보내지 못한 맡길 일은 보낼 곳이 없다 (3단계 리뷰 R3)
        done.extend(inner.fail_undelivered(|q| q.project == project && Some(&q.orch) != orch.as_ref(), "closed"));
        done
    }

    // 프로젝트에 지금 열린 오케스트레이션과 종류
    pub fn head(&self, project: &Path) -> Option<(String, Vec<Kind>)> {
        self.0.lock().unwrap().heads.get(project).map(|h| (h.orch.clone(), h.kinds.clone()))
    }

    // 그 오케스트레이션의 하위 탭 (group_status·close_group)
    pub fn child(&self, project: &Path, orch: &str, tab: &str) -> Option<Child> {
        let inner = self.0.lock().unwrap();
        inner.heads.get(project).filter(|h| h.orch == orch).and_then(|h| h.children.iter().find(|c| c.tab == tab).cloned())
    }

    // lead의 닫기 요청을 만든다 (열림): 요청 번호. mode는 "tab"(탭만 닫기, worktree는 남음) 또는 "end"(작업그룹 끝내기).
    // 지금 열린 오케스트레이션의 하위 탭이 아니면, 프로젝트 폴더에서 연 하위에 end면 요청을 만들지 않고 오류
    pub fn request_close(&self, project: &Path, orch: &str, lead: &str, tab: &str, mode: &str) -> Result<String, String> {
        let mut inner = self.0.lock().unwrap();
        let head = inner.heads.get(project).filter(|h| h.orch == orch).ok_or("This orchestration is no longer open.")?;
        let child = head.children.iter().find(|c| c.tab == tab).ok_or_else(|| format!("\"{tab}\" is not a work group open under your orchestration. See list_groups."))?;
        match mode {
            "tab" => {}
            "end" if !child.worktree => {
                return Err(format!("{tab} opened in the project folder, so it has no worktree to end. Use mode \"tab\" to close its tab."));
            }
            "end" => {}
            _ => return Err("mode must be \"tab\" or \"end\".".into()),
        }
        let n = loop {
            let n = request_id();
            if !inner.requests.contains_key(&n) {
                break n;
            }
        };
        let close = Some((tab.to_string(), mode.to_string(), child.uid.clone()));
        inner.requests.insert(n.clone(), Request { project: project.to_path_buf(), orch: orch.into(), lead: lead.into(), kind: String::new(), task: String::new(), stage: Stage::Open, delivered: false, setup_failed: false, close });
        Ok(n)
    }

    // 화면이 승인한 닫기를 받았다 (15초 안에. 받지 않았으면 실패로 끝난 뒤라 "closed")
    pub fn close_start(&self, n: &str) -> Result<(), String> {
        let mut inner = self.0.lock().unwrap();
        match inner.requests.get_mut(n).map(|q| &mut q.stage) {
            Some(Stage::Closing { started }) if !*started => {
                *started = true;
                Ok(())
            }
            _ => Err("closed".into()),
        }
    }

    // 승인 뒤 15초가 지났다: 화면이 받지 않았으면 실패로 끝낸다
    pub fn close_timeout(&self, n: &str) -> Option<Finished> {
        let mut inner = self.0.lock().unwrap();
        matches!(inner.requests.get(n).map(|q| &q.stage), Some(Stage::Closing { started: false })).then(|| inner.finish(n, "failed", Some("timeout".into())))
    }

    // 화면이 닫기·끝내기를 마쳤다: result는 closed·ended·failed, error는 failed의 까닭(gone·blocked), detail은 남긴 브랜치나 막은 까닭
    pub fn close_done(&self, n: &str, result: &str, error: Option<String>, detail: Option<String>) -> Option<Finished> {
        let mut inner = self.0.lock().unwrap();
        if !matches!(inner.requests.get(n).map(|q| &q.stage), Some(Stage::Closing { .. })) {
            return None;
        }
        let result = match result {
            "closed" => "closed",
            "ended" => "ended",
            _ => "failed",
        };
        Some(inner.finish_with(n, result, error, detail))
    }

    // 열린 하위 탭 키 (list_groups)
    pub fn children(&self, project: &Path, orch: &str) -> Vec<String> {
        let mut v: Vec<String> = self.0.lock().unwrap().open.get(&(project.to_path_buf(), orch.to_string())).map(|s| s.iter().cloned().collect()).unwrap_or_default();
        v.sort();
        v
    }

    // lead의 요청을 만든다 (열림): (요청 번호, 종류 이름). 그 오케스트레이션이 지금 열린 것이 아니거나 종류가 없으면 오류
    pub fn request(&self, project: &Path, orch: &str, lead: &str, kind: &str, task: &str) -> Result<(String, String), String> {
        let mut inner = self.0.lock().unwrap();
        let head = inner.heads.get(project).filter(|h| h.orch == orch).ok_or("This orchestration is no longer open.")?;
        let name = head.kinds.iter().find(|k| k.id == kind).map(|k| k.name.clone()).ok_or_else(|| format!("Unknown work group kind \"{kind}\". See list_groups."))?;
        let n = loop {
            let n = request_id();
            if !inner.requests.contains_key(&n) {
                break n;
            }
        };
        inner.requests.insert(n.clone(), Request { project: project.to_path_buf(), orch: orch.into(), lead: lead.into(), kind: kind.into(), task: task.into(), stage: Stage::Open, delivered: false, setup_failed: false, close: None });
        Ok((n, name))
    }

    // 요청을 버린다 (채팅에 올리지 못함)
    pub fn drop_request(&self, n: &str) {
        self.0.lock().unwrap().requests.remove(n);
    }

    // 답을 기다리는 요청 번호 (화면이 이것에만 버튼을 보인다)
    pub fn open_requests(&self, project: &Path) -> Vec<String> {
        let mut v: Vec<String> = self.0.lock().unwrap().requests.iter().filter(|(_, q)| q.project == project && q.stage == Stage::Open).map(|(n, _)| n.clone()).collect();
        v.sort();
        v
    }

    // 사용자가 답한다. 답을 기다리는 요청에만 ("closed"). 승인이면 같은 잠금에서 자리를 예약하며 처리 중으로 바꾼다 (리뷰 R3).
    // 끝났으면 기록할 내용도 함께
    pub fn answer(&self, project: &Path, n: &str, approve: bool, max: u32, now: Instant) -> Result<(Answered, Option<Finished>), String> {
        let mut inner = self.0.lock().unwrap();
        let Some(q) = inner.requests.get(n).filter(|q| q.project == project && q.stage == Stage::Open) else {
            return Err("closed".into());
        };
        let (orch, kind, close) = (q.orch.clone(), q.kind.clone(), q.close.clone());
        if !approve {
            return Ok((Answered::Rejected, Some(inner.finish(n, "rejected", None))));
        }
        // 요청한 오케스트레이션이 지금 열린 것이 아니면 취소 (리뷰 R4)
        if inner.heads.get(project).is_none_or(|h| h.orch != orch) {
            return Ok((Answered::Cancelled, Some(inner.finish(n, "cancelled", None))));
        }
        // 닫기: 그 하위 탭이 아직 있으면 화면이 한다 (자리는 쓰지 않는다)
        // 그 하위 탭이 만들 때의 그 탭(uid)일 때만: 같은 이름을 다시 쓴 새 탭이면 없어진 것으로 본다 (리뷰 R1)
        if let Some((tab, mode, uid)) = close {
            let Some(child) = inner.heads.get(project).and_then(|h| h.children.iter().find(|c| c.tab == tab && c.uid == uid).cloned()) else {
                return Ok((Answered::Cancelled, Some(inner.finish(n, "failed", Some("gone".into())))));
            };
            inner.requests.get_mut(n).unwrap().stage = Stage::Closing { started: false };
            return Ok((Answered::Close { orch, tab, mode, cwd: child.cwd, uid }, None));
        }
        inner.expire(now);
        let key = (project.to_path_buf(), orch.clone());
        if inner.used(&key) >= max {
            return Ok((Answered::Full, Some(inner.finish(n, "failed", Some("limit".into())))));
        }
        inner.next += 1;
        let reservation = inner.next;
        inner.reservations.insert(reservation, Reservation { key, started: false, at: now });
        inner.requests.get_mut(n).unwrap().stage = Stage::Busy(reservation);
        Ok((Answered::Reserved { reservation, orch, kind }, None))
    }

    // 승인 뒤 15초가 지났다: 아직 시작하지 않았으면 실패로 끝내고 예약을 돌려준다 (시작했으면 결과까지 기다린다)
    pub fn timeout(&self, reservation: u64) -> Option<Finished> {
        let mut inner = self.0.lock().unwrap();
        if inner.reservations.get(&reservation).is_some_and(|r| r.started) {
            return None;
        }
        inner.reservations.remove(&reservation);
        inner.finish_busy(reservation, "failed", Some("timeout".into()))
    }

    // 맡길 일을 보낸다: 그 프로젝트의 열린 요청이고 아직 안 보냈으며, 받을 세션들이 그 탭의 것일 때 (names_of: 탭 → 맞는지)
    // (lead, 일). 한 번만 (3단계 리뷰 Q1: 요청의 탭과 받는 세션을 묶어 본다)
    pub fn deliver(&self, project: &Path, n: &str, names_of: impl Fn(&str) -> bool) -> Option<(String, String)> {
        let mut inner = self.0.lock().unwrap();
        let q = inner.requests.get_mut(n).filter(|q| q.project == project && !q.delivered)?;
        let Stage::Opened(tab) = &q.stage else { return None };
        if !names_of(tab) {
            return None;
        }
        q.delivered = true;
        Some((q.lead.clone(), q.task.clone()))
    }

    // 맡길 일을 보내지 못했다면 되돌린다 (채팅에 올리지 못함)
    pub fn undeliver(&self, n: &str) {
        if let Some(q) = self.0.lock().unwrap().requests.get_mut(n) {
            q.delivered = false;
        }
    }

    // 하위 탭의 준비가 실패했다: 아직 안 보낸 열린 요청이면 한 번 기록한다 (다시 준비해 세션이 뜨면 그때 보낸다)
    pub fn setup_failed(&self, n: &str) -> Option<Finished> {
        let mut inner = self.0.lock().unwrap();
        let q = inner.requests.get_mut(n).filter(|q| matches!(q.stage, Stage::Opened(_)) && !q.delivered && !q.setup_failed)?;
        q.setup_failed = true;
        Some((q.project.clone(), n.to_string(), q.lead.clone(), q.subject(), "failed", Some("setup".into()), None))
    }

    // 채팅을 지웠다: 답을 기다리는 요청을 취소로 끝낸다
    pub fn cancel_project(&self, project: &Path) -> Vec<Finished> {
        let mut inner = self.0.lock().unwrap();
        let gone: Vec<String> = inner.requests.iter().filter(|(_, q)| q.project == project && q.stage == Stage::Open).map(|(n, _)| n.clone()).collect();
        gone.into_iter().map(|n| inner.finish(&n, "cancelled", None)).collect()
    }

    // 지금 열린 하위 탭으로 맞춘다 (다시 켰을 때, 오케스트레이션을 닫을 때는 빈 목록). 예약은 그대로
    pub fn sync(&self, project: &Path, orch: &str, tabs: &[String]) {
        let mut inner = self.0.lock().unwrap();
        let key = (project.to_path_buf(), orch.to_string());
        if tabs.is_empty() {
            inner.open.remove(&key);
        } else {
            inner.open.insert(key, tabs.iter().cloned().collect());
        }
    }
}

// 요청 id: 추측할 수 없고 앱을 다시 켜도 겹치지 않는 무작위 값 (prompts.rs prompt_id와 같은 방식, 짧게)
fn request_id() -> String {
    let mut bytes = [0u8; 6];
    crate::platform::fill_random(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn real(project: &str) -> PathBuf {
    crate::platform::canonical(project).unwrap_or_else(|_| PathBuf::from(project))
}

fn max<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> u32 {
    crate::limits::load(app).max_children
}

#[tauri::command]
pub fn orch_count(app: tauri::AppHandle, state: tauri::State<'_, Orchs>, project: String, orch: String) -> Count {
    state.count(&real(&project), &orch, max(&app), Instant::now())
}

#[tauri::command]
pub fn orch_reserve(app: tauri::AppHandle, state: tauri::State<'_, Orchs>, project: String, orch: String) -> Result<u64, String> {
    state.reserve(&real(&project), &orch, max(&app), Instant::now())
}

#[tauri::command]
pub fn orch_start(state: tauri::State<'_, Orchs>, reservation: u64) -> Result<(), String> {
    state.start(reservation, Instant::now())
}

#[tauri::command]
pub fn orch_opened(app: tauri::AppHandle, state: tauri::State<'_, Orchs>, reservation: u64, tab: String) -> Result<(), String> {
    let done = state.opened(reservation, &tab)?;
    finished(&app, done.into_iter().collect(), None);
    Ok(())
}

#[tauri::command]
pub fn orch_failed(app: tauri::AppHandle, state: tauri::State<'_, Orchs>, reservation: u64) {
    finished(&app, state.failed(reservation).into_iter().collect(), None);
}

// 요청 결과를 채팅에 기록한다 (lead에게 알림). 바뀐 요청 목록을 화면·폰에 알린다
pub fn finished(app: &tauri::AppHandle, done: Vec<Finished>, via: Option<&str>) {
    let Some(chats) = app.state::<crate::chat::ChatsState>().0.clone() else { return };
    for (project, id, lead, subject, result, error, detail) in done {
        // opened면 error 자리에 연 탭 이름이 있다
        let (error, tab) = if result == "opened" { (None, error) } else { (error, None) };
        let what = format!("Request {id} to {subject}");
        let more = detail.as_deref().map(|d| format!(" {d}")).unwrap_or_default();
        let text = match (result, error.as_deref()) {
            ("opened", _) => format!("{what} was approved: opened {}. Your task is sent to its sessions when they join the chat.", tab.as_deref().unwrap_or("?")),
            ("closed", _) => format!("{what} was approved: its tab was closed. Its worktree, if any, is kept."),
            ("ended", _) => format!("{what} was approved: the work group was ended.{more}"),
            ("failed", Some("gone")) => format!("{what} failed: that work group is no longer open."),
            ("failed", Some("blocked")) => format!("{what} was approved but not done:{more}"),
            ("rejected", _) => format!("{what} was rejected by the user."),
            ("cancelled", _) => format!("{what} was cancelled: the orchestration was closed or the chat was cleared."),
            ("failed", Some("closed")) => format!("{what}: the orchestration or its project was closed before the task was sent, so it was not sent."),
            ("failed", Some("reload")) => format!("{what} failed: the ddak window was reloaded, so the task was not sent."),
            ("failed", Some("limit")) => format!("{what} failed: the orchestration already has the most work groups allowed."),
            ("failed", Some("timeout")) => format!("{what} failed: ddak did not start opening it in time."),
            ("failed", Some("setup")) => format!("{what}: its setup failed, so the task was not sent yet. It is sent if the user runs the setup again."),
            _ => format!("{what} failed.{more}"),
        };
        let record = RequestResult { id, result: result.into(), error, tab, detail };
        if let Err(e) = chats.post_note(&project, USER, &text, vec![lead], Record::RequestResult(record), via) {
            eprintln!("요청 결과를 기록하지 못함: {e}");
        }
        changed(app, &project);
    }
}

fn changed(app: &tauri::AppHandle, project: &Path) {
    let _ = app.emit("chat-prompts", json!({ "project": project }));
    crate::mobile::publish(app, Some(project), "members", json!({}));
}

// 프론트가 알린다: 이 프로젝트에 지금 열린 오케스트레이션과 하위로 열 수 있는 종류 (없으면 orch가 null)
#[tauri::command]
pub fn orch_state(app: tauri::AppHandle, state: tauri::State<'_, Orchs>, project: String, orch: Option<String>, kinds: Vec<Kind>, children: Option<Vec<Child>>) {
    let done = state.set_head(&real(&project), orch.map(|o| (o, kinds, children.unwrap_or_default())));
    finished(&app, done, None);
}

// lead 도구 (chat.rs가 lead인 참여자의 호출만 넘긴다): list_groups · open_group · group_status · close_group
pub fn lead_tools(app: tauri::AppHandle) -> crate::chat::LeadTools {
    Box::new(move |project, me, orch, tool, args| lead_tool(&app, project, me, orch, tool, args))
}

fn lead_tool(app: &tauri::AppHandle, project: &Path, me: &str, orch: &str, tool: &str, args: &serde_json::Value) -> (String, bool) {
    let orchs = app.state::<Orchs>();
    let Some((now, kinds)) = orchs.head(project).filter(|(o, _)| o == orch) else {
        return ("Your orchestration is no longer open in ddak.".into(), true);
    };
    match tool {
        "list_groups" => {
            let mut lines = vec!["Kinds you can open (open_group kind):".to_string()];
            for k in &kinds {
                lines.push(kind_line(k));
            }
            let children = orchs.children(project, &now);
            // 하위 그룹의 상태: 그 그룹 세션 중 하나라도 사용자를 기다리면 waiting, 작업 중이면 working, 아니면 idle
            let statuses = app.state::<crate::pty::Ptys>().statuses();
            let members = app.state::<crate::chat::ChatsState>().0.clone().map(|c| c.member_tokens(project)).unwrap_or_default();
            lines.push(if children.is_empty() { "Work groups open under your orchestration: none.".into() } else { "Work groups open under your orchestration:".into() });
            for c in &children {
                let prefix = format!("orch.{c}/");
                let states: Vec<&str> = members.iter().filter(|(_, n)| n.starts_with(&prefix)).filter_map(|(t, _)| statuses.iter().find(|(s, _)| s == t).map(|(_, st)| st.as_str())).collect();
                let state = if states.iter().any(|s| *s != "working") { "waiting for the user" } else if states.contains(&"working") { "working" } else { "idle" };
                lines.push(format!("- {c} ({state}), members {prefix}…"));
            }
            let count = orchs.count(project, &now, max(app), Instant::now());
            lines.push(format!("Limit: {} of {} used (open + being opened).", count.used, count.max));
            (lines.join("\n"), false)
        }
        "open_group" => {
            let kind = args.get("kind").and_then(serde_json::Value::as_str).unwrap_or("").trim();
            let task = args.get("task").and_then(serde_json::Value::as_str).unwrap_or("").trim();
            if kind.is_empty() || task.is_empty() {
                return ("Give both \"kind\" and \"task\".".into(), true);
            }
            let (n, name) = match orchs.request(project, orch, me, kind, task) {
                Ok(r) => r,
                Err(e) => return (e, true),
            };
            let Some(chats) = app.state::<crate::chat::ChatsState>().0.clone() else {
                orchs.drop_request(&n);
                return ("The chat room is not available.".into(), true);
            };
            let record = RequestRecord { id: n.clone(), member: me.into(), kind: kind.into(), kind_name: name.clone(), task: task.into(), action: None, tab: None, mode: None };
            let text = format!("Request {n}: open a {name} work group under the orchestration for this task: {task}");
            if let Err(e) = chats.post_note(project, me, &text, vec![USER.to_string()], Record::Request(record), None) {
                orchs.drop_request(&n);
                return (format!("Could not post the request: {e}"), true);
            }
            changed(app, project);
            (format!("Asked the user to approve request {n}. The result is posted to you in the chat; do not ask again meanwhile."), false)
        }
        "group_status" => {
            let tab = args.get("tab").and_then(serde_json::Value::as_str).unwrap_or("").trim();
            let Some(child) = orchs.child(project, orch, tab) else {
                return (format!("\"{tab}\" is not a work group open under your orchestration. See list_groups."), true);
            };
            if !child.worktree {
                return (format!("{tab} opened in the project folder, so it has no worktree to end. close_group with mode \"tab\" closes its tab."), false);
            }
            match crate::worktrees::status_report(&project.to_string_lossy(), &child.cwd) {
                Ok(report) => (format!("{tab}:\n{report}"), false),
                Err(e) => (format!("Could not check {tab}: {}", e.detail), true),
            }
        }
        "close_group" => {
            let tab = args.get("tab").and_then(serde_json::Value::as_str).unwrap_or("").trim();
            let mode = args.get("mode").and_then(serde_json::Value::as_str).unwrap_or("").trim();
            let n = match orchs.request_close(project, orch, me, tab, mode) {
                Ok(n) => n,
                Err(e) => return (e, true),
            };
            let Some(chats) = app.state::<crate::chat::ChatsState>().0.clone() else {
                orchs.drop_request(&n);
                return ("The chat room is not available.".into(), true);
            };
            let record = RequestRecord { id: n.clone(), member: me.into(), kind: String::new(), kind_name: tab.into(), task: String::new(), action: Some("close".into()), tab: Some(tab.into()), mode: Some(mode.into()) };
            let text = if mode == "end" {
                format!("Request {n}: end the {tab} work group (stop its sessions, remove its worktrees and the branches merged into the original; keep the rest).")
            } else {
                format!("Request {n}: close the tab of {tab} (stop its sessions; its worktree, if any, is kept).")
            };
            if let Err(e) = chats.post_note(project, me, &text, vec![USER.to_string()], Record::Request(record), None) {
                orchs.drop_request(&n);
                return (format!("Could not post the request: {e}"), true);
            }
            changed(app, project);
            (format!("Asked the user to approve request {n}. The result is posted to you in the chat; do not ask again meanwhile."), false)
        }
        other => (format!("Unknown tool: {other}"), true),
    }
}

// 화면이 승인한 닫기를 받았다
#[tauri::command]
pub fn orch_close_start(state: tauri::State<'_, Orchs>, request: String) -> Result<(), String> {
    state.close_start(&request)
}

// 화면이 닫기·끝내기를 마쳤다 (closed·ended·failed)
#[tauri::command]
pub fn orch_close_done(app: tauri::AppHandle, state: tauri::State<'_, Orchs>, request: String, result: String, error: Option<String>, detail: Option<String>) {
    finished(&app, state.close_done(&request, &result, error, detail).into_iter().collect(), None);
}

// 답을 기다리는 요청 번호 (채팅 패널이 이것에만 버튼을 보인다)
#[tauri::command]
pub fn chat_requests(state: tauri::State<'_, Orchs>, project: String) -> Vec<String> {
    state.open_requests(&real(&project))
}

#[tauri::command]
pub fn chat_request_answer(app: tauri::AppHandle, project: String, request: String, approve: bool) -> Result<(), String> {
    answer_request(&app, &real(&project), &request, approve, None)
}

// 사용자가 요청에 답한다 (맥 채팅 패널, 폰 POST …/request). 승인해 자리를 잡으면 그 프로젝트 화면에 열게 하고 (orch-open),
// 15초 안에 시작하지 않으면 실패로 끝낸다
pub fn answer_request(app: &tauri::AppHandle, project: &Path, request: &str, approve: bool, via: Option<&str>) -> Result<(), String> {
    let orchs = app.state::<Orchs>();
    let (answered, done) = orchs.answer(project, request, approve, max(app), Instant::now())?;
    finished(app, done.into_iter().collect(), via);
    if let Answered::Close { orch, tab, mode, cwd, uid } = &answered {
        changed(app, project);
        let _ = app.emit("orch-close", json!({ "project": project, "request": request, "orch": orch, "tab": tab, "mode": mode, "cwd": cwd, "uid": uid }));
        let (app, request) = (app.clone(), request.to_string());
        std::thread::spawn(move || {
            std::thread::sleep(WAIT);
            let done = app.state::<Orchs>().close_timeout(&request);
            finished(&app, done.into_iter().collect(), None);
        });
        return Ok(());
    }
    if let Answered::Reserved { reservation, orch, kind } = answered {
        changed(app, project);
        let _ = app.emit("orch-open", json!({ "project": project, "request": request, "orch": orch, "kind": kind, "reservation": reservation }));
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(WAIT);
            let done = app.state::<Orchs>().timeout(reservation);
            finished(&app, done.into_iter().collect(), None);
        });
    }
    Ok(())
}

// 하위 탭의 세션이 모두 채팅에 들어왔으면 lead 이름으로 맡길 일을 한 번 보낸다. keys: 그 탭 세션들의 창 키.
// 아직 다 들어오지 않았으면 false (프론트가 참여자가 바뀔 때 다시 부른다)
#[tauri::command]
pub fn orch_deliver(app: tauri::AppHandle, state: tauri::State<'_, Orchs>, project: String, request: String, keys: Vec<String>) -> Result<bool, String> {
    let project = real(&project);
    let chats = app.state::<crate::chat::ChatsState>().0.clone().ok_or("no chat")?;
    let Some(names) = chats.names_of_keys(&project, &keys).filter(|n| !n.is_empty()) else { return Ok(false) };
    // 받는 세션이 모두 그 요청의 하위 탭 것인지 (채팅 이름 orch.<탭>/…)
    let Some((lead, task)) = state.deliver(&project, &request, |tab| names.iter().all(|n| n.starts_with(&format!("orch.{tab}/")))) else { return Ok(false) };
    let text = format!("{} {task}", names.iter().map(|n| format!("@{n}")).collect::<Vec<_>>().join(" "));
    if let Err(e) = chats.post(&project, &lead, &text) {
        state.undeliver(&request);
        return Err(e);
    }
    Ok(true)
}

// 하위 탭의 준비가 실패했다 (맡길 일은 아직 보내지 않는다)
#[tauri::command]
pub fn orch_setup_failed(app: tauri::AppHandle, state: tauri::State<'_, Orchs>, request: String) {
    finished(&app, state.setup_failed(&request).into_iter().collect(), None);
}

#[tauri::command]
pub fn orch_closed(state: tauri::State<'_, Orchs>, project: String, orch: String, tab: String) {
    state.closed(&real(&project), &orch, &tab)
}

#[tauri::command]
pub fn orch_sync(state: tauri::State<'_, Orchs>, project: String, orch: String, tabs: Vec<String>) {
    state.sync(&real(&project), &orch, &tabs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seats_count_open_and_reserved() {
        let o = Orchs::default();
        let (p, q) = (Path::new("/p"), Path::new("/q"));
        let t0 = Instant::now();
        let a = o.reserve(p, "O", 2, t0).unwrap();
        let b = o.reserve(p, "O", 2, t0).unwrap();
        assert_eq!(o.reserve(p, "O", 2, t0).unwrap_err(), "full", "예약 중인 자리도 셈");
        assert!(o.reserve(q, "O", 2, t0).is_ok(), "프로젝트마다");
        assert_eq!(o.count(p, "O", 2, t0), Count { used: 2, max: 2 });
        // 대기 예약은 15초 뒤 돌려주고 그 뒤 시작은 거절
        o.start(a, t0).unwrap();
        let later = t0 + WAIT + Duration::from_secs(1);
        assert_eq!(o.start(b, later).unwrap_err(), "expired");
        // 시작한 예약은 15초를 넘겨도 쥐고 있어 다른 예약을 막는다 (a 하나 + 새 예약 하나 = 2)
        let c = o.reserve(p, "O", 2, later).unwrap();
        assert_eq!(o.reserve(p, "O", 2, later).unwrap_err(), "full");
        // 결과: a는 탭으로, c는 실패로 돌려줌
        o.opened(a, "t1").unwrap();
        o.start(c, later).unwrap();
        o.failed(c);
        assert_eq!(o.count(p, "O", 2, later).used, 1);
        assert_eq!(o.opened(c, "t2").unwrap_err(), "expired", "돌려준 예약으로 늦게 탭을 붙이지 않음");
        // 시작하지 않은 예약은 탭으로 바꾸지 않음
        let d = o.reserve(p, "O", 2, later).unwrap();
        assert!(o.opened(d, "t3").is_err());
        o.failed(d);
        // 닫힘·다시 맞춤
        o.closed(p, "O", "t1");
        assert_eq!(o.count(p, "O", 2, later).used, 0);
        o.sync(p, "O", &["x".into(), "y".into()]);
        assert_eq!(o.count(p, "O", 2, later).used, 2);
        assert_eq!(o.count(p, "O", 3, later), Count { used: 2, max: 3 }, "한도를 늘리면 바로");
        o.sync(p, "O", &[]);
        assert_eq!(o.count(p, "O", 2, later).used, 0);
        // 화면이 다시 읽히면 시작한 예약까지 돌려준다 (결과를 알릴 페이지가 없다)
        let e = o.reserve(p, "O", 2, later).unwrap();
        o.start(e, later).unwrap();
        o.new_page();
        assert_eq!(o.count(p, "O", 2, later).used, 0);
        assert!(o.opened(e, "t9").is_err());
    }

    fn kinds() -> Vec<Kind> {
        vec![Kind { id: "dev".into(), name: "Dev".into(), opens: "worktree".into(), description: None, output: None }]
    }

    // list_groups 종류 줄: 결과물 폴더가 있으면 그 틀을 보이고, output이 없는 옛 모양도 읽는다 (docs/orch-output-rule-plan.md)
    #[test]
    fn kind_lines_show_the_output_folder() {
        let old: Kind = serde_json::from_str(r#"{"id":"dev-review","name":"Dev + Review","opens":"worktree"}"#).unwrap();
        assert_eq!(old.output, None);
        assert_eq!(kind_line(&old), "- dev-review (Dev + Review): opens in a new git worktree.");
        let design: Kind = serde_json::from_str(r#"{"id":"design","name":"Design","opens":"project","description":"Drafts.","output":"design/{name}"}"#).unwrap();
        assert_eq!(kind_line(&design), "- design (Design): opens in the project folder; results go to design/<work group name>. Drafts.");
        let blank = Kind { output: Some("  ".into()), ..design.clone() };
        assert_eq!(kind_line(&blank), "- design (Design): opens in the project folder. Drafts.");
        // 앞뒤 공백도 실제 경로의 일부다 (프롬프트의 {output}과 같은 원문): 따옴표로 드러낸다 (코드 리뷰 #822 R1)
        let spaced = Kind { output: Some(" drafts/{name} ".into()), ..design.clone() };
        assert_eq!(kind_line(&spaced), "- design (Design): opens in the project folder; results go to \" drafts/<work group name> \". Drafts.");
    }

    // 3단계: lead 요청 → 답 → 자리 → 결과 (docs/orchestration-plan.md 3단계)
    #[test]
    fn requests_follow_answers_and_seats() {
        let o = Orchs::default();
        let p = Path::new("/p");
        let t0 = Instant::now();
        // 열린 오케스트레이션이 아니면, 모르는 종류면 요청을 만들지 않는다
        assert!(o.request(p, "O", "orch/lead", "dev", "x").is_err());
        o.set_head(p, Some(("O".into(), kinds(), Vec::new())));
        assert!(o.request(p, "X", "orch/lead", "dev", "x").is_err(), "다른 오케스트레이션");
        assert!(o.request(p, "O", "orch/lead", "nope", "x").is_err(), "모르는 종류");
        let (a, name) = o.request(p, "O", "orch/lead", "dev", "task a").unwrap();
        assert_eq!(name, "Dev");
        let (b, _) = o.request(p, "O", "orch/lead", "dev", "task b").unwrap();
        let mut both = vec![a.clone(), b.clone()];
        both.sort();
        assert_eq!(o.open_requests(p), both);
        // 거절은 끝, 다시 답할 수 없다
        let (r, done) = o.answer(p, &b, false, 1, t0).unwrap();
        assert_eq!(r, Answered::Rejected);
        assert_eq!(done.unwrap().4, "rejected");
        assert_eq!(o.answer(p, &b, true, 1, t0).unwrap_err(), "closed");
        // 승인: 같은 잠금에서 자리를 예약 (한도 1)
        let (r, done) = o.answer(p, &a, true, 1, t0).unwrap();
        let Answered::Reserved { reservation, .. } = r else { panic!("{r:?}") };
        assert!(done.is_none());
        assert_eq!(o.count(p, "O", 1, t0).used, 1);
        assert!(o.open_requests(p).is_empty(), "처리 중에는 버튼이 없다");
        // 한도면 실패 (limit)
        let (c, _) = o.request(p, "O", "orch/lead", "dev", "task c").unwrap();
        let (r, done) = o.answer(p, &c, true, 1, t0).unwrap();
        assert_eq!(r, Answered::Full);
        assert_eq!(done.unwrap().5.as_deref(), Some("limit"));
        // 열기 전에는 보내지 않는다 (3단계 리뷰 R2: 확정보다 먼저 온 전달)
        assert!(o.deliver(p, &a, |_| true).is_none());
        // 열었다: 결과는 opened + 탭
        o.start(reservation, t0).unwrap();
        let done = o.opened(reservation, "wt-1").unwrap().unwrap();
        assert_eq!((done.1.as_str(), done.4, done.5.as_deref()), (a.as_str(), "opened", Some("wt-1")));
        assert!(o.setup_failed(&a).is_some());
        assert!(o.setup_failed(&a).is_none(), "준비 실패는 한 번만 기록");
        // 맡길 일: 그 프로젝트의 그 탭 세션에게만, 한 번만 (Q1)
        assert!(o.deliver(Path::new("/q"), &a, |_| true).is_none(), "다른 프로젝트");
        assert!(o.deliver(p, &a, |tab| tab == "other").is_none(), "다른 탭의 세션");
        assert_eq!(o.deliver(p, &a, |tab| tab == "wt-1").map(|d| d.1), Some("task a".into()));
        assert!(o.deliver(p, &a, |_| true).is_none(), "한 번만 보낸다");
        o.undeliver(&a);
        assert!(o.deliver(p, &a, |_| true).is_some(), "보내지 못했으면 되돌린다");
    }

    // lead의 닫기 요청 (작업그룹 정리 4단계): 지금 오케스트레이션의 하위 탭만, 프로젝트 폴더에서 연 하위는 tab만. 승인하면 화면이
    // 받아(close_start) 결과를 알린다(close_done). 15초 안에 받지 않으면 실패, 그새 탭이 없어졌으면 실패(gone), 거절·새로 고침도 끝낸다
    #[test]
    fn close_requests_follow_answers() {
        let o = Orchs::default();
        let p = Path::new("/p");
        let t0 = Instant::now();
        let children = vec![Child { tab: "wt-1".into(), cwd: "/w/wt-1".into(), worktree: true, uid: "P:9".into() }, Child { tab: "pg-1".into(), cwd: "/p".into(), worktree: false, uid: "P:3".into() }];
        o.set_head(p, Some(("O".into(), kinds(), children.clone())));
        assert!(o.request_close(p, "O", "orch/lead", "nope", "tab").is_err(), "하위가 아님");
        assert!(o.request_close(p, "O", "orch/lead", "pg-1", "end").unwrap_err().contains("project folder"), "프로젝트 폴더 하위는 end 없음");
        assert!(o.request_close(p, "O", "orch/lead", "wt-1", "delete").is_err(), "모르는 mode");
        assert!(o.request_close(p, "X", "orch/lead", "wt-1", "tab").is_err(), "다른 오케스트레이션");
        let a = o.request_close(p, "O", "orch/lead", "wt-1", "end").unwrap();
        assert_eq!(o.open_requests(p), [a.clone()]);
        let (r, done) = o.answer(p, &a, true, 1, t0).unwrap();
        assert_eq!(r, Answered::Close { orch: "O".into(), tab: "wt-1".into(), mode: "end".into(), cwd: "/w/wt-1".into(), uid: "P:9".into() });
        assert!(done.is_none() && o.open_requests(p).is_empty());
        assert_eq!(o.count(p, "O", 1, t0).used, 0, "닫기는 자리를 쓰지 않음");
        o.close_start(&a).unwrap();
        assert!(o.close_start(&a).is_err(), "한 번만 받음");
        assert!(o.close_timeout(&a).is_none(), "받았으면 시간으로 끝내지 않음");
        let done = o.close_done(&a, "ended", None, Some("Kept branches: x.".into())).unwrap();
        assert_eq!((done.3.as_str(), done.4, done.6.as_deref()), ("end the wt-1 work group", "ended", Some("Kept branches: x.")));
        assert!(o.close_done(&a, "ended", None, None).is_none(), "끝난 요청");
        // 거절
        let b = o.request_close(p, "O", "orch/lead", "pg-1", "tab").unwrap();
        let (r, done) = o.answer(p, &b, false, 1, t0).unwrap();
        assert_eq!((r, done.unwrap().4), (Answered::Rejected, "rejected"));
        // 화면이 받지 않음 → 실패
        let c = o.request_close(p, "O", "orch/lead", "pg-1", "tab").unwrap();
        o.answer(p, &c, true, 1, t0).unwrap();
        assert_eq!(o.close_timeout(&c).unwrap().5.as_deref(), Some("timeout"));
        assert!(o.close_start(&c).is_err());
        // 승인할 때 그 하위가 없어졌으면 실패(gone)
        let d = o.request_close(p, "O", "orch/lead", "wt-1", "tab").unwrap();
        o.set_head(p, Some(("O".into(), kinds(), vec![children[1].clone()])));
        let (r, done) = o.answer(p, &d, true, 1, t0).unwrap();
        assert_eq!((r, done.unwrap().5.as_deref()), (Answered::Cancelled, Some("gone")));
        // 요청한 뒤 그 탭을 닫고 같은 이름(pg-1)의 새 탭을 열었으면, 옛 요청을 승인해도 새 탭을 닫지 않는다 (리뷰 R1)
        let f = o.request_close(p, "O", "orch/lead", "pg-1", "tab").unwrap();
        o.set_head(p, Some(("O".into(), kinds(), vec![Child { tab: "pg-1".into(), cwd: "/p".into(), worktree: false, uid: "P:12".into() }])));
        let (r, done) = o.answer(p, &f, true, 1, t0).unwrap();
        assert_eq!((r, done.unwrap().5.as_deref()), (Answered::Cancelled, Some("gone")));
        // 하던 닫기는 새로 고침으로 실패
        let e = o.request_close(p, "O", "orch/lead", "pg-1", "tab").unwrap();
        o.answer(p, &e, true, 1, t0).unwrap();
        o.close_start(&e).unwrap();
        assert!(o.new_page().iter().any(|f| f.1 == e && f.5.as_deref() == Some("reload")));
    }

    #[test]
    fn requests_end_on_timeout_close_and_clear() {
        let o = Orchs::default();
        let p = Path::new("/p");
        let t0 = Instant::now();
        o.set_head(p, Some(("O".into(), kinds(), Vec::new())));
        // 앱을 다시 켜도(새 Orchs) 요청 id가 겹치지 않는다 (3단계 리뷰 R1: 1부터 다시 매겨 옛 카드가 새 요청에 답했다)
        let again = Orchs::default();
        again.set_head(p, Some(("O".into(), kinds(), Vec::new())));
        assert_ne!(o.request(p, "O", "l", "dev", "x").unwrap().0, again.request(p, "O", "l", "dev", "x").unwrap().0);
        o.cancel_project(p);
        // 승인 뒤 시작하지 않으면 시간 초과로 실패, 자리도 돌려준다
        let (a, _) = o.request(p, "O", "l", "dev", "x").unwrap();
        let Answered::Reserved { reservation, .. } = o.answer(p, &a, true, 2, t0).unwrap().0 else { panic!() };
        assert_eq!(o.timeout(reservation).unwrap().5.as_deref(), Some("timeout"));
        assert_eq!(o.count(p, "O", 2, t0).used, 0);
        assert!(o.opened(reservation, "t").is_err());
        // 시작했으면 시간으로 끝내지 않는다. 프론트가 실패를 알리면 실패
        let (b, _) = o.request(p, "O", "l", "dev", "x").unwrap();
        let Answered::Reserved { reservation, .. } = o.answer(p, &b, true, 2, t0).unwrap().0 else { panic!() };
        o.start(reservation, t0).unwrap();
        assert!(o.timeout(reservation).is_none());
        assert_eq!(o.failed(reservation).unwrap().4, "failed");
        // 열었지만 보내기 전에 그 탭을 닫으면 버린다 (기록 없음, 늦은 전달도 거절, Q1)
        let (g, _) = o.request(p, "O", "l", "dev", "x").unwrap();
        let Answered::Reserved { reservation, .. } = o.answer(p, &g, true, 2, t0).unwrap().0 else { panic!() };
        o.start(reservation, t0).unwrap();
        o.opened(reservation, "wt-7").unwrap();
        o.closed(p, "O", "wt-7");
        assert!(o.deliver(p, &g, |_| true).is_none());
        // 열었지만 보내기 전에 오케스트레이션이 없어지면 실패(closed) (R3)
        let (h, _) = o.request(p, "O", "l", "dev", "x").unwrap();
        let Answered::Reserved { reservation, .. } = o.answer(p, &h, true, 2, t0).unwrap().0 else { panic!() };
        o.start(reservation, t0).unwrap();
        o.opened(reservation, "wt-8").unwrap();
        // 오케스트레이션을 닫으면 답을 기다리는 요청은 취소, 그 뒤 승인은 closed
        let (c, _) = o.request(p, "O", "l", "dev", "x").unwrap();
        let done = o.set_head(p, None);
        let mut got: Vec<(String, &str, Option<String>)> = done.iter().map(|d| (d.1.clone(), d.4, d.5.clone())).collect();
        got.sort();
        let mut want = vec![(c.clone(), "cancelled", None), (h.clone(), "failed", Some("closed".to_string()))];
        want.sort();
        assert_eq!(got, want);
        assert_eq!(o.answer(p, &c, true, 2, t0).unwrap_err(), "closed");
        // 같은 오케스트레이션을 다시 알리면 그대로
        o.set_head(p, Some(("O".into(), kinds(), Vec::new())));
        let (d, _) = o.request(p, "O", "l", "dev", "x").unwrap();
        o.set_head(p, Some(("O".into(), kinds(), Vec::new())));
        assert_eq!(o.open_requests(p), vec![d.clone()]);
        // 채팅을 지우면 취소
        assert_eq!(o.cancel_project(p).iter().map(|x| x.1.clone()).collect::<Vec<_>>(), vec![d]);
        // 화면이 다시 읽히면 처리 중인 요청과, 열었지만 아직 보내지 못한 요청은 실패 (reload, R3)
        let (e, _) = o.request(p, "O", "l", "dev", "x").unwrap();
        o.answer(p, &e, true, 3, t0).unwrap();
        let (f, _) = o.request(p, "O", "l", "dev", "x").unwrap();
        let Answered::Reserved { reservation, .. } = o.answer(p, &f, true, 3, t0).unwrap().0 else { panic!() };
        o.start(reservation, t0).unwrap();
        o.opened(reservation, "wt-9").unwrap();
        let mut got: Vec<(String, Option<String>)> = o.new_page().iter().map(|x| (x.1.clone(), x.5.clone())).collect();
        got.sort();
        let mut want = vec![(e, Some("reload".into())), (f, Some("reload".into()))];
        want.sort();
        assert_eq!(got, want);
    }
}
