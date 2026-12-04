# 2026-12-04 터미널 한글 깨짐 (WebGL 글자 아틀라스)

대상: 기준 커밋 31c017b + 커밋 안 된 변경 (`src/atlasFix.ts`, `src/Terminal.tsx`, `src/selftest.ts`,
`scripts/selftest-plan.json`, `docs/spec.md`).

## 버그

터미널의 한글이 다른 글자 조각으로 그려졌다. @xterm/addon-webgl 0.19.0의 GlyphRenderer는 글자 그림 페이지를 GPU 텍스처
칸에 다시 올릴지를 칸마다 `pages[i].version`과 `_atlasTextures[i].version`만 비교해서 정한다. 페이지가 16장(macOS의
`MAX_TEXTURE_IMAGE_UNITS`) 차면 4장을 하나로 합치고 뒤 페이지들을 앞 칸으로 당기는데(`_createNewPage`, `_deletePage`),
당겨 온 페이지의 번호가 그 칸에 있던 페이지의 번호와 같으면 다시 올리지 않는다. 번호는 그 페이지에 그린 글자 수와 거의
같아서, 크기가 모두 같은 한글에서 잘 겹친다. 아틀라스는 설정이 같은 모든 터미널이 함께 쓰므로 세션이 많을수록 빨리 찬다.
상류는 0.20 베타에서 페이지 번호를 전역에서 겹치지 않게 해 고쳤다 (`AtlasPage.nextVersion`).

재현: 실제 앱에서 한글 400자씩을 색 80가지로 썼다. 첫 병합 직후 칸 7과 8에 다른 페이지가 남았다(번호 408=408,
413=413). 4분 동안 391프레임이 그랬다.

## 수정

사용자가 고친 베타로 올리는 대신 앱에서 보정하는 방식(A)을 골랐다. `src/atlasFix.ts`는 글리프 렌더러의 프로토타입을 한 번
감싼다. `_bindAtlasPageTexture` 뒤에 칸마다 올린 페이지(캔버스에 WeakMap으로 붙인 번호)를 적고, `render` 앞에서 칸의
페이지가 달라졌으면 그 칸의 텍스처 버전을 -1로 해서 다시 올리게 한다. 캔버스는 붙잡지 않고, 터미널마다 숫자 16개 남짓을
쓴다. 내부 이름이 없으면 아무것도 하지 않고 false를 돌려준다.

## 확인

- 자체 테스트 `atlasUpload`: 한글을 여러 색으로 써서 병합을 일으키고, `_renderRows`로 바로 그린 뒤 칸마다 마지막으로 올린
  캔버스가 지금 그 칸의 페이지인지 본다. 화면 갱신(rAF)을 기다리면 창이 가려졌을 때 그려지지 않아 병합이 0번이었다.
  수정을 켜면 3번 모두 통과(병합 4번, 1초), 끄면 실패(쓰기 16번째, 병합 1번, 칸 8).
- 전체 `scripts/selftest.sh`: 처음 실패한 mobile·mobileChatUnit·mobileChatFilterUnit·terminalContrast는 다시 돌려 통과.
  zoom은 HEAD에서도 같은 실패(이 변경 전부터). webglLoss는 창이 가려져 rAF가 멈춘 한 번만 실패, 다시 돌려 통과.

## 리뷰

지적 없음. 리뷰어는 실제 `atlasFix.ts`와 설치된 GlyphRenderer를 GPU 호출만 스텁으로 바꿔 메모리에서 돌렸다. 보정 전
오류를 재현했고, 보정 후 다음을 확인했다.
- 페이지 이동 300회.
- 변경 없는 프레임 300회에서 업로드가 더 생기지 않음.
- setAtlas 30회.
- 새로 만든 렌더러에도 보정이 걸림.
- 렌더러끼리 상태가 섞이지 않음.
