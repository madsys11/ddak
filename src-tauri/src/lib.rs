use tauri::Manager;

mod chat;
mod claude_trust;
mod clone;
mod convo;
#[cfg(windows)]
mod conpty;
mod fs;
mod git;
mod groups;
mod limits;
mod links;
mod menu;
mod mobile;
mod modes;
mod notify;
mod orch;
mod platform;
mod prepare;
mod projects;
mod prompts;
mod pty;
mod push;
mod repos;
mod restarts;
mod selftest;
mod setup;
mod watch;
#[cfg(windows)]
mod windrop;
#[cfg(windows)]
mod winkeys;
mod workspace;
mod worktrees;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
// 준비 창의 도우미 모드면 그 종료 코드 (main.rs가 창을 열기 전에 본다)
pub fn setup_helper() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    (args.first().map(String::as_str) == Some(prepare::HELPER)).then(|| prepare::run_helper(&args[1..]))
}

// 웹뷰가 앱 화면에 머무는 주소인지. 그 밖의 주소로는 이동하지 않는다 (stay_in_app).
// 앱 화면: 설치한 앱은 맥 tauri://, Windows http(s)://tauri.localhost (Tauri가 WebView2에 쓰는 앱 주소), 개발·자체 테스트는
// 개발 서버(dev_url)와 같은 출처. about:blank 같은 빈 화면은 둔다.
fn app_page(url: &tauri::Url, dev_url: Option<&tauri::Url>) -> bool {
    app_page_on(url, dev_url, cfg!(windows))
}

fn app_page_on(url: &tauri::Url, dev_url: Option<&tauri::Url>, windows: bool) -> bool {
    let installed = if windows {
        matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost") && url.port().is_none()
    } else {
        url.scheme() == "tauri"
    };
    installed || url.scheme() == "about" || dev_url.is_some_and(|d| url.origin() == d.origin())
}

// 웹뷰가 앱 화면을 떠나지 않게 한다. Finder에서 끌어 온 파일을 놓으면 WKWebView가 그 파일로 이동해 작업 화면이 모두
// 사라졌다 (docs/reviews/2026-10-27-drop-navigation.md). 바깥 주소는 웹뷰가 아니라 기본 앱으로 연다 (links.rs open_link).
// 화면 쪽도 터미널·채팅 입력란 밖에 놓은 앱 밖 파일은 받지 않는다 (src/dragPath.ts refuseOutsideDrops).
fn stay_in_app<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("stay-in-app")
        .on_navigation(|webview, url| {
            let dev_url = if tauri::is_dev() { webview.config().build.dev_url.as_ref() } else { None };
            app_page(url, dev_url)
        })
        .build()
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(stay_in_app())
        .manage(pty::Ptys::default())
        .manage(watch::Watches::default())
        .manage(prompts::Prompts::default())
        .manage(modes::Modes::default())
        .manage(restarts::Restarts::default())
        .manage(orch::Orchs::default())
        .setup(|app| {
            menu::install(app.handle());
            notify::init(app.handle());
            let chats = chat::install(app.handle());
            if let Some(c) = &chats.0 {
                c.set_lead_tools(orch::lead_tools(app.handle().clone()));
            }
            let mobile = mobile::install(app.handle(), chats.0.clone());
            app.manage(chats);
            app.manage(mobile);
            pty::start_waker(app.handle().clone());
            restarts::start(app.handle().clone());
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                windrop::install(&window);
                winkeys::install(&window, app.handle().clone());
            }
            Ok(())
        })
        // 알림을 보낼지 정할 때 창이 앞에 있는지 본다 (src-tauri/src/notify.rs)
        .on_window_event(|_, event| {
            if let tauri::WindowEvent::Focused(focused) = event {
                notify::set_focused(*focused);
            }
        })
        .invoke_handler(tauri::generate_handler![
            notify::set_view,
            notify::set_notify_texts,
            notify::set_notify_sound,
            notify::set_badge,
            notify::selftest_notifications,
            notify::selftest_click_notification,
            notify::real_path,
            notify::selftest_set_focused,
            notify::selftest_notify,
            links::link_targets,
            convo::codex_resolve,
            convo::codex_model_of,
            convo::claude_convo,
            prompts::pty_dialog,
            prompts::chat_prompts,
            prompts::chat_answer,
            prompts::prompt_result,
            prompts::prompt_write,
            prompts::pane_ask_open,
            prompts::pane_ask_close,
            modes::chat_set_mode,
            modes::mode_write,
            modes::mode_result,
            modes::selftest_chat_modes,
            restarts::restart_take,
            restarts::restart_track,
            restarts::restart_result,
            restarts::selftest_restart,
            links::open_link,
            links::selftest_opened_links,
            fs::list_dir,
            fs::fs_create,
            fs::fs_rename,
            fs::fs_trash,
            fs::fs_read_text,
            fs::fs_read_image,
            fs::drag_files,
            fs::drop_paths,
            fs::drag_count,
            fs::selftest_drag_files,
            groups::groups_load,
            groups::groups_dir,
            groups::groups_edit_load,
            groups::groups_templates,
            groups::groups_save,
            groups::groups_open_file,
            watch::fs_watch,
            watch::fs_unwatch,
            repos::repo_link,
            repos::repo_clone,
            worktrees::group_create,
            git::git_repos,
            git::git_graph,
            git::git_commit,
            git::git_fingerprint,
            git::git_place,
            git::git_status,
            worktrees::group_status,
            worktrees::group_end,
            workspace::workspace_load,
            workspace::workspace_save,
            workspace::workspace_set_aside,
            setup::setup_script_edit,
            setup::setup_load,
            setup::setup_save,
            projects::projects_load,
            projects::projects_save,
            menu::set_menu,
            pty::pty_spawn,
            chat::chat_messages,
            chat::chat_post,
            chat::chat_members,
            chat::chat_rename,
            orch::orch_count,
            orch::orch_reserve,
            orch::orch_start,
            orch::orch_opened,
            orch::orch_failed,
            orch::orch_closed,
            orch::orch_sync,
            orch::orch_state,
            orch::orch_deliver,
            orch::orch_setup_failed,
            orch::chat_requests,
            orch::chat_request_answer,
            chat::chat_waiting,
            chat::chat_wake_member,
            chat::chat_unread,
            chat::chat_seen,
            chat::chat_paused,
            chat::chat_clear,
            chat::chat_resume,
            chat::chat_reset_limits,
            limits::limits_get,
            limits::limits_set,
            chat::selftest_chat_join,
            chat::selftest_chat_call,
            chat::selftest_chat_leave,
            chat::selftest_chat_post,
            mobile::mobile_status,
            mobile::mobile_set_enabled,
            mobile::mobile_serve,
            mobile::mobile_pair_code,
            mobile::mobile_forget,
            mobile::mobile_set_name,
            mobile::set_opened,
            mobile::selftest_mobile_http,
            mobile::selftest_mobile_pushes,
            pty::pty_write,
            pty::pty_foreground,
            pty::pty_awaiting,
            pty::selftest_pty_awaiting,
            pty::selftest_pty_turn,
            pty::selftest_pty_awaiting_kind,
            pty::pty_working,
            pty::pty_mode,
            pty::selftest_keep_awake,
            pty::pty_resize,
            pty::pty_kill,
            pty::pty_page,
            pty::pty_wait_closed,
            pty::chat_wake_now,
            selftest::selftest_config,
            selftest::selftest_report,
            selftest::selftest_menu,
            selftest::selftest_watched,
            #[cfg(target_os = "macos")]
            selftest::selftest_click_menu,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    // 창의 네이티브 끌어 놓기 처리기를 끈다. 켜 두면 Tauri가 모든 끌기를 가로채(처리기가 늘 true) 웹뷰의 HTML 끌어 놓기
    // (파일 트리 → 터미널·채팅 입력란, src/dragPath.ts)가 dragover·drop을 받지 못한다 (tauri-runtime-wry, wry drag_drop.rs).
    // 자체 테스트는 합성 이벤트라 이것을 잡지 못해서 설정을 직접 본다.
    // 설치한 앱은 번들 전체를 임시(ad-hoc) 서명한다 ("-"). 링커가 실행 파일만 서명하면 서명 식별자가 앱 식별자가 아니고
    // Info.plist도 묶이지 않아, macOS 알림 센터가 앱으로 알아보지 못해 알림 권한을 묻지도 보내지도 못했다
    // (src-tauri/src/notify.rs, docs/reviews/2026-10-25-notify.md). 배포 때 Developer ID로 바꾼다 (docs/spec.md "배포 계획").
    #[test]
    fn bundle_is_signed_ad_hoc() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["bundle"]["macOS"]["signingIdentity"], "-");
    }

    #[test]
    fn webview_stays_on_app_pages() {
        let url = |s: &str| tauri::Url::parse(s).unwrap();
        let dev = url("http://localhost:1430");
        // 개발 서버와 빈 화면은 두 플랫폼 모두 (리뷰 R1: 플랫폼 값을 따르는 app_page로 맥 주소를 보면 Windows CI에서 실패한다)
        for windows in [false, true] {
            for ok in ["about:blank", "http://localhost:1430/src/App.tsx"] {
                assert!(super::app_page_on(&url(ok), Some(&dev), windows), "{ok} {windows}");
            }
            for no in ["file:///Users/x/a.png", "https://example.com/", "http://localhost:3000/", "https://localhost:1430/", "data:text/html,x"] {
                assert!(!super::app_page_on(&url(no), Some(&dev), windows), "{no} {windows}");
            }
        }
        for ok in ["tauri://localhost/", "tauri://localhost/index.html#x"] {
            assert!(super::app_page_on(&url(ok), Some(&dev), false), "{ok}");
        }
        // 지금 플랫폼의 설치판 주소
        let installed = if cfg!(windows) { "http://tauri.localhost/" } else { "tauri://localhost/" };
        assert!(super::app_page(&url(installed), None));
        // 설치한 앱(개발 서버 없음)
        assert!(super::app_page_on(&url("tauri://localhost/"), None, false));
        assert!(!super::app_page_on(&url("http://localhost:1430/"), None, false));
        assert!(!super::app_page_on(&url("http://tauri.localhost/"), None, false));
        // Windows 설치판 (docs/windows-plan.md 0단계): 앱 주소와 새로 고침은 되고, 파일·바깥·다른 포트는 안 된다
        for ok in ["http://tauri.localhost/", "http://tauri.localhost/index.html#x", "https://tauri.localhost/", "about:blank"] {
            assert!(super::app_page_on(&url(ok), None, true), "{ok}");
        }
        for no in ["file:///C:/Users/x/a.png", "https://example.com/", "http://localhost/", "http://tauri.localhost:8080/", "http://tauri.localhost.evil.com/", "tauri://localhost/"] {
            assert!(!super::app_page_on(&url(no), None, true), "{no}");
        }
    }

    #[test]
    fn native_drag_drop_is_off() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let windows = conf["app"]["windows"].as_array().unwrap();
        assert!(!windows.is_empty() && windows.iter().all(|w| w["dragDropEnabled"] == false), "{windows:?}");
    }
}
