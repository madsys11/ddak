import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { codeError } from "./errors";
import { EndGroupDialog } from "./EndGroupDialog";
import { useT } from "./prefs";
import { baseName } from "./useProjects";
import { fromSaved } from "./workspaceState";

// src-tauri/src/worktrees.rs Leftovers·LeftGroup·LeftBranch
type RepoStatus = { changes: number; unsaved: number; incomplete: boolean; error: string | null };
type LeftGroup = { name: string; path: string; status: { repos: RepoStatus[]; unknown: string[] } | null; error: string | null };
type LeftBranch = { label: string; repo: string; branch: string; sha: string; unmerged: number | null; elsewhere: boolean; inUse: "inUse" | "unchecked" | null };
type Leftovers = { groups: LeftGroup[]; branches: LeftBranch[] };

// 탭이 쓰는 폴더: 떠 있는 Workspace의 작업그룹 줄(live), 없으면 저장된 상태의 탭들. 남은 작업그룹에서 빼는 데 쓴다
// (저장된 탭의 폴더를 남은 것으로 보여 끝내면, 다음에 그 탭을 열 때 폴더가 없다). 저장 파일이 없을 때만 빈 목록이고, 읽지 못하거나
// 알 수 없는 내용이면 오류다: 탭 없음으로 보면 쓰는 작업그룹을 남은 것으로 보인다 (리뷰 R1)
export async function tabFolders(project: string, live: string[] | undefined): Promise<string[]> {
  if (live) return live;
  const text = await invoke<string | null>("workspace_load", { project });
  if (text === null) return [];
  const saved = fromSaved(text, project);
  if (!saved) throw new Error("saved tabs could not be read");
  return saved.tabs.map((tab) => tab.cwd);
}

// 남은 작업그룹 정리 (docs/group-cleanup-plan.md 3단계, 사이드바 프로젝트 메뉴): 탭이 없는 작업그룹 폴더는 끝내기 창으로, 그 이름의
// 작업그룹 폴더가 없는 ddak/* 브랜치는 지우기(병합됨·다른 브랜치에 있음) 또는 보관 태그 달고 지우기(사용자 결정 2026-12-19).
// 쓰는 중인 브랜치는 지우지 않는다. 정리하면 그 번호가 비어 새 작업그룹이 다시 쓴다. 닫을 때 빈 작업공간 폴더를 지운다.
export function CleanupDialog({ project, live, onClose }: { project: string; live: string[] | undefined; onClose: () => void }) {
  const t = useT();
  const [list, setList] = useState<Leftovers | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // 한 일 (지운 브랜치, 단 태그)
  const [done, setDone] = useState<string[]>([]);
  // 끝내기 창을 연 남은 작업그룹
  const [ending, setEnding] = useState<LeftGroup | null>(null);
  // 지금 탭이 쓰는 폴더를 읽을 때 쓸 최신 live (끝내기를 누를 때 다시 읽는다, 리뷰 R3)
  const liveRef = useRef(live);
  liveRef.current = live;
  const openNow = () => tabFolders(project, liveRef.current);
  const loads = useRef(0);
  const load = () => {
    const n = ++loads.current;
    openNow()
      .then((open) => invoke<Leftovers>("group_leftovers", { project, open }))
      .then(
        (l) => {
          if (loads.current !== n) return;
          setList(l);
          setError(null);
        },
        (e) => {
          if (loads.current !== n) return;
          // 탭이나 폴더를 읽지 못하면 목록을 보이지 않는다 (그 분류로 정리하지 않게, 리뷰 R1·R2)
          setList(null);
          setError(t("cleanup.loadError", { error: e instanceof Error ? e.message : codeError(e).detail }));
        },
      );
  };
  // 탭이 바뀌면 (새 작업그룹이 남은 폴더를 다시 씀 등) 다시 읽는다 (리뷰 R3)
  const liveKey = live?.join("\n");
  useEffect(() => {
    load();
    return () => {
      loads.current++;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [project, liveKey]);

  // 끝내기 창에 들어가기 전에 지금 탭이 쓰는지 다시 본다 (끝낼 때도 group_end가 다시 본다)
  async function startEnding(g: LeftGroup) {
    if (busy) return;
    try {
      const open = await openNow();
      if (open.some((o) => o === g.path || o.startsWith(g.path + "/"))) {
        setError(t("cleanup.groupInUse", { name: g.name }));
        load();
        return;
      }
      setEnding(g);
    } catch (e) {
      setError(t("cleanup.loadError", { error: e instanceof Error ? e.message : codeError(e).detail }));
    }
  }

  const close = () => {
    if (busy) return;
    void invoke("group_cleanup_empty", { project }).catch(() => {});
    onClose();
  };

  async function cleanBranch(b: LeftBranch, archive: boolean) {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      const tag = await invoke<string | null>("group_branch_cleanup", { project, repo: b.repo, branch: b.branch, sha: b.sha, archive });
      setDone((d) => [...d, tag ? t("cleanup.archivedBranch", { branch: b.branch, tag }) : t("cleanup.deletedBranch", { branch: b.branch })]);
    } catch (raw) {
      const { code, detail } = codeError(raw);
      const known = { inUse: "cleanup.errorInUse", unchecked: "cleanup.errorUnchecked", unmerged: "cleanup.errorUnmerged", changed: "cleanup.errorChanged", inGroup: "cleanup.errorInGroup" } as const;
      setError(code in known ? t(known[code as keyof typeof known], { branch: b.branch }) : detail);
    }
    setBusy(false);
    load();
  }

  const groupState = (g: LeftGroup) => {
    if (!g.status) return { text: t("cleanup.groupUnknown", { error: g.error ?? "" }), bad: true };
    const blocked = g.status.unknown.length > 0 || g.status.repos.some((r) => r.changes > 0 || r.unsaved > 0 || r.incomplete || !!r.error);
    return { text: t(blocked ? "cleanup.groupBlocked" : "cleanup.groupReady"), bad: blocked };
  };
  const branchState = (b: LeftBranch) => {
    if (b.inUse) return { text: t(b.inUse === "inUse" ? "cleanup.inUse" : "cleanup.unchecked"), safe: false };
    if (b.unmerged === 0) return { text: t("cleanup.merged"), safe: true };
    if (b.elsewhere) return { text: t("cleanup.elsewhere"), safe: true };
    if (b.unmerged === null) return { text: t("cleanup.mergeUnknown"), safe: false };
    return { text: t("cleanup.unmerged", { n: b.unmerged }), safe: false };
  };

  if (ending) {
    return (
      <EndGroupDialog
        project={project}
        group={ending.path}
        name={ending.name}
        onClose={() => {
          setEnding(null);
          load();
        }}
        leftover={openNow}
        onStopping={() => {}}
        onFailed={() => {}}
        onEnded={() => {}}
      />
    );
  }

  const empty = !!list && list.groups.length === 0 && list.branches.length === 0;
  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div
        className="modal cleanup-dialog"
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          if (e.key === "Escape") close();
        }}
      >
        <div className="modal-title">{t("cleanup.title")}</div>
        <div className="modal-sub">{baseName(project)}</div>
        <div className="modal-hint">{t("cleanup.hint")}</div>
        {!list && !error && <div className="modal-hint">{t("endGroup.loading")}</div>}
        {empty && <div className="modal-hint" data-cleanup-empty>{t("cleanup.none")}</div>}
        {!!list?.groups.length && <div className="cleanup-section">{t("cleanup.groups")}</div>}
        {list?.groups.map((g) => {
          const { text, bad } = groupState(g);
          return (
            <div key={g.path} className="end-row" data-left-group={g.name} data-path={g.path} title={g.path}>
              <span className="check-dir">{g.name}</span>
              <span className={`end-state${bad ? " error" : ""}`}>{text}</span>
              <button className="secondary" data-action="end-left-group" disabled={busy} onClick={() => void startEnding(g)}>
                {t("endGroup.menu")}
              </button>
            </div>
          );
        })}
        {!!list?.branches.length && <div className="cleanup-section">{t("cleanup.branches")}</div>}
        {list?.branches.map((b) => {
          const { text, safe } = branchState(b);
          return (
            <div key={b.repo + b.branch} className="end-row" data-left-branch={b.branch} data-repo={b.label || baseName(project)}>
              <span className="check-dir">{b.label || baseName(project)}</span>
              <code>{b.branch}</code>
              <span className={`end-state${!safe ? " error" : ""}`}>{text}</span>
              {safe ? (
                <button className="secondary" data-action="delete-branch" disabled={busy} onClick={() => void cleanBranch(b, false)}>
                  {t("cleanup.delete")}
                </button>
              ) : (
                <button className="secondary" data-action="archive-branch" disabled={busy || !!b.inUse} title={t("cleanup.archiveHint")} onClick={() => void cleanBranch(b, true)}>
                  {t("cleanup.archiveDelete")}
                </button>
              )}
            </div>
          );
        })}
        {done.map((d) => (
          <div key={d} className="modal-hint" data-cleanup-done>
            {d}
          </div>
        ))}
        {error && <div className="modal-error">{error}</div>}
        <div className="modal-actions">
          <button autoFocus disabled={busy} onClick={close}>
            {t("endGroup.close")}
          </button>
        </div>
      </div>
    </div>
  );
}
