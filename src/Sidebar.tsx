import { useCallback, useEffect, useMemo, useState } from "react";
import { AddRepoDialog } from "./AddRepoDialog";
import { SetupDialog } from "./SetupDialog";
import { CleanupDialog, tabFolders } from "./CleanupDialog";
import { ContextMenu, type MenuItem, type MenuState } from "./ContextMenu";
import { Children, ProjectContext, TreeContext, Twisty, indent, useFolderMenu, useOpenWhenCreating, useTree } from "./FileTree";
import { ProjectIcon } from "./icons";
import { PANEL_SIZES, usePrefs, useT } from "./prefs";
import { Resizer } from "./Resizer";
import { baseName, type Project } from "./useProjects";
import { type ProjectStatus, statusSummary, topState } from "./projectStatus";
import { invoke } from "@tauri-apps/api/core";
import { fromSaved, groupRows, hideGroupRows, type GroupRow } from "./workspaceState";

type Props = {
  projects: Project[];
  active: string | null;
  // 프로젝트 → 파일 트리가 보여 줄 폴더 (보고 있는 탭이 작업그룹이면 그 worktree 폴더). 없으면 프로젝트 폴더
  treeRoots: Record<string, { cwd: string; worktree: string | null }>;
  // 프로젝트 → 세션이 사용자에게 보낸 안 읽은 메시지 수 (배지)
  unread: Record<string, number>;
  // 프로젝트 → 세션 창들의 상태 수와 멈춘 작업그룹 수 (점·칩, src/projectStatus.ts). 표시할 것이 없는 프로젝트는 빠져 있다
  status: Record<string, ProjectStatus>;
  // 프로젝트 → 작업그룹 목록과 지금 보는 탭 (Workspace가 떠 있는 프로젝트, docs/orchestration-plan.md 4단계)
  groups: Record<string, { rows: GroupRow[]; active: number }>;
  // 목록 파일·작업그룹 설정 오류 등. 비어 있는 것은 건너뛴다.
  errors: (string | null)[];
  onAdd: () => void;
  onActivate: (path: string) => void;
  onRemove: (path: string) => void;
  // 작업그룹 줄을 누름: 그 프로젝트로 가서 그 탭을 고른다
  onSelectGroup: (path: string, tab: number) => void;
};

// 프로젝트 목록. 프로젝트를 펼치면 그 폴더의 파일 트리가 보인다.
export function Sidebar({ projects, active, treeRoots, unread, status, groups, errors, onAdd, onActivate, onRemove, onSelectGroup }: Props) {
  const t = useT();
  const { panels, setPanelWidth } = usePrefs();
  const [addingTo, setAddingTo] = useState<string | null>(null);
  // 작업그룹 준비 창을 연 프로젝트
  const [settingUp, setSettingUp] = useState<string | null>(null);
  // 남은 작업그룹 정리 창을 연 프로젝트 (CleanupDialog). 닫을 때마다 늘려 프로젝트 줄의 남은 것 수를 다시 읽게 한다
  const [cleaning, setCleaning] = useState<string | null>(null);
  const [cleanupTick, setCleanupTick] = useState(0);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [creating, setCreating] = useState<{ dir: string; kind: "file" | "dir" } | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);

  const closeMenu = useCallback(() => setMenu(null), []);
  // 트리 루트가 바뀌면 (작업그룹 탭 ↔ 원본) 이전 폴더 경로로 만든 메뉴·입력란을 닫는다 (리뷰 지적 2).
  // 입력란은 탭을 바꿀 때 터미널이 포커스를 가져가 blur로 먼저 닫히지만, 메뉴는 열린 채 남았다.
  const rootsKey = JSON.stringify(treeRoots);
  useEffect(() => {
    setCreating(null);
    setRenaming(null);
    setMenu(null);
  }, [rootsKey]);
  const tree = useMemo(
    () => ({
      creating,
      startCreate: (dir: string, kind: "file" | "dir") => setCreating({ dir, kind }),
      endCreate: () => setCreating(null),
      renaming,
      startRename: (path: string) => setRenaming(path),
      endRename: () => setRenaming(null),
      openMenu: (e: React.MouseEvent, items: MenuItem[]) => {
        e.preventDefault();
        e.stopPropagation();
        setMenu({ x: e.clientX, y: e.clientY, items });
      },
    }),
    [creating, renaming],
  );

  return (
    // 숨겨도 그리기는 한다 (펼친 폴더 등 트리 상태를 잃지 않게). 보기 메뉴 "파일 트리 보이기"(⌘B, src/prefs.tsx)
    <aside className="sidebar" style={{ width: panels.sidebarWidth, display: panels.sidebar ? undefined : "none" }}>
      <Resizer edge="right" width={panels.sidebarWidth} {...PANEL_SIZES.sidebar} onWidth={(w) => setPanelWidth("sidebar", w)} onReset={() => setPanelWidth("sidebar", null)} />
      <div className="sidebar-header">
        <span>{t("sidebar.projects")}</span>
        <button className="icon-btn" title={t("sidebar.addProject")} onClick={onAdd}>
          +
        </button>
      </div>
      {errors.filter(Boolean).map((e) => (
        <div key={e} className="sidebar-error">
          {e}
        </div>
      ))}
      <TreeContext.Provider value={tree}>
        <div className="tree">
          {projects.map((p) => (
            <ProjectNode
              key={p.path}
              project={p}
              active={p.path === active}
              treeRoot={treeRoots[p.path]}
              unread={unread[p.path] ?? 0}
              status={status[p.path]}
              groups={groups[p.path]}
              onSelectGroup={(tab) => onSelectGroup(p.path, tab)}
              onActivate={() => onActivate(p.path)}
              onRemove={() => onRemove(p.path)}
              onAddRepo={() => setAddingTo(p.path)}
              onSetup={() => setSettingUp(p.path)}
              onCleanup={() => setCleaning(p.path)}
              cleanupTick={cleanupTick}
            />
          ))}
        </div>
      </TreeContext.Provider>
      {menu && <ContextMenu menu={menu} onClose={closeMenu} />}
      {addingTo && <AddRepoDialog project={addingTo} onClose={() => setAddingTo(null)} />}
      {settingUp && <SetupDialog project={settingUp} onClose={() => setSettingUp(null)} />}
      {cleaning && (
        <CleanupDialog
          project={cleaning}
          live={groups[cleaning]?.rows.map((r) => r.cwd)}
          onClose={() => {
            setCleaning(null);
            setCleanupTick((n) => n + 1);
          }}
        />
      )}
    </aside>
  );
}

type NodeProps = {
  project: Project;
  active: boolean;
  treeRoot?: { cwd: string; worktree: string | null };
  unread: number;
  status?: ProjectStatus;
  groups?: { rows: GroupRow[]; active: number };
  onSelectGroup: (tab: number) => void;
  onActivate: () => void;
  onRemove: () => void;
  onAddRepo: () => void;
  onSetup: () => void;
  // 남은 작업그룹 정리 창 (docs/group-cleanup-plan.md 3단계)
  onCleanup: () => void;
  // 정리 창을 닫을 때마다 바뀐다 (남은 것 수를 다시 읽음)
  cleanupTick: number;
};

function ProjectNode({ project, active, treeRoot, unread, status, groups, onSelectGroup, onActivate, onRemove, onAddRepo, onSetup, onCleanup, cleanupTick }: NodeProps) {
  const t = useT();
  const tree = useTree();
  const folderMenu = useFolderMenu();
  const [open, setOpen] = useState(active);
  // 프로젝트로 옮겨 가면 (추가 직후 포함) 그 트리를 펼친다.
  useEffect(() => {
    if (active) setOpen(true);
  }, [active]);
  const { path, missing } = project;
  // 트리가 보여 줄 폴더. 작업그룹 탭을 보고 있으면 그 worktree 폴더 (새 파일도 거기에 만든다)
  const shown = treeRoot?.cwd ?? path;
  useOpenWhenCreating(shown, setOpen);

  // + 버튼: 프로젝트에 넣을 것들. 오른쪽 클릭 메뉴는 여기에 "목록에서 제거"까지.
  const addItems: MenuItem[] = [
    ...folderMenu(shown),
    "separator",
    {
      label: t("repo.addMenu"),
      action: () => {
        setOpen(true);
        onAddRepo();
      },
    },
  ];
  const removeItem: MenuItem = { label: t("sidebar.removeProject"), action: onRemove };
  // 새 작업그룹에 복제할 항목과 준비 스크립트 (SetupDialog, src-tauri/src/setup.rs)
  const setupItem: MenuItem = { label: t("sidebar.setup"), action: onSetup };
  const cleanupItem: MenuItem = { label: t("sidebar.cleanup"), action: onCleanup };
  // 남은 작업그룹 폴더·브랜치 수 (펼칠 때와 탭·정리가 바뀔 때 읽는다. 점검 없이 세기만). 있으면 줄에 표시를 두고 누르면 정리 창
  const [leftovers, setLeftovers] = useState(0);
  const liveFolders = groups?.rows.map((r) => r.cwd);
  const liveKey = liveFolders?.join("\n");
  useEffect(() => {
    if (!open || missing) return;
    let alive = true;
    tabFolders(path, liveFolders)
      .then((openFolders) => invoke<number>("group_leftover_count", { project: path, open: openFolders }))
      .then(
        (n) => alive && setLeftovers(n),
        () => alive && setLeftovers(0),
      );
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, missing, path, liveKey, cleanupTick]);
  // 가장 급한 상태 하나를 아이콘 위 점과 칩으로. 툴팁·스크린리더 이름에는 상태별 수 (리뷰 R2·R3)
  const top = topState(status);
  const summary = statusSummary(status, t);
  const label = [baseName(path), treeRoot?.worktree, summary, unread > 0 ? t("sidebar.unread", { n: unread }) : null].filter(Boolean).join(", ");

  return (
    <>
      <div
        className={`tree-row project-row${active ? " active" : ""}${missing ? " missing" : ""}`}
        style={{ paddingLeft: indent(0) }}
        data-project={path}
        data-status={top ?? undefined}
        title={missing ? t("sidebar.notFound", { path }) : summary ? `${path}\n${summary}` : path}
        onClick={() => !missing && onActivate()}
        onContextMenu={(e) => tree.openMenu(e, missing ? [removeItem] : [...addItems, "separator", setupItem, cleanupItem, "separator", removeItem])}
      >
        {/* 화살표만 누르면 옮겨 가지 않고 접고 펼치기만 한다. */}
        <Twisty
          open={missing ? null : open}
          onClick={(e) => {
            e.stopPropagation();
            if (!missing) setOpen(!open);
          }}
        />
        {/* 프로젝트 고르기는 진짜 버튼: 키보드로 가고 (Enter·Space는 누름, 줄의 onClick으로 올라감) 이름에 상태 요약이 들어간다.
            파일 트리 방향키 탐색은 없다 (계획 리뷰 R3, 코드 리뷰 R4: 역할 없는 div의 aria-label은 이름이 되지 않는다).
            화살표·+·×는 버튼 밖에 둔다 */}
        <button
          type="button"
          className="project-select"
          aria-label={missing ? t("sidebar.notFound", { path }) : label}
          aria-current={active ? "true" : undefined}
          aria-disabled={missing || undefined}
        >
          <span className="project-icon">
            <ProjectIcon />
            {top && <span className={`project-dot ${top}`} />}
          </span>
          <span className="tree-name">{baseName(path)}</span>
          {top === "awaiting" && <span className="project-chip awaiting">{t("sidebar.state.awaiting", { n: status!.awaiting })}</span>}
          {top === "paused" && <span className="project-chip paused">{t("sidebar.resumeNeeded")}</span>}
          {top === "error" && <span className="project-chip error">{t("status.error")}</span>}
          {unread > 0 && (
            <span className="project-unread" data-unread={unread} title={t("sidebar.unread", { n: unread })}>
              {unread}
            </span>
          )}
          {treeRoot?.worktree && (
            <span className="project-worktree" title={treeRoot.cwd}>
              {treeRoot.worktree}
            </span>
          )}
        </button>
        {open && !missing && leftovers > 0 && (
          <span
            className="project-chip leftover"
            data-leftovers={leftovers}
            title={t("sidebar.leftoversHint", { n: leftovers })}
            onClick={(e) => {
              e.stopPropagation();
              onCleanup();
            }}
          >
            {t("sidebar.leftovers", { n: leftovers })}
          </span>
        )}
        {!missing && (
          <span className="row-action" data-action="add" title={t("sidebar.addTo")} onClick={(e) => tree.openMenu(e, addItems)}>
            +
          </span>
        )}
        <span
          className="row-action"
          data-action="remove"
          title={t("sidebar.removeProject")}
          onClick={(e) => {
            e.stopPropagation();
            onRemove();
          }}
        >
          ×
        </span>
      </div>
      {/* key: 루트가 바뀌면 새로 그린다. 같은 컴포넌트를 쓰면 새 목록이 올 때까지 이전 폴더의 항목이 남아서,
          작업그룹으로 바꾼 뒤에도 그 항목으로 원본 파일을 바꿀 수 있었다 (리뷰 지적 2). */}
      {open && !missing && <GroupList path={path} active={active} live={groups} onSelect={onSelectGroup} />}
      {open && !missing && (
        <ProjectContext.Provider value={path}>
          <Children key={shown} path={shown} depth={1} />
        </ProjectContext.Provider>
      )}
    </>
  );
}

// 작업그룹 목록 (docs/orchestration-plan.md 4단계): 오케스트레이션 머리·하위·단독 순, 이름 옆에 브랜치 또는 "프로젝트 폴더", 끝에
// 상태 점. 누르면 그 탭으로. Workspace가 떠 있으면 그 목록(live), 아니면 저장된 상태를 읽기 전용으로 (터미널을 띄우지 않고 상태
// 점 없음, 리뷰 R2). 읽는 동안·읽지 못함·저장 없음·숨김 조건이면 아무것도 그리지 않는다 (파일 트리만, 지금과 같다)
// active: 그 프로젝트를 보고 있음. 지금 탭 강조는 보고 있는 프로젝트에서만 (보지 않는 프로젝트의 줄이 고른 것처럼 보였다, 2026-12-13)
function GroupList({ path, active, live, onSelect }: { path: string; active: boolean; live?: { rows: GroupRow[]; active: number }; onSelect: (tab: number) => void }) {
  const t = useT();
  const [saved, setSaved] = useState<{ rows: GroupRow[]; active: number } | null>(null);
  // 떠 있는 Workspace가 없을 때만, 펼칠 때마다 다시 읽는다 (이 컴포넌트는 펼친 동안만 있다)
  useEffect(() => {
    if (live) return;
    let alive = true;
    setSaved(null);
    invoke<string | null>("workspace_load", { project: path }).then(
      (text) => {
        const s = text ? fromSaved(text, path) : null;
        if (alive && s) setSaved({ rows: groupRows(s.tabs, (tab, i) => tab.name ?? tab.worktree ?? tab.instance ?? tab.group ?? t("workspace.tabTitle", { n: i + 1 })), active: s.active });
      },
      () => {},
    );
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path, !!live]);
  const list = live ?? saved;
  const rows = list?.rows ?? [];
  const branches = useBranches(
    rows.filter((r) => r.worktree).map((r) => r.cwd),
    rows.map((r) => r.tab).join(","),
  );
  if (!list || hideGroupRows(rows)) return null;
  return (
    <div className="group-list" data-groups={path}>
      {rows.map((r) => (
        // 진짜 버튼: 키보드로 가고 Enter·Space로 누른다 (리뷰 R5). 지금 보는 탭은 aria-current
        <button
          type="button"
          key={r.tab}
          className={`group-row ${r.kind}${active && r.tab === list.active ? " current" : ""}`}
          aria-current={active && r.tab === list.active ? "true" : undefined}
          style={{ paddingLeft: indent(r.kind === "child" ? 2 : 1) }}
          data-group-tab={r.tab}
          data-state={r.state ?? undefined}
          data-cwd={r.cwd}
          title={r.cwd}
          onClick={() => onSelect(r.tab)}
        >
          <span className={`group-icon ${r.kind}`}>{r.kind === "head" ? "◆" : r.kind === "child" ? "◇" : "○"}</span>
          <span className="group-name">{r.name}</span>
          <span className="group-place">{r.worktree ? (branches[r.cwd] ?? r.worktree) : t("sidebar.projectFolder")}</span>
          {r.state && <span className={`group-dot ${r.state}`} title={t(`sidebar.state.${r.state}`, { n: 1 })} />}
        </button>
      ))}
      <div className="group-sep" />
    </div>
  );
}

// worktree 탭 폴더의 지금 브랜치 (리뷰 R3). 폴더마다 기억하되 늘 다시 확인한다: 목록이 보이게 될 때, 탭 목록이 바뀔 때(tabs), 창이
// 다시 앞에 올 때, 보이는 동안 15초마다. 읽지 못하면 없음(화면은 worktree 이름)으로 두고 다음 계기에 다시 읽는다. 사라진 폴더는 지운다
const BRANCH_REFRESH_MS = 15_000;
function useBranches(cwds: string[], tabs: string): Record<string, string | undefined> {
  const [branches, setBranches] = useState<Record<string, string | undefined>>({});
  const key = [...new Set(cwds)].sort().join("\n");
  useEffect(() => {
    if (!key) return void setBranches({});
    const dirs = key.split("\n");
    let alive = true;
    // 조회가 겹치면 늦게 시작한 것만 쓴다 (리뷰 R2: 느린 앞 조회가 빠른 뒤 조회를 덮었다)
    const take = newest((got: (readonly [string, string | undefined])[]) => alive && setBranches(Object.fromEntries(got)));
    const read = () => take(Promise.all(dirs.map((cwd) => invoke<string | null>("tab_branch", { cwd }).then((b) => [cwd, b ?? undefined] as const, () => [cwd, undefined] as const))));
    void read();
    const timer = setInterval(read, BRANCH_REFRESH_MS);
    window.addEventListener("focus", read);
    return () => {
      alive = false;
      clearInterval(timer);
      window.removeEventListener("focus", read);
    };
  }, [key, tabs]);
  return branches;
}

// 겹치는 비동기 조회에서 가장 늦게 시작한 것의 결과만 쓴다 (먼저 시작한 것이 늦게 끝나도 덮지 않는다). 실패는 버린다
export function newest<T>(apply: (value: T) => void) {
  let issued = 0;
  let applied = 0;
  return (p: Promise<T>) => {
    const me = ++issued;
    void p.then(
      (v) => {
        if (me <= applied) return;
        applied = me;
        apply(v);
      },
      () => {},
    );
  };
}
