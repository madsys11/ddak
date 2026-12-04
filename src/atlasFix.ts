// xterm WebGL 렌더러(@xterm/addon-webgl 0.19.0)의 글자 아틀라스 업로드 보정. 이 버그는 0.20 베타에서 고쳐졌다
// (페이지 버전을 전역에서 겹치지 않게 함). 정식판으로 올리면 이 파일을 지운다.
//
// 버그: 글자 그림 페이지를 GPU 텍스처 칸에 올릴 때 칸마다 페이지 버전 번호만 비교한다. 페이지가 16장 차면 4장을 하나로
// 합치고 뒤 페이지들을 앞 칸으로 당기는데, 당겨 온 페이지의 번호가 그 칸에 있던 페이지의 번호와 같으면 다시 올리지 않아
// 다른 페이지 그림에서 글자를 잘라 그린다. 번호는 그 페이지에 그린 글자 수와 거의 같아서, 크기가 모두 같은 한글에서
// 잘 겹친다 (실제 앱에서 408=408, 413=413. 자체 테스트 atlasUpload).
//
// 보정: 칸마다 실제로 올린 페이지(번호)를 적어 두고, 그릴 때 칸의 페이지가 달라졌으면 그 칸의 텍스처 버전을 무효로 해서
// 다시 올리게 한다. 페이지 그림(캔버스)을 붙잡지 않도록 캔버스에 WeakMap으로 번호만 붙인다 (숨은 탭이 합쳐져 사라진
// 페이지를 남기지 않게). 터미널마다 숫자 16개 남짓.
//
// 글리프 렌더러는 공개 API가 아니라서 내부 이름(_glyphRenderer, _bindAtlasPageTexture, _atlasTextures)에 기댄다.
// 이름이 바뀌면 아무것도 하지 않고 false를 돌려준다 (자체 테스트 atlasUpload가 잡는다). 렌더러는 컨텍스트 복구·배율 변경
// 때 새로 만들어지므로 인스턴스가 아니라 프로토타입을 한 번 감싼다.
import type { Terminal } from "@xterm/xterm";

type Page = { canvas: object };
type Atlas = { pages: Page[] };
type GlyphRenderer = {
  _atlas?: Atlas;
  _atlasTextures: { version: number }[];
  _bindAtlasPageTexture(gl: unknown, atlas: Atlas, i: number): void;
  render(model: unknown): void;
};

const pageIds = new WeakMap<object, number>();
let nextPageId = 1;
const pageId = (canvas: object) => {
  let id = pageIds.get(canvas);
  if (id === undefined) pageIds.set(canvas, (id = nextPageId++));
  return id;
};
// 글리프 렌더러 → 칸마다 마지막으로 올린 페이지 번호
const uploaded = new WeakMap<object, number[]>();
const patched = new WeakSet<object>();

// 터미널의 WebGL 글리프 렌더러를 찾는다 (없으면 DOM 렌더러이거나 내부 이름이 바뀜)
export function glyphRendererOf(term: Terminal): GlyphRenderer | undefined {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  return (term as any)._core?._renderService?._renderer?.value?._glyphRenderer?.value;
}

// WebGL 애드온을 붙인 직후 부른다. 보정이 걸려 있으면 true
export function guardAtlasUpload(term: Terminal): boolean {
  const gr = glyphRendererOf(term);
  if (!gr || !Array.isArray(gr._atlasTextures)) return false;
  const proto = Object.getPrototypeOf(gr) as GlyphRenderer;
  if (patched.has(proto)) return true;
  if (typeof proto._bindAtlasPageTexture !== "function" || typeof proto.render !== "function") return false;
  const bind = proto._bindAtlasPageTexture;
  const render = proto.render;
  proto._bindAtlasPageTexture = function (this: GlyphRenderer, gl, atlas, i) {
    bind.call(this, gl, atlas, i);
    let ids = uploaded.get(this);
    if (!ids) uploaded.set(this, (ids = []));
    ids[i] = pageId(atlas.pages[i].canvas);
  };
  proto.render = function (this: GlyphRenderer, model) {
    const pages = this._atlas?.pages;
    const ids = uploaded.get(this);
    if (pages && ids) {
      for (let i = 0; i < pages.length; i++) {
        const tex = this._atlasTextures[i];
        if (tex && ids[i] !== undefined && ids[i] !== pageId(pages[i].canvas)) tex.version = -1;
      }
    }
    return render.call(this, model);
  };
  patched.add(proto);
  return true;
}
