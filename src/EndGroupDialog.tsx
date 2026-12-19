import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { codeError } from "./errors";
import { useT } from "./prefs";
import { baseName } from "./useProjects";

// src-tauri/src/worktrees.rs GroupStatus·Ended
type RepoStatus = {
  label: string;
  branch: string | null;
  unmerged: number;
  unsaved: number;
  changes: number;
  missing: boolean;
  incomplete: boolean;
  // 상태를 확인하지 못한 git 오류 (끝내지 않는다)
  error: string | null;
};
type Status = { repos: RepoStatus[]; recorded: boolean; unknown: string[] };
type Kept = { label: string; branch: string; reason: "unmerged" | "inUse" | "unchecked" | "changed" | "noRecord" | "keep" };
// archived: 이 작업그룹에서 보관하고 끝내기로 보관한 폴더 (앞서 실패한 끝내기의 것 포함)
type Ended = { kept: Kept[]; archived: string[] };

const KEPT_REASON = {
  unmerged: "endGroup.keptUnmerged",
  inUse: "endGroup.keptInUse",
  unchecked: "endGroup.keptUnchecked",
  changed: "endGroup.keptChanged",
  noRecord: "endGroup.keptNoRecord",
  keep: "endGroup.keptKeep",
} as const;
// group_end가 거부한 이유 (worktrees.rs GroupStatus::blocked, "running") → 문구
const BLOCKED = {
  dirty: "endGroup.dirty",
  unsaved: "endGroup.unsavedError",
  unknown: "endGroup.unknownError",
  incomplete: "endGroup.incompleteError",
  running: "endGroup.runningError",
  archive: "endGroup.archiveError",
  inUse: "endGroup.inUseError",
} as const;

// 작업그룹 끝내기: 저장소마다 상태(커밋 안 한 변경, 브랜치에 없는 커밋, 원본에 병합 안 된 커밋)를 보이고, 끝내면 worktree를
// 지우고 병합된 우리 브랜치를 지운다 (병합 안 된 것·사용 중인 것은 남긴다). 지우는 기능이라 커밋 안 한 변경, 브랜치에 없는
// 커밋, 작업그룹 폴더의 모르는 항목, 덜 된 worktree가 있으면 끝내지 않는다. 병합·PR은 사용자가 한다.
// group_end는 확인한 뒤 이 폴더를 잠그고 그 안에서 띄운 세션을 끝내고 기다린 뒤 다시 확인하고 지운다 (확인한 뒤 세션이 만든
// 커밋을 잃지 않게, 리뷰 P1). onStopping: 부르기 직전 (세션이 끝나도 창을 닫지 않게). onFailed(stopped): 끝내지 못함,
// stopped면 세션을 끝낸 뒤라 다시 띄워야 한다.
// onCloseTab: 작업그룹의 마지막 탭을 닫으려다 열린 창이면 "탭만 닫기"로 할 일 (안내와 단추가 더해진다)
// 풀기 (docs/group-cleanup-plan.md 2단계): 커밋 안 한 변경만 막으면 "보관하고 끝내기"(확인 뒤 group_end archive: 변경을
// ~/.ddak/archive에 보관하고 확인한 뒤 버리고 끝냄. 같은 잠금 안에서), 브랜치에 없는 커밋이 있는 줄에는 "브랜치 만들기"
// (group_keep_branch: 그 HEAD에 ddak-keep/… 브랜치. 끝내면 남긴 목록에 보인다)
// leftover: 남은 작업그룹 정리 창에서 연 창이면 지금 탭이 쓰는 폴더를 읽는 함수. 끝낼 때 넘겨 쓰는 그룹이면 세션을 끝내지 않고
// 거절하게 한다 (worktrees.rs end_with, 리뷰 R3)
export function EndGroupDialog({ project, group, name, onClose, onCloseTab, onStopping, onFailed, onEnded, leftover }: {
  project: string;
  group: string;
  name: string;
  onClose: () => void;
  onCloseTab?: () => void;
  onStopping: () => void;
  onFailed: (stopped: boolean) => void;
  onEnded: () => void;
  leftover?: () => Promise<string[]>;
}) {
  const t = useT();
  const [status, setStatus] = useState<Status | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // 끝냈고 남긴 브랜치나 보관한 곳이 있으면 알려 주고 닫는다
  const [ended, setEnded] = useState<Ended | null>(null);
  // 보관하고 끝내기를 확인하는 중
  const [confirmArchive, setConfirmArchive] = useState(false);
  // 브랜치 만들기로 만든 브랜치 (안내)
  const [madeBranch, setMadeBranch] = useState<string | null>(null);
  // 끝내기가 실패했어도 이미 보관한 폴더 (보관하고 버린 뒤 실패. src-tauri/src/worktrees.rs EndError.archived, 리뷰 R2)
  const [archivedPaths, setArchivedPaths] = useState<string[]>([]);
  // 세션을 끝낸 뒤 실패해서 다시 띄웠다
  const [restarted, setRestarted] = useState(false);

  // 읽는 차례: 늦게 온 옛 응답이 새 상태를 덮지 않게
  const loads = useRef(0);
  const load = () => {
    const n = ++loads.current;
    invoke<Status>("group_status", { project, group }).then(
      (s) => loads.current === n && setStatus(s),
      (e) => loads.current === n && setError(codeError(e).detail),
    );
  };
  useEffect(() => {
    load();
    return () => {
      loads.current++;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [project, group]);

  const dirty = !!status && status.repos.some((r) => r.changes > 0);
  // 커밋 안 한 변경 말고 막는 것 (이것이 있으면 보관하고 끝내기도 하지 않는다)
  const blockedOther = !!status && (status.unknown.length > 0 || status.repos.some((r) => r.unsaved > 0 || r.incomplete || !!r.error));
  const blocked = blockedOther || dirty;
  const archivable = dirty && !blockedOther;
  const labelOf = (r: { label: string }) => r.label || baseName(project);

  async function keepBranch(label: string) {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      setMadeBranch(await invoke<string>("group_keep_branch", { project, group, label }));
      load();
    } catch (raw) {
      setError(codeError(raw).detail);
    }
    setBusy(false);
  }

  async function end(archive = false) {
    if (busy || !status || (archive ? !archivable : blocked)) return;
    setConfirmArchive(false);
    setBusy(true);
    setError(null);
    const fail = (raw: unknown) => {
      const { code, detail } = codeError(raw);
      setError(code in BLOCKED ? t(BLOCKED[code as keyof typeof BLOCKED], { items: detail }) : detail);
      setBusy(false);
    };
    onStopping();
    try {
      const open = leftover ? await leftover() : undefined;
      const done = await invoke<Ended>("group_end", { project, group, archive, leftover: open });
      onEnded();
      if (done.kept.length || done.archived.length) setEnded(done);
      else onClose();
    } catch (raw) {
      fail(raw);
      // src-tauri/src/worktrees.rs EndError.stopped·archived
      const err = typeof raw === "object" && raw !== null ? (raw as { stopped?: boolean; archived?: string[] }) : {};
      const stopped = err.stopped === true;
      if (err.archived?.length) setArchivedPaths(err.archived);
      onFailed(stopped);
      setRestarted(stopped);
      // 보관하고 버린 뒤 멈췄을 수 있어 지금 상태를 다시 읽는다
      load();
    }
  }

  const row = (r: RepoStatus) => {
    if (r.error) return { text: t("endGroup.checkFailed", { error: r.error }), error: true };
    if (r.missing) return { text: t("endGroup.missing"), error: false };
    if (r.incomplete) return { text: t("endGroup.incomplete"), error: true };
    // 브랜치 만들기는 변경 표시와 따로: 같은 줄에 변경과 브랜치에 없는 커밋이 함께 있어도 단추를 보인다 (리뷰 R1)
    if (r.changes > 0) return { text: t("endGroup.changes", { n: r.changes }), error: true, keep: r.unsaved > 0 };
    if (r.unsaved > 0) return { text: t("endGroup.unsaved", { n: r.unsaved }), error: true, keep: true };
    if (r.unmerged > 0) return { text: t("endGroup.unmerged", { n: r.unmerged }), error: false };
    return { text: t(status?.recorded ? "endGroup.merged" : "endGroup.mergedKept"), error: false };
  };

  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && !busy && onClose()}>
      <div
        className="modal end-group-dialog"
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          if (e.key === "Escape" && !busy) onClose();
        }}
      >
        <div className="modal-title">{t("endGroup.title")}</div>
        <div className="modal-sub">{name}</div>
        {ended ? (
          <>
            {/* 앞서 실패한 끝내기가 알린 곳도 함께 (응답에 빠져도 이 창에서 잃지 않게, 리뷰 R2 재리뷰) */}
            {[...new Set([...archivedPaths, ...ended.archived])].map((path) => (
              <div key={path} className="modal-hint" data-archived={path}>
                {t("endGroup.archived", { path })}
              </div>
            ))}
            {ended.kept.length > 0 && <div className="modal-hint">{t("endGroup.kept")}</div>}
            {ended.kept.map((k) => (
              <div key={k.label + k.branch} className="end-row" data-kept={labelOf(k)}>
                <span className="check-dir">{labelOf(k)}</span>
                <code>{k.branch}</code>
                <span className="end-state">{t(KEPT_REASON[k.reason])}</span>
              </div>
            ))}
            <div className="modal-actions">
              <button autoFocus onClick={onClose}>
                {t("endGroup.close")}
              </button>
            </div>
          </>
        ) : confirmArchive && status ? (
          <>
            <div className="modal-hint" data-archive-confirm>
              {t("endGroup.archiveConfirm", {
                items: status.repos.filter((r) => r.changes > 0).map(labelOf).join(", "),
                path: `~/.ddak/archive/${baseName(project)}/`,
              })}
            </div>
            <div className="modal-actions">
              <button className="secondary" onClick={() => setConfirmArchive(false)}>
                {t("common.cancel")}
              </button>
              <button data-action="archive-confirm" autoFocus onClick={() => void end(true)}>
                {t("endGroup.archiveConfirmSubmit")}
              </button>
            </div>
          </>
        ) : (
          <>
            {onCloseTab && <div className="modal-hint" data-last-tab>{t("endGroup.lastTab")}</div>}
            <div className="modal-hint">{t("endGroup.hint")}</div>
            {!status && !error && <div className="modal-hint">{t("endGroup.loading")}</div>}
            {status?.repos.map((r) => {
              const { text, error: bad, keep } = row(r);
              return (
                <div key={r.label} className="end-row" data-repo={labelOf(r)}>
                  <span className="check-dir">{labelOf(r)}</span>
                  {r.branch && <code>{r.branch}</code>}
                  <span className={`end-state${bad ? " error" : ""}`}>{text}</span>
                  {keep && (
                    <button className="secondary" data-action="keep-branch" disabled={busy} title={t("endGroup.keepBranchHint")} onClick={() => void keepBranch(r.label)}>
                      {t("endGroup.keepBranch")}
                    </button>
                  )}
                </div>
              );
            })}
            {status && !status.recorded && <div className="modal-hint">{t("endGroup.noRecord")}</div>}
            {!!status?.unknown.length && <div className="modal-error">{t("endGroup.unknownError", { items: status.unknown.join(", ") })}</div>}
            {dirty && <div className="modal-error">{t(archivable ? "endGroup.commitOrArchive" : "endGroup.commitFirst")}</div>}
            {madeBranch && <div className="modal-hint" data-made-branch={madeBranch}>{t("endGroup.keepBranchMade", { branch: madeBranch })}</div>}
            {archivedPaths.map((path) => (
              <div key={path} className="modal-hint" data-archived={path}>
                {t("endGroup.archived", { path })}
              </div>
            ))}
            {status?.repos.some((r) => r.unsaved > 0) && <div className="modal-error">{t("endGroup.branchFirst")}</div>}
            {error && <div className="modal-error" data-end-error>{error}</div>}
            {error && restarted && <div className="modal-hint">{t("endGroup.restarted")}</div>}
            <div className="modal-actions">
              <button className="secondary" disabled={busy} onClick={onClose}>
                {t("common.cancel")}
              </button>
              {onCloseTab && (
                <button
                  className="secondary"
                  data-action="close-tab-only"
                  disabled={busy}
                  onClick={() => {
                    onCloseTab();
                    onClose();
                  }}
                >
                  {t("endGroup.closeTabOnly")}
                </button>
              )}
              {archivable ? (
                <button data-action="archive-end" disabled={busy} onClick={() => setConfirmArchive(true)}>
                  {t("endGroup.archiveEnd")}
                </button>
              ) : (
                <button data-action="end-group" disabled={busy || !status || blocked} onClick={() => void end()}>
                  {t("endGroup.submit")}
                </button>
              )}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
