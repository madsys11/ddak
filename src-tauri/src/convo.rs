// 이어 갈 대화 찾기와 모델 보충 (docs/session-cli-plan.md 1단계, docs/reviews/2026-12-11-session-cli-stage0.md).
//
// 모델 보충: claude는 이어 가면 모델은 되살리지만 effort는 되살리지 않고, `/model` 뒤 메시지 없이 끝내면 그 전 모델로 잇는다.
// codex는 모델·effort 둘 다 되살리지 않는다. 그래서 이어서 할 때마다 그 대화의 기록을 그때 읽어 마지막 값을 인자로 준다
// (미리 저장해 둔 값에 기대지 않는다: CLI 안에서만 바꾸고 끝내도 다음에 바뀐 값으로 잇게).
//
// codex 대화 찾기: codex는 시작할 때 대화 ID를 정할 수 없다. ddak은 역할 글 끝에 창 표시(`ddak pane: <sid>.<세대>`)를 붙이고
// (세대는 창을 codex로 만들거나 바꿀 때 새로 정한다), 기록 파일 앞쪽에 남은 그 표시로 그 창이 만든 대화를 찾는다(근거 A).
// 채팅 도구 호출이 알려 온 대화 ID(cur)와 받은 시각(curAt)이 근거 B다 (chat.rs codex_thread). 둘 중 늦은 쪽을 잇는다.
// 같은 폴더에서 그 뒤에 기록된, 설명되지 않는 대화가 있으면 띄우기 전에 사용자에게 묻는다 (화면 안 /resume으로 옮기고 도구를
// 안 부름, ddak 밖에서 띄운 codex, 다른 창이 이 창의 옛 대화를 이어 씀 등).

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

// 기록 폴더 (자체 테스트는 DDAK_HOME 아래: 사용자의 기록을 읽지 않게)
fn cli_home(env: &str, dir: &str) -> Option<PathBuf> {
    if std::env::var_os("DDAK_SELFTEST").is_some() {
        return std::env::var_os("DDAK_HOME").map(|h| PathBuf::from(h).join(dir));
    }
    std::env::var_os(env).filter(|d| !d.is_empty()).map(PathBuf::from).or_else(|| crate::platform::home().map(|h| h.join(dir)))
}
fn codex_sessions() -> Option<PathBuf> {
    cli_home("CODEX_HOME", ".codex").map(|h| h.join("sessions"))
}
fn claude_projects() -> Option<PathBuf> {
    cli_home("CLAUDE_CONFIG_DIR", ".claude").map(|h| h.join("projects"))
}

// "2026-12-10T23:30:22.645Z" 같은 UTC 시각 → 1970년부터의 밀리초. 모양이 다르면 None
pub fn iso_ms(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || !s.ends_with('Z') {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d, hh, mm, ss) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    let frac = &s[19..s.len() - 1];
    let ms = match frac.strip_prefix('.') {
        Some(f) if !f.is_empty() && f.bytes().all(|c| c.is_ascii_digit()) => format!("{f:0<3}")[..3].parse::<i64>().ok()?,
        None if frac.is_empty() => 0,
        _ => return None,
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((days_from_civil(y, m, d) * 86_400 + hh * 3_600 + mm * 60 + ss) * 1_000 + ms)
}

// 그레고리력 날짜 → 1970-01-01부터의 날 수 (Howard Hinnant의 days_from_civil)
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn mtime_ms(path: &Path) -> Option<i64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64)
}

// 파일의 줄을 끝에서부터 읽는다 (큰 기록도 끝부분만). 해석하지 못하는 줄은 건너뛴다
fn lines_from_end(path: &Path, mut each: impl FnMut(&serde_json::Value) -> bool) -> std::io::Result<()> {
    const CHUNK: u64 = 256 * 1024;
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut end = len;
    let mut carry: Vec<u8> = Vec::new();
    while end > 0 {
        let start = end.saturating_sub(CHUNK);
        f.seek(SeekFrom::Start(start))?;
        let mut buf = vec![0u8; (end - start) as usize];
        f.read_exact(&mut buf)?;
        buf.extend_from_slice(&carry);
        // 맨 앞 조각은 줄 중간일 수 있어 다음 조각과 이어 붙인다 (파일 처음이면 그대로 한 줄)
        let mut parts: Vec<&[u8]> = buf.split(|c| *c == b'\n').collect();
        let head = if start > 0 { parts.remove(0).to_vec() } else { Vec::new() };
        for line in parts.iter().rev() {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(line) {
                if each(&v) {
                    return Ok(());
                }
            }
        }
        carry = head;
        end = start;
    }
    Ok(())
}

// 그 대화의 마지막 모델·effort (claude 대화 기록 또는 codex 기록 파일). 없거나 null이면 None
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Model {
    pub model: Option<String>,
    pub effort: Option<String>,
}

fn text(v: &serde_json::Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

// claude: assistant 줄의 message.model·effort, `/model` 명령 줄의 인자. 모델은 둘 중 나중 것 (claude는 마지막 assistant 모델로
// 이어 가서 `/model` 뒤 메시지 없이 끝내면 바꾼 모델이 빠진다), effort는 assistant 줄에서.
// claude가 직접 만든 assistant 줄(API 오류·중단 안내: 모델 `<synthetic>`, `isApiErrorMessage`)은 건너뛴다. 실제 모델이 아니어서
// `--model <synthetic>`으로 띄우면 "model_not_found" 오류 줄이 다시 `<synthetic>`으로 남아 계속 되풀이됐다
pub fn claude_model(path: &Path) -> std::io::Result<Model> {
    let mut m = Model::default();
    lines_from_end(path, |v| {
        let synthetic = v["message"]["model"] == "<synthetic>" || v["isApiErrorMessage"] == true;
        if v["type"] == "assistant" && !synthetic {
            if m.model.is_none() {
                m.model = text(&v["message"]["model"]);
            }
            if m.effort.is_none() {
                m.effort = text(&v["effort"]);
            }
        } else if v["type"] == "user" && m.model.is_none() {
            if let Some(c) = v["message"]["content"].as_str() {
                if c.contains("<command-name>/model</command-name>") {
                    let args = c.split("<command-args>").nth(1).and_then(|r| r.split("</command-args>").next()).map(str::trim);
                    m.model = args.filter(|a| !a.is_empty() && !a.contains(char::is_whitespace)).map(str::to_string);
                }
            }
        }
        m.model.is_some() && m.effort.is_some()
    })?;
    Ok(m)
}

// codex: turn_context(model·effort)와 thread_settings_applied(thread_settings.model·reasoning_effort) 중 나중 줄 (화면의
// /model 뒤 메시지 없이 끝내면 뒤의 것에만 남는다)
pub fn codex_model(path: &Path) -> std::io::Result<Model> {
    let mut m = Model::default();
    lines_from_end(path, |v| {
        let p = &v["payload"];
        let (model, effort) = if v["type"] == "turn_context" {
            (text(&p["model"]), text(&p["effort"]))
        } else if p["type"] == "thread_settings_applied" {
            (text(&p["thread_settings"]["model"]), text(&p["thread_settings"]["reasoning_effort"]))
        } else {
            return false;
        };
        if m.model.is_none() {
            m.model = model;
        }
        if m.effort.is_none() {
            m.effort = effort;
        }
        m.model.is_some() && m.effort.is_some()
    })?;
    Ok(m)
}

// claude 대화 기록 (projects/<폴더>/<id>.jsonl. 폴더 이름 규칙에 기대지 않고 id로 찾는다)
pub fn claude_transcript(projects: &Path, id: &str) -> Option<PathBuf> {
    let name = format!("{id}.jsonl");
    std::fs::read_dir(projects).ok()?.flatten().map(|d| d.path().join(&name)).find(|p| p.is_file())
}

// codex 기록 파일 하나
#[derive(Debug, Clone)]
struct Rollout {
    path: PathBuf,
    id: String,
    // 대화를 만든 시각 (session_meta.timestamp)
    created: i64,
    cwd: String,
    // 마지막 기록 시각
    mtime: i64,
    // 앞쪽 줄 (창 표시를 찾는다)
    head: String,
}

// 기록 파일 이름 rollout-<로컬 시각>-<id>.jsonl의 id (UUID 모양)
fn rollout_id(name: &str) -> Option<&str> {
    let stem = name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
    let id = stem.get(stem.len().checked_sub(36)?..)?;
    (id.len() == 36 && id.bytes().filter(|c| *c == b'-').count() == 4).then_some(id)
}

// 앞쪽 줄: 첫 줄(session_meta)에서 만든 시각·cwd, 몇 줄 더 읽어 창 표시를 찾는다
const HEAD_LINES: usize = 12;
const HEAD_BYTES: u64 = 2 * 1024 * 1024;

// 이름이 기록 파일인데 첫 줄(session_meta)을 읽을 수 없으면 오류다 (빈 목록과 구분해 묻는다, 코드 리뷰 R4). 아직 아무것도
// 쓰지 않은 빈 파일은 건너뛴다 (codex가 막 만드는 중)
fn read_rollout(path: &Path) -> std::io::Result<Option<Rollout>> {
    let Some(id) = path.file_name().and_then(|n| n.to_str()).and_then(rollout_id).map(str::to_string) else { return Ok(None) };
    let f = std::fs::File::open(path)?;
    let mut reader = BufReader::new(f.take(HEAD_BYTES));
    let mut head = String::new();
    let mut first = None;
    for _ in 0..HEAD_LINES {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        if first.is_none() {
            first = serde_json::from_str::<serde_json::Value>(&line).ok();
        }
        head.push_str(&line);
    }
    if head.is_empty() {
        return Ok(None);
    }
    let Some(meta) = first.filter(|v| v["type"] == "session_meta") else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("broken codex record: {}", path.display())));
    };
    let p = &meta["payload"];
    let created = p["timestamp"].as_str().and_then(iso_ms).unwrap_or(0);
    let cwd = p["cwd"].as_str().unwrap_or("").to_string();
    Ok(Some(Rollout { path: path.to_path_buf(), id, created, cwd, mtime: mtime_ms(path).unwrap_or(0), head }))
}

// 날짜 폴더 sessions/YYYY/MM/DD (이름 순). from: 이 날짜(YYYYMMDD) 이전 폴더는 뺀다
fn day_dirs(sessions: &Path, from: Option<i64>) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let sorted = |p: &Path| -> std::io::Result<Vec<(String, PathBuf)>> {
        let mut v: Vec<(String, PathBuf)> = Vec::new();
        for e in std::fs::read_dir(p)? {
            let e = e?;
            if e.file_type()?.is_dir() {
                v.push((e.file_name().to_string_lossy().into_owned(), e.path()));
            }
        }
        v.sort();
        Ok(v)
    };
    if !sessions.exists() {
        return Ok(out);
    }
    for (y, yp) in sorted(sessions)? {
        for (m, mp) in sorted(&yp)? {
            for (d, dp) in sorted(&mp)? {
                let day = format!("{y}{m}{d}").parse::<i64>().unwrap_or(0);
                if from.is_none_or(|f| day >= f) {
                    out.push(dp);
                }
            }
        }
    }
    Ok(out)
}

fn rollout_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| rollout_id(n).is_some()) {
            v.push(p);
        }
    }
    Ok(v)
}

// ms → UTC 날짜 YYYYMMDD
fn utc_day(ms: i64) -> i64 {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    y * 10_000 + m * 100 + d
}

// 창 하나의 근거 (프론트가 저장한 값)
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneRef {
    pub cwd: String,
    // 창 표시 (`<sid>.<세대>`). 예전 창은 없다
    #[serde(default)]
    pub mark: Option<String>,
    // 지금 세대를 시작한 시각 (ISO). 근거 A를 찾을 날짜 폴더를 줄이고, 근거가 없을 때 기준 시각
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub cur: Option<String>,
    // cur를 받은 시각 (ISO)
    #[serde(default)]
    pub cur_at: Option<String>,
}

pub fn mark_line(mark: &str) -> String {
    format!("ddak pane: {mark}")
}

// 근거 A·B로 고른 대화와 그 시각
struct Chosen {
    rollout: Rollout,
    at: i64,
}

fn choose(pane: &PaneRef, all: &[Rollout]) -> Option<Chosen> {
    let a = pane.mark.as_deref().and_then(|mark| {
        let line = mark_line(mark);
        all.iter().filter(|r| r.head.contains(&line)).max_by_key(|r| r.created).map(|r| Chosen { rollout: r.clone(), at: r.created })
    });
    let b = pane.cur.as_deref().and_then(|cur| {
        let r = all.iter().find(|r| r.id == cur)?;
        // 받은 시각이 없는 예전 창은 그 파일의 마지막 기록 시각
        let at = pane.cur_at.as_deref().and_then(iso_ms).unwrap_or(r.mtime);
        Some(Chosen { rollout: r.clone(), at })
    });
    match (a, b) {
        (Some(a), Some(b)) => Some(if b.at > a.at { b } else { a }),
        (a, b) => a.or(b),
    }
}

// 묻는 창의 후보
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: String,
    // 첫 사용자 메시지 일부
    pub first: String,
    // 마지막 기록 시각 (ms)
    pub last_at: i64,
    // 근거로 고른 대화
    pub chosen: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Resolve {
    // 이 대화를 잇는다 (모델 보충 값과 함께)
    Resume { id: String, model: Option<String>, effort: Option<String> },
    // 대화가 없었다: 새로 시작
    Fresh,
    // 사용자에게 묻는다 (error: 기록 폴더를 읽지 못함)
    Ask { candidates: Vec<Candidate>, error: Option<String> },
}

const ASK_MAX: usize = 5;

// 첫 사용자 메시지 (앞쪽 줄에서, 길면 자른다)
fn first_message(r: &Rollout) -> String {
    for line in r.head.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let p = &v["payload"];
        if v["type"] == "response_item" && p["type"] == "message" && p["role"] == "user" {
            let t = p["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join(" ");
            let t = t.trim();
            // codex가 넣는 환경 안내(<environment_context> 등)는 건너뛴다
            if t.is_empty() || t.starts_with('<') {
                continue;
            }
            return t.chars().take(80).collect();
        }
    }
    String::new()
}

// 기록 폴더의 모든 codex 대화 (앞쪽만 읽음)
fn scan(sessions: &Path, from_day: Option<i64>) -> std::io::Result<Vec<Rollout>> {
    let mut all = Vec::new();
    for dir in day_dirs(sessions, from_day)? {
        for p in rollout_files(&dir)? {
            if let Some(r) = read_rollout(&p)? {
                all.push(r);
            }
        }
    }
    Ok(all)
}

pub fn resolve_codex(sessions: &Path, pane: &PaneRef, others: &[PaneRef]) -> Resolve {
    let ask_error = |e: std::io::Error| Resolve::Ask { candidates: Vec::new(), error: Some(e.to_string()) };
    // 근거 B와 설명되지 않는 기록 검사는 모든 날짜 폴더를 본다 (예전 날짜의 대화를 이어 써도 그 파일에 붙는다)
    let all = match scan(sessions, None) {
        Ok(all) => all,
        Err(e) => return ask_error(e),
    };
    // 근거 A는 그 창의 지금 세대를 시작한 날짜 하루 전부터 (파일 이름의 로컬 날짜와 UTC 차이). 다른 창도 그 창의 날짜로 (코드 리뷰 R3)
    let since = pane.since.as_deref().and_then(iso_ms);
    let day_of = |r: &Rollout| r.path.parent().and_then(|d| {
        let m = d.parent()?;
        let y = m.parent()?;
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
        format!("{}{}{}", name(y)?, name(m)?, name(d)?).parse::<i64>().ok()
    });
    let pick = |p: &PaneRef| {
        let from_day = p.since.as_deref().and_then(iso_ms).map(|s| utc_day(s - 86_400_000));
        let a_pool: Vec<Rollout> = if p.mark.is_some() { all.iter().filter(|r| from_day.is_none_or(|f| day_of(r).is_some_and(|d| d >= f))).cloned().collect() } else { Vec::new() };
        // A는 날짜를 줄인 것에서, B는 전체에서
        let a = choose(&PaneRef { cur: None, cur_at: None, ..p.clone() }, &a_pool);
        let b = choose(&PaneRef { mark: None, ..p.clone() }, &all);
        match (a, b) {
            (Some(a), Some(b)) => Some(if b.at > a.at { b } else { a }),
            (a, b) => a.or(b),
        }
    };
    let chosen = pick(pane);
    // 다른 ddak 창이 지금 쓰는 대화 (그 창이 같은 규칙으로 고른 파일 하나)
    let taken: Vec<PathBuf> = others.iter().filter_map(|o| pick(o).map(|c| c.rollout.path)).collect();
    // 기준 시각: 고른 근거의 시각, 근거가 없으면 지금 세대를 시작한 시각. 예전 창(표시도 cur도 없음)은 기준이 없다
    let base = chosen.as_ref().map(|c| c.at).or(since);
    // codex는 실제 경로(심볼릭 링크를 푼 것)를 적을 수 있어 둘 다 본다
    let real = std::fs::canonicalize(&pane.cwd).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| pane.cwd.clone());
    let mut unexplained: Vec<&Rollout> = all
        .iter()
        .filter(|r| r.cwd == pane.cwd || r.cwd == real)
        .filter(|r| chosen.as_ref().is_none_or(|c| c.rollout.path != r.path))
        .filter(|r| !taken.contains(&r.path))
        .filter(|r| base.is_none_or(|b| r.mtime > b))
        .collect();
    if unexplained.is_empty() {
        return match chosen {
            Some(c) => {
                let m = codex_model(&c.rollout.path).unwrap_or_default();
                Resolve::Resume { id: c.rollout.id, model: m.model, effort: m.effort }
            }
            None => Resolve::Fresh,
        };
    }
    unexplained.sort_by_key(|r| std::cmp::Reverse(r.mtime));
    let mut candidates: Vec<Candidate> = chosen.iter().map(|c| Candidate { id: c.rollout.id.clone(), first: first_message(&c.rollout), last_at: c.rollout.mtime, chosen: true }).collect();
    candidates.extend(unexplained.into_iter().take(ASK_MAX).map(|r| Candidate { id: r.id.clone(), first: first_message(r), last_at: r.mtime, chosen: false }));
    Resolve::Ask { candidates, error: None }
}

// 이어서 할 codex 대화 (프론트가 복원한 codex 창을 띄우기 전에 부른다). others: 같은 프로젝트의 다른 codex 창들
#[tauri::command]
pub async fn codex_resolve(pane: PaneRef, others: Vec<PaneRef>) -> Resolve {
    let Some(sessions) = codex_sessions() else {
        return Resolve::Ask { candidates: Vec::new(), error: Some("no home".into()) };
    };
    tauri::async_runtime::spawn_blocking(move || resolve_codex(&sessions, &pane, &others)).await.unwrap_or(Resolve::Ask { candidates: Vec::new(), error: Some("failed".into()) })
}

// 고른 codex 대화의 모델 (묻는 창에서 고른 뒤)
#[tauri::command]
pub async fn codex_model_of(id: String) -> Model {
    tauri::async_runtime::spawn_blocking(move || {
        let sessions = codex_sessions()?;
        let all = scan(&sessions, None).ok()?;
        let r = all.into_iter().find(|r| r.id == id)?;
        codex_model(&r.path).ok()
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_default()
}

// claude 대화의 모델 (복원한 claude 창을 띄우기 전에). 기록이 있는지도 알린다 (기록이 있는 id로 --session-id를 쓰면 오류)
// missing: 기록 폴더를 읽었는데 그 대화의 기록이 없음 (확인된 없음). 폴더가 없거나 읽지 못하면 false (모름): 이어서 하기가
// 실패해도 묻는 길(pty.rs fallback)이 있지만, 기록이 있는 ID로 새로 시작하면 claude가 거절하고 물을 길이 없다.
// 새로 시작한 뒤 아무것도 보내지 않은 대화는 기록 파일이 생기지 않아, 이어서 하기(--resume)가 늘 실패했다 (리얼당구 lead, 12-19).
#[derive(Debug, Default, Serialize)]
pub struct ClaudeConvo {
    pub exists: bool,
    pub missing: bool,
    pub model: Option<String>,
    pub effort: Option<String>,
}

// 기록 폴더 projects에서 대화 id를 찾는다
fn claude_convo_in(projects: &Path, id: &str) -> ClaudeConvo {
    let name = format!("{id}.jsonl");
    let Ok(dirs) = std::fs::read_dir(projects) else { return ClaudeConvo::default() };
    let mut unsure = false;
    for d in dirs {
        let Ok(d) = d else {
            unsure = true;
            continue;
        };
        let path = d.path().join(&name);
        match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => {
                let m = claude_model(&path).unwrap_or_default();
                return ClaudeConvo { exists: true, missing: false, model: m.model, effort: m.effort };
            }
            Ok(_) => {}
            // 항목이 폴더가 아니면(.DS_Store 같은 일반 파일, 리뷰 #804 R1) 그 아래에 기록이 있을 수 없다
            Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => {}
            Err(_) => unsure = true,
        }
    }
    ClaudeConvo { missing: !unsure && !id.is_empty(), ..ClaudeConvo::default() }
}

#[tauri::command]
pub async fn claude_convo(id: String) -> ClaudeConvo {
    tauri::async_runtime::spawn_blocking(move || claude_projects().map(|p| claude_convo_in(&p, &id)).unwrap_or_default())
        .await
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn iso_times() {
        assert_eq!(iso_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(iso_ms("1970-01-02T00:00:00.5Z"), Some(86_400_500));
        assert_eq!(iso_ms("2026-12-10T23:30:22.645Z"), Some(1_796_945_422_645));
        assert_eq!(iso_ms("2026-12-10 23:30:22Z"), None);
        assert_eq!(iso_ms("2026-13-10T23:30:22Z"), None);
        assert_eq!(utc_day(1_796_945_422_645), 20261210);
        assert_eq!(utc_day(0), 19700101);
    }

    fn write(path: &Path, lines: &[serde_json::Value], tail: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = std::fs::File::create(path).unwrap();
        for l in lines {
            writeln!(f, "{l}").unwrap();
        }
        write!(f, "{tail}").unwrap();
    }

    #[test]
    fn claude_last_model() {
        let dir = std::env::temp_dir().join(format!("ddak-convo-claude-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("p").join("id1.jsonl");
        let assistant = |model: &str, effort: serde_json::Value| serde_json::json!({ "type": "assistant", "effort": effort, "message": { "model": model } });
        let model_cmd = |m: &str| serde_json::json!({ "type": "user", "message": { "content": format!("<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args>{m}</command-args>") } });
        // 마지막 assistant의 모델·effort. 끊긴 마지막 줄과 null은 건너뛴다
        write(&path, &[assistant("claude-haiku-5-5", "low".into()), assistant("claude-opus-5-5", serde_json::Value::Null)], "{\"type\":\"assist");
        assert_eq!(claude_model(&path).unwrap(), Model { model: Some("claude-opus-5-5".into()), effort: Some("low".into()) });
        // /model 뒤 메시지 없이 끝냄: 바꾼 모델
        write(&path, &[assistant("claude-haiku-5-5", "low".into()), model_cmd("sonnet")], "");
        assert_eq!(claude_model(&path).unwrap(), Model { model: Some("sonnet".into()), effort: Some("low".into()) });
        // 그 뒤 메시지가 있으면 그 메시지의 모델
        write(&path, &[model_cmd("sonnet"), assistant("claude-sonnet-5-5", "high".into())], "");
        assert_eq!(claude_model(&path).unwrap(), Model { model: Some("claude-sonnet-5-5".into()), effort: Some("high".into()) });
        // claude가 만든 오류 줄(<synthetic>, isApiErrorMessage)은 건너뛰고 그 앞의 실제 모델
        let api_error = serde_json::json!({ "type": "assistant", "isApiErrorMessage": true, "effort": null, "message": { "model": "<synthetic>" } });
        let other_error = serde_json::json!({ "type": "assistant", "isApiErrorMessage": true, "effort": "max", "message": { "model": "claude-x" } });
        write(&path, &[assistant("claude-opus-5-5", "high".into()), api_error.clone(), assistant("<synthetic>", "low".into()), other_error], "");
        assert_eq!(claude_model(&path).unwrap(), Model { model: Some("claude-opus-5-5".into()), effort: Some("high".into()) });
        // 오류 줄뿐이면 None (설정의 모델을 그대로 쓴다)
        write(&path, &[api_error], "");
        assert_eq!(claude_model(&path).unwrap(), Model::default());
        // 값이 없으면 None
        write(&path, &[serde_json::json!({ "type": "user", "message": { "content": "hi" } })], "");
        assert_eq!(claude_model(&path).unwrap(), Model::default());
        assert_eq!(claude_transcript(&dir, "id1"), Some(path.clone()));
        assert_eq!(claude_transcript(&dir, "nope"), None);
        // 기록이 있는지: 있으면 exists, 폴더를 읽었는데 없으면 missing, 폴더가 없으면 둘 다 false (모름)
        let c = claude_convo_in(&dir, "id1");
        assert!(c.exists && !c.missing);
        let c = claude_convo_in(&dir, "nope");
        assert!(!c.exists && c.missing);
        // 기록 폴더에 일반 파일이 섞여 있어도 없음은 없음 (리뷰 #804 R1)
        std::fs::write(dir.join(".DS_Store"), "x").unwrap();
        let c = claude_convo_in(&dir, "nope");
        assert!(!c.exists && c.missing);
        assert!(claude_convo_in(&dir, "id1").exists);
        let c = claude_convo_in(&dir.join("no-such-dir"), "nope");
        assert!(!c.exists && !c.missing);
        assert!(!claude_convo_in(&dir, "").missing);
        // 큰 기록: 조각 경계를 넘는 줄도 읽는다
        let big: Vec<serde_json::Value> = (0..3000).map(|i| serde_json::json!({ "type": "user", "message": { "content": "x".repeat(300 + i % 7) } })).collect();
        let mut lines = vec![assistant("claude-haiku-5-5", "low".into())];
        lines.extend(big);
        write(&path, &lines, "");
        assert_eq!(claude_model(&path).unwrap(), Model { model: Some("claude-haiku-5-5".into()), effort: Some("low".into()) });
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 견본 codex 기록 폴더
    struct Fake {
        sessions: PathBuf,
    }
    impl Fake {
        fn new(name: &str) -> Fake {
            let sessions = std::env::temp_dir().join(format!("ddak-convo-{name}-{}", std::process::id())).join("sessions");
            let _ = std::fs::remove_dir_all(sessions.parent().unwrap());
            std::fs::create_dir_all(&sessions).unwrap();
            Fake { sessions }
        }
        // day: "2026/12/11", created: ISO, mark: 역할 글에 넣은 창 표시
        fn add(&self, day: &str, id: &str, created: &str, cwd: &str, mark: Option<&str>, user: &str, model: (&str, &str), mtime_ms: i64) -> PathBuf {
            let path = self.sessions.join(day).join(format!("rollout-2026-12-11T08-00-00-{id}.jsonl"));
            let dev = mark.map(|m| format!("Role text.\n\n{}", mark_line(m))).unwrap_or("Role text.".into());
            let lines = [
                serde_json::json!({ "type": "session_meta", "payload": { "id": id, "timestamp": created, "cwd": cwd } }),
                serde_json::json!({ "type": "response_item", "payload": { "type": "message", "role": "developer", "content": [{ "type": "input_text", "text": dev }] } }),
                serde_json::json!({ "type": "response_item", "payload": { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "<environment_context>x</environment_context>" }] } }),
                serde_json::json!({ "type": "response_item", "payload": { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": user }] } }),
                serde_json::json!({ "type": "turn_context", "payload": { "model": model.0, "effort": model.1 } }),
            ];
            write(&path, &lines, "");
            self.touch(&path, mtime_ms);
            path
        }
        fn touch(&self, path: &Path, ms: i64) {
            let t = UNIX_EPOCH + std::time::Duration::from_millis(ms as u64);
            std::fs::File::options().write(true).open(path).unwrap().set_modified(t).unwrap();
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.sessions.parent().unwrap());
        }
    }

    const ID: [&str; 6] = [
        "01a26240-0000-7000-8000-000000000001",
        "01a26240-0000-7000-8000-000000000002",
        "01a26240-0000-7000-8000-000000000003",
        "01a26240-0000-7000-8000-000000000004",
        "01a26240-0000-7000-8000-000000000005",
        "01a26240-0000-7000-8000-000000000006",
    ];
    const T0: i64 = 1_796_900_000_000; // 2026-12-10 UTC
    fn iso(ms: i64) -> String {
        let day = utc_day(ms);
        let s = (ms.rem_euclid(86_400_000)) / 1000;
        format!("{}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z", day / 10000, day / 100 % 100, day % 100, s / 3600, s / 60 % 60, s % 60, ms.rem_euclid(1000))
    }
    fn pane(mark: Option<&str>, since: Option<i64>, cur: Option<&str>, cur_at: Option<i64>) -> PaneRef {
        PaneRef { cwd: "/p".into(), mark: mark.map(str::to_string), since: since.map(iso), cur: cur.map(str::to_string), cur_at: cur_at.map(iso) }
    }
    fn resume_id(r: &Resolve) -> Option<&str> {
        match r {
            Resolve::Resume { id, .. } => Some(id),
            _ => None,
        }
    }
    fn ask_ids(r: &Resolve) -> Vec<(String, bool)> {
        match r {
            Resolve::Ask { candidates, .. } => candidates.iter().map(|c| (c.id.clone(), c.chosen)).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn codex_finding() {
        assert_eq!(iso(T0 + 1_234), "2026-12-10T10:53:21.234Z");
        assert_eq!(iso_ms(&iso(T0 + 1_234)), Some(T0 + 1_234));
        let day = "2026/12/10";
        // A만: 창 표시 파일을 잇고 모델은 그 파일의 마지막 값
        let f = Fake::new("a");
        f.add(day, ID[0], &iso(T0 + 1_000), "/p", Some("S.g1"), "hello there", ("gpt-6-luna", "low"), T0 + 5_000);
        let p = pane(Some("S.g1"), Some(T0), None, None);
        assert_eq!(resolve_codex(&f.sessions, &p, &[]), Resolve::Resume { id: ID[0].into(), model: Some("gpt-6-luna".into()), effort: Some("low".into()) });
        // /new 뒤: 같은 세대 표시의 더 늦게 만든 파일 B를 잇는다 (도구 호출로 알린 A의 cur보다 늦게 만듦)
        f.add(day, ID[1], &iso(T0 + 10_000), "/p", Some("S.g1"), "second", ("gpt-6.1-sol", "high"), T0 + 12_000);
        let p = pane(Some("S.g1"), Some(T0), Some(ID[0]), Some(T0 + 4_000));
        assert_eq!(resume_id(&resolve_codex(&f.sessions, &p, &[])), Some(ID[1]));
        // 다른 창이 옛 대화 A를 이어 써서 A의 수정 시각이 늦어도 고른 대화는 B (수정 시각을 쓰지 않는다, 리뷰 R1).
        // 그 창의 지금 대화가 A면(도구 호출) 묻지 않는다
        f.touch(&f.sessions.join(day).join(format!("rollout-2026-12-11T08-00-00-{}.jsonl", ID[0])), T0 + 20_000);
        let q = pane(None, None, Some(ID[0]), Some(T0 + 19_000));
        assert_eq!(resume_id(&resolve_codex(&f.sessions, &p, &[q.clone()])), Some(ID[1]));
        // 그 창이 도구를 안 불러 A가 설명되지 않으면 묻는다 (고른 B가 먼저)
        assert_eq!(ask_ids(&resolve_codex(&f.sessions, &p, &[])), [(ID[1].into(), true), (ID[0].into(), false)]);
        // Q가 C에서 도구를 부른 뒤 /new D로 옮겼다: Q의 지금 대화는 D라 이 창이 이어 쓴 C는 예외가 아니다 (재리뷰 #630)
        let g = Fake::new("q");
        g.add(day, ID[0], &iso(T0 + 1_000), "/p", Some("P.g1"), "p own", ("m", "e"), T0 + 2_000);
        g.add(day, ID[2], &iso(T0 + 3_000), "/p", Some("Q.g1"), "c", ("m", "e"), T0 + 30_000);
        g.add(day, ID[3], &iso(T0 + 8_000), "/p", Some("Q.g1"), "d", ("m", "e"), T0 + 9_000);
        let p = pane(Some("P.g1"), Some(T0), None, None);
        let q = pane(Some("Q.g1"), Some(T0), Some(ID[2]), Some(T0 + 4_000));
        assert_eq!(ask_ids(&resolve_codex(&g.sessions, &p, &[q])), [(ID[0].into(), true), (ID[2].into(), false)]);
    }

    #[test]
    fn codex_cases() {
        let day = "2026/12/10";
        // 새 창·근거 없음·기록 없음: 새로 시작. 같은 폴더에 그 뒤 기록이 있으면 묻기 (리뷰 R2)
        let f = Fake::new("fresh");
        let p = pane(Some("S.g1"), Some(T0 + 50_000), None, None);
        assert_eq!(resolve_codex(&f.sessions, &p, &[]), Resolve::Fresh);
        f.add(day, ID[0], &iso(T0 + 1_000), "/p", None, "before", ("m", "e"), T0 + 2_000);
        f.add(day, ID[1], &iso(T0 + 1_000), "/other", None, "elsewhere", ("m", "e"), T0 + 90_000);
        assert_eq!(resolve_codex(&f.sessions, &p, &[]), Resolve::Fresh, "그 전 기록·다른 폴더 기록은 상관없음");
        f.add(day, ID[2], &iso(T0 + 60_000), "/p", None, "outside ddak", ("m", "e"), T0 + 70_000);
        assert_eq!(ask_ids(&resolve_codex(&f.sessions, &p, &[])), [(ID[2].into(), false)]);
        // 옛 세대 표시 파일은 근거 A가 아니다: 같은 초에 만든 전환 전 파일 (리뷰 R3)
        let g = Fake::new("gen");
        g.add(day, ID[0], &iso(T0 + 1_100), "/p", Some("S.g1"), "old gen", ("m", "e"), T0 + 1_120);
        let p = pane(Some("S.g2"), Some(T0 + 1_150), None, None);
        assert_eq!(resolve_codex(&g.sessions, &p, &[]), Resolve::Fresh);
        g.add(day, ID[1], &iso(T0 + 1_300), "/p", Some("S.g2"), "new gen", ("m", "e"), T0 + 1_400);
        assert_eq!(resume_id(&resolve_codex(&g.sessions, &p, &[])), Some(ID[1]));
        // 예전 창 (표시 없음): cur만 있으면 그 파일. cur도 없으면 같은 폴더 기록 전부가 후보, 없으면 새로 시작
        let h = Fake::new("old");
        let old = pane(None, None, None, None);
        assert_eq!(resolve_codex(&h.sessions, &old, &[]), Resolve::Fresh);
        h.add("2026/11/15", ID[0], &iso(T0 - 30 * 86_400_000), "/p", None, "november", ("m", "e"), T0 - 30 * 86_400_000);
        assert_eq!(ask_ids(&resolve_codex(&h.sessions, &old, &[])), [(ID[0].into(), false)]);
        let with_cur = pane(None, None, Some(ID[0]), None);
        assert_eq!(resume_id(&resolve_codex(&h.sessions, &with_cur, &[])), Some(ID[0]));
        // 예전 날짜 폴더의 대화를 /resume해 이어 쓰면(수정 시각이 기준 뒤) 묻는다: 날짜 제한은 근거 A에만
        let p = pane(Some("S.g1"), Some(T0), None, None);
        h.touch(&h.sessions.join("2026/11/15").join(format!("rollout-2026-12-11T08-00-00-{}.jsonl", ID[0])), T0 + 5_000);
        assert_eq!(ask_ids(&resolve_codex(&h.sessions, &p, &[])), [(ID[0].into(), false)]);
        // 첫 사용자 메시지: 환경 안내는 건너뛴다
        let r = read_rollout(&h.sessions.join("2026/11/15").join(format!("rollout-2026-12-11T08-00-00-{}.jsonl", ID[0]))).unwrap().unwrap();
        assert_eq!(first_message(&r), "november");
        // 기록 폴더를 읽지 못하면 오류와 함께 묻기 (빈 목록과 다르다)
        assert_eq!(resolve_codex(&h.sessions.join("none"), &p, &[]), Resolve::Fresh, "기록 폴더가 없으면 기록 없음");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = Fake::new("locked");
            std::fs::create_dir_all(locked.sessions.join("2026")).unwrap();
            std::fs::set_permissions(locked.sessions.join("2026"), std::fs::Permissions::from_mode(0o000)).unwrap();
            let r = resolve_codex(&locked.sessions, &p, &[]);
            std::fs::set_permissions(locked.sessions.join("2026"), std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(matches!(r, Resolve::Ask { ref error, .. } if error.is_some()), "{r:?}");
        }
    }

    // 다른 창의 지금 대화는 그 창의 날짜 범위로 정한다 (코드 리뷰 R3): Q는 11월에 만들어 C에서 도구를 부른 뒤 /new D로 옮겼고,
    // P(12월)가 C를 /resume해 도구 없이 이어 썼다. Q의 지금 대화는 D라 C는 설명되지 않는 기록이다
    #[test]
    fn other_pane_uses_its_own_range() {
        let f = Fake::new("range");
        let nov = T0 - 30 * 86_400_000;
        f.add("2026/12/10", ID[0], &iso(T0 + 1_000), "/p", Some("P.g1"), "p own", ("m", "e"), T0 + 2_000);
        let c = f.add("2026/11/10", ID[1], &iso(nov), "/p", Some("Q.g1"), "c", ("m", "e"), nov + 1_000);
        f.add("2026/11/20", ID[2], &iso(nov + 10 * 86_400_000), "/p", Some("Q.g1"), "d", ("m", "e"), nov + 10 * 86_400_000 + 1_000);
        f.touch(&c, T0 + 5_000);
        let p = pane(Some("P.g1"), Some(T0), None, None);
        let q = pane(Some("Q.g1"), Some(nov - 1_000), Some(ID[1]), Some(nov + 500));
        assert_eq!(ask_ids(&resolve_codex(&f.sessions, &p, &[q])), [(ID[0].into(), true), (ID[1].into(), false)]);
    }

    // 깨진 기록(첫 줄이 session_meta가 아님)은 오류와 함께 묻는다 (코드 리뷰 R4). 빈 파일은 건너뛴다
    #[test]
    fn broken_record_asks() {
        let f = Fake::new("broken");
        let dir = f.sessions.join("2026/12/10");
        std::fs::create_dir_all(&dir).unwrap();
        let name = |id: &str| dir.join(format!("rollout-2026-12-11T08-00-00-{id}.jsonl"));
        std::fs::write(name(ID[0]), "").unwrap();
        let p = pane(Some("S.g1"), Some(T0), None, None);
        assert_eq!(resolve_codex(&f.sessions, &p, &[]), Resolve::Fresh, "빈 파일");
        std::fs::write(name(ID[1]), "{\"type\":\"sess\n{\"type\":\"response_item\"}\n").unwrap();
        let r = resolve_codex(&f.sessions, &p, &[]);
        assert!(matches!(r, Resolve::Ask { ref error, .. } if error.as_deref().is_some_and(|e| e.contains("broken codex record"))), "{r:?}");
    }

    #[test]
    fn codex_last_model() {
        let f = Fake::new("model");
        let path = f.add("2026/12/10", ID[0], &iso(T0), "/p", None, "x", ("gpt-6.1-sol", "high"), T0);
        // 화면의 /model 뒤 메시지 없이 끝냄: thread_settings_applied에만 남는다
        let settings = serde_json::json!({ "type": "event_msg", "payload": { "type": "thread_settings_applied", "thread_settings": { "model": "gpt-6-luna", "reasoning_effort": "medium" } } });
        let mut f2 = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(f2, "{settings}").unwrap();
        assert_eq!(codex_model(&path).unwrap(), Model { model: Some("gpt-6-luna".into()), effort: Some("medium".into()) });
        let turn = serde_json::json!({ "type": "turn_context", "payload": { "model": "gpt-6-sol", "effort": null } });
        writeln!(f2, "{turn}").unwrap();
        assert_eq!(codex_model(&path).unwrap(), Model { model: Some("gpt-6-sol".into()), effort: Some("medium".into()) });
        assert_eq!(rollout_id("rollout-2026-12-11T08-00-00-01a26240-0000-7000-8000-000000000001.jsonl"), Some(ID[0]));
        assert_eq!(rollout_id("rollout-x.jsonl"), None);
    }
}
