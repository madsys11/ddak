import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useT } from "./prefs";
import type { MessageKey } from "./i18n";
import { devHooks } from "./devHooks";
import type { Cli } from "./useGroups";
import { ContextMenu, type MenuItem, type MenuState } from "./ContextMenu";

// Rust(groups.rs)가 돌려주는 오류 코드 → 문구. "io" 등 나머지는 원문을 그대로 보인다 (App의 설정 오류 줄과 이 창이 같이 쓴다)
export const GROUP_ERRORS: Record<string, MessageKey> = {
  badJson: "groups.error.badJson",
  noGroups: "groups.error.noGroups",
  emptyId: "groups.error.emptyId",
  duplicateGroup: "groups.error.duplicateGroup",
  emptyGroup: "groups.error.emptyGroup",
  emptyName: "groups.error.emptyName",
  unknownDefault: "groups.error.unknownDefault",
  badCli: "groups.error.badCli",
  badOpens: "groups.error.badOpens",
  duplicateOrchestration: "groups.error.duplicateOrchestration",
  orchestrationDefault: "groups.error.orchestrationDefault",
  badArgs: "groupsEdit.badArgs",
};

// 인자 글 ↔ 배열 (코드 리뷰 R1: 따옴표 두 종류가 든 인자를 고치면 값과 뒤 옵션이 깨졌다). 공백으로 나눈다. "…" 안에서는 \가 다음
// 글자를 그대로 넣고(\" \\), '…' 안은 글자 그대로, 따옴표 밖의 \도 다음 글자를 그대로 넣는다. joinArgs는 공백·따옴표·\·빈 인자를
// "…"로 감싸고 그 안의 \와 "만 \로 막으므로 어떤 배열도 splitArgs(joinArgs(a))가 a로 돌아온다. 닫히지 않은 따옴표나 끝의 \는 오류
export class ArgsError extends Error {
  group: number | null = null;
  session: number | null = null;
  field: string | null = null;
}
export function splitArgs(text: string): string[] {
  const out: string[] = [];
  let cur = "";
  let quote: string | null = null;
  let has = false;
  const chars = [...text];
  for (let i = 0; i < chars.length; i++) {
    const ch = chars[i];
    if (quote === "'") {
      if (ch === "'") quote = null;
      else cur += ch;
    } else if (ch === "\\") {
      if (i + 1 >= chars.length) throw new ArgsError(text);
      cur += chars[++i];
      has = true;
    } else if (quote === '"') {
      if (ch === '"') quote = null;
      else cur += ch;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
      has = true;
    } else if (/\s/.test(ch)) {
      if (has) out.push(cur);
      cur = "";
      has = false;
    } else {
      cur += ch;
      has = true;
    }
  }
  if (quote) throw new ArgsError(text);
  if (has) out.push(cur);
  return out;
}
export const joinArgs = (args: string[]) => args.map((a) => (a === "" || /[\s"'\\]/.test(a) ? `"${a.replace(/[\\"]/g, "\\$&")}"` : a)).join(" ");
const argsOf = (text: string, orig: string[], field: string) => {
  if (text === joinArgs(orig)) return orig;
  try {
    return splitArgs(text);
  } catch (e) {
    if (e instanceof ArgsError) e.field = field;
    throw e;
  }
};

// Rust groups.rs (groups_edit_load·groups_templates·groups_save)
type Invalid = { code: string; detail: string; group: number | null; session: number | null; field: string | null };
type SessionView = { cli: Cli | null; extra: string[]; role: string | null };
type GroupView = { opens: "worktree" | "project"; output: string | null; rules: string | null; sessions: SessionView[] };
type EditDoc = { value: Record<string, unknown> | null; hash: string; view: GroupView[] | null; error: Invalid | null };
type Pair = [string[], string[]];
type Templates = { claude: Pair; codex: Pair; codexReadOnly: Pair; shiftEnter: string };

type Raw = Record<string, unknown>;
type Kind = Cli | "custom";
// 화면의 세션·그룹. raw: 파일 원문(새로 더한 것은 null), touched: 그 칸을 고쳤는지 (고치지 않은 것은 원문 그대로 쓴다)
type ESession = {
  key: number;
  raw: Raw | null;
  touched: boolean;
  name: string;
  kind: Kind;
  readOnly: boolean;
  roleOpen: boolean;
  role: string;
  extra: string;
  extraOrig: string[];
  command: string;
  args: string;
  argsOrig: string[];
  // 직접 입력의 이어서 하기 인자: resumeOn이면 resume 글(빈 글이면 빈 배열 []), 아니면 없음(처음 인자로 이어서). 고치지 않았으면
  // 원문 값(없음·null·[])을 그대로 쓴다 (코드 리뷰 R2: []와 없음은 이어서 하기 명령이 다르다, workspaceState.ts commandOf)
  resumeOn: boolean;
  resumeOnOrig: boolean;
  // 원문이 직접 입력이었고 CLI 종류를 바꾼 적이 없는지. 이때만 원문 resume을 그대로 쓴다 (코드 리뷰 R4: CLI → 직접 입력으로 바꾸면
  // 체크가 꺼져 있는데 원문의 이어서 하기 인자가 되살아났다)
  resumeFromRaw: boolean;
  resume: string;
  resumeOrig: string[];
  roCleared: boolean;
};
type EGroup = {
  key: number;
  raw: Raw | null;
  touched: boolean;
  id: string;
  name: string;
  opens: "worktree" | "project";
  output: string;
  description: string;
  rulesOpen: boolean;
  rules: string;
  sessions: ESession[];
};
type Model = { top: Raw; groups: EGroup[]; defaultKey: number | null; hash: string };

let nextKey = 1;
const str = (v: unknown) => (typeof v === "string" ? v : "");
const strs = (v: unknown) => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);

// 원문 그룹과 그 유효값 → 화면의 그룹 (고치지 않은 것: 저장하면 원문 그대로)
function groupOf(g: Raw, view: GroupView): EGroup {
  const rawSessions = Array.isArray(g.sessions) ? (g.sessions as Raw[]) : [];
  return {
    key: nextKey++,
    raw: g,
    touched: false,
    id: str(g.id),
    name: str(g.name),
    opens: view.opens,
    output: view.output ?? "",
    description: str(g.description),
    rulesOpen: false,
    rules: view.rules ?? "",
    sessions: rawSessions.map((s, j): ESession => {
      const sv = view.sessions[j];
      const resume = Array.isArray(s.resume) ? strs(s.resume) : [];
      return {
        key: nextKey++,
        raw: s,
        touched: false,
        name: str(s.name),
        kind: sv.cli ?? "custom",
        readOnly: s.readOnly === true,
        roleOpen: false,
        role: sv.role ?? "",
        extra: joinArgs(sv.extra),
        extraOrig: sv.extra,
        command: str(s.command),
        args: joinArgs(strs(s.args)),
        argsOrig: strs(s.args),
        resumeOn: Array.isArray(s.resume),
        resumeOnOrig: Array.isArray(s.resume),
        resumeFromRaw: !sv.cli,
        resume: joinArgs(resume),
        resumeOrig: resume,
        roCleared: false,
      };
    }),
  };
}

// 원문 그룹 배열 (groups_edit_load·groups_defaults)
function groupsOf(doc: EditDoc): Raw[] {
  return doc.value && Array.isArray(doc.value.groups) ? (doc.value.groups as Raw[]) : [];
}

function toModel(doc: EditDoc): Model | null {
  const value = doc.value;
  if (!value || !doc.view) return null;
  const groups = groupsOf(doc).map((g, i) => groupOf(g, doc.view![i]));
  const def = str(value.default);
  return { top: value, groups, defaultKey: groups.find((g) => g.id === def)?.key ?? null, hash: doc.hash };
}

const newSession = (name: string): ESession => ({
  key: nextKey++,
  raw: null,
  touched: true,
  name,
  kind: "claude",
  readOnly: false,
  roleOpen: false,
  role: "",
  extra: "",
  extraOrig: [],
  command: "",
  args: "",
  argsOrig: [],
  resumeOn: false,
  resumeOnOrig: false,
  resumeFromRaw: false,
  resume: "",
  resumeOrig: [],
  roCleared: false,
});

// 원문 키 순서를 되도록 지키며 값을 바꾼다 (없앨 키는 undefined)
function assign(base: Raw, values: Raw): Raw {
  const out: Raw = {};
  for (const [k, v] of Object.entries(base)) if (!(k in values)) out[k] = v;
  for (const [k, v] of Object.entries(values)) if (v !== undefined) out[k] = v;
  const order = [...Object.keys(base), ...Object.keys(values)];
  return Object.fromEntries(Object.entries(out).sort(([a], [b]) => order.indexOf(a) - order.indexOf(b)));
}

// 세션 → 파일 값 (docs/session-cli-plan.md 2단계).
// - 고치지 않은 세션은 원문 그대로 (그룹을 고쳤으면 역할만 유효값으로: 예전 기본 글을 읽을 때 바꾸는 upgrade와 맞게)
// - 원문에 cli가 없던 세션은 고쳐도 명령 형식으로 쓴다: 틀 인자 + 추가 인자, shiftEnter는 원래대로 (리뷰 R1: cli 형식이면
//   expand가 shiftEnter 없음에 ESC CR을 넣어 shiftEnterFor를 따르던 ⇧↩이 바뀐다). 새로 더한 세션만 cli 형식
// - cli 세션을 직접 입력으로 바꾸면 expand가 넣던 ⇧↩(ESC CR)을 적어 둔다 (shiftEnter가 없었으면)
function sessionValue(s: ESession, groupTouched: boolean, tpl: Templates): Raw {
  const role = s.role === "" ? undefined : s.role;
  if (!s.touched && s.raw) return groupTouched ? assign(s.raw, { role }) : s.raw;
  const raw = s.raw ?? {};
  const hadCli = s.raw === null || typeof raw.cli === "string";
  const readOnly = s.kind !== "claude" && s.readOnly ? true : undefined;
  const clear = { cli: undefined, command: undefined, args: undefined, resume: undefined, readOnly: undefined };
  if (s.kind === "custom") {
    const sameResume = s.resumeFromRaw && s.resumeOn === s.resumeOnOrig && s.resume === joinArgs(s.resumeOrig);
    const resume = sameResume ? raw.resume : s.resumeOn ? argsOf(s.resume, s.resumeOrig, "resume") : undefined;
    const shiftEnter = hadCli && s.raw && (raw.shiftEnter === undefined || raw.shiftEnter === null) ? tpl.shiftEnter : raw.shiftEnter;
    return assign(raw, { name: s.name, ...clear, command: s.command, args: argsOf(s.args, s.argsOrig, "args"), resume, readOnly, shiftEnter, role });
  }
  const extra = argsOf(s.extra, s.extraOrig, "extra");
  if (hadCli) return assign(raw, { name: s.name, ...clear, cli: s.kind, args: extra.length ? extra : undefined, readOnly, role });
  const [args, resume] = s.kind === "claude" ? tpl.claude : readOnly ? tpl.codexReadOnly : tpl.codex;
  return assign(raw, { name: s.name, ...clear, command: s.kind, args: [...args, ...extra], resume: [...resume, ...extra], readOnly, role });
}

// 고치지 않은 그룹은 원문 그대로, 고친 그룹은 유효값으로 (opens가 없던 그룹도 명시해서 id를 바꿔도 여는 곳이 남게. 리뷰 확인 질문)
function groupValue(g: EGroup, tpl: Templates): Raw {
  // 세션만 고쳐도 그룹을 유효값으로 쓴다: 그룹의 글(예전 기본 규약 등)과 세션 역할을 같은 기준으로 (예전 디자인 그룹은 규약·두 역할이
  // 모두 예전 글일 때만 읽을 때 새 글로 바뀐다, groups.rs upgrade)
  const touched = g.touched || g.sessions.some((s) => s.touched);
  if (!touched && g.raw) return g.raw;
  const sessions = g.sessions.map((s, j) => {
    try {
      return sessionValue(s, true, tpl);
    } catch (e) {
      if (e instanceof ArgsError) e.session = j;
      throw e;
    }
  });
  const opt = (v: string) => (v.trim() === "" ? undefined : v);
  return assign(g.raw ?? {}, {
    id: g.id,
    name: g.name,
    opens: g.opens,
    output: opt(g.output),
    description: opt(g.description),
    rules: opt(g.rules),
    sessions,
  });
}

export function fileText(m: Model, tpl: Templates): string {
  const def = m.groups.find((g) => g.key === m.defaultKey)?.id ?? str(m.top.default);
  const groups = m.groups.map((g, i) => {
    try {
      return groupValue(g, tpl);
    } catch (e) {
      if (e instanceof ArgsError) e.group = i;
      throw e;
    }
  });
  return JSON.stringify(assign(m.top, { default: def, groups }), null, 2) + "\n";
}

// 앱 메뉴 "작업그룹 설정…" 창 (docs/spec.md "작업그룹 설정 창"): 왼쪽 그룹 목록, 오른쪽 고른 그룹의 칸. 저장하면 groups.json을 쓰고
// (Rust 검증 그대로, 오류는 그 칸 옆에), 이후 새로 여는 세션부터 쓴다. 화면을 연 뒤 파일이 밖에서 바뀌었으면 저장할 때 고르게 한다
export function GroupsDialog({ onClose }: { onClose: () => void }) {
  const t = useT();
  const [model, setModel] = useState<Model | null>(null);
  const [tpl, setTpl] = useState<Templates | null>(null);
  const [broken, setBroken] = useState<string | null>(null);
  const [sel, setSel] = useState(0);
  const [dirty, setDirty] = useState(false);
  const [busy, setBusy] = useState(false);
  const [invalid, setInvalid] = useState<Invalid | null>(null);
  const [changed, setChanged] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  // "＋ 그룹" 메뉴와 거기서 고르는 기본 설정의 그룹들 (groups_defaults, 읽지 못하면 빈 그룹만)
  const [addMenu, setAddMenu] = useState<MenuState | null>(null);
  const [defaults, setDefaults] = useState<EditDoc | null>(null);
  const drag = useRef<number | null>(null);
  // 저장하는 동안에는 고치지 못하게 한다 (코드 리뷰 R3: 저장 중에 고친 것이 저장되지 않은 채 창이 닫혔다). 칸은 fieldset으로 막고,
  // 끌어 옮기기처럼 칸이 아닌 편집은 여기서 막는다
  const busyRef = useRef(false);
  const setBusyBoth = (v: boolean) => {
    busyRef.current = v;
    setBusy(v);
  };
  // 창을 열면 창에 포커스를 둔다: 터미널에 포커스가 남으면 Esc가 터미널로 간다 (코드 리뷰 확인 질문)
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => root.current?.focus(), []);

  const message = (e: { code: string; detail: string }) => (GROUP_ERRORS[e.code] ? t(GROUP_ERRORS[e.code], { detail: e.detail }) : e.detail);
  const load = () =>
    invoke<EditDoc>("groups_edit_load").then(
      (doc) => {
        const m = toModel(doc);
        setModel(m);
        setBroken(m ? null : message(doc.error ?? { code: "badJson", detail: "" }));
        setDirty(false);
        setInvalid(null);
        setChanged(false);
        setSel((i) => Math.min(i, Math.max(0, (m?.groups.length ?? 1) - 1)));
      },
      (e) => setBroken(String(e?.detail ?? e)),
    );
  useEffect(() => {
    load();
    invoke<Templates>("groups_templates").then(setTpl);
    invoke<EditDoc>("groups_defaults").then(setDefaults, () => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const edit = (f: (m: Model) => void) =>
    !busyRef.current &&
    setModel((m) => {
      if (!m) return m;
      const next = { ...m, groups: m.groups.map((g) => ({ ...g, sessions: g.sessions.map((s) => ({ ...s })) })) };
      f(next);
      setDirty(true);
      return next;
    });
  const editGroup = (f: (g: EGroup) => void) =>
    edit((m) => {
      const g = m.groups[sel];
      f(g);
      g.touched = true;
    });
  const editSession = (j: number, f: (s: ESession) => void) =>
    edit((m) => {
      const s = m.groups[sel].sessions[j];
      f(s);
      s.touched = true;
    });

  const close = async () => {
    if (busyRef.current) return;
    if (dirty && !(await devHooks.confirm(t("groupsEdit.discard"), { okLabel: t("groupsEdit.discardOk"), cancelLabel: t("common.cancel") }))) return;
    onClose();
  };
  const openFile = async () => {
    if (busyRef.current) return;
    if (dirty && !(await devHooks.confirm(t("groupsEdit.discard"), { okLabel: t("groupsEdit.discardOk"), cancelLabel: t("common.cancel") }))) return;
    await invoke("groups_open_file").catch((e) => setFailed(t("groupsEdit.saveFailed", { message: String(e?.detail ?? e) })));
    onClose();
  };
  const save = async (overwrite: boolean) => {
    if (!model || !tpl || busyRef.current) return;
    setFailed(null);
    let text: string;
    try {
      text = fileText(model, tpl);
    } catch (e) {
      if (!(e instanceof ArgsError)) throw e;
      const err = { code: "badArgs", detail: e.message, group: e.group, session: e.session, field: e.field };
      setInvalid(err);
      if (err.group !== null) setSel(err.group);
      setFailed(t("groupsEdit.saveFailed", { message: message(err) }));
      return;
    }
    setBusyBoth(true);
    try {
      if (import.meta.env.DEV) await devHooks.groupsSaveGate;
      await invoke<string>("groups_save", { text, base: overwrite ? null : model.hash });
      onClose();
    } catch (e) {
      const err = e as Invalid;
      setBusyBoth(false);
      if (err?.code === "changed") {
        setChanged(true);
        return;
      }
      setInvalid(err);
      if (typeof err?.group === "number") setSel(err.group);
      setFailed(t("groupsEdit.saveFailed", { message: message(err ?? { code: "io", detail: String(e) }) }));
    }
  };

  const group = model?.groups[sel] ?? null;
  const bad = (field: string, session?: number) =>
    !!invalid && invalid.group === sel && invalid.field === field && (session === undefined ? invalid.session === null : invalid.session === session);
  const errAt = (field: string, session?: number) =>
    bad(field, session) && (
      <div className="groups-field-error" data-invalid={field}>
        {message(invalid!)}
      </div>
    );
  const field = (name: string, label: string, value: string, set: (v: string) => void, placeholder?: string) => (
    <div className={"groups-row" + (bad(name) ? " invalid" : "")}>
      <span className="groups-label">{label}</span>
      <input data-field={name} value={value} placeholder={placeholder} onChange={(e) => set(e.target.value)} />
      {errAt(name)}
    </div>
  );
  const seg = <V extends string>(attr: string, value: V, options: [V, string][], set: (v: V) => void) => (
    <div className="groups-seg" role="group">
      {options.map(([v, label]) => (
        <button key={v} type="button" data-seg={attr} data-value={v} aria-pressed={value === v} onClick={() => value !== v && set(v)}>
          {label}
        </button>
      ))}
    </div>
  );

  const session = (s: ESession, j: number) => (
    <div className={"groups-session" + (bad("cli", j) || bad("name", j) ? " invalid" : "")} key={s.key} data-session={j}>
      <div className="groups-session-head">
        <input data-field="sessionName" aria-label={t("groupsEdit.sessionName")} value={s.name} onChange={(e) => editSession(j, (x) => (x.name = e.target.value))} />
        {seg<Kind>("cli", s.kind, [["claude", "claude"], ["codex", "codex"], ["custom", t("groupsEdit.custom")]], (kind) =>
          editSession(j, (x) => {
            // 읽기 전용 codex → claude: claude는 읽기 전용 틀이 없어 끈다 (리뷰 Q3, 검증 badCli). 다시 codex로 가도 켜지 않는다
            if (kind === "claude" && x.readOnly) {
              x.readOnly = false;
              x.roCleared = true;
            }
            // 틀 CLI로 돌아가면 직접 입력 칸은 지우고, 직접 입력으로 바꾸면 빈 칸에서 시작한다
            if (kind === "custom" || x.kind === "custom") Object.assign(x, { command: "", args: "", argsOrig: [], resumeOn: false, resumeOnOrig: false, resumeFromRaw: false, resume: "", resumeOrig: [] });
            x.kind = kind;
          }),
        )}
        {s.kind === "claude" ? (
          <label className="groups-check disabled" title={t("groupsEdit.readOnlyClaude")}>
            <input type="checkbox" data-field="readOnly" checked={false} disabled />
            {t("groupsEdit.readOnlyClaude")}
          </label>
        ) : s.kind === "codex" ? (
          <label className="groups-check">
            <input type="checkbox" data-field="readOnly" checked={s.readOnly} onChange={(e) => editSession(j, (x) => ((x.readOnly = e.target.checked), (x.roCleared = false)))} />
            {t("groupsEdit.readOnly")}
          </label>
        ) : null}
        <button type="button" className="groups-icon" data-action="remove-session" title={t("groupsEdit.removeSession")} onClick={() => editGroup((g) => g.sessions.splice(j, 1))}>
          ✕
        </button>
      </div>
      {errAt("name", j)}
      {errAt("cli", j)}
      {s.roCleared && s.kind === "claude" && (
        <div className="groups-note" data-note="ro-cleared">
          {t("groupsEdit.readOnlyCleared")}
        </div>
      )}
      {s.kind === "custom" ? (
        <>
          {(["command", "args"] as const).map((k) => (
            <div className={"groups-row" + (bad(k, j) ? " invalid" : "")} key={k}>
              <span className="groups-label">{t(`groupsEdit.${k}`)}</span>
              <input data-field={k} value={s[k]} onChange={(e) => editSession(j, (x) => (x[k] = e.target.value))} />
              {errAt(k, j)}
            </div>
          ))}
          <div className={"groups-row" + (bad("resume", j) ? " invalid" : "")}>
            <label className="groups-check">
              <input type="checkbox" data-field="resumeOn" checked={s.resumeOn} onChange={(e) => editSession(j, (x) => (x.resumeOn = e.target.checked))} />
              {t("groupsEdit.resume")}
            </label>
            <input data-field="resume" value={s.resume} disabled={!s.resumeOn} placeholder={s.resumeOn ? "" : t("groupsEdit.resumeOff")} onChange={(e) => editSession(j, (x) => (x.resume = e.target.value))} />
            {errAt("resume", j)}
          </div>
          <div className="groups-hint">{t("groupsEdit.customHint")}</div>
        </>
      ) : (
        <>
          <div className={"groups-row" + (bad("extra", j) ? " invalid" : "")}>
            <span className="groups-label">{t("groupsEdit.extra")}</span>
            <input data-field="extra" value={s.extra} onChange={(e) => editSession(j, (x) => (x.extra = e.target.value))} />
            {errAt("extra", j)}
          </div>
          <div className="groups-hint">{t("groupsEdit.extraHint", { cli: s.kind })}</div>
        </>
      )}
      <button type="button" className="groups-fold" data-fold="role" onClick={() => setModel((m) => m && { ...m, groups: m.groups.map((g, i) => (i !== sel ? g : { ...g, sessions: g.sessions.map((x, k) => (k === j ? { ...x, roleOpen: !x.roleOpen } : x)) })) })}>
        {s.roleOpen ? "▾" : "▸"} {t("groupsEdit.role")}
      </button>
      {s.roleOpen && <textarea data-field="role" rows={6} value={s.role} onChange={(e) => editSession(j, (x) => (x.role = e.target.value))} />}
    </div>
  );

  // "＋ 그룹" 메뉴: 빈 그룹, 그리고 기본 설정의 그룹 (docs/groups-add-default-plan.md). 기본 설정의 그룹은 고치지 않으면 원문
  // 그대로 저장한다. 같은 id가 있으면 비어 있는 id(design-2)와 이름 " 2"로 더하고 고친 그룹(유효값)으로 쓴다. 오케스트레이션은
  // 하나만이라 (duplicateOrchestration) 이미 있으면 흐린다
  const addEmpty = () => {
    edit((m) => {
      const ids = new Set(m.groups.map((g) => g.id));
      let n = 1;
      while (ids.has(`group-${n}`)) n++;
      m.groups.push({ key: nextKey++, raw: null, touched: true, id: `group-${n}`, name: t("groupsEdit.newGroup"), opens: "worktree", output: "", description: "", rulesOpen: false, rules: "", sessions: [newSession("dev")] });
    });
    setSel(model?.groups.length ?? 0);
  };
  const addDefault = (raw: Raw, view: GroupView) => {
    edit((m) => {
      // JSON으로 복사한다: structuredClone은 Safari 15.4부터라 최소 지원 macOS 11(Safari 14)에 없다 (코드 리뷰 #812 R1)
      const g = groupOf(JSON.parse(JSON.stringify(raw)) as Raw, view);
      const ids = new Set(m.groups.map((x) => x.id));
      if (ids.has(g.id)) {
        let n = 2;
        while (ids.has(`${g.id}-${n}`)) n++;
        g.id = `${g.id}-${n}`;
        g.name = `${g.name} ${n}`;
        g.touched = true;
      }
      m.groups.push(g);
    });
    setSel(model?.groups.length ?? 0);
  };
  const addItems = (): MenuItem[] => {
    const items: MenuItem[] = [{ id: "add-empty", label: t("groupsEdit.addEmpty"), action: addEmpty }];
    const raws = defaults ? groupsOf(defaults) : [];
    if (!defaults?.view || raws.length === 0) return items;
    const hasOrch = !!model?.groups.some((g) => g.raw?.orchestration === true);
    items.push("separator", { header: t("groupsEdit.fromDefaults") });
    raws.forEach((raw, i) => {
      const view = defaults.view![i];
      const blocked = raw.orchestration === true && hasOrch;
      items.push({
        id: `add-default-${str(raw.id)}`,
        label: str(raw.name) || str(raw.id),
        note: view.opens === "project" ? t("groupsEdit.opensProject") : t("groupsEdit.opensWorktree"),
        disabled: blocked,
        title: blocked ? t("groupsEdit.orchestrationExists") : undefined,
        action: () => addDefault(raw, view),
      });
    });
    return items;
  };

  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div
        className="modal groups-modal"
        data-dialog="groups"
        ref={root}
        tabIndex={-1}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          // 메뉴가 떠 있으면 Esc는 메뉴만 닫는다 (메뉴가 창 캡처로 닫고 전파는 멈추지 않는다, 계획 리뷰 #809)
          if (e.key === "Escape" && !addMenu) close();
        }}
      >
        {addMenu && <ContextMenu menu={addMenu} onClose={() => setAddMenu(null)} />}
        <div className="groups-title">
          <span className="modal-title">{t("groupsEdit.title")}</span>
          <span className="groups-file">groups.json</span>
        </div>
        <fieldset className="groups-fieldset" disabled={busy} data-busy={busy || undefined}>
        {changed && (
          <div className="groups-changed" data-changed>
            <span>{t("groupsEdit.changed")}</span>
            <button type="button" data-action="reload" onClick={() => !busyRef.current && load()}>
              {t("groupsEdit.reload")}
            </button>
            <button type="button" data-action="overwrite" onClick={() => save(true)}>
              {t("groupsEdit.overwrite")}
            </button>
          </div>
        )}
        {broken !== null ? (
          <div className="modal-error" data-broken>
            {t("groupsEdit.broken", { message: broken })}
          </div>
        ) : !model ? (
          <div className="modal-hint">{t("groupsEdit.loading")}</div>
        ) : (
          <div className="groups-body">
            <div className="groups-list">
              {model.groups.map((g, i) => (
                <div
                  key={g.key}
                  className={"groups-item" + (i === sel ? " active" : "")}
                  data-group={i}
                  draggable
                  onClick={() => setSel(i)}
                  onDragStart={() => (drag.current = i)}
                  onDragOver={(e) => e.preventDefault()}
                  onDrop={(e) => {
                    e.preventDefault();
                    const from = drag.current;
                    drag.current = null;
                    if (from === null || from === i) return;
                    edit((m) => {
                      const [moved] = m.groups.splice(from, 1);
                      m.groups.splice(i, 0, moved);
                    });
                    setSel(i);
                  }}
                >
                  <span className="groups-grip">⋮⋮</span>
                  <span className="groups-item-name">{g.name || g.id}</span>
                  {invalid?.group === i && <span className="groups-bad">!</span>}
                  {g.key === model.defaultKey && (
                    <span className="groups-star" title={t("groupsEdit.defaultMark")} data-default>
                      ★
                    </span>
                  )}
                </div>
              ))}
              <div className="groups-list-actions">
                <button
                  type="button"
                  data-action="add-group"
                  onClick={(e) => {
                    const r = e.currentTarget.getBoundingClientRect();
                    setAddMenu({ x: r.left, y: r.bottom + 2, items: addItems() });
                  }}
                >
                  {t("groupsEdit.addGroup")}
                </button>
                <button
                  type="button"
                  data-action="make-default"
                  // 오케스트레이션은 기본 그룹이 될 수 없다 (groups.rs orchestrationDefault)
                  disabled={!group || group.key === model.defaultKey || group.raw?.orchestration === true}
                  title={group?.raw?.orchestration === true ? t("groups.error.orchestrationDefault", { detail: group.id }) : undefined}
                  onClick={() => group && edit((m) => (m.defaultKey = group.key))}
                >
                  {t("groupsEdit.makeDefault")}
                </button>
              </div>
              {invalid?.field === "default" && <div className="groups-field-error" data-invalid="default">{message(invalid)}</div>}
            </div>
            {group && (
              <div className="groups-edit">
                <div className="groups-section">{t("groupsEdit.groupSection")}</div>
                {field("name", t("groupsEdit.name"), group.name, (v) => editGroup((g) => (g.name = v)))}
                {field("id", t("groupsEdit.id"), group.id, (v) => editGroup((g) => (g.id = v)))}
                <div className="groups-row">
                  <span className="groups-label">{t("groupsEdit.opens")}</span>
                  {seg("opens", group.opens, [["worktree", t("groupsEdit.opensWorktree")], ["project", t("groupsEdit.opensProject")]], (v) => editGroup((g) => (g.opens = v)))}
                </div>
                {field("output", t("groupsEdit.output"), group.output, (v) => editGroup((g) => (g.output = v)), t("groupsEdit.outputHint"))}
                {field("description", t("groupsEdit.description"), group.description, (v) => editGroup((g) => (g.description = v)))}
                <button type="button" className="groups-fold" data-fold="rules" onClick={() => setModel((m) => m && { ...m, groups: m.groups.map((g, i) => (i === sel ? { ...g, rulesOpen: !g.rulesOpen } : g)) })}>
                  {group.rulesOpen ? "▾" : "▸"} {group.rules ? t("groupsEdit.rules") : t("groupsEdit.rulesEmpty")}
                </button>
                {group.rulesOpen && <textarea data-field="rules" rows={8} value={group.rules} onChange={(e) => editGroup((g) => (g.rules = e.target.value))} />}
                <div className="groups-section">{t("groupsEdit.sessions")}</div>
                {errAt("sessions")}
                {group.sessions.map(session)}
                <div className="groups-list-actions">
                  <button type="button" data-action="add-session" onClick={() => editGroup((g) => g.sessions.push(newSession("session")))}>
                    {t("groupsEdit.addSession")}
                  </button>
                  <button type="button" data-action="remove-group" onClick={() => (edit((m) => m.groups.splice(sel, 1)), setSel((i) => Math.max(0, i - 1)))}>
                    {t("groupsEdit.removeGroup")}
                  </button>
                </div>
              </div>
            )}
          </div>
        )}
        {failed && <div className="modal-error" data-failed>{failed}</div>}
        <div className="modal-actions">
          <button type="button" className="secondary groups-open-file" data-action="open-file" onClick={openFile}>
            {t("groupsEdit.openFile")}
          </button>
          <span className="groups-grow" />
          <button type="button" data-action="cancel" onClick={close} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" data-action="groups-save" onClick={() => save(false)} disabled={busy || !model || !tpl}>
            {t("groupsEdit.save")}
          </button>
        </div>
        </fieldset>
      </div>
    </div>
  );
}
