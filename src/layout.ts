// 탭 하나의 분할 구조. 잎은 터미널 하나, 가지는 두 영역으로 나눈 것.
export type Layout =
  | { pane: number }
  | { dir: "row" | "col"; ratio: number; a: Layout; b: Layout };

export type Path = ("a" | "b")[];
// 0~1 비율 좌표
export type Rect = { x: number; y: number; w: number; h: number };

export function paneIds(l: Layout): number[] {
  return "pane" in l ? [l.pane] : [...paneIds(l.a), ...paneIds(l.b)];
}

// 여러 터미널을 왼쪽부터 같은 폭으로 나란히 놓는다 (작업그룹의 세션들).
export function row(panes: number[]): Layout {
  const [first, ...rest] = panes;
  if (rest.length === 0) return { pane: first };
  return { dir: "row", ratio: 1 / panes.length, a: { pane: first }, b: row(rest) };
}

// 터미널 하나를 두 개로 나눈다. 새 터미널은 오른쪽(row) 또는 아래(col)에 놓인다.
export function split(l: Layout, target: number, dir: "row" | "col", added: number): Layout {
  if ("pane" in l) return l.pane === target ? { dir, ratio: 0.5, a: l, b: { pane: added } } : l;
  return { ...l, a: split(l.a, target, dir, added), b: split(l.b, target, dir, added) };
}

// 터미널 하나를 빼고, 남은 쪽이 그 자리를 채운다. 마지막 하나를 빼면 null.
export function remove(l: Layout, target: number): Layout | null {
  if ("pane" in l) return l.pane === target ? null : l;
  const a = remove(l.a, target);
  const b = remove(l.b, target);
  if (!a) return b;
  if (!b) return a;
  return { ...l, a, b };
}

export function setRatio(l: Layout, path: Path, ratio: number): Layout {
  if ("pane" in l) return l;
  if (path.length === 0) return { ...l, ratio };
  const [head, ...rest] = path;
  return { ...l, [head]: setRatio(l[head], rest, ratio) };
}

// 같은 방향으로 이어 나눈 칸 수. 다른 방향으로 나눈 부분은 한 칸으로 센다.
function cells(l: Layout, dir: "row" | "col"): number {
  return "pane" in l || l.dir !== dir ? 1 : cells(l.a, dir) + cells(l.b, dir);
}

// 구분선을 더블클릭: 탭 전체에서 같은 방향으로 이어 나눈 칸들이 같은 크기가 되게 비율을 고친다 (트리 모양은 그대로).
// 세션 추가처럼 한 창을 반으로 나누어 넣으면 [A|B] 옆의 C가 반을 차지하는데, 이것을 세 칸 1/3씩으로 맞춘다.
export function equalize(l: Layout): Layout {
  if ("pane" in l) return l;
  return { ...l, ratio: cells(l.a, l.dir) / cells(l, l.dir), a: equalize(l.a), b: equalize(l.b) };
}

export type Divider = { path: Path; dir: "row" | "col"; parent: Rect; ratio: number };

export function measure(l: Layout, rect: Rect = { x: 0, y: 0, w: 1, h: 1 }, path: Path = []) {
  const panes: { id: number; rect: Rect }[] = [];
  const dividers: Divider[] = [];
  (function walk(l: Layout, r: Rect, path: Path) {
    if ("pane" in l) {
      panes.push({ id: l.pane, rect: r });
      return;
    }
    const [ra, rb] =
      l.dir === "row"
        ? [{ ...r, w: r.w * l.ratio }, { ...r, x: r.x + r.w * l.ratio, w: r.w * (1 - l.ratio) }]
        : [{ ...r, h: r.h * l.ratio }, { ...r, y: r.y + r.h * l.ratio, h: r.h * (1 - l.ratio) }];
    dividers.push({ path, dir: l.dir, parent: r, ratio: l.ratio });
    walk(l.a, ra, [...path, "a"]);
    walk(l.b, rb, [...path, "b"]);
  })(l, rect, path);
  return { panes, dividers };
}
