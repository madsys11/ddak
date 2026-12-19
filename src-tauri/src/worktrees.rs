// 작업그룹 추가: 프로젝트의 저장소마다 git worktree를 만들어 한 폴더로 묶는다 (docs/spec.md "작업그룹 · worktree 설계").
//
//   ~/.ddak/worktrees/<프로젝트 이름>-<경로 해시>/<그룹>-<번호>/
//      ├─ server/  ← server 저장소의 worktree (브랜치 ddak/<그룹>-<번호>, 원본의 현재 HEAD에서)
//      └─ notes.md ← 저장소가 아닌 항목은 원본으로 가는 심볼릭 링크 (그룹끼리 공유)
//
// 프로젝트 폴더 자체가 저장소면 그 폴더 전체를 worktree 하나로 만든다.
// 중간에 실패하면 이미 만든 worktree·브랜치·폴더를 지우고 실패를 돌려준다.

use crate::fs::{code_err, git_kind, CodeError};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use crate::pty::Ptys;
use tauri::{AppHandle, Manager};

// ~/.ddak. DDAK_HOME이 있으면 그 폴더 (자체 테스트가 사용자 폴더를 건드리지 않게).
fn ddak_home() -> Result<PathBuf, CodeError> {
    if let Some(dir) = std::env::var_os("DDAK_HOME") {
        return Ok(PathBuf::from(dir));
    }
    if std::env::var_os("DDAK_SELFTEST").is_some() {
        return Err(code_err("io", "자체 테스트에는 DDAK_HOME이 필요하다"));
    }
    let home = crate::platform::home().ok_or_else(|| code_err("io", "HOME 없음"))?;
    Ok(home.join(".ddak"))
}

// 이름이 같은 프로젝트가 둘 있어도 섞이지 않게 경로 해시를 붙인다 (FNV-1a, 실행마다 같은 값).
pub fn project_slug(root: &Path) -> String {
    let mut h: u32 = 0x811c9dc5;
    for b in root.as_os_str().as_encoded_bytes() {
        h = (h ^ *b as u32).wrapping_mul(0x01000193);
    }
    let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{}-{:06x}", branch_safe(&name), h & 0xffffff)
}

// 브랜치·폴더 이름으로 쓸 수 있게 바꾼다 (영문·숫자·._- 만, 앞의 .·- 제거).
// git이 거부하는 ".."와 끝의 "."·".lock"도 없앤다 (git check-ref-format. 리뷰 지적 4: 항목 z.lock).
fn branch_safe(s: &str) -> String {
    let mapped: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '-' }).collect();
    let mut t = mapped.trim_start_matches(['.', '-']).replace("..", "-");
    while let Some(rest) = t.strip_suffix(".lock").or_else(|| t.strip_suffix('.')) {
        t = rest.to_string();
    }
    if t.is_empty() { "group".into() } else { t }
}

// 테스트에서만 git 대신 감싼 스크립트를 쓸 수 있다 (명령 사이에 다른 프로세스의 동작을 끼워 넣기 위해).
// 환경 변수(PATH)를 바꾸면 병렬로 도는 다른 테스트에도 번지므로 스레드별로 둔다 (create는 테스트 스레드에서 돈다).
#[cfg(test)]
thread_local! {
    static TEST_GIT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn git_command() -> Command {
    #[cfg(test)]
    if let Some(program) = TEST_GIT.with(|g| g.borrow().clone()) {
        return Command::new(program);
    }
    crate::platform::background("git")
}

pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = git_command()
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

// git의 표준 출력 그대로 (앞뒤 공백·줄 끝을 자르지 않고 UTF-8로 바꾸지 않는다). -z 경로 목록용: 파일 이름 앞뒤의 공백도
// 이름이다 (재리뷰 R1: git()이 자른 탓에 " secret.local"을 "secret.local"로 보고 지나쳤다)
fn git_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = git_command().arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

// NUL로 나눈 경로 목록 (git -z). 유닉스는 바이트 그대로 경로로
fn nul_paths(out: &[u8]) -> Vec<PathBuf> {
    #[cfg(unix)]
    let path = |b: &[u8]| PathBuf::from(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b));
    #[cfg(not(unix))]
    let path = |b: &[u8]| PathBuf::from(String::from_utf8_lossy(b).into_owned());
    out.split(|b| *b == 0).filter(|p| !p.is_empty()).map(path).collect()
}

pub struct Repo {
    // 그룹 폴더 안의 이름 (프로젝트 자체가 저장소면 None = 그룹 폴더 자체)
    pub name: Option<String>,
    pub path: PathBuf,
}

// 프로젝트의 저장소와 그 밖의 항목 이름. root는 실제 경로(canonicalize). 프로젝트 폴더 자체가 저장소면 그것 하나.
pub fn project_repos(root: &Path) -> Result<(Vec<Repo>, Vec<String>), CodeError> {
    let mut repos = Vec::new();
    let mut others = Vec::new();
    if git_kind(root).is_some() {
        repos.push(Repo { name: None, path: root.to_path_buf() });
        return Ok((repos, others));
    }
    let mut entries: Vec<_> = std::fs::read_dir(root).map_err(|e| code_err("io", e))?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        if name == ".DS_Store" {
            continue;
        }
        let path = e.path();
        if std::fs::metadata(&path).is_ok_and(|m| m.is_dir()) && git_kind(&path).is_some() {
            repos.push(Repo { name: Some(name), path });
        } else {
            others.push(name);
        }
    }
    Ok((repos, others))
}

// 작업그룹에 만들 것 (group_repos)
pub struct Layout {
    pub repos: Vec<Repo>,
    // 원본으로 링크할 저장소 아닌 항목
    pub others: Vec<String>,
    // 같은 저장소의 다른 checkout이 있어 만들지 않은 항목 이름 (기록에 적어 준비가 그 안의 항목을 건너뛴다, prepare.rs)
    pub left_out: Vec<String>,
}

// 주 checkout인지: 그 폴더의 git dir이 common dir과 같다 (보조 worktree는 <common>/worktrees/<이름>). 별도 git 폴더
// (--separate-git-dir)·서브모듈(.git/modules/<이름>)도 git이 알려 주는 대로 본다 (리뷰 R1: .git 모양으로 보면 그런 저장소의
// 보조 worktree도 주 checkout으로 보였다). 읽지 못하면 아님. 경로마다 따로 읽어 바이트 그대로 비교한다 (리뷰 R3: 한 번에 두 경로를
// 받아 줄로 나누면 경로 안의 줄바꿈에서 잘렸다. git은 경로를 이스케이프하지 않고 찍고 끝에 줄바꿈 하나를 붙인다)
fn is_main_checkout(dir: &Path) -> bool {
    let path = |arg: &str| git_bytes(dir, &["rev-parse", "--path-format=absolute", arg]).map(|mut out| {
        if out.last() == Some(&b'\n') {
            out.pop();
        }
        out
    });
    matches!((path("--git-dir"), path("--git-common-dir")), (Ok(a), Ok(b)) if a == b)
}

// 작업그룹에 만들 저장소 (docs/group-cleanup-plan.md 1단계, 사용자 결정 2026-12-19): project_repos에서 같은 저장소(git common
// dir)의 checkout이 여럿이면 하나만 둔다. 주 checkout(is_main_checkout)이 있으면 그것, 없으면 (다른 곳 저장소의 worktree만
// 있음) 이름순 첫째. 빠진 보조 worktree는 그룹 폴더에 만들지도 링크하지도 않는다 (링크하면 여러 그룹이 같은 원본 checkout을
// 고친다). common dir을 읽지 못하면 묶지 않고 그대로 둔다. 이 목록은 작업그룹 만들기·다시 쓰기·준비 창 후보만 쓴다 (Git Graph의
// 저장소 고르기와 기록 없는 옛 그룹의 짐작은 project_repos 그대로)
pub fn group_repos(root: &Path) -> Result<Layout, CodeError> {
    let (repos, others) = project_repos(root)?;
    let commons: Vec<Option<String>> = repos.iter().map(|r| git(&r.path, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok()).collect();
    let mains: Vec<bool> = repos.iter().map(|r| is_main_checkout(&r.path)).collect();
    let keep: Vec<bool> = (0..repos.len())
        .map(|i| {
            let Some(common) = &commons[i] else { return true };
            let same: Vec<usize> = (0..repos.len()).filter(|j| commons[*j].as_ref() == Some(common)).collect();
            // 이름순으로 들어 있다 (project_repos). 주 checkout이 있으면 그것, 없으면 첫째
            let main = same.iter().copied().find(|j| mains[*j]).unwrap_or(same[0]);
            main == i
        })
        .collect();
    let mut kept = Vec::new();
    let mut left_out = Vec::new();
    for (r, k) in repos.into_iter().zip(keep) {
        if k {
            kept.push(r);
        } else if let Some(name) = r.name {
            left_out.push(name);
        }
    }
    Ok(Layout { repos: kept, others, left_out })
}

// 준비(prepare.rs)가 볼 것: 이 작업그룹을 만들 때 같은 저장소라 빼고 만든 항목 이름. 기록이 없거나 읽지 못하면 빈 목록
// (그러면 준비는 빠진 폴더를 건너뛰지 않고 전처럼 실패로 알린다)
pub fn left_out_of(group: &Path) -> Vec<String> {
    let (Some(base), Some(name)) = (group.parent(), group.file_name()) else { return Vec::new() };
    std::fs::read(record_path(base, &name.to_string_lossy()))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok())
        .map(|r| r.left_out)
        .unwrap_or_default()
}

#[derive(Debug, serde::Serialize)]
pub struct Created {
    name: String,
    path: String,
    // 준비 창에서 돌릴 명령 (setup.rs: 복제 + 준비 스크립트). 할 준비가 없으면 None
    setup: Option<Vec<String>>,
    // 이 폴더를 탭에 넘긴 표시의 세대 번호 (Claims). 프론트는 그 탭이 없어질 때 이 번호로 푼다 (group_release)
    claim: Option<u64>,
}

// 저장소 하나에 만들 것: 원본 저장소, worktree 폴더, 브랜치
type Step = (PathBuf, PathBuf, String);

// 만든 것을 기억했다가 실패하면 거꾸로 지운다. 우리가 만든 것만 들어 있어야 한다.
struct Undo {
    // (원본 저장소, worktree 폴더): 그룹 폴더(dir) 안이라 우리 것
    worktrees: Vec<(PathBuf, PathBuf)>,
    // (원본 저장소, 브랜치, 만든 커밋): 없을 때만 만들기에 성공한 것
    branches: Vec<(PathBuf, String, String)>,
    dir: PathBuf,
}
impl Undo {
    fn run(self) {
        for (repo, target) in self.worktrees.into_iter().rev() {
            let _ = git(&repo, &["worktree", "remove", "--force", &target.to_string_lossy()]);
        }
        // 아직 우리가 만든 커밋을 가리킬 때만 지운다 (update-ref -d의 oldvalue 확인)
        for (repo, branch, sha) in self.branches.into_iter().rev() {
            let _ = git(&repo, &["update-ref", "-d", &format!("refs/heads/{branch}"), &sha]);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn branch_exists(repo: &Path, branch: &str) -> bool {
    git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok()
}

// 저장소마다 만들 worktree 폴더와 브랜치. 같은 저장소(git common dir)의 worktree가 프로젝트에 둘 있으면
// (server와 그 worktree인 web 등) 같은 브랜치를 두 번 만들 수 없어서 두 번째부터 항목 이름을 붙인다.
// 항목 이름을 바꾼 결과가 겹치면 (한글 이름 둘 → 둘 다 group) 번호를 더 붙인다 (리뷰 지적 4).
fn plan(repos: &[Repo], commons: &[String], dest: &Path, name: &str) -> Vec<Step> {
    let mut used: Vec<(&str, String)> = Vec::new();
    let mut steps = Vec::new();
    for (repo, common) in repos.iter().zip(commons) {
        let target = repo.name.as_ref().map_or(dest.to_path_buf(), |n| dest.join(n));
        let base = if used.iter().any(|(c, _)| *c == common.as_str()) {
            format!("ddak/{name}-{}", branch_safe(repo.name.as_deref().unwrap_or("repo")))
        } else {
            format!("ddak/{name}")
        };
        let mut branch = base.clone();
        let mut k = 2;
        while used.iter().any(|(c, b)| *c == common.as_str() && *b == branch) {
            branch = format!("{base}-{k}");
            k += 1;
        }
        used.push((common, branch.clone()));
        steps.push((repo.path.clone(), target, branch));
    }
    steps
}

// home: ~/.ddak (테스트는 임시 폴더). in_use: 그 작업그룹 폴더를 지금 쓰는지 (프론트의 탭, ddak 터미널. 남은 것을 다시 쓸 때)
// taken: 다른 탭이 쓰는 작업그룹 이름 (그 이름의 폴더는 다시 쓰지도 새로 만들지도 않는다, group_create)
// 시험용: 끝내는 중인 폴더 없이 (앱은 create_claimed)
#[cfg(test)]
fn create(home: &Path, project: &str, prefix: &str, in_use: &dyn Fn(&Path) -> bool, taken: &[String]) -> Result<Created, CodeError> {
    create_with(home, project, prefix, in_use, taken, &|_| false)
}

// ending: 그 번호의 폴더를 지금 끝내는 중인지 (남은 작업그룹 정리 등). 폴더가 이미 지워졌어도 (끝내기가 지운 뒤 잠금을 놓기 전)
// 그 번호는 쓰지 않는다 (리뷰 R5: 폴더가 없으면 끝내는 중인지 보지 않고 같은 번호를 새로 만들었다)
fn create_with(home: &Path, project: &str, prefix: &str, in_use: &dyn Fn(&Path) -> bool, taken: &[String], ending: &dyn Fn(&Path) -> bool) -> Result<Created, CodeError> {
    let root = crate::platform::canonical(project).map_err(|e| code_err("io", e))?;
    let base = home.join("worktrees").join(project_slug(&root));

    let layout = group_repos(&root)?;
    let (repos, others) = (&layout.repos, &layout.others);
    if repos.is_empty() {
        return Err(code_err("noRepos", root.to_string_lossy()));
    }

    let prefix = branch_safe(prefix);
    let commons: Vec<String> = repos.iter().map(|r| git(&r.path, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).unwrap_or_default()).collect();
    let busy = |d: &Path| in_use(d) || d.file_name().is_some_and(|n| taken.iter().any(|t| n == t.as_str()));
    // 이름: <그룹>-<번호>. 1번부터 보고 처음 쓸 수 있는 번호 (사용자 결정 2026-12-13: 1·2를 쓰다 둘 다 지우면 1, 2만 지우면 2.
    // 남은 높은 번호를 먼저 다시 쓰면 첫 그룹이 2번이 되었다). 그 번호의 폴더가 남아 있으면 다시 쓸 수 있을 때 다시 쓰고(reuse_one),
    // 쓰는 중이거나 잃을 것이 있으면 다음 번호. 폴더가 없으면 실제로 만들 브랜치도 (항목 이름이 붙은 것까지) 없을 때 새로 (리뷰 지적 3)
    let mut chosen = None;
    for n in 1..1000 {
        let name = format!("{prefix}-{n}");
        if taken.iter().any(|t| *t == name) {
            continue;
        }
        let dest = base.join(&name);
        if ending(&dest) {
            continue;
        }
        if dest.symlink_metadata().is_ok() {
            if let Some(made) = reuse_one(&base, &root, &name, &layout, &commons, &busy) {
                return Ok(made);
            }
            continue;
        }
        if plan(&repos, &commons, &dest, &name).iter().all(|(repo, _, b)| !branch_exists(repo, b)) {
            chosen = Some(name);
            break;
        }
    }
    let name = chosen.ok_or_else(|| code_err("io", "이름을 정하지 못함"))?;
    let dest = base.join(&name);
    std::fs::create_dir_all(&base).map_err(|e| code_err("io", e))?;
    std::fs::create_dir(&dest).map_err(|e| code_err("io", e))?;

    let mut undo = Undo { worktrees: Vec::new(), branches: Vec::new(), dir: dest.clone() };
    for (repo, target, branch) in plan(&repos, &commons, &dest, &name) {
        // 오류에 쓸 항목 이름 (그룹 폴더 자체가 worktree면 프로젝트 경로)
        let label = if target == dest { root.to_string_lossy() } else { target.file_name().unwrap_or_default().to_string_lossy() };
        let fail = |undo: Undo, e: String| {
            undo.run();
            Err(code_err("git", format!("{label}: {e}")))
        };
        // 브랜치는 worktree와 따로, 없을 때만 만든다: update-ref의 oldvalue ""는 ref를 잠근 채 없음을 확인한다.
        // 이름을 정한 뒤 다른 프로세스가 같은 브랜치를 만들었으면 여기서 실패하고 그 브랜치는 건드리지 않는다
        // (리뷰 후속 P1: 확인 → worktree add -b 사이에 생긴 외부 브랜치를 정리하며 지웠다).
        let sha = match git(&repo, &["rev-parse", "--verify", "HEAD^{commit}"]) {
            Ok(sha) => sha,
            Err(e) => return fail(undo, e),
        };
        if let Err(e) = git(&repo, &["update-ref", "-m", "ddak: work group", &format!("refs/heads/{branch}"), &sha, ""]) {
            return fail(undo, e);
        }
        undo.branches.push((repo.clone(), branch.clone(), sha));
        // 실패한 명령도 worktree 등록을 남길 수 있어서 (post-checkout 훅 실패. 리뷰 지적 1) 명령 전에 기록한다.
        // 그룹 폴더 자체가 worktree가 되는 경우 git은 빈 폴더만 받는다 (방금 만든 빈 폴더라 그대로 된다)
        undo.worktrees.push((repo.clone(), target.clone()));
        if let Err(e) = git(&repo, &["worktree", "add", &target.to_string_lossy(), &branch]) {
            return fail(undo, e);
        }
    }
    for other in others {
        if let Err(e) = crate::platform::symlink(&root.join(other), &dest.join(other)) {
            undo.run();
            if crate::platform::link_privilege_missing(&e) {
                return Err(code_err("linkPrivilege", other));
            }
            return Err(code_err("io", format!("{other}: {e}")));
        }
    }
    // 만든 것을 적어 둔다: 끝낼 때 우리가 만든 브랜치만 지우기 위해 (worktree 안에서 사용자가 다른 브랜치로 바꿨을 수 있다)
    let made = undo.branches.iter().zip(&undo.worktrees).map(|((repo, branch, sha), (_, worktree))| Made {
        repo: repo.clone(),
        worktree: worktree.clone(),
        branch: branch.clone(),
        start: sha.clone(),
    });
    if let Err(e) = write_record(&record_path(&base, &name), &Record { repos: made.collect(), left_out: layout.left_out.clone(), keeps: Vec::new() }) {
        undo.run();
        return Err(e);
    }
    // 같은 이름의 예전 그룹이 남긴 보관 목록은 이 새 그룹의 것이 아니다
    let _ = std::fs::remove_file(archived_path(&base, &name));
    Ok(Created { name, path: dest.to_string_lossy().into_owned(), setup: None, claim: None })
}

// 남은 작업그룹 다시 쓰기 (사용자 결정 2026-10-29): 탭을 닫으면 작업그룹 폴더·브랜치는 남아서, 새 작업그룹이 늘 다음 번호를
// 만들었다. 그 번호의 남은 폴더(<그룹>-<번호>)가 잃을 것도 모르는 것도 없으면 원본의 지금 커밋으로 앞으로 감아(merge --ff-only)
// 새것처럼 쓴다. 쓸 수 없으면 None (create가 다음 번호를 본다. 번호는 create가 1번부터 고른다, 2026-12-13).
// 다시 쓰는 조건:
// - 지금 쓰지 않음 (in_use: 프론트의 탭이나 ddak 터미널, 닫는 중 포함)
// - 만들 때 적은 기록이 있고, 기록의 (저장소, worktree, 브랜치)가 지금 프로젝트로 새로 만들 것과 같음 (저장소를 더하거나 뺐으면 아님)
// - 끝내기와 같은 상태 검사(status_of)에서 막힐 것이 없음: 모르는 항목, worktree 아님, 커밋 안 한 변경(추적 안 하는 파일 포함),
//   어느 브랜치에도 없는 커밋. 그리고 빠진 worktree, 원본 HEAD에 병합 안 된 커밋도 없음
// - 각 worktree가 기록한 브랜치에 있고, 그 HEAD가 원본의 지금 HEAD의 조상 (앞으로 감기만 하면 됨)
// 원본의 저장소 아닌 항목 중 링크가 없는 것(나중에 생긴 메모 등)은 링크를 더한다. 확인하지 못하면(git 오류) 쓰지 않는다.
fn reuse_one(base: &Path, root: &Path, name: &str, layout: &Layout, commons: &[String], in_use: &dyn Fn(&Path) -> bool) -> Option<Created> {
    let (repos, others) = (&layout.repos, &layout.others);
    let name = name.to_string();
    {
        let dest = base.join(&name);
        if !dest.is_dir() || in_use(&dest) {
            return None;
        }
        let Ok((made, true)) = members(base, &name, root) else { return None };
        let mut planned: Vec<Step> = plan(repos, commons, &dest, &name);
        let mut recorded: Vec<Step> = made.iter().map(|m| (m.repo.clone(), m.worktree.clone(), m.branch.clone())).collect();
        planned.sort();
        recorded.sort();
        if planned != recorded {
            return None;
        }
        let Ok(now) = status_of(&dest, root, &made, true) else { return None };
        if now.blocked().is_some() || now.repos.iter().any(|r| r.missing || r.unmerged > 0) {
            return None;
        }
        let mut targets = Vec::new();
        for m in &made {
            let Ok(sha) = git(&m.repo, &["rev-parse", "--verify", "HEAD^{commit}"]) else { return None };
            let on_branch = git(&m.worktree, &["branch", "--show-current"]).is_ok_and(|b| b == m.branch);
            let Ok(head) = git(&m.worktree, &["rev-parse", "HEAD"]) else { return None };
            if !on_branch || git(&m.repo, &["merge-base", "--is-ancestor", &head, &sha]).is_err() {
                return None;
            }
            // 다른 checkout(다른 worktree)이 이 브랜치를 쓰면 옮기지 않는다: 그쪽의 HEAD와 인덱스가 어긋난다 (리뷰 R2)
            let Ok(own) = git(&m.worktree, &["rev-parse", "--absolute-git-dir"]) else { return None };
            if branch_in_use_except(&m.repo, &m.branch, Some(Path::new(&own))).unwrap_or(true) {
                return None;
            }
            // 앞으로 감으며 새로 생길 파일 자리에 이미 무엇이 있으면 (커밋 안 한 변경이 없으니 무시된 파일) 덮어쓰므로 쓰지 않는다
            // (리뷰 R1: git merge는 무시된 파일을 지켜 주지 않는다). 그 자리의 상위 경로가 폴더가 아닌 것으로 있어도 마찬가지
            let Ok(added) = git_bytes(&m.worktree, &["diff", "--name-only", "--no-renames", "--diff-filter=A", "-z", &head, &sha]) else { return None };
            for path in nul_paths(&added) {
                let at = m.worktree.join(path);
                let blocked = at.symlink_metadata().is_ok()
                    || at.ancestors().skip(1).take_while(|a| *a != m.worktree).any(|a| a.symlink_metadata().is_ok_and(|meta| !meta.is_dir()));
                if blocked {
                    return None;
                }
            }
            targets.push(sha);
        }
        // 설치·복제 성공 기록은 지운다: 앞으로 감은 코드의 lockfile에 맞게 준비가 다시 설치한다 (리뷰 R3)
        if crate::prepare::forget_installs(base, &dest).is_err() {
            return None;
        }
        // 확인을 마친 뒤에만 바꾼다. 앞으로 감기만 하고, 무시된 파일을 덮게 되면 git도 멈춘다 (--no-overwrite-ignore: 위 검사가
        // 놓친 경우의 두 번째 막이). 중간에 실패해도 잃는 것은 없다 (남은 것은 다음에 다시 본다)
        for (m, sha) in made.iter().zip(&targets) {
            if git(&m.worktree, &["merge", "--ff-only", "--no-overwrite-ignore", "--quiet", sha]).is_err() {
                return None;
            }
        }
        for other in others {
            let link = dest.join(other);
            if link.symlink_metadata().is_err() && crate::platform::symlink(&root.join(other), &link).is_err() {
                return None;
            }
        }
        let record = Record { repos: made.iter().zip(&targets).map(|(m, sha)| Made { start: sha.clone(), ..m.clone() }).collect(), left_out: layout.left_out.clone(), keeps: Vec::new() };
        let _ = write_record(&record_path(base, &name), &record);
        let _ = std::fs::remove_file(archived_path(base, &name));
        Some(Created { name, path: dest.to_string_lossy().into_owned(), setup: None, claim: None })
    }
}

// 작업그룹을 만들 때 적는 기록 (작업그룹 폴더들이 든 ddak 폴더의 .ddak-group-<이름>.json)
#[derive(serde::Serialize, serde::Deserialize)]
struct Record {
    repos: Vec<Made>,
    // 같은 저장소라 빼고 만든 항목 이름 (group_repos. 이 필드가 생기기 전의 기록은 빈 목록)
    #[serde(default)]
    left_out: Vec<String>,
    // 끝내기 창의 "브랜치 만들기"로 만든 브랜치 (group_keep_branch). 끝낼 때 남긴 목록에 보인다
    #[serde(default)]
    keeps: Vec<KeepRec>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct KeepRec {
    label: String,
    repo: PathBuf,
    branch: String,
}

// 보관하고 끝내기로 보관한 폴더 목록 (ddak 폴더의 .ddak-archived-<이름>.json). 만든 기록(.ddak-group-…)과 따로 둔다: 기록이 없는
// 옛 그룹도 적을 수 있어야 하고 (리뷰 R2 재리뷰), 만든 기록이 생기면 "기록 없음 → 브랜치를 지우지 않음" 보호가 바뀐다.
// 버리기 전에 적어, 그 뒤 끝내기가 실패해도 다시 끝낼 때 알린다. 끝내면 지운다
fn archived_path(base: &Path, name: &str) -> PathBuf {
    base.join(format!(".ddak-archived-{name}.json"))
}

fn read_archived(base: &Path, name: &str) -> Vec<String> {
    std::fs::read(archived_path(base, name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_archived(base: &Path, name: &str, list: &[String]) -> Result<(), CodeError> {
    let path = archived_path(base, name);
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(list).map_err(|e| code_err("io", e))?;
    std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, &path)).map_err(|e| code_err("io", e))
}

fn read_record(base: &Path, name: &str) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(record_path(base, name)).ok()?).ok()
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Made {
    // 원본 저장소, 그 worktree, 우리가 만든 브랜치, 시작 커밋
    repo: PathBuf,
    worktree: PathBuf,
    branch: String,
    start: String,
}

fn record_path(base: &Path, name: &str) -> PathBuf {
    base.join(format!(".ddak-group-{name}.json"))
}

fn write_record(path: &Path, record: &Record) -> Result<(), CodeError> {
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(record).map_err(|e| code_err("io", e))?;
    std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, path)).map_err(|e| code_err("io", e))
}

// 작업그룹 끝내기 (docs/spec.md "그룹 끝내기"). 병합·PR은 사용자(또는 에이전트)가 하고, 여기서는 상태를 보여 주고 정리한다.
// 지우는 기능이라 아는 것만 지우고, 모르거나 덜 된 것이 있으면 아무것도 지우지 않고 멈춘다 (리뷰 P1 세 건, 후속 P1 두 건·P2).
// - 커밋하지 않은 변경(추적 안 하는 파일 포함, 무시된 파일 제외)이 있으면 끝내지 않는다. git worktree remove도 강제 없이
//   부르므로 확인 뒤에 생긴 변경도 git이 거부한다 (2026-10-24 실험: 무시된 node_modules만 있으면 지우고, 추적 안 하는 파일이나
//   고친 파일이 있으면 거부).
// - worktree의 실제 HEAD에서 어느 브랜치에도, 원본 HEAD에도 없는 커밋(detached HEAD에서 만든 것 등)이 있으면 끝내지 않는다
//   (worktree를 지우면 닿을 수 없게 되고 GC로 사라진다).
// - 작업그룹 폴더에 끝낼 worktree와 우리가 만든 링크(원본의 같은 이름 항목을 가리킴) 말고 다른 것이 있거나, worktree 자리에
//   폴더는 있는데 worktree가 아니면 (.git이 없음) 끝내지 않는다. 마지막에는 그 링크만 지우고 빈 폴더만 지운다.
// - 확인을 못 하면(git 오류) 0으로 보지 않고 멈춘다. 확인한 뒤 세션이 커밋하지 않게, 이 폴더를 잠그고 세션을 끝낸 뒤
//   다시 확인하고 지운다 (end).
// - 브랜치는 만들 때 적은 것만, 지금 커밋이 원본 HEAD에 있고 쓰는 곳(worktree HEAD·rebase·bisect)이 없을 때 그 커밋일
//   때만 지운다 (branch_in_use, update-ref -d의 기대값). 쓰는지 확인하지 못하면 남긴다. 지우지 못한 것은 남기고 알린다. 기록이 없는 작업그룹(이전 버전)의
//   브랜치는 모두 남긴다.

#[derive(serde::Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    // 작업그룹 폴더 안의 이름 (프로젝트 자체가 저장소면 "")
    label: String,
    branch: Option<String>,
    // 원본의 지금 HEAD에 없는 커밋 수 (병합 안 됨, 기록한 브랜치 기준)
    unmerged: u32,
    // worktree HEAD에서 어느 브랜치에도·원본 HEAD에도 없는 커밋 수 (끝내면 잃는다)
    unsaved: u32,
    // 커밋하지 않은 변경 (git status --porcelain 줄 수)
    changes: u32,
    // worktree 자리가 아예 없음 (이미 지움)
    missing: bool,
    // 자리는 있는데 worktree가 아님 (.git이 없음)
    incomplete: bool,
    // 상태를 확인하지 못한 git 오류 (끝내지 않는다. 위의 수는 0)
    error: Option<String>,
}

#[derive(serde::Serialize, Debug)]
pub struct GroupStatus {
    repos: Vec<RepoStatus>,
    // 만들 때 적은 기록이 있는지 (없으면 브랜치를 지우지 않는다)
    recorded: bool,
    // 작업그룹 폴더에 있는 모르는 항목 (끝내지 않는다)
    unknown: Vec<String>,
}

impl GroupStatus {
    fn blocked(&self) -> Option<(&'static str, String)> {
        self.blocked_unless(false)
    }

    // allow_dirty: 커밋 안 한 변경은 막지 않는다 (보관하고 끝내기가 보관한 뒤 버린다. docs/group-cleanup-plan.md 2단계)
    fn blocked_unless(&self, allow_dirty: bool) -> Option<(&'static str, String)> {
        let names = |f: fn(&RepoStatus) -> bool| self.repos.iter().filter(|r| f(r)).map(|r| r.label.clone()).collect::<Vec<_>>().join(", ");
        if !self.unknown.is_empty() {
            return Some(("unknown", self.unknown.join(", ")));
        }
        // 확인하지 못한 저장소는 git 오류 문구까지 알린다 (이름만으로는 무엇이 막는지 모른다)
        if let Some(r) = self.repos.iter().find(|r| r.error.is_some()) {
            return Some(("git", format!("{}: {}", r.label, r.error.as_deref().unwrap_or_default())));
        }
        for (code, f) in [("incomplete", (|r: &RepoStatus| r.incomplete) as fn(&RepoStatus) -> bool), ("dirty", |r| r.changes > 0), ("unsaved", |r| r.unsaved > 0)] {
            if allow_dirty && code == "dirty" {
                continue;
            }
            let list = names(f);
            if self.repos.iter().any(f) {
                return Some((code, list));
            }
        }
        None
    }
}

// 작업그룹 폴더가 이 프로젝트의 ddak 폴더 바로 아래 것인지 확인하고 (ddak 폴더, 이름, 원본 폴더)
fn locate(home: &Path, project: &str, group: &str) -> Result<(PathBuf, String, PathBuf), CodeError> {
    let root = crate::platform::canonical(project).map_err(|e| code_err("io", e))?;
    let base = home.join("worktrees").join(project_slug(&root));
    let group = Path::new(group);
    let name = group.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let real_base = crate::platform::canonical(&base).map_err(|e| code_err("io", e))?;
    let real_parent = group.parent().and_then(|p| crate::platform::canonical(p).ok());
    if name.is_empty() || name.starts_with('.') || real_parent.as_deref() != Some(real_base.as_path()) {
        return Err(code_err("io", format!("{}: not a work group of this project", group.display())));
    }
    Ok((base, name, root))
}

// 끝낼 저장소들: 기록이 있으면 그것, 없으면 지금 프로젝트 모양으로 짐작한다 (브랜치는 worktree의 지금 브랜치).
// 짐작에서 빠진 worktree(원본에서 연결을 끊은 저장소 등)는 모르는 항목으로 걸린다.
fn members(base: &Path, name: &str, root: &Path) -> Result<(Vec<Made>, bool), CodeError> {
    if let Ok(bytes) = std::fs::read(record_path(base, name)) {
        let record: Record = serde_json::from_slice(&bytes).map_err(|e| code_err("io", e))?;
        return Ok((record.repos, true));
    }
    let dest = base.join(name);
    let (repos, _) = project_repos(root)?;
    let made = repos.into_iter().map(|r| {
        let worktree = r.name.as_ref().map_or(dest.clone(), |n| dest.join(n));
        let branch = git(&worktree, &["branch", "--show-current"]).unwrap_or_default();
        Made { repo: r.path, worktree, branch, start: String::new() }
    });
    Ok((made.collect(), false))
}

// 작업그룹 폴더 안에서 우리가 만든 링크: 원본의 같은 이름 항목을 가리키는 심볼릭 링크
fn our_link(path: &Path, root: &Path) -> bool {
    let name = path.file_name().unwrap_or_default();
    path.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) && std::fs::read_link(path).is_ok_and(|t| t == root.join(name))
}

// 원본 저장소에서 git을 돌릴 폴더. 기록한 원본 폴더가 없으면 (프로젝트 폴더의 보조 worktree를 사용자가 지우거나 옮김) 그룹
// worktree가 속한 저장소의 주 checkout으로 본다 (사용자 리포트 2026-12-19: 원본 폴더가 없어 끝내기 점검이 통째로 멈췄다).
// 원본 HEAD(병합 판단 기준)는 그때 주 checkout의 HEAD다. 찾지 못하면 기록한 경로를 그대로 둔다 (git이 그 오류를 낸다).
fn source_dir(m: &Made) -> PathBuf {
    if m.repo.is_dir() {
        return m.repo.clone();
    }
    // -z: 필드를 NUL로 나눠 경로를 그대로 받는다 (경로에 줄바꿈이 있어도 자르지 않는다. 리뷰 R1). 묶음은 빈 필드로 끝난다
    let main = git_bytes(&m.worktree, &["worktree", "list", "--porcelain", "-z"]).ok().and_then(|out| {
        // 첫 묶음이 주 checkout. 맨 저장소(bare)면 HEAD를 볼 checkout이 없다
        let first: Vec<&[u8]> = out.split(|b| *b == 0).take_while(|f| !f.is_empty()).collect();
        let path = first.first()?.strip_prefix(b"worktree ")?;
        (!first.contains(&&b"bare"[..])).then(|| nul_paths(path).pop()).flatten()
    });
    main.filter(|p| p.is_dir()).unwrap_or_else(|| m.repo.clone())
}

// 상태·HEAD·커밋 수를 확인하지 못하면 0(안전)으로 보지 않는다 (리뷰 P1: 원본 HEAD가 아직 커밋이 없는 브랜치면 커밋 수
// 검사가 실패했는데 0으로 보고 worktree를 지웠다). 그 저장소 줄에 오류(error)로 남기고 끝내기를 막는다. 다른 저장소의 상태는
// 계속 본다 (사용자 리포트 2026-12-19: 한 저장소의 오류가 점검 전체를 멈춰 다른 막는 항목이 가려졌다).
fn status_of(dest: &Path, root: &Path, made: &[Made], recorded: bool) -> Result<GroupStatus, CodeError> {
    let mut repos = Vec::new();
    for m in made {
        let label = m.worktree.strip_prefix(dest).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let branch = (!m.branch.is_empty()).then(|| m.branch.clone());
        let exists = m.worktree.symlink_metadata().is_ok();
        let worktree = exists && m.worktree.join(".git").is_file() && git(&m.worktree, &["rev-parse", "--is-inside-work-tree"]).is_ok();
        let repo = source_dir(m);
        let counts = || -> Result<(u32, u32, u32), String> {
            let count = |dir: &Path, args: &[&str]| git(dir, args).and_then(|n| n.parse::<u32>().map_err(|e| e.to_string()));
            let changes = if worktree { git(&m.worktree, &["status", "--porcelain"])?.lines().count() as u32 } else { 0 };
            // 기록한 브랜치를 사용자가 지웠으면 지울 것도 셀 것도 없다
            let branch_ref = format!("refs/heads/{}", m.branch);
            let has_branch = !m.branch.is_empty() && git(&repo, &["rev-parse", "--verify", "--quiet", &branch_ref]).is_ok();
            let unmerged = if has_branch { count(&repo, &["rev-list", "--count", &format!("HEAD..{branch_ref}")])? } else { 0 };
            let unsaved = if worktree {
                let head = git(&m.worktree, &["rev-parse", "HEAD"])?;
                count(&repo, &["rev-list", "--count", &head, "--not", "--branches", "HEAD"])?
            } else {
                0
            };
            Ok((changes, unmerged, unsaved))
        };
        let (changes, unmerged, unsaved, error) = match counts() {
            Ok((c, m, u)) => (c, m, u, None),
            Err(e) => (0, 0, 0, Some(e)),
        };
        repos.push(RepoStatus { label, branch, unmerged, unsaved, changes, missing: !exists, incomplete: exists && !worktree, error });
    }
    // 프로젝트 자체가 저장소면 작업그룹 폴더가 곧 worktree라 git status가 본다
    let mut unknown = Vec::new();
    if !made.iter().any(|m| m.worktree == dest) {
        if let Ok(entries) = std::fs::read_dir(dest) {
            for e in entries.flatten() {
                let path = e.path();
                let known = made.iter().any(|m| m.worktree == path) || our_link(&path, root) || e.file_name() == ".DS_Store";
                if !known {
                    unknown.push(e.file_name().to_string_lossy().into_owned());
                }
            }
        }
    }
    unknown.sort();
    Ok(GroupStatus { repos, recorded, unknown })
}

// lead의 group_status (orch.rs, docs/group-cleanup-plan.md 4단계): 끝내기와 같은 점검을 글로. 저장소마다 브랜치·커밋 안 한 변경·
// 브랜치에 없는 커밋·원본에 병합 안 된 커밋, 그리고 끝내기를 막는 것
pub fn status_report(project: &str, group: &str) -> Result<String, CodeError> {
    let st = status(&ddak_home()?, project, group)?;
    let mut lines = Vec::new();
    for r in &st.repos {
        let label = if r.label.is_empty() { "(project)" } else { r.label.as_str() };
        let state = if let Some(e) = &r.error {
            format!("could not check: {e}")
        } else if r.missing {
            "worktree already removed".into()
        } else if r.incomplete {
            "not a complete worktree (.git missing)".into()
        } else {
            format!("{} uncommitted changes, {} commits on no branch, {} commits not merged into the original", r.changes, r.unsaved, r.unmerged)
        };
        lines.push(format!("- {label} ({}): {state}", r.branch.as_deref().unwrap_or("no branch")));
    }
    if !st.unknown.is_empty() {
        lines.push(format!("Other items in the work group folder: {}", st.unknown.join(", ")));
    }
    if !st.recorded {
        lines.push("Made by an older version: ending keeps all its branches.".into());
    }
    lines.push(match st.blocked() {
        None => "Ending it is not blocked. Branches not merged into the original are kept.".into(),
        Some(("dirty", items)) => format!("Ending is blocked by uncommitted changes in: {items}. Commit them, or the user can archive and end from the ddak window."),
        Some(("unsaved", items)) => format!("Ending is blocked by commits on no branch in: {items}. Create a branch for them first."),
        Some(("unknown", items)) => format!("Ending is blocked by other items in the work group folder: {items}. Move or delete them first."),
        Some((code, items)) => format!("Ending is blocked ({code}): {items}"),
    });
    Ok(lines.join("\n"))
}

fn status(home: &Path, project: &str, group: &str) -> Result<GroupStatus, CodeError> {
    let (base, name, root) = locate(home, project, group)?;
    let (made, recorded) = members(&base, &name, &root)?;
    status_of(&base.join(&name), &root, &made, recorded)
}

// 브랜치를 쓰는 곳이 있는지: 어느 worktree(원본 포함)의 HEAD나 진행 중인 rebase(--update-refs 포함)·bisect가 그 브랜치를
// 가리키면 쓴다. git branch -d의 검사(branch.c branch_checked_out)와 같은 것을 직접 본다. git branch -d는 upstream이 있으면
// 원본 HEAD가 아니라 upstream 기준으로 병합을 판단해서 쓰지 않는다 (리뷰 P2). 파일이 없으면 그 상태가 아닌 것이고,
// 그 밖에 읽지 못하면 (권한 등) 쓰는지 모르므로 오류 (리뷰 후속 P2: 빈 내용으로 보고 지웠다).
fn branch_in_use(repo: &Path, branch: &str) -> Result<bool, CodeError> {
    branch_in_use_except(repo, branch, None)
}

// own: 이 worktree의 git 폴더는 HEAD만 보지 않는다 (다시 쓰는 작업그룹 자신은 그 브랜치에 있는 것이 맞다. 진행 중인
// rebase·bisect는 본다)
fn branch_in_use_except(repo: &Path, branch: &str, own: Option<&Path>) -> Result<bool, CodeError> {
    let common = git(repo, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).map_err(|e| code_err("git", e))?;
    let common = PathBuf::from(common);
    let io = |p: &Path, e: std::io::Error| code_err("io", format!("{}: {e}", p.display()));
    let mut dirs = vec![common.clone()];
    match std::fs::read_dir(common.join("worktrees")) {
        Ok(entries) => {
            for e in entries {
                dirs.push(e.map_err(|e| io(&common, e))?.path());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(io(&common, e)),
    }
    let read = |p: PathBuf| match std::fs::read_to_string(&p) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(io(&p, e)),
    };
    let full = format!("refs/heads/{branch}");
    let own = own.and_then(|p| crate::platform::canonical(p).ok());
    for d in dirs {
        let bisect = read(d.join("BISECT_START"))?;
        let is_own = own.is_some() && crate::platform::canonical(&d).ok() == own;
        let used = (!is_own && read(d.join("HEAD"))?.trim() == format!("ref: {full}"))
            || read(d.join("rebase-merge/head-name"))?.trim() == full
            || read(d.join("rebase-apply/head-name"))?.trim() == full
            || read(d.join("rebase-merge/update-refs"))?.lines().any(|l| l.trim() == full)
            || bisect.trim() == branch
            || bisect.trim() == full;
        if used {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Kept {
    label: String,
    branch: String,
    // "unmerged": 원본 HEAD에 병합 안 됨, "inUse": 다른 worktree에 체크아웃됨·rebase·bisect 중, "unchecked": 쓰는지
    // 확인하지 못함, "changed": 확인한 뒤 브랜치가 움직임, "noRecord": 기록 없음, "keep": 끝내기 창에서 만든 브랜치
    reason: &'static str,
}

#[derive(serde::Serialize, Debug)]
pub struct Ended {
    kept: Vec<Kept>,
    // 이 작업그룹에서 보관하고 끝내기로 보관한 폴더 (그 아래 저장소마다 폴더. 앞서 실패한 끝내기의 것 포함)
    archived: Vec<String>,
}

// 끝내기가 실패한 이유. stopped: 세션을 끝낸 뒤라 프론트가 다시 띄워야 한다.
#[derive(serde::Serialize, Debug)]
pub struct EndError {
    code: &'static str,
    detail: String,
    stopped: bool,
    // 이미 보관한 폴더 (보관하고 버린 뒤 끝내기가 실패해도 창이 알린다. 리뷰 R2)
    archived: Vec<String>,
}

impl From<CodeError> for EndError {
    fn from(e: CodeError) -> Self {
        EndError { code: e.code, detail: e.detail, stopped: false, archived: Vec::new() }
    }
}

// 확인한 뒤 지우기 전에 세션이 커밋하면 잃으므로 (리뷰 P1):
// 1. 확인해서 끝낼 수 없으면 세션을 건드리지 않고 멈춘다.
// 2. 끝날 때까지 이 폴더를 잠가 새 터미널을 막고 (리뷰 후속 P1), ddak이 이 폴더에서 띄운 터미널(닫는 중인 것 포함)을
//    모두 끝내고 기다린다 (pty::stop_under).
// 3. 다시 확인하고 지운다 (finish).
// archive: 커밋 안 한 변경을 보관하고 버린 뒤 끝낸다 (보관하고 끝내기). 보관과 버리기를 이 잠금 안에서 해서, 그 사이 세션이
// 바꾼 것이 보관 없이 지워지지 않는다 (계획 리뷰 R3)
#[cfg(test)]
fn end(home: &Path, project: &str, group: &str, ptys: &Ptys, archive: bool) -> Result<Ended, EndError> {
    end_with(home, project, group, ptys, archive, None, &|_| false, &|| ())
}

// 작업그룹 만들기가 탭에 넘긴 폴더 (실제 경로). 프론트가 그 탭이 없어졌다고 알릴 때(group_release)까지 쓰는 것으로 본다:
// 정리 창의 탭 목록은 새 탭이 생기기 전에 읽혔을 수 있어서, 남은 작업그룹 끝내기는 이 목록도 본다 (리뷰 R3 재리뷰). 만들기와
// 끝내기는 이 잠금으로 겹치지 않는다: 만들기는 잠근 채 폴더를 고르고 적으며 끝내는 중(hold)인 폴더를 고르지 않고, 남은 작업그룹
// 끝내기는 hold를 잡은 뒤 잠가서 본다. 알림을 놓치면 앱을 다시 켤 때까지 그 폴더는 정리하지 못한다 (지우는 쪽이 아니다)
// 세대 번호: 같은 폴더를 다시 쓰는 새 탭의 표시를 옛 탭의 늦은 알림이 지우지 않게, 표시마다 새 번호를 매기고 같은 번호일 때만
// 푼다 (리뷰 R4)
#[derive(Default)]
pub struct Claims(std::sync::Mutex<ClaimSet>);

#[derive(Default)]
pub struct ClaimSet {
    by_path: std::collections::HashMap<PathBuf, u64>,
    next: u64,
}

impl Claims {
    fn has(&self, path: &Path) -> bool {
        self.0.lock().unwrap().by_path.contains_key(path)
    }
}

// 아직 없는 폴더도 끝내는 중 목록(실제 경로)과 같은 모양으로 비교한다: 부모를 실제 경로로 바꾸고 이름을 붙인다 (리뷰 R5)
fn real_path(p: &Path) -> PathBuf {
    crate::platform::canonical(p).unwrap_or_else(|_| match (p.parent().and_then(|d| crate::platform::canonical(d).ok()), p.file_name()) {
        (Some(parent), Some(name)) => parent.join(name),
        _ => p.to_path_buf(),
    })
}

// leftover: 남은 작업그룹 정리 창에서 끝낸다 (docs/group-cleanup-plan.md 3단계). 그 목록은 지금 탭이 쓰는 폴더(프론트가 끝내기를
// 누를 때 다시 읽은 것). 그 폴더나 그 안을 탭이 쓰거나, 잠근 뒤 그 안에서 터미널이 돌면 세션을 끝내지 않고 "inUse"로 거절한다
// (리뷰 R3: 창을 연 뒤 다시 쓰게 된 그룹을 오래된 목록에서 끝내면 쓰는 세션을 끝내고 폴더를 지웠다)
// claimed: 작업그룹 만들기가 탭에 넘겼고 아직 그 탭이 남은 폴더인지 (Claims. hold를 잡은 뒤 본다)
// on_done: 끝낸 뒤 잠금(hold)을 놓기 전에 할 일 (그 폴더의 표시 지우기: 잠금 동안에는 새 만들기가 그 번호를 고르지 못한다, 리뷰 R4)
fn end_with(home: &Path, project: &str, group: &str, ptys: &Ptys, archive: bool, leftover: Option<&[String]>, claimed: &dyn Fn(&Path) -> bool, on_done: &dyn Fn()) -> Result<Ended, EndError> {
    let (base, name, _) = locate(home, project, group)?;
    let dest = base.join(&name);
    let real = crate::platform::canonical(&dest).unwrap_or_else(|_| dest.clone());
    let used = |open: &[String]| open.iter().any(|o| crate::platform::canonical(o).unwrap_or_else(|_| PathBuf::from(o)).starts_with(&real));
    if leftover.is_some_and(used) {
        return Err(code_err("inUse", real.display()).into());
    }
    if let Some((code, detail)) = status(home, project, group)?.blocked_unless(archive) {
        return Err(code_err(code, detail).into());
    }
    let _ending = crate::pty::hold(ptys, &real);
    if leftover.is_some() && (crate::pty::running_under(ptys, &real) || claimed(&real)) {
        return Err(code_err("inUse", real.display()).into());
    }
    let stopped = |e: CodeError, archived: Vec<String>| EndError { code: e.code, detail: e.detail, stopped: leftover.is_none(), archived };
    if leftover.is_none() && !crate::pty::stop_under(ptys, &real) {
        return Err(stopped(code_err("running", real.display()), Vec::new()));
    }
    let mut archived = Vec::new();
    let ended = finish(home, project, group, archive, &mut archived).map_err(|e| stopped(e, archived))?;
    on_done();
    Ok(ended)
}

// archived: 이 작업그룹에서 보관한 폴더 (기록에 적힌 앞의 것과 이번 것). 실패해도 부른 쪽이 알린다
fn finish(home: &Path, project: &str, group: &str, archive: bool, archived: &mut Vec<String>) -> Result<Ended, CodeError> {
    let (base, name, root) = locate(home, project, group)?;
    archived.extend(read_archived(&base, &name));
    let dest = base.join(&name);
    let (made, recorded) = members(&base, &name, &root)?;
    let mut now = status_of(&dest, &root, &made, recorded)?;
    if let Some((code, detail)) = now.blocked_unless(archive) {
        return Err(code_err(code, detail));
    }
    // 보관하고 끝내기: 변경이 있는 저장소를 모두 보관하고 확인한 뒤에만 버린다. 하나라도 실패하면 아무것도 버리지 않는다
    if archive && now.repos.iter().any(|r| r.changes > 0) {
        let out = archive_dir(home, &root, &name).map_err(|e| code_err("archive", e))?;
        let dirty: Vec<(&Made, &RepoStatus)> = made.iter().zip(&now.repos).filter(|(_, s)| s.changes > 0).collect();
        for (m, s) in &dirty {
            let sub = if s.label.is_empty() { root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "repo".into()) } else { s.label.clone() };
            archive_repo(&m.worktree, &out.join(sub)).map_err(|e| code_err("archive", format!("{}: {e}", s.label)))?;
        }
        // 버리기 전에 보관한 곳을 알리고 적는다: 버린 뒤 실패해도 (잠긴 worktree 등) 경로를 잃지 않는다 (리뷰 R2). 적지 못하면
        // 버리지 않는다. 만든 기록이 없는 옛 그룹도 따로 된 파일에 적는다 (리뷰 R2 재리뷰)
        archived.push(out.to_string_lossy().into_owned());
        write_archived(&base, &name, archived)?;
        for (m, s) in &dirty {
            let discard = git(&m.worktree, &["reset", "--hard", "--quiet"]).and_then(|_| git(&m.worktree, &["clean", "-fd", "--quiet"]));
            discard.map_err(|e| code_err("git", format!("{}: {e}", s.label)))?;
        }
        // 버린 뒤 다시 확인한다 (버리지 못한 것이 있으면 끝내지 않는다. 보관한 것은 남는다)
        now = status_of(&dest, &root, &made, recorded)?;
        if let Some((code, detail)) = now.blocked() {
            return Err(code_err(code, detail));
        }
    }
    // 원본 폴더가 없으면 주 checkout에서 (source_dir. 점검과 같은 폴더)
    let sources: Vec<PathBuf> = made.iter().map(source_dir).collect();
    for ((m, s), repo) in made.iter().zip(&now.repos).zip(&sources) {
        if !s.missing {
            git(repo, &["worktree", "remove", &m.worktree.to_string_lossy()]).map_err(|e| code_err("git", format!("{}: {e}", s.label)))?;
        }
    }
    // 브랜치: 지금 커밋을 읽고, 그 커밋이 원본 HEAD에 있고 브랜치를 쓰는 곳이 없으면, 브랜치가 아직 그 커밋일 때만 지운다
    // (update-ref의 기대값).
    // 검사와 지우기 사이에 누가 체크아웃하면 그 worktree는 없는 브랜치에 남지만, 지운 커밋은 원본 HEAD에 있다.
    let mut kept = Vec::new();
    for ((m, s), repo) in made.iter().zip(&now.repos).zip(&sources) {
        let repo = repo.as_path();
        let branch_ref = format!("refs/heads/{}", m.branch);
        let Some(sha) = (!m.branch.is_empty()).then(|| git(repo, &["rev-parse", "--verify", "--quiet", &branch_ref]).ok()).flatten() else {
            continue;
        };
        let keep = |reason| Kept { label: s.label.clone(), branch: m.branch.clone(), reason };
        if !recorded {
            kept.push(keep("noRecord"));
        } else if git(repo, &["merge-base", "--is-ancestor", &sha, "HEAD"]).is_err() {
            kept.push(keep("unmerged"));
        } else if let Some(reason) = branch_in_use(repo, &m.branch).map_or(Some("unchecked"), |used| used.then_some("inUse")) {
            kept.push(keep(reason));
        } else if git(repo, &["update-ref", "-d", &branch_ref, &sha]).is_err() {
            kept.push(keep("changed"));
        }
    }
    // 남은 것은 우리가 만든 링크와 .DS_Store뿐이어야 한다. 그것만 지우고 빈 폴더를 지운다 (모르는 것이 그새 생겼으면 남긴다).
    if dest.exists() {
        if let Ok(entries) = std::fs::read_dir(&dest) {
            for e in entries.flatten() {
                if our_link(&e.path(), &root) || e.file_name() == ".DS_Store" {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        std::fs::remove_dir(&dest).map_err(|e| code_err("leftover", format!("{}: {e}", dest.display())))?;
    }
    // 끝내기 창에서 만든 브랜치는 지우지 않고 알린다 (아직 있는 것만)
    for k in read_record(&base, &name).map(|r| r.keeps).unwrap_or_default() {
        if git(&k.repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{}", k.branch)]).is_ok() {
            kept.push(Kept { label: k.label, branch: k.branch, reason: "keep" });
        }
    }
    let _ = std::fs::remove_file(record_path(&base, &name));
    let _ = std::fs::remove_file(archived_path(&base, &name));
    let _ = std::fs::remove_file(base.join(format!(".ddak-state-{name}.json")));
    Ok(Ended { kept, archived: archived.clone() })
}

// 보관 폴더 이름에 쓰는 지금 시각 (UTC, YYYYMMDD-HHMMSS). 날짜 계산은 Howard Hinnant의 civil_from_days
fn utc_stamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rest / 3_600, rest % 3_600 / 60, rest % 60)
}

// 보관 폴더: ~/.ddak/archive/<프로젝트 폴더 이름>/<그룹>-<시각>/ (사용자 결정 2026-12-19: 자동으로 지우지 않는다). 같은 이름이
// 있으면 -2, -3을 붙인다 (만들기로 확인: create_dir는 있으면 실패)
fn archive_dir(home: &Path, root: &Path, name: &str) -> Result<PathBuf, String> {
    let project = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into());
    let parent = home.join("archive").join(project);
    std::fs::create_dir_all(&parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let stem = format!("{name}-{}", utc_stamp());
    for k in 1..100 {
        let dir = parent.join(if k == 1 { stem.clone() } else { format!("{stem}-{k}") });
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
    }
    Err(format!("{}: no free name", parent.display()))
}

// 임시 인덱스(GIT_INDEX_FILE)로 git을 돌린다 (보관 확인이 실제 인덱스를 건드리지 않게)
fn git_index(dir: &Path, index: &Path, args: &[&str]) -> Result<String, String> {
    let out = git_command().arg("-C").arg(dir).args(args).env("GIT_INDEX_FILE", index).env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

// 패치를 만드는 diff: 사용자 설정(외부 diff·textconv·접두사 없음·색)이 패치 모양을 바꾸지 않게 고정한다
const PATCH_DIFF: [&str; 7] = ["diff", "--binary", "--no-ext-diff", "--no-textconv", "--no-color", "--src-prefix=a/", "--dst-prefix=b/"];

// 저장소 하나의 커밋 안 한 변경을 out에 보관하고 내용을 확인한다 (docs/group-cleanup-plan.md 2단계). HEAD·인덱스·작업 파일을
// 나눠 둔다 (계획 리뷰 R2): head, staged.patch(HEAD → 인덱스), unstaged.patch(인덱스 → 작업 파일), untracked.tar(추적 안 하는
// 파일, 무시된 파일 제외), README.txt. 빈 것은 만들지 않는다 (계획 리뷰 R6: git apply는 빈 입력에 실패한다).
// 확인: 임시 인덱스에 HEAD + staged를 적용한 tree = 지금 인덱스 tree, 거기에 unstaged를 더한 tree = 지금 작업 파일의 tree
// (실제 인덱스를 복사한 임시 인덱스에 add -u), tar 목록 = 추적 안 하는 파일 목록. 하나라도 다르면 오류 (버리지 않는다)
fn archive_repo(wt: &Path, out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let write = |file: &str, bytes: &[u8]| std::fs::write(out.join(file), bytes).map_err(|e| format!("{file}: {e}"));
    let head = git(wt, &["rev-parse", "HEAD"])?;
    write("head", format!("{head}\n").as_bytes())?;
    let staged = git_bytes(wt, &[&PATCH_DIFF[..], &["--cached"]].concat())?;
    let unstaged = git_bytes(wt, &PATCH_DIFF)?;
    let untracked = git_bytes(wt, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    let mut steps = vec![format!("git checkout --detach {head}   (or any branch at that commit)")];
    if !staged.is_empty() {
        write("staged.patch", &staged)?;
        steps.push("git apply --index staged.patch".into());
    }
    if !unstaged.is_empty() {
        write("unstaged.patch", &unstaged)?;
        steps.push("git apply unstaged.patch".into());
    }
    if !untracked.is_empty() {
        // 목록은 파일로 넘긴다: 표준 입력으로 쓰는 동안 tar의 오류 출력이 파이프를 채우면 서로 기다려 멈췄다 (리뷰 R3).
        // output()은 표준 출력·오류를 함께 읽는다
        let list = out.join(".untracked-list");
        std::fs::write(&list, &untracked).map_err(|e| format!("untracked list: {e}"))?;
        let done = crate::platform::background("tar")
            .current_dir(wt)
            .arg("-cf")
            .arg(out.join("untracked.tar"))
            .arg("--null")
            .arg("-T")
            .arg(&list)
            .stdin(Stdio::null())
            .output();
        let _ = std::fs::remove_file(&list);
        let done = done.map_err(|e| format!("tar: {e}"))?;
        if !done.status.success() {
            let err = String::from_utf8_lossy(&done.stderr);
            // 오류가 많으면 앞부분만
            return Err(format!("tar: {}", err.trim().chars().take(2000).collect::<String>()));
        }
        steps.push("tar -xf untracked.tar".into());
    }
    let readme = format!(
        "Uncommitted changes saved by ddak before ending the work group.\nTo restore, in a checkout of the same repository run (in order, with paths to these files):\n\n{}\n",
        steps.iter().map(|s| format!("  {s}")).collect::<Vec<_>>().join("\n")
    );
    write("README.txt", readme.as_bytes())?;

    // 확인: 임시 인덱스 두 개 (보관 폴더 안에 두고 끝나면 지운다)
    let tmp = out.join(".verify-index");
    let tmp_wt = out.join(".verify-index-worktree");
    let check = || -> Result<(), String> {
        let index_tree = git(wt, &["write-tree"])?;
        git_index(wt, &tmp, &["read-tree", "HEAD"])?;
        if !staged.is_empty() {
            git_index(wt, &tmp, &["apply", "--cached", &out.join("staged.patch").to_string_lossy()])?;
        }
        if git_index(wt, &tmp, &["write-tree"])? != index_tree {
            return Err("staged.patch does not reproduce the index".into());
        }
        let real_index = git(wt, &["rev-parse", "--path-format=absolute", "--git-path", "index"])?;
        std::fs::copy(&real_index, &tmp_wt).map_err(|e| format!("index: {e}"))?;
        git_index(wt, &tmp_wt, &["add", "-u"])?;
        let worktree_tree = git_index(wt, &tmp_wt, &["write-tree"])?;
        if !unstaged.is_empty() {
            git_index(wt, &tmp, &["apply", "--cached", &out.join("unstaged.patch").to_string_lossy()])?;
        }
        if git_index(wt, &tmp, &["write-tree"])? != worktree_tree {
            return Err("unstaged.patch does not reproduce the working files".into());
        }
        if !untracked.is_empty() {
            let listed = crate::platform::background("tar").arg("-tf").arg(out.join("untracked.tar")).stdin(Stdio::null()).output().map_err(|e| format!("tar: {e}"))?;
            let mut got: Vec<String> = String::from_utf8_lossy(&listed.stdout).lines().map(str::to_string).collect();
            let mut want: Vec<String> = untracked.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect();
            got.sort();
            want.sort();
            if !listed.status.success() || got != want {
                return Err("untracked.tar does not list the untracked files".into());
            }
        }
        Ok(())
    };
    let result = check();
    let _ = std::fs::remove_file(&tmp);
    let _ = std::fs::remove_file(&tmp_wt);
    result
}

// 끝내기 창의 "브랜치 만들기" (docs/group-cleanup-plan.md 2단계): 그 저장소 worktree의 HEAD에 ddak-keep/<그룹>-<시각> 브랜치를
// 없을 때만 만든다 (update-ref의 빈 기대값). 어느 브랜치에도 없는 커밋이 브랜치에 들어가 끝낼 수 있게 된다. 만들기만 하므로
// 잠그지 않는다. 기록이 있으면 적어 끝낼 때 남긴 목록에 보인다
fn keep_branch(home: &Path, project: &str, group: &str, label: &str) -> Result<String, CodeError> {
    let (base, name, root) = locate(home, project, group)?;
    let dest = base.join(&name);
    let (made, _) = members(&base, &name, &root)?;
    let m = made
        .iter()
        .find(|m| m.worktree.strip_prefix(&dest).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default() == label)
        .ok_or_else(|| code_err("io", format!("{label}: not in the work group")))?;
    let fail = |e: String| code_err("git", format!("{label}: {e}"));
    let head = git(&m.worktree, &["rev-parse", "--verify", "HEAD^{commit}"]).map_err(fail)?;
    let repo = source_dir(m);
    let stem = format!("ddak-keep/{name}-{}", utc_stamp());
    for k in 1..100 {
        let branch = if k == 1 { stem.clone() } else { format!("{stem}-{k}") };
        if git(&repo, &["update-ref", "-m", "ddak: keep", &format!("refs/heads/{branch}"), &head, ""]).is_ok() {
            if let Some(mut record) = read_record(&base, &name) {
                record.keeps.push(KeepRec { label: label.to_string(), repo: repo.clone(), branch: branch.clone() });
                let _ = write_record(&record_path(&base, &name), &record);
            }
            return Ok(branch);
        }
    }
    Err(fail("no free branch name".into()))
}

// 사이드바 작업그룹 목록의 브랜치 (docs/orchestration-plan.md 4단계): 그 폴더가 저장소면 그 저장소, 아니면 바로 아래 첫 저장소
// (이름 순)의 지금 브랜치. 분리된 HEAD·읽지 못함은 없음. 가벼운 읽기라 프론트가 계기마다 다시 부른다
pub fn current_branch(dir: &Path) -> Option<String> {
    let repo = if dir.join(".git").exists() {
        dir.to_path_buf()
    } else {
        std::fs::read_dir(dir).ok()?.filter_map(Result::ok).map(|e| e.path()).filter(|d| d.join(".git").exists()).min()?
    };
    git(&repo, &["branch", "--show-current"]).ok().filter(|b| !b.is_empty())
}

#[tauri::command]
pub async fn tab_branch(cwd: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || current_branch(Path::new(&cwd))).await.ok().flatten()
}

#[tauri::command]
pub async fn group_status(project: String, group: String) -> Result<GroupStatus, CodeError> {
    let home = ddak_home()?;
    tauri::async_runtime::spawn_blocking(move || status(&home, &project, &group)).await.map_err(|e| code_err("io", e))?
}

#[tauri::command]
// leftover: 남은 작업그룹 정리 창에서 부름 (지금 탭이 쓰는 폴더. end_with)
pub async fn group_end(app: AppHandle, project: String, group: String, archive: Option<bool>, leftover: Option<Vec<String>>) -> Result<Ended, EndError> {
    let home = ddak_home()?;
    let archive = archive.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || end_claimed(&home, &project, &group, &app.state::<Ptys>(), &app.state::<Claims>(), archive, leftover.as_deref()))
        .await
        .map_err(|e| EndError::from(code_err("io", e)))?
}

// 남은 작업그룹 정리 (docs/group-cleanup-plan.md 3단계): 탭이 없는 작업그룹 폴더와, 그 이름의 작업그룹 폴더가 없는 ddak/* 브랜치.
// 정리하면 그 번호가 비어 새 작업그룹이 다시 쓴다 (create는 남은 폴더나 브랜치가 있는 번호를 건너뛴다)
#[derive(serde::Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LeftGroup {
    name: String,
    path: String,
    // 끝내기 창과 같은 점검 (읽지 못하면 error)
    status: Option<GroupStatus>,
    error: Option<String>,
}

#[derive(serde::Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LeftBranch {
    // 저장소 항목 이름 (프로젝트 자체가 저장소면 "")
    label: String,
    repo: String,
    branch: String,
    // 목록을 읽을 때의 커밋: 병합 판단·태그·지우기가 모두 이 커밋으로 한다 (계획 리뷰 R4)
    sha: String,
    // 원본 HEAD에 없는 커밋 수 (읽지 못하면 None: 병합으로 보지 않는다)
    unmerged: Option<u32>,
    // 같은 커밋이 ddak/* 말고 다른 로컬 브랜치에 있음 (지워도 커밋이 남는다)
    elsewhere: bool,
    // 쓰는 중이면 이유 ("inUse": 어느 checkout의 HEAD·rebase·bisect, "unchecked": 확인하지 못함)
    in_use: Option<&'static str>,
}

#[derive(serde::Serialize, Debug)]
pub struct Leftovers {
    groups: Vec<LeftGroup>,
    branches: Vec<LeftBranch>,
}

// 작업그룹 폴더 이름들 (ddak 폴더 바로 아래 폴더, 점으로 시작하지 않음). ddak 폴더가 없으면 빈 목록이고, 그 밖에 읽지 못하면
// (폴더·항목·종류) 오류: 빈 목록으로 보면 "그 이름의 폴더 없음"으로 보호 검사를 건너뛴다 (리뷰 R2)
fn group_dirs(base: &Path) -> Result<Vec<(String, PathBuf)>, CodeError> {
    let io = |e: std::io::Error| code_err("io", format!("{}: {e}", base.display()));
    let entries = match std::fs::read_dir(base) {
        Ok(it) => it,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io(e)),
    };
    let mut dirs = Vec::new();
    for e in entries {
        let e = e.map_err(io)?;
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') && e.file_type().map_err(io)?.is_dir() {
            dirs.push((name, e.path()));
        }
    }
    dirs.sort();
    Ok(dirs)
}

// 브랜치가 어느 작업그룹 폴더의 것인지: ddak/<이름> 또는 항목 이름이 붙은 ddak/<이름>-<항목> (plan)
fn branch_of_group(branch: &str, group: &str) -> bool {
    let own = format!("ddak/{group}");
    branch == own || branch.strip_prefix(&own).is_some_and(|rest| rest.starts_with('-'))
}

// open: 탭이 쓰는 폴더 (프론트: 떠 있는 탭 또는 저장된 탭). busy: 터미널이 도는 폴더. full이 아니면 점검 없이 수만 센다
fn leftovers(home: &Path, project: &str, open: &[String], busy: &dyn Fn(&Path) -> bool, full: bool) -> Result<Leftovers, CodeError> {
    let root = crate::platform::canonical(project).map_err(|e| code_err("io", e))?;
    let base = home.join("worktrees").join(project_slug(&root));
    let open: Vec<PathBuf> = open.iter().map(|p| crate::platform::canonical(p).unwrap_or_else(|_| PathBuf::from(p))).collect();
    let dirs = group_dirs(&base)?;
    let mut groups = Vec::new();
    for (name, path) in &dirs {
        let real = crate::platform::canonical(path).unwrap_or_else(|_| path.clone());
        if open.iter().any(|o| o == &real || o.starts_with(&real)) || busy(&real) {
            continue;
        }
        let (status, error) = if full {
            match status(home, project, &path.to_string_lossy()) {
                Ok(s) => (Some(s), None),
                Err(e) => (None, Some(e.detail)),
            }
        } else {
            (None, None)
        };
        groups.push(LeftGroup { name: name.clone(), path: path.to_string_lossy().into_owned(), status, error });
    }
    let mut branches = Vec::new();
    for repo in group_repos(&root)?.repos {
        let label = repo.name.clone().unwrap_or_default();
        // 읽지 못하면 오류 (브랜치가 없는 것으로 보이지 않게, 리뷰 R2)
        let out = git_bytes(&repo.path, &["for-each-ref", "--format=%(refname)%00%(objectname)", "refs/heads/ddak/"])
            .map_err(|e| code_err("git", format!("{}: {e}", if label.is_empty() { root.to_string_lossy().into_owned() } else { label.clone() })))?;
        for line in String::from_utf8_lossy(&out).lines() {
            let Some((refname, sha)) = line.split_once('\0') else { continue };
            let Some(branch) = refname.strip_prefix("refs/heads/") else { continue };
            if dirs.iter().any(|(g, _)| branch_of_group(branch, g)) {
                continue;
            }
            let (unmerged, elsewhere, in_use) = if full {
                let unmerged = git(&repo.path, &["rev-list", "--count", &format!("HEAD..{sha}")]).ok().and_then(|n| n.parse().ok());
                let elsewhere = git(&repo.path, &["for-each-ref", "--contains", sha, "--format=%(refname)", "refs/heads/"])
                    .is_ok_and(|refs| refs.lines().any(|r| !r.starts_with("refs/heads/ddak/")));
                let in_use = match branch_in_use(&repo.path, branch) {
                    Ok(false) => None,
                    Ok(true) => Some("inUse"),
                    Err(_) => Some("unchecked"),
                };
                (unmerged, elsewhere, in_use)
            } else {
                (None, false, None)
            };
            branches.push(LeftBranch { label: label.clone(), repo: repo.path.to_string_lossy().into_owned(), branch: branch.to_string(), sha: sha.to_string(), unmerged, elsewhere, in_use });
        }
    }
    Ok(Leftovers { groups, branches })
}

// 남은 브랜치 지우기. archive면 archive/<브랜치>-<UTC 시각> 태그를 읽은 커밋(sha)에 단 뒤 지운다 (태그를 달지 못하면 지우지
// 않는다). 아니면 그 커밋이 원본 HEAD에 있거나 ddak/* 말고 다른 로컬 브랜치에 있을 때만 지운다. 둘 다 쓰는 중이거나 확인하지
// 못하면 지우지 않고 (계획 리뷰 R4), 지우기는 브랜치가 아직 그 커밋일 때만 (update-ref -d의 기대값). 그 이름의 작업그룹 폴더가
// 그새 생겼으면 지우지 않는다. 돌려주는 것: 단 태그 (archive일 때)
fn cleanup_branch(home: &Path, project: &str, repo: &str, branch: &str, sha: &str, archive: bool) -> Result<Option<String>, CodeError> {
    let root = crate::platform::canonical(project).map_err(|e| code_err("io", e))?;
    let base = home.join("worktrees").join(project_slug(&root));
    let repo = group_repos(&root)?.repos.into_iter().find(|r| r.path == Path::new(repo)).ok_or_else(|| code_err("io", format!("{repo}: not a repository of this project")))?;
    if !branch.starts_with("ddak/") {
        return Err(code_err("io", format!("{branch}: not a work group branch")));
    }
    if group_dirs(&base)?.iter().any(|(g, _)| branch_of_group(branch, g)) {
        return Err(code_err("inGroup", branch));
    }
    match branch_in_use(&repo.path, branch) {
        Ok(false) => {}
        Ok(true) => return Err(code_err("inUse", branch)),
        Err(e) => return Err(code_err("unchecked", format!("{branch}: {}", e.detail))),
    }
    let r = &repo.path;
    let mut tag = None;
    if archive {
        let stem = format!("archive/{branch}-{}", utc_stamp());
        for k in 1..100 {
            let name = if k == 1 { stem.clone() } else { format!("{stem}-{k}") };
            if git(r, &["update-ref", "-m", "ddak: archive", &format!("refs/tags/{name}"), sha, ""]).is_ok() {
                tag = Some(name);
                break;
            }
        }
        if tag.is_none() {
            return Err(code_err("git", format!("{branch}: could not create an archive tag")));
        }
    } else {
        let merged = git(r, &["merge-base", "--is-ancestor", sha, "HEAD"]).is_ok();
        let elsewhere = git(r, &["for-each-ref", "--contains", sha, "--format=%(refname)", "refs/heads/"]).is_ok_and(|refs| refs.lines().any(|l| !l.starts_with("refs/heads/ddak/")));
        if !merged && !elsewhere {
            return Err(code_err("unmerged", branch));
        }
    }
    git(r, &["update-ref", "-d", &format!("refs/heads/{branch}"), sha]).map_err(|e| code_err("changed", format!("{branch}: {e}")))?;
    Ok(tag)
}

#[tauri::command]
pub async fn group_leftovers(app: AppHandle, project: String, open: Vec<String>) -> Result<Leftovers, CodeError> {
    let home = ddak_home()?;
    tauri::async_runtime::spawn_blocking(move || {
        let ptys = app.state::<Ptys>();
        leftovers(&home, &project, &open, &|d| crate::pty::running_under(&ptys, d), true)
    })
    .await
    .map_err(|e| code_err("io", e))?
}

// 프로젝트 줄의 표시: 남은 작업그룹 폴더와 브랜치 수 (점검 없이)
#[tauri::command]
pub async fn group_leftover_count(app: AppHandle, project: String, open: Vec<String>) -> Result<usize, CodeError> {
    let home = ddak_home()?;
    tauri::async_runtime::spawn_blocking(move || {
        let ptys = app.state::<Ptys>();
        leftovers(&home, &project, &open, &|d| crate::pty::running_under(&ptys, d), false).map(|l| l.groups.len() + l.branches.len())
    })
    .await
    .map_err(|e| code_err("io", e))?
}

#[tauri::command]
pub async fn group_branch_cleanup(project: String, repo: String, branch: String, sha: String, archive: bool) -> Result<Option<String>, CodeError> {
    let home = ddak_home()?;
    tauri::async_runtime::spawn_blocking(move || cleanup_branch(&home, &project, &repo, &branch, &sha, archive)).await.map_err(|e| code_err("io", e))?
}

// 정리 창을 닫을 때: 이 프로젝트의 작업공간 폴더가 비었으면 (.DS_Store만 있어도) 지운다
#[tauri::command]
pub fn group_cleanup_empty(project: String) -> Result<(), CodeError> {
    let home = ddak_home()?;
    let root = crate::platform::canonical(&project).map_err(|e| code_err("io", e))?;
    remove_if_empty(&home.join("worktrees").join(project_slug(&root)));
    Ok(())
}

fn remove_if_empty(base: &Path) {
    let Ok(entries) = std::fs::read_dir(base) else { return };
    let names: Vec<_> = entries.flatten().map(|e| e.file_name()).collect();
    if names.iter().all(|n| n == ".DS_Store") {
        let _ = std::fs::remove_file(base.join(".DS_Store"));
        let _ = std::fs::remove_dir(base);
    }
}

// group_end의 몸통 (시험이 Ptys·Claims로 부른다): 남은 작업그룹이면 Claims도 보고, 끝냈으면 그 폴더 표시를 뺀다
fn end_claimed(home: &Path, project: &str, group: &str, ptys: &Ptys, claims: &Claims, archive: bool, leftover: Option<&[String]>) -> Result<Ended, EndError> {
    let claimed = |d: &Path| claims.has(d);
    // 끝내면 폴더가 없어 실제 경로를 읽지 못하므로 먼저
    let real = real_path(Path::new(group));
    // 잠금 안에서 지운다: 잠금 동안 새 만들기는 이 번호를 고르지 못하므로 (create_with의 ending) 지우는 것은 끝낸 그룹 자신의 표시뿐
    let forget = || {
        claims.0.lock().unwrap().by_path.remove(&real);
    };
    end_with(home, project, group, ptys, archive, leftover, &claimed, &forget)
}

// group_create의 고르기 (시험이 Ptys·Claims로 부른다): 탭이 쓰는 폴더(in_use), 터미널이 도는 폴더, 끝내는 중인 폴더는 다시 쓰지
// 않는다. 고르고 적는 동안 Claims를 잠가 남은 작업그룹 끝내기의 확인과 겹치지 않게 한다 (리뷰 R3 재리뷰)
fn create_claimed(home: &Path, project: &str, prefix: &str, in_use: &[String], taken: &[String], ptys: &Ptys, claims: &Claims) -> Result<Created, CodeError> {
    let tabs: Vec<PathBuf> = in_use.iter().map(|p| real_path(Path::new(p))).collect();
    let busy = |dir: &Path| {
        let dir = real_path(dir);
        tabs.iter().any(|t| t.starts_with(&dir)) || crate::pty::running_under(ptys, &dir) || crate::pty::ending_under(ptys, &dir)
    };
    // 폴더가 없어도 끝내는 중인 번호는 쓰지 않는다 (리뷰 R5)
    let ending = |dir: &Path| crate::pty::ending_under(ptys, &real_path(dir));
    let mut set = claims.0.lock().unwrap();
    let made = create_with(home, project, prefix, &busy, taken, &ending)?;
    set.next += 1;
    let id = set.next;
    set.by_path.insert(real_path(Path::new(&made.path)), id);
    Ok(Created { claim: Some(id), ..made })
}

// 프론트: 작업그룹 탭이 없어진 폴더와 그 탭을 만들 때 받은 표시 번호. 번호가 같을 때만 뺀다 (같은 폴더를 다시 쓰는 새 탭의 표시는
// 남긴다, 리뷰 R4)
#[derive(serde::Deserialize)]
pub struct Release {
    path: String,
    claim: u64,
}

fn release(claims: &Claims, items: &[Release]) {
    let mut set = claims.0.lock().unwrap();
    for r in items {
        let real = real_path(Path::new(&r.path));
        if set.by_path.get(&real) == Some(&r.claim) {
            set.by_path.remove(&real);
        }
    }
}

#[tauri::command]
pub fn group_release(app: AppHandle, items: Vec<Release>) {
    release(&app.state::<Claims>(), &items);
}

#[tauri::command]
pub async fn group_keep_branch(project: String, group: String, label: String) -> Result<String, CodeError> {
    let home = ddak_home()?;
    tauri::async_runtime::spawn_blocking(move || keep_branch(&home, &project, &group, &label)).await.map_err(|e| code_err("io", e))?
}

// git 명령이 몇 초 걸릴 수 있어 별도 스레드에서 돈다.
// 할 준비가 있으면 준비 창에서 돌릴 명령을 함께 돌려준다. 준비 설정은 만들기 전에 읽는다 (잘못됐으면 아무것도
// 만들지 않고 실패).
#[tauri::command]
// taken: 이 프로젝트에서 이미 쓰는 작업그룹 이름 (프로젝트 폴더에 연 탭의 이름 design-1 등). 그 이름의 폴더는 다시 쓰지도 새로
// 만들지도 않는다: 채팅 그룹 이름이 겹치지 않게 (코드 리뷰 R4)
pub async fn group_create(app: AppHandle, project: String, prefix: String, in_use: Vec<String>, taken: Option<Vec<String>>) -> Result<Created, CodeError> {
    let taken = taken.unwrap_or_default();
    let home = ddak_home()?;
    let plan = crate::setup::plan(&app, Path::new(&project))?;
    let origin = project.clone();
    let made = tauri::async_runtime::spawn_blocking(move || {
        // 지금 쓰는 작업그룹 폴더: 프론트가 넘긴 이 프로젝트 탭들의 폴더, 그 안에 ddak 터미널이 있는 것, 끝내는 중인 것
        let made = create_claimed(&home, &project, &prefix, &in_use, &taken, &app.state::<Ptys>(), &app.state::<Claims>())?;
        // 원본 프로젝트를 claude가 신뢰하면 작업그룹 폴더도 (첫 claude가 신뢰를 묻는 동안 깨우기의 Enter가 답을 고르지 않게)
        crate::claude_trust::inherit_for_group(Path::new(&project), Path::new(&made.path));
        Ok::<_, CodeError>(made)
    })
    .await
    .map_err(|e| code_err("io", e))??;
    let setup = match plan {
        Some(plan) => Some(crate::setup::command(&plan, &origin, &made.path, &made.name)?),
        None => None,
    };
    Ok(Created { setup, ..made })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: &Path, cmd: &str) {
        let ok = Command::new(crate::platform::sh().unwrap()).arg("-c").arg(cmd).current_dir(dir).status().unwrap().success();
        assert!(ok, "{cmd}");
    }
    const INIT: &str = "git init -q && git -c user.name=t -c user.email=t@example.com commit -q --allow-empty -m init";

    // 사이드바 작업그룹 목록의 브랜치: 그 폴더의 저장소, 아니면 바로 아래 첫 저장소. 바꾸면 다시 읽은 값이 바뀐다. 분리된 HEAD는 없음
    #[test]
    fn current_branch_of_folder() {
        let tmp = std::env::temp_dir().join(format!("ddak-branch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for d in ["one", "multi/b", "multi/a", "plain"] {
            std::fs::create_dir_all(tmp.join(d)).unwrap();
        }
        sh(&tmp.join("one"), &format!("{INIT} && git switch -q -c ddak/dev-1"));
        sh(&tmp.join("multi/a"), &format!("{INIT} && git switch -q -c ddak/a"));
        sh(&tmp.join("multi/b"), &format!("{INIT} && git switch -q -c ddak/b"));
        assert_eq!(current_branch(&tmp.join("one")).as_deref(), Some("ddak/dev-1"));
        assert_eq!(current_branch(&tmp.join("multi")).as_deref(), Some("ddak/a"), "이름 순 첫 저장소");
        assert_eq!(current_branch(&tmp.join("plain")), None);
        sh(&tmp.join("one"), "git switch -q -c other");
        assert_eq!(current_branch(&tmp.join("one")).as_deref(), Some("other"));
        sh(&tmp.join("one"), "git switch -q --detach");
        assert_eq!(current_branch(&tmp.join("one")), None);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn names() {
        assert_eq!(branch_safe("dev-review"), "dev-review");
        assert_eq!(branch_safe("개발 그룹"), "group"); // 한글·공백 → - 만 남아 잘림
        assert_eq!(branch_safe("..a b"), "a-b");
        assert_ne!(project_slug(Path::new("/x/app")), project_slug(Path::new("/y/app")));
        assert!(project_slug(Path::new("/x/app")).starts_with("app-"));
    }

    #[test]
    fn creates_and_rolls_back() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let proj = tmp.join("proj");
        for d in ["server", "docs"] {
            std::fs::create_dir_all(proj.join(d)).unwrap();
        }
        sh(&proj.join("server"), INIT);
        std::fs::write(proj.join("notes.md"), "n").unwrap();
        let home = tmp.join("home");
        let p = proj.to_string_lossy().into_owned();

        let a = create(&home, &p, "dev", &|_| true, &[]).unwrap();
        assert_eq!(a.name, "dev-1");
        let dest = PathBuf::from(&a.path);
        assert_eq!(git(&dest.join("server"), &["branch", "--show-current"]).unwrap(), "ddak/dev-1");
        assert_eq!(std::fs::read_link(dest.join("notes.md")).unwrap(), crate::platform::canonical(&proj).unwrap().join("notes.md"));
        assert!(std::fs::read_link(dest.join("docs")).is_ok());
        assert_eq!(create(&home, &p, "dev", &|_| true, &[]).unwrap().name, "dev-2");

        // 커밋 없는 저장소가 있으면 실패하고, 먼저 만든 worktree·브랜치·폴더를 지운다
        std::fs::create_dir_all(proj.join("zempty")).unwrap();
        sh(&proj.join("zempty"), "git init -q");
        let e = create(&home, &p, "dev", &|_| true, &[]).unwrap_err();
        assert_eq!(e.code, "git");
        assert!(!dest.with_file_name("dev-3").exists());
        assert!(git(&proj.join("server"), &["rev-parse", "--verify", "--quiet", "refs/heads/ddak/dev-3"]).is_err());
        let list = git(&proj.join("server"), &["worktree", "list"]).unwrap();
        assert!(!list.contains("dev-3"), "{list}");

        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 남은 작업그룹 다시 쓰기: 쓰지 않고 잃을 것이 없는 가장 작은 번호를 원본의 지금 커밋으로 앞으로 감아 쓴다. 쓰는 중·고친
    // 파일·추적 안 하는 파일·병합 안 된 커밋·모르는 항목·기록 없음·저장소 구성이 다름이면 건너뛴다. 새로 생긴 메모는 링크를 더한다
    #[test]
    fn reuses_the_smallest_idle_clean_group() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-reuse-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let none: &dyn Fn(&Path) -> bool = &|_| false;
        let all: &dyn Fn(&Path) -> bool = &|_| true;
        let names: Vec<String> = (0..7).map(|_| create(&home, &p, "g", all, &[]).unwrap().name).collect();
        assert_eq!(names.join(","), "g-1,g-2,g-3,g-4,g-5,g-6,g-7");
        let dir = |n: &str| home.join("worktrees").join(project_slug(&crate::platform::canonical(&proj).unwrap())).join(n);
        // g-1: 쓰는 중, g-2: 고친 파일, g-3: 추적 안 하는 파일, g-4: 병합 안 된 커밋, g-5: 모르는 항목, g-6: 기록 없음, g-7: 깨끗함
        std::fs::write(dir("g-2").join("a/x"), "x").unwrap();
        sh(&dir("g-2").join("a"), "git add x");
        std::fs::write(dir("g-3").join("b/new.txt"), "x").unwrap();
        std::fs::write(dir("g-4").join("a/w.txt"), "w").unwrap();
        sh(&dir("g-4").join("a"), COMMIT);
        std::fs::write(dir("g-5").join("todo.md"), "t").unwrap();
        std::fs::remove_file(record_path(&dir("g-6").parent().unwrap().to_path_buf(), "g-6")).unwrap();
        // 원본이 앞으로 가고 새 메모가 생겼다
        std::fs::write(proj.join("a/main.txt"), "m").unwrap();
        sh(&proj.join("a"), COMMIT);
        std::fs::write(proj.join("plan.md"), "p").unwrap();
        let g1 = dir("g-1");
        let busy = move |d: &Path| d == g1;
        let again = create(&home, &p, "g", &busy, &[]).unwrap();
        assert_eq!(again.name, "g-7", "가장 작은 깨끗한 번호");
        let head = |d: &Path| git(d, &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(head(&dir("g-7").join("a")), head(&proj.join("a")), "원본의 지금 커밋으로 앞으로 감음");
        assert_eq!(git(&dir("g-7").join("a"), &["branch", "--show-current"]).unwrap(), "ddak/g-7");
        assert!(std::fs::read_link(dir("g-7").join("plan.md")).is_ok(), "새 메모 링크");
        assert_ne!(head(&dir("g-4").join("a")), head(&proj.join("a")), "병합 안 된 것은 그대로");
        // 다 쓰면 새 번호. 다른 그룹 이름의 폴더는 보지 않는다
        assert_eq!(create(&home, &p, "g", &move |d: &Path| d.ends_with("g-1") || d.ends_with("g-7"), &[]).unwrap().name, "g-8");
        assert_eq!(create(&home, &p, "other", none, &[]).unwrap().name, "other-1");
        // 저장소를 더하면 구성이 달라 다시 쓰지 않는다
        std::fs::create_dir_all(proj.join("c")).unwrap();
        sh(&proj.join("c"), INIT);
        assert_eq!(create(&home, &p, "g", &move |d: &Path| d.ends_with("g-1"), &[]).unwrap().name, "g-9");
        // 쓰는 중인 이름은 아직 폴더가 없어도 새로 만들지 않는다 (프로젝트 폴더에 연 탭의 이름, 코드 리뷰 R4)
        assert_eq!(create(&home, &p, "fresh", none, &["fresh-1".to_string()]).unwrap().name, "fresh-2");
        // 다시 쓸 수 있는 g-9도 다른 탭이 그 이름을 쓰면 다시 쓰지 않는다
        assert_eq!(create(&home, &p, "g", none, &["g-9".to_string()]).unwrap().name, "g-10", "쓰는 이름의 남은 폴더는 다시 쓰지 않음");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 번호는 1번부터 처음 쓸 수 있는 것 (사용자 결정 2026-12-13): 1·2를 쓰다 둘 다 끝내면 새로 1, 2만 끝내면 2. 1을 끝내고 2는 탭만
    // 닫아 폴더가 남아도 새것은 1 (남은 2를 먼저 다시 쓰면 첫 그룹이 2가 되었다). 1이 쓰는 중이면 남은 2를 다시 쓴다
    #[test]
    fn picks_the_smallest_usable_number() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-number-{}", std::process::id()));
        let (_proj, home, p) = end_project(&tmp);
        let all: &dyn Fn(&Path) -> bool = &|_| true;
        let none: &dyn Fn(&Path) -> bool = &|_| false;
        let g1 = create(&home, &p, "g", all, &[]).unwrap();
        let g2 = create(&home, &p, "g", all, &[]).unwrap();
        assert_eq!((g1.name.as_str(), g2.name.as_str()), ("g-1", "g-2"));
        // 2만 끝내면 2
        end(&home, &p, &g2.path, &Ptys::default(), false).unwrap();
        let busy1 = |d: &Path| d.ends_with("g-1");
        assert_eq!(create(&home, &p, "g", &busy1, &[]).unwrap().name, "g-2", "1이 쓰는 중이면 2");
        // 1은 끝내고 2는 탭만 닫아 남김: 새것은 1 (남은 2보다 작은 번호)
        end(&home, &p, &g1.path, &Ptys::default(), false).unwrap();
        assert_eq!(create(&home, &p, "g", none, &[]).unwrap().name, "g-1", "끝낸 1을 새로 만듦");
        // 1이 쓰는 중이면 남은 2를 다시 씀, 둘 다 쓰는 중이면 3
        assert_eq!(create(&home, &p, "g", &busy1, &[]).unwrap().name, "g-2", "남은 2를 다시 씀");
        assert_eq!(create(&home, &p, "g", all, &[]).unwrap().name, "g-3");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 다시 쓰다 잃을 수 있는 것은 건너뛴다 (리뷰 R1·R2): 앞으로 감으면 새로 생길 파일 자리의 무시된 파일 (덮어씀), 같은 브랜치를
    // 다른 worktree가 쓰는 것 (그쪽 HEAD·인덱스가 어긋남). 다시 쓰면 설치·복제 성공 기록을 지운다 (리뷰 R3: 바뀐 lockfile에도
    // 설치를 건너뛰었다). 가상 환경 기록은 둔다
    #[test]
    fn reuse_skips_what_it_could_lose() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-reuse-lose-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        std::fs::write(proj.join("a/.gitignore"), "*.local\n").unwrap();
        sh(&proj.join("a"), COMMIT);
        let all: &dyn Fn(&Path) -> bool = &|_| true;
        for _ in 0..3 {
            create(&home, &p, "g", all, &[]).unwrap();
        }
        let base = home.join("worktrees").join(project_slug(&crate::platform::canonical(&proj).unwrap()));
        // g-1: 무시된 " secret.local" (이름 앞 공백. 원본이 같은 이름을 추적 파일로 더한다), g-2: 같은 브랜치를 다른 worktree가 씀,
        // g-3: 깨끗함
        std::fs::write(base.join("g-1/a/ secret.local"), "PRIVATE").unwrap();
        let other = tmp.join("other");
        sh(&proj.join("a"), &format!("git worktree add -q --force '{}' ddak/g-2", other.display()));
        std::fs::write(base.join(".ddak-state-g-3.json"), r#"{"started":["install:b\nnpm i"],"done":["install:a\nnpm ci","clone:a/node_modules","venv:a/.venv"],"made":{"venv:a/.venv":[1,2,3,4]}}"#).unwrap();
        sh(&proj.join("a"), "git rm -q --cached .gitignore && rm .gitignore && printf FROM-MAIN > ' secret.local' && git add ' secret.local' && git -c user.name=t -c user.email=t@example.com commit -qm add");
        let made = create(&home, &p, "g", &|_| false, &[]).unwrap();
        assert_eq!(made.name, "g-3", "무시된 파일을 덮을 g-1, 다른 worktree가 쓰는 g-2는 건너뜀");
        assert_eq!(std::fs::read_to_string(base.join("g-1/a/ secret.local")).unwrap(), "PRIVATE", "무시된 파일 그대로");
        assert_eq!(git(&other, &["rev-parse", "HEAD"]).unwrap(), git(&base.join("g-2/a"), &["rev-parse", "HEAD"]).unwrap(), "다른 worktree는 그대로");
        assert_ne!(git(&other, &["rev-parse", "HEAD"]).unwrap(), git(&proj.join("a"), &["rev-parse", "HEAD"]).unwrap());
        let state: serde_json::Value = serde_json::from_slice(&std::fs::read(base.join(".ddak-state-g-3.json")).unwrap()).unwrap();
        assert_eq!(state["done"], serde_json::json!(["venv:a/.venv"]), "설치·복제 성공 기록만 지움");
        assert_eq!(state["started"], serde_json::json!([]));
        assert!(state["made"]["venv:a/.venv"].is_array(), "만든 폴더 기록은 둠");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 끝내기 테스트용 프로젝트: 저장소 a, b와 메모 하나
    fn end_project(tmp: &Path) -> (PathBuf, PathBuf, String) {
        let _ = std::fs::remove_dir_all(tmp);
        let proj = tmp.join("proj");
        for d in ["a", "b"] {
            std::fs::create_dir_all(proj.join(d)).unwrap();
            sh(&proj.join(d), INIT);
        }
        std::fs::write(proj.join("notes.md"), "n").unwrap();
        let p = proj.to_string_lossy().into_owned();
        (proj, tmp.join("home"), p)
    }
    const COMMIT: &str = "git add -A && git -c user.name=t -c user.email=t@example.com commit -qm work";

    // 작업그룹 끝내기: 커밋 안 한 변경이 있으면 끝내지 않고, 병합된 우리 브랜치만 지우고 병합 안 된 것은 남긴다.
    // worktree에서 사용자가 만든 다른 브랜치는 (병합됐어도) 지우지 않는다. 원본과 링크 대상은 그대로.
    #[test]
    fn end_removes_worktrees_and_only_merged_own_branches() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-end-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let branch = |repo: &str, b: &str| git(&proj.join(repo), &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).is_ok();

        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let dest = PathBuf::from(&g.path);
        let st = status(&home, &p, &g.path).unwrap();
        assert!(st.recorded && st.unknown.is_empty() && st.blocked().is_none(), "{st:?}");
        // 커밋 안 한 파일 → 끝내지 않음
        std::fs::write(dest.join("a/new.txt"), "x").unwrap();
        assert_eq!(status(&home, &p, &g.path).unwrap().repos[0].changes, 1);
        assert_eq!(end(&home, &p, &g.path, &Ptys::default(), false).unwrap_err().code, "dirty");
        assert!(dest.join("a/.git").exists());
        // 커밋 → 병합 안 됨 → 그 브랜치는 남기고 나머지는 지움
        sh(&dest.join("a"), COMMIT);
        assert_eq!(status(&home, &p, &g.path).unwrap().repos[0].unmerged, 1);
        let ended = end(&home, &p, &g.path, &Ptys::default(), false).unwrap();
        assert_eq!(ended.kept, vec![Kept { label: "a".into(), branch: "ddak/g-1".into(), reason: "unmerged" }]);
        assert!(branch("a", "ddak/g-1") && !branch("b", "ddak/g-1"));
        assert!(!dest.exists() && !record_path(dest.parent().unwrap(), "g-1").exists());
        assert!(proj.join("notes.md").exists());
        assert!(!git(&proj.join("a"), &["worktree", "list"]).unwrap().contains("g-1"));

        // worktree에서 브랜치를 바꿨으면: 우리 브랜치(병합됨)만 지우고 사용자 브랜치는 둔다
        let g2 = create(&home, &p, "g", &|_| true, &[]).unwrap();
        sh(&PathBuf::from(&g2.path).join("b"), "git checkout -q -b mine");
        end(&home, &p, &g2.path, &Ptys::default(), false).unwrap();
        assert!(branch("b", "mine") && !branch("b", &format!("ddak/{}", g2.name)));

        // 이 프로젝트의 작업그룹이 아니면 거부
        assert!(end(&home, &p, &tmp.join("proj").to_string_lossy(), &Ptys::default(), false).is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 모르거나 덜 된 것이 있으면 아무것도 지우지 않는다 (리뷰 P1): 작업그룹 맨 위에 새로 만든 메모·폴더, .git이 없어진
    // worktree, 기록 없는 작업그룹에서 짐작에 빠진 worktree(원본에서 연결을 끊은 저장소).
    #[test]
    fn end_keeps_everything_it_does_not_know() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-unknown-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let dest = PathBuf::from(&g.path);
        std::fs::write(dest.join("todo.md"), "mine").unwrap();
        std::fs::create_dir_all(dest.join("drafts")).unwrap();
        std::fs::write(dest.join(".DS_Store"), "").unwrap(); // Finder가 만드는 것은 괜찮다
        assert_eq!(status(&home, &p, &g.path).unwrap().unknown, ["drafts", "todo.md"]);
        assert_eq!(end(&home, &p, &g.path, &Ptys::default(), false).unwrap_err().code, "unknown");
        assert!(dest.join("todo.md").exists() && dest.join("a/.git").exists() && dest.join("b/.git").exists());
        std::fs::remove_file(dest.join("todo.md")).unwrap();
        std::fs::remove_dir(dest.join("drafts")).unwrap();

        // .git이 없어진 worktree: 이미 지운 것으로 보지 않는다
        std::fs::write(dest.join("b/work.txt"), "keep").unwrap();
        std::fs::rename(dest.join("b/.git"), tmp.join("b.git")).unwrap();
        assert!(status(&home, &p, &g.path).unwrap().repos[1].incomplete);
        assert_eq!(end(&home, &p, &g.path, &Ptys::default(), false).unwrap_err().code, "incomplete");
        assert!(dest.join("b/work.txt").exists() && dest.join("a/.git").exists());
        std::fs::rename(tmp.join("b.git"), dest.join("b/.git")).unwrap();
        std::fs::remove_file(dest.join("b/work.txt")).unwrap();
        end(&home, &p, &g.path, &Ptys::default(), false).unwrap();
        assert!(!dest.exists());

        // 기록 없는 작업그룹(이전 버전)에서 b를 프로젝트에서 뺐으면, b의 worktree는 모르는 항목
        let g2 = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let dest2 = PathBuf::from(&g2.path);
        std::fs::remove_file(record_path(dest2.parent().unwrap(), &g2.name)).unwrap();
        std::fs::write(dest2.join("b/uncommitted.txt"), "x").unwrap();
        // b를 프로젝트에서 뺀다 (옮김). 지금 프로젝트 모양으로 짐작하면 b가 빠진다
        std::fs::rename(proj.join("b"), tmp.join("b-elsewhere")).unwrap();
        let st = status(&home, &p, &g2.path).unwrap();
        assert!(!st.recorded && st.unknown.contains(&"b".to_string()), "{st:?}");
        assert_eq!(end(&home, &p, &g2.path, &Ptys::default(), false).unwrap_err().code, "unknown");
        assert!(dest2.join("b/uncommitted.txt").exists());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // worktree HEAD에만 있는 커밋(detached HEAD에서 만든 것)이 있으면 끝내지 않는다 (리뷰 P1). 브랜치를 만들어 두면 끝낸다.
    #[test]
    fn end_refuses_commits_on_no_branch() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-detached-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let a = PathBuf::from(&g.path).join("a");
        sh(&a, "git checkout -q --detach && echo x > f.txt");
        sh(&a, COMMIT);
        let st = status(&home, &p, &g.path).unwrap();
        assert_eq!((st.repos[0].unsaved, st.repos[0].unmerged), (1, 0), "{st:?}");
        assert_eq!(end(&home, &p, &g.path, &Ptys::default(), false).unwrap_err().code, "unsaved");
        sh(&a, "git branch saved");
        assert_eq!(status(&home, &p, &g.path).unwrap().repos[0].unsaved, 0);
        end(&home, &p, &g.path, &Ptys::default(), false).unwrap();
        assert!(git(&proj.join("a"), &["rev-parse", "--verify", "--quiet", "refs/heads/saved"]).is_ok());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 다른 worktree(원본 등)에 체크아웃된 우리 브랜치는 지우지 않고 알린다 (리뷰 P1: update-ref -d가 원본의 HEAD를 깨뜨렸다)
    #[test]
    fn end_keeps_branch_checked_out_elsewhere() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-inuse-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        sh(&PathBuf::from(&g.path).join("a"), "git checkout -q -b mine");
        sh(&proj.join("a"), "git checkout -q ddak/g-1");
        let ended = end(&home, &p, &g.path, &Ptys::default(), false).unwrap();
        assert_eq!(ended.kept, vec![Kept { label: "a".into(), branch: "ddak/g-1".into(), reason: "inUse" }]);
        assert_eq!(git(&proj.join("a"), &["branch", "--show-current"]).unwrap(), "ddak/g-1");
        assert!(git(&proj.join("a"), &["rev-parse", "HEAD"]).is_ok());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 상태를 확인하지 못하면 0으로 보지 않고 멈춘다 (리뷰 후속 P1: 원본이 커밋 없는 브랜치면 커밋 수 검사가 실패했는데
    // 브랜치에 없는 커밋 0으로 보고 worktree를 지웠다).
    #[test]
    fn end_stops_when_a_check_fails() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-checkfail-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let a = PathBuf::from(&g.path).join("a");
        sh(&a, "git checkout -q --detach && echo x > f.txt");
        sh(&a, COMMIT);
        sh(&proj.join("a"), "git checkout -q --orphan empty");
        // 그 저장소 줄에만 오류를 남기고, 다른 저장소(b)의 상태는 계속 보인다 (사용자 리포트 2026-12-19)
        std::fs::write(PathBuf::from(&g.path).join("b/new.txt"), "x").unwrap();
        let st = status(&home, &p, &g.path).unwrap();
        assert!(st.repos[0].error.is_some() && st.repos[1].error.is_none() && st.repos[1].changes == 1, "{st:?}");
        assert_eq!(st.blocked().unwrap().0, "git");
        assert_eq!(end(&home, &p, &g.path, &Ptys::default(), false).unwrap_err().code, "git");
        assert!(a.join("f.txt").exists(), "worktree를 지움");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 주 checkout은 git이 알려 주는 git dir = common dir로 판정한다 (리뷰 R1: .git 모양(git_kind)으로 보면 별도 git 폴더·서브모듈의
    // 보조 worktree도 주 checkout으로 보여, 이름이 앞선 보조 worktree a-aux를 골랐다). 주 checkout z-main이 이름순으로 뒤이고 보조
    // worktree는 다른 커밋에 있다. 빼고 만든 a-aux는 기록에 적힌다 (left_out_of)
    #[test]
    fn main_checkout_of_separate_git_dir() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-sepdir-{}", std::process::id()));
        // 별도 git 폴더 (--separate-git-dir), 서브모듈 모양 (git 폴더가 다른 저장소의 .git/modules/<이름>)
        for (case, meta) in [("sep", "meta"), ("sub", "outer/.git/modules/z-main")] {
            let _ = std::fs::remove_dir_all(&tmp);
            let proj = tmp.join("proj");
            std::fs::create_dir_all(&proj).unwrap();
            let meta = tmp.join(meta);
            std::fs::create_dir_all(meta.parent().unwrap()).unwrap();
            sh(&proj, &format!("git init -q --separate-git-dir '{}' z-main", meta.display()));
            let main = proj.join("z-main");
            sh(&main, "git -c user.name=t -c user.email=t@example.com commit -q --allow-empty -m init");
            sh(&main, "git worktree add -q -b aux ../a-aux");
            sh(&proj.join("a-aux"), "git -c user.name=t -c user.email=t@example.com commit -q --allow-empty -m aux");
            let home = tmp.join("home");
            let made = create(&home, &proj.to_string_lossy(), "dev", &|_| true, &[]).unwrap();
            let dest = PathBuf::from(&made.path);
            let names: Vec<String> = std::fs::read_dir(&dest).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            assert_eq!(names, ["z-main"], "{case}");
            let head = |d: &Path| git(d, &["rev-parse", "HEAD"]).unwrap();
            assert_eq!(head(&dest.join("z-main")), head(&main), "{case}: 주 checkout의 커밋에서 시작");
            assert_eq!(left_out_of(&dest), ["a-aux"], "{case}");
        }
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 프로젝트 안 주 checkout의 경로에 줄바꿈이 있어도 주 checkout을 고른다 (리뷰 R3: git dir·common dir을 한 번에 받아 줄로
    // 나눠 비교해서 주 checkout도 아닌 것으로 보고 이름순 앞인 보조 worktree를 골랐다). 보조 a-aux는 다른 커밋에 있다
    #[test]
    #[cfg(unix)]
    fn main_checkout_with_newline_in_path() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-nlmain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let proj = tmp.join("proj");
        let main = proj.join("z-ma\nin");
        std::fs::create_dir_all(&main).unwrap();
        sh(&main, INIT);
        sh(&main, "git worktree add -q -b aux ../a-aux");
        sh(&proj.join("a-aux"), "git -c user.name=t -c user.email=t@example.com commit -q --allow-empty -m aux");
        let made = create(&tmp.join("home"), &proj.to_string_lossy(), "dev", &|_| true, &[]).unwrap();
        let dest = PathBuf::from(&made.path);
        let names: Vec<String> = std::fs::read_dir(&dest).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["z-ma\nin"]);
        let head = |d: &Path| git(d, &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(head(&dest.join("z-ma\nin")), head(&main), "주 checkout의 커밋에서 시작");
        assert_eq!(left_out_of(&dest), ["a-aux"]);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 프로젝트 폴더의 worktree(web: 프로젝트 밖 저장소 server의 worktree)를 지운 뒤에도 끝낼 수 있다 (사용자 리포트 2026-12-19:
    // 기록한 원본 폴더로 git을 돌려 "cannot change to"로 점검이 멈췄다). 그 저장소는 주 checkout(server)에서 보고 지운다.
    // 같은 저장소의 checkout이 프로젝트 안에 둘이면 하나만 만들므로 (group_repos), 주 checkout을 프로젝트 밖에 둔다
    #[test]
    fn end_works_after_source_worktree_removed() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-srcgone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let server = tmp.join("server");
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&server).unwrap();
        std::fs::create_dir_all(&proj).unwrap();
        sh(&server, INIT);
        sh(&server, "git worktree add -q -b w0 ../proj/web");
        let home = tmp.join("home");
        let p = proj.to_string_lossy().into_owned();
        let g = create(&home, &p, "dev", &|_| true, &[]).unwrap();
        let dest = PathBuf::from(&g.path);
        assert!(dest.join("web/.git").is_file());
        sh(&server, "git worktree remove ../proj/web");
        let st = status(&home, &p, &g.path).unwrap();
        assert!(st.repos.iter().all(|r| r.error.is_none()) && st.blocked().is_none(), "{st:?}");
        let ended = end(&home, &p, &g.path, &Ptys::default(), false).unwrap();
        assert!(ended.kept.is_empty(), "{:?}", ended.kept);
        assert!(!dest.exists());
        assert!(git(&server, &["branch", "--list", "ddak/*"]).unwrap().is_empty(), "브랜치가 남음");
        assert!(!git(&server, &["worktree", "list"]).unwrap().contains("dev-1"));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 보관하고 끝내기 (docs/group-cleanup-plan.md 2단계): 변경 모양마다 보관한 뒤 버리고 끝내며, 보관 폴더의 README 순서로 같은
    // 커밋의 새 checkout에 되살리면 인덱스·작업 파일·추적 안 하는 파일이 원래와 같다. 빈 패치·tar는 만들지 않는다 (계획 리뷰 R6)
    #[test]
    #[cfg(unix)]
    fn archive_and_end_restores_each_case() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-archive-{}", std::process::id()));
        // (이름, 변경을 만드는 명령, 보관 폴더에 있어야 할 파일)
        let cases: [(&str, &str, &[&str]); 6] = [
            ("untracked", "echo u > u.txt && mkdir -p d && echo v > d/v.txt", &["untracked.tar"]),
            ("staged", "echo B > f && git add f", &["staged.patch"]),
            ("unstaged", "echo B > f", &["unstaged.patch"]),
            ("all", "echo B > f && git add f && echo C > f && echo G > g && echo u > u.txt", &["staged.patch", "unstaged.patch", "untracked.tar"]),
            ("staged-new-deleted", "echo n > n.txt && git add n.txt && rm n.txt", &["staged.patch", "unstaged.patch"]),
            ("index-only", "echo B > f && git add f && echo A > f", &["staged.patch", "unstaged.patch"]),
        ];
        for (case, change, files) in cases {
            let _ = std::fs::remove_dir_all(&tmp);
            let proj = tmp.join("proj");
            let a = proj.join("a");
            std::fs::create_dir_all(&a).unwrap();
            sh(&a, "git init -q && echo A > f && echo g > g && echo 'ign*' > .gitignore");
            sh(&a, COMMIT);
            let home = tmp.join("home");
            let p = proj.to_string_lossy().into_owned();
            let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
            let wt = PathBuf::from(&g.path).join("a");
            sh(&wt, change);
            std::fs::write(wt.join("ignored.log"), "x").unwrap(); // 무시된 파일은 보관하지 않고, 남아 있어도 끝낸다
            // 원래 상태: 인덱스 tree, 작업 파일 tree, 추적 안 하는 파일
            let state = |dir: &Path| {
                let index = git(dir, &["write-tree"]).unwrap();
                let tmp_index = tmp.join(format!("state-index-{}", dir.file_name().unwrap().to_string_lossy()));
                std::fs::copy(git(dir, &["rev-parse", "--path-format=absolute", "--git-path", "index"]).unwrap(), &tmp_index).unwrap();
                git_index(dir, &tmp_index, &["add", "-u"]).unwrap();
                let work = git_index(dir, &tmp_index, &["write-tree"]).unwrap();
                let mut untracked: Vec<(String, String)> = git(dir, &["ls-files", "--others", "--exclude-standard"])
                    .unwrap()
                    .lines()
                    .map(|f| (f.to_string(), std::fs::read_to_string(dir.join(f)).unwrap()))
                    .collect();
                untracked.sort();
                (index, work, untracked)
            };
            let before = state(&wt);
            let head = git(&wt, &["rev-parse", "HEAD"]).unwrap();
            assert_eq!(status(&home, &p, &g.path).unwrap().blocked().unwrap().0, "dirty", "{case}");
            let ended = end(&home, &p, &g.path, &Ptys::default(), true).unwrap();
            assert!(!PathBuf::from(&g.path).exists(), "{case}: 끝내지 않음");
            assert_eq!(ended.archived.len(), 1, "{case}");
            let out = PathBuf::from(&ended.archived[0]).join("a");
            let mut got: Vec<String> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            got.sort();
            let mut want: Vec<String> = files.iter().map(|f| f.to_string()).chain(["README.txt".into(), "head".into()]).collect();
            want.sort();
            assert_eq!(got, want, "{case}");
            // README 순서로 되살린다 (첫 단계는 그 커밋의 checkout: 새 worktree로)
            let restore = tmp.join("restore");
            sh(&a, &format!("git worktree add -q --detach '{}' {head}", restore.display()));
            let readme = std::fs::read_to_string(out.join("README.txt")).unwrap();
            for step in readme.lines().filter_map(|l| l.strip_prefix("  ")).skip(1) {
                let file = |w: &str| if ["staged.patch", "unstaged.patch", "untracked.tar"].contains(&w) { format!("'{}'", out.join(w).display()) } else { w.to_string() };
                let cmd = step.split(' ').map(file).collect::<Vec<_>>().join(" ");
                sh(&restore, &cmd);
            }
            assert_eq!(state(&restore), before, "{case}: 되살린 상태가 다름");
            sh(&a, &format!("git worktree remove --force '{}'", restore.display()));
        }
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 보관을 확인하지 못하면 아무것도 버리지 않고 끝내지 않는다: 이름에 줄바꿈이 든 추적 안 하는 파일은 tar 목록과 맞지 않는다
    #[test]
    #[cfg(unix)]
    fn archive_failure_discards_nothing() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-archfail-{}", std::process::id()));
        let (_proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let a = PathBuf::from(&g.path).join("a");
        std::fs::write(a.join("we\nird"), "keep").unwrap();
        std::fs::write(a.join("plain"), "keep").unwrap();
        let err = end(&home, &p, &g.path, &Ptys::default(), true).unwrap_err();
        assert_eq!(err.code, "archive", "{err:?}");
        assert!(a.join("we\nird").exists() && a.join("plain").exists(), "버림");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 보관하고 버린 뒤 끝내기가 실패해도 (잠긴 worktree라 remove가 거부) 보관한 폴더를 오류와 함께 알리고, 다시 끝낼 때(이미
    // 깨끗해 새로 보관하지 않음)도 기록의 그 폴더를 알린다 (리뷰 R2)
    #[test]
    fn archive_path_survives_a_failed_end() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-archlock-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let a = PathBuf::from(&g.path).join("a");
        std::fs::write(a.join("new.txt"), "keep").unwrap();
        sh(&proj.join("a"), &format!("git worktree lock '{}'", a.display()));
        let err = end(&home, &p, &g.path, &Ptys::default(), true).unwrap_err();
        assert_eq!((err.code, err.stopped, err.archived.len()), ("git", true, 1), "{err:?}");
        let out = PathBuf::from(&err.archived[0]);
        assert!(out.join("a/untracked.tar").is_file() && !a.join("new.txt").exists(), "보관하고 버린 뒤 멈춰야 함");
        sh(&proj.join("a"), &format!("git worktree unlock '{}'", a.display()));
        let ended = end(&home, &p, &g.path, &Ptys::default(), true).unwrap();
        assert_eq!(ended.archived, err.archived, "다시 끝낼 때도 앞서 보관한 곳을 알림");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 만든 기록이 없는 옛 그룹도 보관한 곳을 잃지 않는다 (리뷰 R2 재리뷰): 보관 목록은 만든 기록과 따로 적어, 기록 없음 →
    // 브랜치는 모두 남김(noRecord) 보호도 그대로다
    #[test]
    fn archive_path_survives_a_failed_end_without_record() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-archnorec-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let dest = PathBuf::from(&g.path);
        let record = record_path(dest.parent().unwrap(), &g.name);
        std::fs::remove_file(&record).unwrap();
        let a = dest.join("a");
        std::fs::write(a.join("new.txt"), "keep").unwrap();
        sh(&proj.join("a"), &format!("git worktree lock '{}'", a.display()));
        let err = end(&home, &p, &g.path, &Ptys::default(), true).unwrap_err();
        assert_eq!((err.code, err.archived.len()), ("git", 1), "{err:?}");
        assert!(!record.exists(), "만든 기록을 새로 만들면 noRecord 보호가 바뀐다");
        sh(&proj.join("a"), &format!("git worktree unlock '{}'", a.display()));
        let ended = end(&home, &p, &g.path, &Ptys::default(), true).unwrap();
        assert_eq!(ended.archived, err.archived, "다시 끝낼 때도 앞서 보관한 곳을 알림");
        let reasons: Vec<&str> = ended.kept.iter().map(|k| k.reason).collect();
        assert_eq!(reasons, ["noRecord", "noRecord"], "{:?}", ended.kept);
        assert!(!archived_path(dest.parent().unwrap(), &g.name).exists(), "끝내면 보관 목록 파일도 지움");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // tar가 오류를 많이 내도 (읽을 수 없는 추적 안 하는 파일 수천 개) 멈추지 않고 보관 오류로 돌아오며 아무것도 버리지 않는다
    // (리뷰 R3: 목록을 표준 입력으로 쓰는 동안 오류 출력 파이프가 차서 서로 기다렸다)
    #[test]
    #[cfg(unix)]
    fn archive_tar_errors_do_not_hang() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-tarerr-{}", std::process::id()));
        let (_proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let a = PathBuf::from(&g.path).join("a");
        let locked = a.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        for i in 0..3000 {
            std::fs::write(locked.join(format!("file-with-a-fairly-long-name-to-fill-the-error-pipe-{i:05}.txt")), "x").unwrap();
        }
        sh(&locked, "chmod 000 *");
        let started = std::time::Instant::now();
        let err = end(&home, &p, &g.path, &Ptys::default(), true).unwrap_err();
        assert!(started.elapsed() < std::time::Duration::from_secs(60), "{:?}", started.elapsed());
        assert_eq!(err.code, "archive", "{}", err.detail.chars().take(200).collect::<String>());
        assert!(locked.join("file-with-a-fairly-long-name-to-fill-the-error-pipe-00000.txt").exists(), "버림");
        sh(&locked, "chmod 644 *");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 남은 것 정리 (docs/group-cleanup-plan.md 3단계): 탭이 없는 작업그룹 폴더와 폴더 없는 ddak/* 브랜치를 보이고, 병합됐거나 다른
    // 브랜치에 있는 것은 지우기, 병합 안 된 것은 보관 태그를 단 뒤 지우기. 쓰는 중·그새 움직임·폴더가 있는 브랜치는 지우지 않는다.
    // 정리하면 그 번호를 새 작업그룹이 다시 쓴다
    #[test]
    fn leftovers_list_and_cleanup() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-leftover-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let a = proj.join("a");
        let none = |_: &Path| false;
        let g1 = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let g2 = create(&home, &p, "g", &|_| true, &[]).unwrap();
        sh(&PathBuf::from(&g2.path).join("a"), "echo x > f.txt");
        sh(&PathBuf::from(&g2.path).join("a"), COMMIT);
        let ended = end(&home, &p, &g2.path, &Ptys::default(), false).unwrap();
        assert_eq!(ended.kept.len(), 1, "{:?}", ended.kept);
        // g-1은 탭이 쓴다 (open). g-1의 브랜치는 폴더가 있어 빠진다
        let l = leftovers(&home, &p, &[g1.path.clone()], &none, true).unwrap();
        assert!(l.groups.is_empty(), "{:?}", l.groups);
        let names: Vec<&str> = l.branches.iter().map(|b| b.branch.as_str()).collect();
        assert_eq!(names, ["ddak/g-2"]);
        let b = &l.branches[0];
        assert_eq!((b.label.as_str(), b.unmerged, b.elsewhere, b.in_use), ("a", Some(1), false, None));
        // 탭이 없으면 g-1도 남은 작업그룹으로, 끝내기와 같은 점검과 함께. 터미널이 돌면(busy) 빠진다
        let l2 = leftovers(&home, &p, &[], &none, true).unwrap();
        assert_eq!(l2.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["g-1"]);
        assert!(l2.groups[0].status.as_ref().is_some_and(|s| s.blocked().is_none()));
        assert!(leftovers(&home, &p, &[], &|_| true, false).unwrap().groups.is_empty());
        // 병합 안 된 것은 그냥 지우지 않는다. 보관 태그를 달고 지우면 태그가 그 커밋을 가리킨다
        assert_eq!(cleanup_branch(&home, &p, &b.repo, &b.branch, &b.sha, false).unwrap_err().code, "unmerged");
        let tag = cleanup_branch(&home, &p, &b.repo, &b.branch, &b.sha, true).unwrap().unwrap();
        assert!(tag.starts_with("archive/ddak/g-2-"), "{tag}");
        assert_eq!(git(&a, &["rev-parse", &format!("refs/tags/{tag}")]).unwrap(), b.sha);
        assert!(git(&a, &["rev-parse", "--verify", "--quiet", "refs/heads/ddak/g-2"]).is_err());
        // 번호가 비어 새 작업그룹은 다시 g-2 (g-1은 쓰는 중)
        let busy1 = |d: &Path| d.ends_with("g-1");
        assert_eq!(create(&home, &p, "g", &busy1, &[]).unwrap().name, "g-2");
        // 병합된 것·다른 브랜치에 있는 것은 그냥 지운다
        sh(&a, "git branch ddak/x-9 && git checkout -q -b side && echo y > y.txt && git add -A && git -c user.name=t -c user.email=t@example.com commit -qm side && git branch ddak/y-1 && git checkout -q -");
        let l3 = leftovers(&home, &p, &[], &none, true).unwrap();
        let find = |l: &Leftovers, n: &str| l.branches.iter().find(|b| b.branch == n).map(|b| (b.repo.clone(), b.sha.clone(), b.unmerged, b.elsewhere)).unwrap();
        let (repo, sha, unmerged, _) = find(&l3, "ddak/x-9");
        assert_eq!(unmerged, Some(0));
        assert_eq!(cleanup_branch(&home, &p, &repo, "ddak/x-9", &sha, false).unwrap(), None);
        let (repo, sha, unmerged, elsewhere) = find(&l3, "ddak/y-1");
        assert_eq!((unmerged, elsewhere), (Some(1), true));
        cleanup_branch(&home, &p, &repo, "ddak/y-1", &sha, false).unwrap();
        // 그새 움직인 브랜치·쓰는 중인 브랜치·작업그룹 폴더가 있는 브랜치는 지우지 않는다
        sh(&a, "git branch ddak/m-1");
        let old = git(&a, &["rev-parse", "ddak/m-1"]).unwrap();
        sh(&a, "git branch -f ddak/m-1 side");
        assert_eq!(cleanup_branch(&home, &p, &repo, "ddak/m-1", &old, false).unwrap_err().code, "changed");
        sh(&a, &format!("git branch ddak/u-1 && git worktree add -q '{}' ddak/u-1", tmp.join("elsewhere").display()));
        let sha = git(&a, &["rev-parse", "ddak/u-1"]).unwrap();
        assert_eq!(cleanup_branch(&home, &p, &repo, "ddak/u-1", &sha, true).unwrap_err().code, "inUse");
        let sha = git(&a, &["rev-parse", "ddak/g-1"]).unwrap();
        assert_eq!(cleanup_branch(&home, &p, &repo, "ddak/g-1", &sha, true).unwrap_err().code, "inGroup");
        assert!(["ddak/m-1", "ddak/u-1", "ddak/g-1"].iter().all(|b| git(&a, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).is_ok()));
        // 프로젝트 밖 경로나 ddak/ 아닌 브랜치는 받지 않는다
        assert!(cleanup_branch(&home, &p, &tmp.to_string_lossy(), "ddak/m-1", &old, true).is_err());
        assert!(cleanup_branch(&home, &p, &repo, "side", &old, true).is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 정리 창에서 끝낼 때 (leftover): 지금 탭이 쓰는 폴더면, 잠근 뒤 그 안에서 터미널이 돌면 세션을 끝내지 않고 inUse로 거절한다
    // (리뷰 R3). 쓰는 것이 없으면 끝낸다
    #[test]
    #[cfg(unix)]
    fn leftover_end_refuses_groups_in_use() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-leftuse-{}", std::process::id()));
        let (_proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let dest = PathBuf::from(&g.path);
        let real = crate::platform::canonical(&dest).unwrap();
        let ptys = Ptys::default();
        let err = end_with(&home, &p, &g.path, &ptys, false, Some(&[dest.join("a").to_string_lossy().into_owned()]), &|_| false, &|| ()).unwrap_err();
        assert_eq!((err.code, err.stopped), ("inUse", false));
        crate::pty::test_open(&ptys, 1, &dest, &["/bin/sh", "-c", "sleep 30"]);
        let err = end_with(&home, &p, &g.path, &ptys, false, Some(&[]), &|_| false, &|| ()).unwrap_err();
        assert_eq!((err.code, err.stopped), ("inUse", false));
        assert!(crate::pty::running_under(&ptys, &real), "도는 터미널을 끝냄");
        assert!(dest.join("a/.git").exists());
        crate::pty::stop_under(&ptys, &real);
        end_with(&home, &p, &g.path, &ptys, false, Some(&[]), &|_| false, &|| ()).unwrap();
        assert!(!dest.exists());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 정리 창이 탭 목록을 읽은 뒤 새 작업그룹이 그 남은 폴더를 다시 써도 (탭은 아직 터미널이 없음), 오래된 목록으로 끝내지 않는다:
    // 만들기가 적은 폴더(Claims)라 inUse. 탭이 없어졌다고 알리면(release) 끝낸다 (리뷰 R3 재리뷰)
    #[test]
    fn leftover_end_respects_folders_handed_to_new_tabs() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-claim-{}", std::process::id()));
        let (_proj, home, p) = end_project(&tmp);
        let (ptys, claims) = (Ptys::default(), Claims::default());
        let g = create_claimed(&home, &p, "g", &[], &[], &ptys, &claims).unwrap();
        let real = crate::platform::canonical(&g.path).unwrap();
        release(&claims, &[Release { path: g.path.clone(), claim: g.claim.unwrap() }]); // 그 탭을 닫음 → 남은 작업그룹
        let snapshot: Vec<String> = Vec::new(); // 정리 창이 읽은 탭 목록 (탭 없음)
        // 그 뒤 새 작업그룹이 그 폴더를 다시 쓴다 (탭은 생겼지만 정리 창의 목록에는 없다)
        let again = create_claimed(&home, &p, "g", &[], &[], &ptys, &claims).unwrap();
        assert_eq!(again.name, g.name);
        assert_ne!(again.claim, g.claim);
        // 옛 탭의 늦은 알림(옛 번호)은 새 탭의 표시를 지우지 않는다 (리뷰 R4)
        release(&claims, &[Release { path: g.path.clone(), claim: g.claim.unwrap() }]);
        assert!(claims.has(&real), "늦은 알림이 새 표시를 지움");
        let err = end_claimed(&home, &p, &g.path, &ptys, &claims, false, Some(&snapshot)).unwrap_err();
        assert_eq!((err.code, err.stopped), ("inUse", false));
        assert!(PathBuf::from(&g.path).join("a/.git").exists());
        release(&claims, &[Release { path: again.path.clone(), claim: again.claim.unwrap() }]); // 그 탭도 닫음
        end_claimed(&home, &p, &g.path, &ptys, &claims, false, Some(&snapshot)).unwrap();
        assert!(!PathBuf::from(&g.path).exists());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 끝내는 중(hold)인 남은 폴더는 새 작업그룹이 다시 쓰지 않고 다음 번호를 쓴다 (리뷰 R3 재리뷰)
    #[test]
    fn create_skips_folders_being_ended() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-ending-{}", std::process::id()));
        let (_proj, home, p) = end_project(&tmp);
        let (ptys, claims) = (Ptys::default(), Claims::default());
        let g = create_claimed(&home, &p, "g", &[], &[], &ptys, &claims).unwrap();
        claims.0.lock().unwrap().by_path.clear();
        let real = crate::platform::canonical(&g.path).unwrap();
        {
            let _ending = crate::pty::hold(&ptys, &real);
            assert_eq!(create_claimed(&home, &p, "g", &[], &[], &ptys, &claims).unwrap().name, "g-2");
        }
        // 끝내기가 끝나면 (hold를 놓음) 다시 쓸 수 있다
        claims.0.lock().unwrap().by_path.clear();
        let busy2 = vec![PathBuf::from(&g.path).with_file_name("g-2").to_string_lossy().into_owned()];
        assert_eq!(create_claimed(&home, &p, "g", &busy2, &[], &ptys, &claims).unwrap().name, "g-1");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 끝내기는 그 폴더의 표시를 잠금(hold) 안에서 지우고, 잠금 동안에는 폴더·브랜치가 이미 지워졌어도 새 작업그룹이 그 번호를
    // 고르지 않는다 (리뷰 R4·R5: 잠금을 놓은 뒤 지우면 그 사이 같은 번호로 새로 만든 그룹의 표시를 지웠고, 폴더가 없으면 끝내는
    // 중인지 보지 않았다)
    #[test]
    fn end_forgets_claim_inside_hold_and_create_waits_for_it() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-hold-{}", std::process::id()));
        let (_proj, home, p) = end_project(&tmp);
        let (ptys, claims) = (Ptys::default(), Claims::default());
        let g = create_claimed(&home, &p, "g", &[], &[], &ptys, &claims).unwrap();
        let real = real_path(Path::new(&g.path));
        // 끝내기의 "끝낸 뒤·잠금을 놓기 전": 폴더와 브랜치는 이미 없다. 그때 새 작업그룹은 g-1을 고르지 않고, 표시를 지우는 것도
        // 잠금 안이다
        let inside = std::cell::RefCell::new(None);
        let on_done = || {
            assert!(!PathBuf::from(&g.path).exists(), "끝낸 뒤여야 함");
            let made = create_claimed(&home, &p, "g", &[], &[], &ptys, &claims).unwrap();
            *inside.borrow_mut() = Some((crate::pty::ending_under(&ptys, &real), made.name));
            claims.0.lock().unwrap().by_path.remove(&real);
        };
        end_with(&home, &p, &g.path, &ptys, false, None, &|_| false, &on_done).unwrap();
        assert_eq!(inside.into_inner(), Some((true, "g-2".to_string())));
        // 잠금을 놓은 뒤에는 다시 g-1을 쓰고, 그 표시는 남는다
        let again = create_claimed(&home, &p, "g", &[PathBuf::from(&g.path).with_file_name("g-2").to_string_lossy().into_owned()], &[], &ptys, &claims).unwrap();
        assert_eq!(again.name, "g-1");
        assert!(claims.has(&real));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 작업공간 폴더를 읽지 못하면 남은 것을 빈 목록으로 보이지 않고, 브랜치도 "그 이름의 폴더 없음"으로 지우지 않는다 (리뷰 R2)
    #[test]
    #[cfg(unix)]
    fn leftovers_stop_when_folders_cannot_be_read() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-leftperm-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let base = PathBuf::from(&g.path).parent().unwrap().to_path_buf();
        let a = proj.join("a");
        // 그룹 폴더가 있는 ddak/g-1을 다른 브랜치로 바꿔 쓰는 중이 아니게
        sh(&PathBuf::from(&g.path).join("a"), "git checkout -q -b other");
        let sha = git(&a, &["rev-parse", "ddak/g-1"]).unwrap();
        sh(&base, "chmod 000 .");
        let listed = leftovers(&home, &p, &[], &|_| false, true);
        let cleaned = cleanup_branch(&home, &p, &a.to_string_lossy(), "ddak/g-1", &sha, true);
        sh(&tmp, &format!("chmod 755 '{}'", base.display()));
        assert!(listed.is_err(), "읽지 못했는데 목록을 돌려줌");
        assert!(cleaned.is_err(), "읽지 못했는데 지움");
        assert!(git(&a, &["rev-parse", "--verify", "--quiet", "refs/heads/ddak/g-1"]).is_ok());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 정리 창을 닫을 때 빈 작업공간 폴더만 지운다 (.DS_Store만 있어도 빈 것)
    #[test]
    fn removes_only_empty_workspace_folder() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join(".DS_Store"), "").unwrap();
        remove_if_empty(&tmp);
        assert!(!tmp.exists());
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join(".ddak-group-g-1.json"), "{}").unwrap();
        remove_if_empty(&tmp);
        assert!(tmp.join(".ddak-group-g-1.json").exists());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 끝내기 창의 "브랜치 만들기": 어느 브랜치에도 없는 커밋에 ddak-keep 브랜치를 만들면 끝낼 수 있고, 그 브랜치는 남고 알린다.
    // 보관하고 끝내기도 커밋 안 한 변경 말고 막는 것(브랜치에 없는 커밋)이 있으면 하지 않는다
    #[test]
    fn keep_branch_lets_the_group_end() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-keep-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let a = PathBuf::from(&g.path).join("a");
        sh(&a, "git checkout -q --detach && echo x > f.txt");
        sh(&a, COMMIT);
        assert_eq!(end(&home, &p, &g.path, &Ptys::default(), true).unwrap_err().code, "unsaved");
        let branch = keep_branch(&home, &p, &g.path, "a").unwrap();
        assert!(branch.starts_with("ddak-keep/g-1-"), "{branch}");
        assert_eq!(status(&home, &p, &g.path).unwrap().repos[0].unsaved, 0);
        let ended = end(&home, &p, &g.path, &Ptys::default(), false).unwrap();
        assert!(ended.kept.contains(&Kept { label: "a".into(), branch: branch.clone(), reason: "keep" }), "{:?}", ended.kept);
        assert!(git(&proj.join("a"), &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok());
        assert!(ended.archived.is_empty());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 확인한 커밋에서 브랜치가 움직였으면 지우지 않는다 (리뷰 후속 P2: git branch -d는 upstream이 있으면 원본 HEAD가 아니라
    // upstream 기준이라, upstream에만 있는 새 커밋으로 옮겨진 브랜치를 지웠다). 지우는 명령 직전에 브랜치를 옮기는 git
    // 래퍼로 순서를 정한다. upstream은 같은 저장소의 브랜치(remote ".")로 둔다.
    // (Windows는 .sh 래퍼를 git 대신 바로 실행하지 못해 유닉스에서만)
    #[test]
    #[cfg(unix)]
    fn end_keeps_branch_moved_after_check() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-moved-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let repo = proj.join("a");
        sh(&PathBuf::from(&g.path).join("a"), "git checkout -q -b mine");
        sh(&repo, "git branch up ddak/g-1 && git branch -q -u up ddak/g-1");
        let mark = tmp.join("moved");
        let wrapper = tmp.join("git-wrapper.sh");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\ncase \" $* \" in *\" -d \"*ddak/g-1*)\n  if [ ! -e '{m}' ]; then touch '{m}'; sha=$(git -C '{r}' commit-tree 'HEAD^{{tree}}' -p HEAD -m later); git -C '{r}' update-ref refs/heads/up \"$sha\"; git -C '{r}' update-ref refs/heads/ddak/g-1 \"$sha\"; fi;;\nesac\nexec git \"$@\"\n",
                m = mark.display(),
                r = repo.display()
            ),
        )
        .unwrap();
        sh(&tmp, "chmod +x git-wrapper.sh");
        TEST_GIT.with(|g| *g.borrow_mut() = Some(wrapper.clone()));
        let ended = end(&home, &p, &g.path, &Ptys::default(), false);
        TEST_GIT.with(|g| *g.borrow_mut() = None);
        assert!(mark.exists(), "래퍼가 끼어들지 않음");
        assert_eq!(ended.unwrap().kept, vec![Kept { label: "a".into(), branch: "ddak/g-1".into(), reason: "changed" }]);
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", "ddak/g-1"]).as_deref(), Ok("later"));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 원본에서 rebase 중인 브랜치는 (HEAD가 detached여도) 쓰는 중이라 지우지 않는다 (git branch -d와 같은 검사)
    #[test]
    fn end_keeps_branch_being_rebased() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-rebase-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let repo = proj.join("a");
        sh(&PathBuf::from(&g.path).join("a"), "git checkout -q -b mine");
        sh(&repo, "git checkout -q ddak/g-1 && echo y > r.txt");
        sh(&repo, COMMIT);
        // 커밋 하나를 다시 적용한 뒤 exec가 실패해서 rebase가 멈춘다 (HEAD는 detached, 같은 커밋)
        let _ = Command::new("git").arg("-C").arg(&repo).args(["rebase", "-q", "--exec", "false", "HEAD~1"]).output();
        assert!(git(&repo, &["branch", "--show-current"]).unwrap().is_empty(), "rebase가 멈추지 않음");
        let ended = end(&home, &p, &g.path, &Ptys::default(), false).unwrap();
        assert_eq!(ended.kept, vec![Kept { label: "a".into(), branch: "ddak/g-1".into(), reason: "inUse" }]);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 브랜치를 쓰는지 확인하지 못하면 (다른 worktree의 HEAD를 읽지 못함) 지우지 않고 남긴다 (리뷰 후속 P2: 빈 내용으로
    // 보고 그 worktree가 체크아웃한 브랜치를 지웠다). (Windows는 chmod 000으로 읽기를 막지 못해 유닉스에서만)
    #[test]
    #[cfg(unix)]
    fn end_keeps_branch_it_cannot_check() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-unchecked-{}", std::process::id()));
        let (proj, home, p) = end_project(&tmp);
        let g = create(&home, &p, "g", &|_| true, &[]).unwrap();
        let repo = proj.join("a");
        sh(&PathBuf::from(&g.path).join("a"), "git checkout -q -b mine");
        sh(&repo, &format!("git worktree add -q '{}' ddak/g-1", tmp.join("other").display()));
        let head = repo.join(".git/worktrees/other/HEAD");
        sh(&tmp, &format!("chmod 000 '{}'", head.display()));
        let ended = end(&home, &p, &g.path, &Ptys::default(), false);
        sh(&tmp, &format!("chmod 644 '{}'", head.display()));
        assert_eq!(ended.unwrap().kept, vec![Kept { label: "a".into(), branch: "ddak/g-1".into(), reason: "unchecked" }]);
        assert_eq!(git(&tmp.join("other"), &["branch", "--show-current"]).unwrap(), "ddak/g-1");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 리뷰 후속 P1: 이름을 정한 뒤 (또는 마지막 확인 뒤) 다른 프로세스가 같은 브랜치를 만들어도 그 브랜치를 지우지 않는다.
    // 브랜치를 만드는 명령 직전에 외부 브랜치(고유 커밋)를 만드는 git 래퍼로 실행 순서를 정한다. (유닉스에서만, 위와 같이)
    #[test]
    #[cfg(unix)]
    fn never_deletes_branch_created_by_others() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-race-{}", std::process::id()));
        let proj = shared_repo_project(&tmp, &[]);
        let server = proj.join("server");
        let mark = tmp.join("raced");
        let wrapper = tmp.join("git-wrapper.sh");
        // rev-parse(확인)는 그냥 통과시키고, ddak/dev-1을 만드는 첫 명령 직전에 한 번만 끼어든다
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\ncase \" $* \" in *\" rev-parse \"*) ;; *\" ddak/dev-1 \"*|*\" refs/heads/ddak/dev-1 \"*)\n  if [ ! -e '{m}' ]; then touch '{m}'; sha=$(git -C '{r}' commit-tree 'HEAD^{{tree}}' -p HEAD -m external); git -C '{r}' branch ddak/dev-1 \"$sha\"; fi;;\nesac\nexec git \"$@\"\n",
                m = mark.display(),
                r = server.display()
            ),
        )
        .unwrap();
        sh(&tmp, "chmod +x git-wrapper.sh");
        TEST_GIT.with(|g| *g.borrow_mut() = Some(wrapper.clone()));
        let result = create(&tmp.join("home"), &proj.to_string_lossy(), "dev", &|_| true, &[]);
        TEST_GIT.with(|g| *g.borrow_mut() = None);

        assert!(mark.exists(), "래퍼가 끼어들지 않음");
        assert_eq!(result.unwrap_err().code, "git");
        let external = git(&server, &["log", "-1", "--format=%s", "ddak/dev-1"]);
        assert_eq!(external.as_deref(), Ok("external"), "외부 브랜치가 지워지거나 바뀜");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    fn valid_branch(name: &str) -> bool {
        Command::new("git").args(["check-ref-format", "--branch", name]).output().unwrap().status.success()
    }

    // 리뷰 지적 4: 항목 이름에서 만든 브랜치가 git이 받는 이름이어야 한다
    #[test]
    fn branch_names_are_valid() {
        for s in ["z.lock", "a.", "..x", ".hidden", "리뷰", "a..b", "x.lock.lock", "-a", "a/b", "a b", "@{u}", "a.lock."] {
            let b = branch_safe(s);
            assert!(valid_branch(&format!("ddak/{b}-1")) && valid_branch(&format!("ddak/n-{b}")), "{s} → {b}");
        }
    }

    // 프로젝트: server(저장소)와 그 worktree들 (같은 저장소의 두 번째부터 브랜치에 항목 이름이 붙는다)
    fn shared_repo_project(tmp: &Path, worktrees: &[&str]) -> PathBuf {
        let _ = std::fs::remove_dir_all(tmp);
        let proj = tmp.join("proj");
        std::fs::create_dir_all(proj.join("server")).unwrap();
        sh(&proj.join("server"), INIT);
        for (i, w) in worktrees.iter().enumerate() {
            sh(&proj.join("server"), &format!("git worktree add -q -b w{i} '../{w}'"));
        }
        proj
    }

    // 주 checkout 경로에 줄바꿈이 있어도 원본을 찾는다 (리뷰 R1: --porcelain을 줄로 나눠 경로를 잘랐다). 윈도에는 그런 이름이 없다.
    // 주 checkout은 프로젝트 밖 (위 시험과 같은 이유)
    #[test]
    #[cfg(unix)]
    fn end_finds_main_checkout_with_newline_in_path() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-nlpath-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let proj = tmp.join("proj");
        let main = tmp.join("ser\nver");
        std::fs::create_dir_all(&main).unwrap();
        std::fs::create_dir_all(&proj).unwrap();
        sh(&main, INIT);
        sh(&main, "git worktree add -q -b w0 ../proj/web");
        let home = tmp.join("home");
        let p = proj.to_string_lossy().into_owned();
        let g = create(&home, &p, "dev", &|_| true, &[]).unwrap();
        sh(&main, "git worktree remove ../proj/web");
        let st = status(&home, &p, &g.path).unwrap();
        assert!(st.repos.iter().all(|r| r.error.is_none()), "{st:?}");
        assert!(end(&home, &p, &g.path, &Ptys::default(), false).unwrap().kept.is_empty());
        assert!(git(&main, &["branch", "--list", "ddak/*"]).unwrap().is_empty(), "브랜치가 남음");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 리뷰 지적 1: git 명령이 실패해도 그 명령이 만든 브랜치·worktree 등록은 지운다 (훅 실패 등). 앞서 만든 저장소(a)의 것도
    #[test]
    fn failed_add_cleans_up_its_own_branch() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let proj = tmp.join("proj");
        for d in ["a", "web"] {
            std::fs::create_dir_all(proj.join(d)).unwrap();
            sh(&proj.join(d), INIT);
        }
        let web = proj.join("web");
        let home = tmp.join("home");
        let p = proj.to_string_lossy().into_owned();
        // web(두 번째 항목)을 만들 때 실패하는 post-checkout 훅
        let hook = web.join(".git/hooks/post-checkout");
        std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
        sh(&web, "chmod +x .git/hooks/post-checkout");
        assert_eq!(create(&home, &p, "dev", &|_| true, &[]).unwrap_err().code, "git");
        for d in ["a", "web"] {
            assert!(git(&proj.join(d), &["branch", "--list", "ddak/*"]).unwrap().is_empty(), "{d}: 브랜치가 남음");
            let list = git(&proj.join(d), &["worktree", "list"]).unwrap();
            assert!(!list.contains("dev-1"), "{list}");
        }
        // 남은 것이 없으니 다시 하면 같은 이름으로 된다
        std::fs::remove_file(&hook).unwrap();
        assert_eq!(create(&home, &p, "dev", &|_| true, &[]).unwrap().name, "dev-1");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    // 같은 저장소(git common dir)의 checkout이 프로젝트에 여럿이면 주 checkout 하나만 만든다 (docs/group-cleanup-plan.md 1단계,
    // 사용자 결정 2026-12-19). 보조 worktree는 그룹 폴더에 만들지도 링크하지도 않는다. 이름을 정할 때 만들 브랜치가 이미 있으면
    // 그 번호를 건너뛴다. 주 checkout이 프로젝트 밖이면 프로젝트 안의 worktree 중 이름순 첫째 하나
    #[test]
    fn one_worktree_per_repository() {
        let tmp = std::env::temp_dir().join(format!("ddak-wt-onerepo-{}", std::process::id()));
        let proj = shared_repo_project(&tmp, &["web", "z.lock", "리뷰"]);
        let server = proj.join("server");
        sh(&server, "git branch ddak/dev-1");
        let home = tmp.join("home");
        let made = create(&home, &proj.to_string_lossy(), "dev", &|_| true, &[]).unwrap();
        assert_eq!(made.name, "dev-2", "ddak/dev-1이 이미 있어서 dev-1은 건너뛴다");
        let dest = PathBuf::from(&made.path);
        let names: Vec<String> = std::fs::read_dir(&dest).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["server"]);
        assert_eq!(git(&dest.join("server"), &["branch", "--show-current"]).unwrap(), "ddak/dev-2");
        assert_eq!(git(&server, &["branch", "--list", "ddak/*"]).unwrap().lines().count(), 2, "ddak/dev-1, ddak/dev-2만");

        // 주 checkout이 프로젝트 밖: 프로젝트 안의 worktree api·web 중 api 하나
        let outside = tmp.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        sh(&outside, INIT);
        let proj2 = tmp.join("proj2");
        std::fs::create_dir_all(&proj2).unwrap();
        sh(&outside, "git worktree add -q -b x1 ../proj2/web && git worktree add -q -b x2 ../proj2/api");
        let made = create(&home, &proj2.to_string_lossy(), "dev", &|_| true, &[]).unwrap();
        let names: Vec<String> = std::fs::read_dir(&made.path).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["api"]);
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
