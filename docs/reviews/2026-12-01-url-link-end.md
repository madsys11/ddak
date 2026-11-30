# 2026-12-01 웹 주소 링크의 끝 판정

대상: 기준 커밋 7ea0ed2 + 커밋 안 된 변경 (`src/urls.ts`, `src/terminalLinks.ts`, `src/selftest.ts`, `docs/spec.md`).

## 버그

터미널에서 ⌘+클릭한 웹 주소가 `)`나 그 뒤 글자까지 열려 페이지를 찾지 못했다. `URL_RE`가 공백 전까지를 다 잡고
`TRAIL_RE`로 맨 끝의 문장 부호만 뗐기 때문이다. `(https://a.com/x)를`처럼 `)` 뒤에 조사가 붙으면 `)`가 끝이 아니라서
남았다 (`…/x)를`). `https://a.com/x를`, `…/x）。`, `**…/x**`도 그대로였고, 반대로 `…/Foo_(bar)`는 짝 있는 `)`를 뗐다.
채팅 글(`splitUrls`)도 같은 정규식을 써서 같았다.

## 수정

`src/urls.ts`의 `urlEnd`·`findUrls`를 터미널(`findLinks`)과 채팅(`splitUrls`)이 함께 쓴다. 짝 없는 닫는 괄호와 전각 문장
부호에서 끝나고, 끝에 붙은 조사를 빼고, 끝의 문장 부호·`**`를 뺀다.

## 리뷰 R1 (P2): 영문·숫자 바로 뒤의 한글을 다 조사로 보고 주소 중간을 자름

판단: 타당. 처음 수정은 영문·숫자 바로 뒤의 첫 한글에서 주소를 끝냈다.

근거: 빌드한 `urlEnd`로 돌려 보니 `https://abc한국.com/path` → `https://abc`, `…/2026년/계획` → `…/2026`,
`?q=Codex설치&lang=ko` → `?q=Codex`. 리뷰에 없던 주소 끝의 한글 낱말(`…/2026년`, `?q=Codex설치`)도 잘렸다.

수정: 한글은 주소의 맨 끝(뒤에는 문장 부호만)에 있고, 조사·어미(`를`·`에서`·`입니다` 등, `PARTICLE_RE`)로만 되어 있을
때만 뗀다. 그 앞 글자가 영문·숫자·`*`·닫는 괄호여야 하는 것은 그대로다. 주소 안의 한글과 조사가 아닌 끝 낱말은 주소다.
한글 낱말 뒤에 붙은 조사(`/wiki/서울을`, `?q=Codex설치를`)는 가릴 수 없어 둔다 (spec에 적음).

확인:
- `terminalLinksUnit`·`chatLinksUnit`에 혼합 호스트·경로·쿼리, 끝 낱말 `/2026년`, 겹친 조사 `에서는`·`입니다.` 사례를 넣었다.
- 대조: 처음 규칙으로 되돌리면 두 단계가 `https://abc`, `…/2026`, `?q=Codex`로 실패, 되돌리면 통과 (실제로 돌림).
- `node scripts/selftest-changed.mjs`: tsc, main의 `chatLinksUnit`·`terminalLinksUnit`·`terminalLinkWrap`·`terminalLinks`·
  `docView`·`chatLinks` 통과.

## 재리뷰 1회차 R2 (P2, R1 수정의 회귀): 조사 정규식의 지수 시간

판단: 타당. `PARTICLE_RE`의 `(?:…|이고|…|이|…|고|…)+`는 같은 글자를 여러 방법으로 나눌 수 있어서, 끝에서 맞지 않으면 나눌
방법을 다 따졌다. 이 판정은 터미널 링크 찾기와 채팅 글 그리기에서 동기로 돈다.

근거: 빌드한 `urlEnd`로 `"https://example.com/?q=a" + "이고".repeat(n) + "끝"`을 재 보니 n=20에 20ms, 22에 81ms, 24에
335ms (두 번 늘 때마다 약 4배).

수정: 정규식 대신 `isParticles`로 판정한다. 낱말의 앞에서부터 조사 목록으로 닿을 수 있는 자리만 표시해서 낱말 길이 × 조사 수
안에 끝난다. 꼬리 찾기도 정규식(`TAIL_PARTICLE_RE`) 대신 끝에서 문장 부호·한글을 거꾸로 세는 `withoutParticle`로 바꿨다.
판정 결과는 R1 수정과 같다 (R1 사례 15개를 다시 돌려 같은 값).

확인:
- 같은 입력이 n=28에 0.1ms, n=1000에 4ms, n=100000에 78ms.
- `terminalLinksUnit`에 n=26 꼬리가 50ms 안에 끝나고 주소가 그대로인지 보는 검사를 넣었다. 대조: 정규식 판정으로 되돌리면
  3962ms로 실패, 되돌리면 0.0ms로 통과 (실제로 돌림).
- `node scripts/selftest-changed.mjs`: tsc와 관련 main 단계 통과.
