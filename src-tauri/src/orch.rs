// 오케스트레이션 하위 그룹의 자리 (docs/orchestration-plan.md 2단계, 리뷰 R3·재리뷰 R3).
// 오케스트레이션(프로젝트, orchId)마다 열린 하위 탭 수 + 예약 수를 한 잠금에서 센다. 한도는 협업 제한의 maxChildren (limits.rs).
// 하위를 열기 전에 자리를 예약하고 (orch_reserve), 만들기를 시작하기 바로 전에 시작으로 바꾼다 (orch_start).
// - 대기 예약: 15초 안에 시작하지 않으면 돌려준다 (그 뒤 시작은 거절, 프론트는 만들지 않는다).
// - 시작한 예약: 시간으로 돌려주지 않는다. 결과(orch_opened 또는 orch_failed)가 올 때까지 자리를 쥔다. 그 프로젝트 화면이 내려가면
//   프론트가 orch_failed를 보낸다.
// 하위 탭이 닫히거나 단독으로 빠지면 orch_closed, 다시 켜면 복원한 하위 탭으로 orch_sync. 메뉴는 orch_count로 미리 흐린다.
// 탭은 프론트가 정한 문자열 키로 센다 (다시 켜면 탭 번호가 바뀔 수 있어 orch_sync로 다시 맞춘다).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const WAIT: Duration = Duration::from_secs(15);

struct Reservation {
    key: (PathBuf, String),
    started: bool,
    at: Instant,
}

#[derive(Default)]
struct Inner {
    // (프로젝트, orchId) → 열린 하위 탭 키
    open: HashMap<(PathBuf, String), HashSet<String>>,
    reservations: HashMap<u64, Reservation>,
    next: u64,
}

#[derive(Default)]
pub struct Orchs(Mutex<Inner>);

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Count {
    pub used: u32,
    pub max: u32,
}

impl Inner {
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

    // 만들었다: 예약을 그 탭의 자리로 바꾼다 (시작한 예약만)
    pub fn opened(&self, id: u64, tab: &str) -> Result<(), String> {
        let mut inner = self.0.lock().unwrap();
        match inner.reservations.remove(&id) {
            Some(r) if r.started => {
                inner.open.entry(r.key).or_default().insert(tab.to_string());
                Ok(())
            }
            Some(r) => {
                inner.reservations.insert(id, r);
                Err("not started".into())
            }
            None => Err("expired".into()),
        }
    }

    // 만들지 못했다 (또는 그 프로젝트 화면이 내려감): 예약을 돌려준다
    pub fn failed(&self, id: u64) {
        self.0.lock().unwrap().reservations.remove(&id);
    }

    // 하위 탭이 닫혔거나 단독으로 빠졌다
    pub fn closed(&self, project: &Path, orch: &str, tab: &str) {
        let mut inner = self.0.lock().unwrap();
        if let Some(set) = inner.open.get_mut(&(project.to_path_buf(), orch.to_string())) {
            set.remove(tab);
        }
    }

    // 웹 화면이 다시 읽혔다 (pty.rs pty_page): 옛 페이지의 예약은 결과를 알릴 곳이 없으므로 모두 돌려준다. 열린 하위 탭은 새 페이지가
    // 복원한 뒤 orch_sync로 다시 센다
    pub fn new_page(&self) {
        self.0.lock().unwrap().reservations.clear();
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
pub fn orch_opened(state: tauri::State<'_, Orchs>, reservation: u64, tab: String) -> Result<(), String> {
    state.opened(reservation, &tab)
}

#[tauri::command]
pub fn orch_failed(state: tauri::State<'_, Orchs>, reservation: u64) {
    state.failed(reservation)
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
}
