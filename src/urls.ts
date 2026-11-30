// 글자 속 웹 주소 찾기: 터미널 링크(src/terminalLinks.ts)와 채팅 글(src/ChatText.tsx)이 같이 쓴다.
// 폰 화면도 쓰므로 Tauri API를 들이지 않는다.

export const URL_RE = /\bhttps?:\/\/[^\s<>"'`]+/gi;
// 문장 부호로 끝나면 뺀다 ("spec.md." "x.html:"). 경로 후보(src/terminalLinks.ts)가 쓴다
export const TRAIL_RE = /[.,:;!?)\]}>'"]+$/;

// 주소 끝의 문장 부호와 마크다운 굵게(**). 닫는 괄호는 urlEnd가 짝으로 따진다
const URL_TRAIL_RE = /[.,:;!?'"*]+$/;
// 주소에 그대로 나오지 않는 전각 문장 부호: 여기서 주소가 끝난다 ("주소）。")
const FULLWIDTH_STOP = new Set("（）［］｛｝「」『』【】〈〉《》。、，：；！？");
const OPEN: Record<string, string> = { ")": "(", "]": "[", "}": "{" };
// 주소 끝에 붙은 조사·어미 ("주소를" "주소에서는" "주소입니다"). 이것들로만 된 한글이 영문·숫자·*·닫는 괄호 바로 뒤에서
// 주소를 끝낼 때만 뗀다 (주소 안의 한글 "abc한국.com" "/2026년/계획" "?q=Codex설치"는 주소, 리뷰 R1)
const PARTICLES = "에서 에게 께서 으로 까지 부터 처럼 보다 이나 이랑 하고 이라고 라고 이라는 라는 이며 이고 이다 입니다 이에요 예요 을 를 이 가 은 는 에 께 와 과 의 도 만 로 랑 나 며 고 요".split(" ");
const HANGUL = /[ㄱ-ㆎ가-힣]/;

// 조사들로만 이어진 낱말인지. 정규식 (a|b|ab)+는 안 맞는 긴 꼬리에서 나눌 방법을 다 따져 지수 시간이 걸린다
// (리뷰 R2: "이고"×24에 0.3초). 앞에서부터 닿을 수 있는 자리만 표시해 낱말 길이 × 조사 수에 끝낸다
function isParticles(word: string): boolean {
  const reach = new Array<boolean>(word.length + 1).fill(false);
  reach[0] = true;
  for (let i = 0; i < word.length; i++) if (reach[i]) for (const p of PARTICLES) if (word.startsWith(p, i)) reach[i + p.length] = true;
  return reach[word.length];
}

// 주소 끝(뒤에는 문장 부호만)의 조사를 뺀 길이. 조사가 아니면 그대로
function withoutParticle(url: string): number {
  let end = url.length;
  while (end > 0 && /[.,:;!?'"*]/.test(url[end - 1])) end--;
  let start = end;
  while (start > 0 && HANGUL.test(url[start - 1])) start--;
  if (start === end || start === 0 || !/[A-Za-z0-9*)\]}]/.test(url[start - 1])) return url.length;
  return isParticles(url.slice(start, end)) ? start : url.length;
}

// 정규식이 잡은 글에서 주소의 끝 (공백까지 다 주소로 보고 끝의 문장 부호만 떼면 "(주소)를"이 ")를"까지 열렸다).
// - 짝 없는 닫는 괄호에서 끝난다: "(https://a.com/x)에서" → …/x, 짝이 있으면 주소다: …/Foo_(bar)
// - 전각 문장 부호에서 끝난다 ("주소）。")
// - 끝에 붙은 조사는 뺀다 (PARTICLES): "https://a.com/x를" → …/x, "…/Foo_(bar)를" → …/Foo_(bar).
//   한글 경로 뒤의 조사 "/wiki/서울을"은 가릴 수 없어 둔다
// - 끝의 문장 부호·**는 뺀다
export function urlEnd(raw: string): string {
  const depth: Record<string, number> = { "(": 0, "[": 0, "{": 0 };
  let end = raw.length;
  for (let i = 0; i < raw.length; i++) {
    const c = raw[i];
    if (c in depth) depth[c]++;
    else if (c in OPEN) {
      if (depth[OPEN[c]] === 0) { end = i; break; }
      depth[OPEN[c]]--;
    } else if (FULLWIDTH_STOP.has(c)) { end = i; break; }
  }
  const url = raw.slice(0, end);
  return url.slice(0, withoutParticle(url)).replace(URL_TRAIL_RE, "");
}

// 글 속의 웹 주소들: 시작 위치와 주소. raw는 정규식이 잡은 글 전체 (그 안의 다른 후보를 거를 때 쓴다)
export function findUrls(text: string): { index: number; url: string; raw: string }[] {
  const out: { index: number; url: string; raw: string }[] = [];
  for (const m of text.matchAll(URL_RE)) {
    const url = urlEnd(m[0]);
    if (/^https?:\/\/./i.test(url)) out.push({ index: m.index, url, raw: m[0] });
  }
  return out;
}

// 글을 웹 주소와 나머지로 나눈다 (순서대로, 이어 붙이면 원래 글). 주소 끝의 문장 부호는 나머지로
export function splitUrls(text: string): { text: string; url?: string }[] {
  const out: { text: string; url?: string }[] = [];
  let at = 0;
  for (const { index, url } of findUrls(text)) {
    if (index > at) out.push({ text: text.slice(at, index) });
    out.push({ text: url, url });
    at = index + url.length;
  }
  if (at < text.length) out.push({ text: text.slice(at) });
  return out;
}
