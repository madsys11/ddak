import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { codeError, type CodeError } from "./errors";
import { watchDir } from "./watchDir";
import { fillRules } from "./limits";

// 작업그룹 설정 (src-tauri/src/groups.rs). 명령이 비어 있는 세션은 그냥 셸이다.
// resume: 복원할 때 args 대신 쓸 인자 (CLI의 이어서 하기). 인자의 자리표시자({session}, {chat}, {prompt}, {prompt:toml})는
// 띄울 때 Rust가 한 번에 바꾼다 (pty.rs fill_placeholders). role: 세션의 역할, rules: 그룹의 공통 규약 (합쳐 {prompt}).
// cli: 잘 아는 CLI (Rust groups.rs expand가 틀로 명령·인자를 채운 세션, 예전 파일은 틀과 같으면 알아본다)
export type Cli = "claude" | "codex";
export type Session = { name: string; cli?: Cli; command: string; args: string[]; resume: string[] | null; readOnly: boolean; shiftEnter: string | null; role?: string | null };
// 작업그룹 종류 (docs/spec.md "작업그룹 종류"): opens 여는 곳(새 worktree | 프로젝트 폴더, Rust가 읽을 때 채움), output 결과물
// 폴더 틀({name}은 그 탭 이름, 규약·역할의 {output}에 채움), description 맡는 일, orchestration 오케스트레이션 구성
export type Group = { id: string; name: string; rules?: string | null; opens?: "worktree" | "project"; output?: string | null; description?: string | null; orchestration?: boolean; sessions: Session[] };
// shiftEnterFor: 세션 설정에 shiftEnter가 없는 터미널에서 ⇧↩을 누를 때, 앞에서 도는 프로그램 이름 → 보낼 입력 (Terminal.tsx)
export type Groups = { default: string; shiftEnterFor?: Record<string, string>; groups: Group[] };

// 세션의 프롬프트 (인자의 {prompt}) = 역할 + 그 세션이 든 작업그룹의 규약. 세션을 만들 때 정해 함께 저장한다
// (설정을 고쳐도 이미 연 창과 복원은 그때의 것을 쓴다. 다른 탭에 더해도 그 세션이 든 그룹의 규약).
// 규약의 {reReviews}는 지금 협업 제한의 재리뷰 횟수로 (src/limits.ts. 역할에는 넣지 않는다)
// name: 그 탭의 이름 (worktree 이름이나 프로젝트 폴더 그룹의 design-1 등). 있으면 글의 {output}을 그 탭의 결과물 폴더로 채운다
export const outputOf = (group: Group, name: string) => (group.output ?? "").split("{name}").join(name);
export const promptOf = (group: Group, session: Session, reReviews?: number, name?: string) => {
  const text = [session.role, group.rules ? fillRules(group.rules, reReviews) : null].filter(Boolean).join("\n\n");
  const output = name === undefined ? "" : outputOf(group, name);
  return output ? text.split("{output}").join(output) : text;
};

// 같은 그룹을 프로젝트 폴더에 둘째로 열 수 있는지 (docs/orchestration-plan.md 1단계, 리뷰 R1·R8). 새 worktree 그룹은 늘 된다.
// 세션에게 일을 시키는 그룹(규약이나 역할 글이 있음)은 결과물 폴더가 탭마다 나뉠 때만: output이 비어 있지 않고 {name}을 품으며
// 글에 {output}이 있다. 글이 없는 그룹(예전 설정의 shell 등)은 몇 개든
// 그 탭이 이 그룹을 프로젝트 폴더에 연 것인지. groupId가 없는 예전 탭은 그룹 이름으로 본다 (코드 리뷰 R2)
export const isGroupTabOf = (tab: { groupId?: string; group?: string; cwd: string }, group: Group, root: string) =>
  tab.cwd === root && (tab.groupId ? tab.groupId === group.id : tab.group === group.name);

// 프로젝트 폴더에 열 탭의 이름: <그룹 id>-<n>, 열린 탭의 이름(instance)과 worktree 이름에 없는 가장 작은 n (채팅 그룹 이름이
// 겹치지 않게, 코드 리뷰 R4)
export function nextInstance(id: string, tabs: { instance?: string; worktree?: string }[]): string {
  const used = new Set(tabs.flatMap((tab) => [tab.instance, tab.worktree]));
  let n = 1;
  while (used.has(`${id}-${n}`)) n++;
  return `${id}-${n}`;
}

export function opensMany(group: Group): boolean {
  if (group.opens !== "project") return true;
  const text = [group.rules ?? "", ...group.sessions.map((s) => s.role ?? "")].join("\n");
  if (!text.trim()) return true;
  const output = group.output ?? "";
  return output.trim() !== "" && output.includes("{name}") && text.includes("{output}");
}

// 골라 열 수 있는 작업그룹: 기본 그룹이 먼저, 나머지는 설정 순서 (프로젝트 추가 때 그룹 고르기, 탭 바 메뉴, 탭 없을 때 화면)
// 오케스트레이션 그룹은 빼고 (＋ 메뉴의 "새 오케스트레이션"으로만 연다, docs/orchestration-plan.md 2단계)
export const groupChoices = (group: Group | null, groups: Group[] | null) =>
  [...(group ? [group] : []), ...(groups ?? []).filter((g) => g.id !== group?.id)].filter((g) => !g.orchestration);

// 설정 파일을 고치면 다시 읽는다. 고친 내용이 잘못됐으면 오류를 보여 주고 마지막으로 읽은 올바른 설정을 계속 쓴다
// (편집 중 잠깐 깨진 상태 때문에 쓰던 설정이 사라지지 않게).
export function useGroups() {
  const [groups, setGroups] = useState<Groups | null>(null);
  const [error, setError] = useState<CodeError | null>(null);

  useEffect(() => {
    let alive = true;
    let unwatch: (() => void) | undefined;
    // 다시 읽기가 겹치면 늦게 끝난 이전 요청이 최신 설정을 되돌릴 수 있다. 마지막 요청의 결과만 쓴다 (리뷰 지적 5).
    let latest = 0;
    const load = () => {
      const n = ++latest;
      const current = () => alive && n === latest;
      return invoke<Groups>("groups_load").then(
        (g) => current() && (setGroups(g), setError(null)),
        (e) => current() && setError(codeError(e)),
      );
    };
    load();
    invoke<string>("groups_dir").then(
      (dir) => {
        if (alive) unwatch = watchDir(dir, load, { contents: true });
      },
      (e) => alive && setError(codeError(e)),
    );
    return () => {
      alive = false;
      unwatch?.();
    };
  }, []);

  return { groups, error };
}
