// 세션 다시 시작 요청 (docs/spec.md "세션 다시 시작"). 맥 화면의 ↻는 프론트만으로 하고, 여기는 기록이 남는 두 길을 다룬다.
// - 폰 (phone): 폰이 참여자 이름으로 요청한다 (mobile.rs). 이름으로 터미널 하나를 고르고 프론트에 `pane-restart`를 보낸다.
//   프론트는 `restart_take`를 부르고, Rust가 요청이 아직 유효한지 본 그 잠금 안에서 옛 터미널을 끝낸다. 그래서 시간이 지나
//   지운 요청으로는 아무것도 끝나지 않는다 (리뷰 R2). 끝낸 뒤에는 취소하지 않는다: 새로 띄우는 것은 늦어도 사용자가 요청한 일이다.
// - codex 업데이트 (update): 세션 명령이 업데이트를 마치고 끝나면 프론트가 스스로 다시 시작한다 (Terminal.tsx·Workspace.tsx).
//   옛 터미널이 있는 동안 `restart_track`으로 참여자 이름을 잡아 두고, 결과를 기록한다.
// 결과(`restart_result`)는 채팅에 기록한다. 결과가 오지 않으면: 대기 중인 요청은 WAIT_TAKE 뒤 지우고 failed로, 끝낸 요청은
// WAIT_RESULT 뒤 "모름"으로 기록하고 남겨 둔다 (그 뒤 결과가 오면 그것도 기록한다).
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::json;
use tauri::{Emitter, Manager, State};

use crate::chat::{ChatsState, Record, RestartRecord, USER};

// 프론트가 대기 중인 폰 요청을 가져가기(restart_take)를 기다리는 한도
const WAIT_TAKE: Duration = Duration::from_secs(15);
// 끝낸 뒤 결과를 기다리는 한도 (넘으면 "모름"으로 기록)
const WAIT_RESULT: Duration = Duration::from_secs(30);
// "모름"을 기록한 뒤에도 늦은 결과를 받으려고 남겨 두는 한도. 지나면 지운다 (프로젝트 화면이 닫혀 결과가 끝내 오지 않는 경우)
const KEEP_UNKNOWN: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    // 프론트가 가져가기를 기다린다 (폰)
    Waiting,
    // 옛 터미널을 끝냈거나 (폰) 프론트가 다시 시작을 시작했다 (업데이트). 결과를 기다린다
    Taken,
}

struct Req {
    project: PathBuf,
    member: String,
    pty: u32,
    reason: &'static str,
    via: Option<String>,
    stage: Stage,
    // 지금 단계에 들어온 때
    at: Instant,
    // "모름"을 이미 기록했다
    noted: bool,
}

// 기록할 것: (프로젝트, 기록, 보낸 기기)
pub type Note = (PathBuf, RestartRecord, Option<String>);

#[derive(Default)]
pub struct Restarts {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    requests: u64,
    reqs: HashMap<u64, Req>,
}

impl Restarts {
    // 폰 요청을 받는다: (터미널, 요청 번호). terminals: 그 참여자 이름의 터미널. 꼭 하나여야 하고 (둘이면 어느 쪽인지 모른다),
    // 그 터미널에 처리 중인 요청이 없어야 한다. 이름으로는 막지 않는다: 옛 터미널을 끝낸 뒤 새 터미널이 뜨기 전에는 그 이름의
    // 터미널이 없어 none이고, 새 터미널(새 번호)은 결과가 오지 않은 옛 요청에 막히지 않는다 (리뷰 R6: 화면이 닫혀 결과가 끝내
    // 오지 않은 요청이 같은 이름을 계속 busy로 막았다)
    pub fn begin(&self, project: &Path, member: &str, terminals: &[u32], via: Option<&str>, now: Instant) -> Result<(u32, u64), String> {
        let pty = match terminals {
            [] => return Err("none".into()),
            [pty] => *pty,
            _ => return Err("ambiguous".into()),
        };
        let mut inner = self.inner.lock().unwrap();
        if inner.reqs.values().any(|r| r.pty == pty) {
            return Err("busy".into());
        }
        inner.requests += 1;
        let request = inner.requests;
        inner.reqs.insert(request, Req { project: project.to_path_buf(), member: member.to_string(), pty, reason: "phone", via: via.map(str::to_string), stage: Stage::Waiting, at: now, noted: false });
        Ok((pty, request))
    }

    // 프론트가 폰 요청을 가져간다: 대기 중이고 WAIT_TAKE 안이고 그 터미널이 맞고 살아 있으면 같은 잠금 안에서 kill로 끝내고
    // true. 기한은 여기서도 본다 (tick이 아직 지우지 않았어도 지난 요청으로는 끝내지 않는다)
    pub fn take(&self, request: u64, pty: u32, alive: impl FnOnce() -> bool, kill: impl FnOnce(), now: Instant) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let Some(r) = inner.reqs.get_mut(&request) else { return false };
        if r.stage != Stage::Waiting || now.duration_since(r.at) >= WAIT_TAKE || r.pty != pty || !alive() {
            return false;
        }
        kill();
        r.stage = Stage::Taken;
        r.at = now;
        true
    }

    // 업데이트로 다시 시작하는 터미널을 잡아 둔다 (옛 터미널이 아직 있을 때 이름을 안다). 그 터미널에 처리 중인 것이 있으면 None
    pub fn track(&self, project: &Path, member: &str, pty: u32, now: Instant) -> Option<u64> {
        let mut inner = self.inner.lock().unwrap();
        if inner.reqs.values().any(|r| r.pty == pty) {
            return None;
        }
        inner.requests += 1;
        let request = inner.requests;
        inner.reqs.insert(request, Req { project: project.to_path_buf(), member: member.to_string(), pty, reason: "update", via: None, stage: Stage::Taken, at: now, noted: false });
        Some(request)
    }

    // 프론트의 결과: restarted·failed (끝낸 뒤) 또는 busy (그 창이 이미 다시 시작 중이라 가져가지 않음, 대기 중일 때만)
    pub fn finish(&self, request: u64, result: &str, error: Option<&str>) -> Option<Note> {
        let mut inner = self.inner.lock().unwrap();
        let ok = match inner.reqs.get(&request) {
            Some(r) => match r.stage {
                Stage::Waiting => result == "busy",
                Stage::Taken => result == "restarted" || result == "failed",
            },
            None => false,
        };
        if !ok {
            return None;
        }
        let r = inner.reqs.remove(&request).unwrap();
        Some((r.project, RestartRecord { member: r.member, reason: r.reason.into(), result: result.into(), error: error.map(str::to_string) }, r.via))
    }

    // 시간이 지난 요청: 대기 중인 것은 지우고 failed, 끝낸 것은 한 번 "모름"(unknown)으로 기록하고 남겨 둔다
    pub fn tick(&self, now: Instant) -> Vec<Note> {
        let mut inner = self.inner.lock().unwrap();
        let mut notes = Vec::new();
        let expired: Vec<u64> = inner.reqs.iter().filter(|(_, r)| r.stage == Stage::Waiting && now.duration_since(r.at) >= WAIT_TAKE).map(|(id, _)| *id).collect();
        for id in expired {
            let r = inner.reqs.remove(&id).unwrap();
            notes.push((r.project, RestartRecord { member: r.member, reason: r.reason.into(), result: "failed".into(), error: Some("no answer".into()) }, r.via));
        }
        for r in inner.reqs.values_mut().filter(|r| r.stage == Stage::Taken && !r.noted && now.duration_since(r.at) >= WAIT_RESULT) {
            r.noted = true;
            notes.push((r.project.clone(), RestartRecord { member: r.member.clone(), reason: r.reason.into(), result: "unknown".into(), error: None }, r.via.clone()));
        }
        inner.reqs.retain(|_, r| !(r.noted && now.duration_since(r.at) >= WAIT_RESULT + KEEP_UNKNOWN));
        notes
    }
}

fn record(app: &tauri::AppHandle, (project, change, via): Note) {
    let Some(chats) = app.state::<ChatsState>().0.clone() else { return };
    let text = format!("{}: restart ({}) — {}", change.member, change.reason, change.result);
    if let Err(e) = chats.post_note(&project, USER, &text, Vec::new(), Record::Restart(change), via.as_deref()) {
        eprintln!("세션 다시 시작을 기록하지 못함: {e}");
    }
}

// 폰에서 다시 시작한다 (mobile.rs). 그 이름의 터미널을 하나 골라 프론트에 알린다 (그 터미널이 있는 프로젝트 화면이 처리한다)
pub fn restart(app: &tauri::AppHandle, project: &Path, member: &str, via: Option<&str>) -> Result<(), String> {
    let chats = app.state::<ChatsState>().0.clone().ok_or("chat")?;
    let ptys = app.state::<crate::pty::Ptys>();
    let terminals: Vec<u32> = chats.tokens_named(project, &[member.to_string()]).iter().filter_map(|t| ptys.pty_of_token(t)).collect();
    let (pty, request) = app.state::<Restarts>().begin(project, member, &terminals, via, Instant::now())?;
    app.emit("pane-restart", json!({ "project": project, "pty": pty, "request": request })).map_err(|e| e.to_string())
}

// 프론트가 폰 요청을 가져간다: true면 옛 터미널은 이미 끝났다 (pty_kill과 같음)
#[tauri::command]
pub fn restart_take(app: tauri::AppHandle, restarts: State<'_, Restarts>, ptys: State<'_, crate::pty::Ptys>, request: u64, pty: u32) -> bool {
    let taken = restarts.take(request, pty, || ptys.exists(pty), || crate::pty::close_pty(&ptys, pty), Instant::now());
    if taken {
        crate::prompts::pty_gone(&app, pty);
    }
    taken
}

// 업데이트로 다시 시작할 터미널의 참여자를 잡아 둔다 (채팅에 참여한 터미널만). 요청 번호
#[tauri::command]
pub fn restart_track(restarts: State<'_, Restarts>, ptys: State<'_, crate::pty::Ptys>, chats: State<'_, ChatsState>, pty: u32) -> Option<u64> {
    let token = ptys.token_of(pty)?;
    let (project, member) = chats.0.as_ref()?.member_of(&token)?;
    restarts.track(&project, &member, pty, Instant::now())
}

#[tauri::command]
pub fn restart_result(app: tauri::AppHandle, restarts: State<'_, Restarts>, request: u64, result: String, error: Option<String>) {
    if let Some(note) = restarts.finish(request, &result, error.as_deref()) {
        record(&app, note);
    }
}

// 자체 테스트: 폰 요청과 같은 길 (via는 "selftest")
#[tauri::command]
pub fn selftest_restart(app: tauri::AppHandle, project: String, member: String) -> Result<(), String> {
    let project = crate::platform::canonical(&project).unwrap_or_else(|_| PathBuf::from(&project));
    restart(&app, &project, &member, Some("selftest"))
}

// 시간이 지난 요청을 1초마다 기록한다
pub fn start(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(1));
        for note in app.state::<Restarts>().tick(Instant::now()) {
            record(&app, note);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> &'static Path {
        Path::new("/p")
    }

    #[test]
    fn begin_picks_one_terminal() {
        let r = Restarts::default();
        let now = Instant::now();
        assert_eq!(r.begin(p(), "g/dev", &[], None, now), Err("none".into()));
        assert_eq!(r.begin(p(), "g/dev", &[1, 2], None, now), Err("ambiguous".into()));
        let (pty, req) = r.begin(p(), "g/dev", &[1], Some("phone"), now).unwrap();
        assert_eq!(pty, 1);
        // 같은 터미널에 처리 중인 것이 있으면 busy. 이름으로는 막지 않는다 (새 터미널은 옛 요청에 막히지 않음, 리뷰 R6)
        assert_eq!(r.begin(p(), "g/rev", &[1], None, now), Err("busy".into()));
        assert!(r.begin(p(), "g/dev", &[3], None, now).is_ok());
        // 다른 이름·터미널은 따로
        assert!(r.begin(p(), "g/rev", &[4], None, now).is_ok());
        assert!(req > 0);
    }

    #[test]
    fn take_kills_only_a_waiting_request_for_that_terminal() {
        let r = Restarts::default();
        let now = Instant::now();
        let (pty, req) = r.begin(p(), "g/dev", &[7], None, now).unwrap();
        let mut killed = 0;
        assert!(!r.take(req, 8, || true, || killed += 1, now), "다른 터미널");
        assert!(!r.take(req, pty, || false, || killed += 1, now), "이미 끝난 터미널");
        assert!(!r.take(req + 99, pty, || true, || killed += 1, now), "모르는 요청");
        assert_eq!(killed, 0);
        assert!(r.take(req, pty, || true, || killed += 1, now));
        assert_eq!(killed, 1);
        // 두 번 가져가지 않는다
        assert!(!r.take(req, pty, || true, || killed += 1, now));
        assert_eq!(killed, 1);
        // 끝낸 터미널에는 다시 받지 않는다. 새로 뜬 터미널(새 번호)은 받는다
        assert_eq!(r.begin(p(), "g/dev", &[pty], None, now), Err("busy".into()));
        assert!(r.begin(p(), "g/dev", &[9], None, now).is_ok());
    }

    #[test]
    fn expired_waiting_request_is_failed_and_cannot_be_taken() {
        let r = Restarts::default();
        let now = Instant::now();
        let (pty, req) = r.begin(p(), "g/dev", &[7], Some("phone"), now).unwrap();
        assert!(r.tick(now + WAIT_TAKE - Duration::from_millis(1)).is_empty());
        let notes = r.tick(now + WAIT_TAKE);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].1, RestartRecord { member: "g/dev".into(), reason: "phone".into(), result: "failed".into(), error: Some("no answer".into()) });
        assert_eq!(notes[0].2.as_deref(), Some("phone"));
        // 늦게 받은 이벤트는 아무것도 끝내지 않는다 (리뷰 R2)
        let mut killed = false;
        assert!(!r.take(req, pty, || true, || killed = true, now + WAIT_TAKE));
        assert!(!killed);
    }

    // tick이 지우기 전이라도 기한이 지난 요청은 가져가지 못한다 (재리뷰 확인 질문)
    #[test]
    fn take_checks_the_deadline_itself() {
        let r = Restarts::default();
        let now = Instant::now();
        let (pty, req) = r.begin(p(), "g/dev", &[7], None, now).unwrap();
        let mut killed = false;
        assert!(!r.take(req, pty, || true, || killed = true, now + WAIT_TAKE + Duration::from_secs(1)));
        assert!(!killed);
        assert!(r.take(req, pty, || true, || killed = true, now + WAIT_TAKE - Duration::from_millis(1)));
        assert!(killed);
    }

    // 결과가 끝내 오지 않은 요청 (프로젝트 화면이 닫힘): 모름을 기록하고 한동안 늦은 결과를 받다가 지운다. 그동안에도 같은
    // 이름의 새 터미널은 막지 않는다 (리뷰 R6)
    #[test]
    fn abandoned_request_does_not_block_the_name_and_is_dropped() {
        let r = Restarts::default();
        let now = Instant::now();
        let (pty, req) = r.begin(p(), "g/dev", &[7], None, now).unwrap();
        assert!(r.take(req, pty, || true, || (), now));
        assert_eq!(r.tick(now + WAIT_RESULT).len(), 1);
        assert!(r.begin(p(), "g/dev", &[8], None, now + WAIT_RESULT).is_ok(), "새로 뜬 같은 이름의 터미널");
        r.tick(now + WAIT_RESULT + KEEP_UNKNOWN);
        assert!(r.finish(req, "restarted", None).is_none(), "오래된 요청은 지움");
    }

    #[test]
    fn taken_request_notes_unknown_once_then_accepts_a_late_result() {
        let r = Restarts::default();
        let now = Instant::now();
        let (pty, req) = r.begin(p(), "g/dev", &[7], None, now).unwrap();
        assert!(r.take(req, pty, || true, || (), now));
        let later = now + WAIT_RESULT;
        let notes = r.tick(later);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].1.result, "unknown");
        assert!(r.tick(later + WAIT_RESULT).is_empty(), "모름은 한 번만");
        // 끝낸 뒤에는 busy로 끝내지 않는다 (가져가지 않았을 때만)
        assert!(r.finish(req, "busy", None).is_none());
        let (_, rec, _) = r.finish(req, "restarted", None).unwrap();
        assert_eq!(rec.result, "restarted");
        assert!(r.finish(req, "restarted", None).is_none(), "끝난 요청");
    }

    #[test]
    fn waiting_request_ends_busy_without_taking() {
        let r = Restarts::default();
        let now = Instant::now();
        let (_, req) = r.begin(p(), "g/dev", &[7], None, now).unwrap();
        assert!(r.finish(req, "restarted", None).is_none(), "가져가지 않은 요청은 다시 시작했다고 할 수 없다");
        assert_eq!(r.finish(req, "busy", None).unwrap().1.result, "busy");
        assert!(r.begin(p(), "g/dev", &[7], None, now).is_ok());
    }

    #[test]
    fn track_records_update_restarts() {
        let r = Restarts::default();
        let now = Instant::now();
        let req = r.track(p(), "g/rev", 5, now).unwrap();
        assert!(r.track(p(), "g/rev", 5, now).is_none(), "같은 터미널에 둘");
        let (_, rec, via) = r.finish(req, "failed", Some("spawn")).unwrap();
        assert_eq!(rec, RestartRecord { member: "g/rev".into(), reason: "update".into(), result: "failed".into(), error: Some("spawn".into()) });
        assert_eq!(via, None);
    }
}
