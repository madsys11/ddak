import { invoke } from "@tauri-apps/api/core";
import { DEFAULT_LOCALE, isLocale, translate } from "./i18n";

// 이 프론트 페이지의 ID (읽힐 때마다 새로). 터미널을 띄울 때 함께 보내고, 페이지가 뜨면 Rust가 옛 페이지의 터미널을 닫는다
// (src-tauri/src/pty.rs new_page: WebKit 내용 프로세스가 끝나 화면이 다시 읽히면 옛 터미널이 화면 밖에서 계속 돌았다)
export const PAGE = crypto.randomUUID();

type PageResult = { closed: number; ended: boolean };

// 저장한 언어 (prefs.tsx와 같은 키. 화면을 그리기 전이라 직접 읽는다)
const savedLocale = () => {
  try {
    const v = localStorage.getItem("ddak.locale");
    return isLocale(v) ? v : DEFAULT_LOCALE;
  } catch {
    return DEFAULT_LOCALE;
  }
};

// 옛 페이지(다시 읽히기 전의 화면)가 띄운 터미널을 닫고 다 끝날 때까지 기다린다 (main.tsx가 화면을 그리기 전에). 다 끝났다고
// 확인할 때까지 돌아오지 않는다: 끝나지 않았거나 부르기가 실패하면 (확인하지 못함) root에 알림과 "다시 해 보기"를 보이고, 누르면
// 다시 부른다. 옛 CLI가 대화를 쥔 채 같은 대화로 새 CLI를 띄우지 않게 (리뷰 R1, 재리뷰 R1)
export async function settlePage(root: HTMLElement, call: () => Promise<PageResult> = () => invoke<PageResult>("pty_page", { page: PAGE })) {
  for (;;) {
    const r = await call().catch(() => null);
    if (r?.ended) return;
    const box = document.createElement("div");
    box.className = "page-blocked";
    box.dataset.pageBlocked = "";
    const text = document.createElement("p");
    text.textContent = translate(savedLocale(), "page.blocked");
    const retry = document.createElement("button");
    retry.textContent = translate(savedLocale(), "page.retry");
    box.append(text, retry);
    root.replaceChildren(box);
    await new Promise<void>((resolve) => retry.addEventListener("click", () => resolve(), { once: true }));
    box.remove();
  }
}
