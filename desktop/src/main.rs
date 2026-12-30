mod account;
mod agents;
mod cleanup;
mod codex;
mod schedules;
mod services;
mod voice;

use anyhow::Result;
use std::process::Command;
use tauri::{
    Manager, RunEvent, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent,
    menu::{MenuBuilder, SubmenuBuilder},
    webview::NewWindowResponse,
};

fn external(url: &Url) {
    if matches!(url.scheme(), "https" | "http") && url.host_str().is_some() {
        let _ = Command::new("/usr/bin/open").arg(url.as_str()).spawn();
    }
}

fn launch() -> Result<()> {
    let supervisor = services::Supervisor::start()?;
    *services::SUPERVISOR.lock().unwrap() = Some(supervisor);
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![agents::agent_bridge])
        .menu(|app| {
            let app_menu = SubmenuBuilder::new(app, "Zakaz SPB")
                .about_with_text("О программе Zakaz SPB", None)
                .separator()
                .text("folder", "Показать папку данных")
                .separator()
                .hide_with_text("Скрыть Zakaz SPB")
                .hide_others_with_text("Скрыть остальные")
                .show_all_with_text("Показать все")
                .separator()
                .quit_with_text("Завершить Zakaz SPB")
                .build()?;
            let edit = SubmenuBuilder::new(app, "Правка")
                .undo_with_text("Отменить")
                .redo_with_text("Повторить")
                .separator()
                .cut_with_text("Вырезать")
                .copy_with_text("Скопировать")
                .paste_with_text("Вставить")
                .select_all_with_text("Выбрать всё")
                .build()?;
            let integrate = SubmenuBuilder::new(app, "Codex")
                .text("connect", "Подключить…")
                .text("check", "Проверить подключение")
                .separator()
                .text("disconnect", "Отключить…")
                .build()?;
            let window = SubmenuBuilder::new(app, "Окно")
                .text("board", "Открыть Kanzo")
                .text("tenders", "Тендеры")
                .text("purchases", "Закупки")
                .text("contracts", "Документы")
                .text("refresh", "Обновить")
                .separator()
                .minimize_with_text("Свернуть")
                .fullscreen_with_text("На весь экран")
                .close_window_with_text("Закрыть окно")
                .build()?;
            MenuBuilder::new(app)
                .items(&[&app_menu, &edit, &integrate, &window])
                .build()
        })
        .on_menu_event(|app, event| {
            let Some(window) = app.get_webview_window("main") else {
                return;
            };
            let id = event.id().as_ref();
            match id {
                "board" | "tenders" | "purchases" | "contracts" => {
                    let page = match id {
                        "purchases" => "#zakupki".to_owned(),
                        _ => format!("?section={id}"),
                    };
                    let _ = window.navigate(format!("{}{page}", services::URL).parse().unwrap());
                    let _ = window.show();
                    let _ = window.set_focus();
                }
                "refresh" => {
                    let _ = window.reload();
                }
                "folder" => {
                    if let Ok(path) = services::data() {
                        let _ = Command::new("/usr/bin/open").arg(path).spawn();
                    }
                }
                "connect" | "check" | "disconnect" => {
                    let id = id.to_owned();
                    std::thread::spawn(move || {
                        if let Err(e) = codex::action(&window, &id) {
                            codex::notice(&window, "Подключение Codex", &format!("{e:#}"));
                        }
                    });
                }
                _ => (),
            }
        })
        .setup(|app| {
            let home = Url::parse(services::URL)?;
            let origin = home.origin();
            let main = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(home))
                .title("Закупки Петербурга")
                // Kanzo and the board sidebar handle drags in the WebView.
                .disable_drag_drop_handler()
                .inner_size(1290., 820.)
                .min_inner_size(830., 560.)
                .center()
                .on_navigation(move |url| {
                    if url.origin() == origin {
                        true
                    } else {
                        external(url);
                        false
                    }
                })
                .on_new_window(|url, _| {
                    external(&url);
                    NewWindowResponse::Deny
                })
                .build()?;
            std::thread::spawn(|| {
                // Codex may be unavailable. Each chat also checks the current permissions.
                let _ = agents::prepare_access();
            });
            schedules::start(main);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                voice::cancel(None);
                if let Some(view) = window.get_webview_window("main") {
                    let _ = view.eval("window.dispatchEvent(new Event('zakaz-chat-hidden'))");
                }
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())?;
    app.run(move |app, event| match event {
        RunEvent::Exit => {
            voice::cancel(None);
            drop(services::SUPERVISOR.lock().unwrap().take());
        }
        RunEvent::Reopen { .. } => {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }
        _ => (),
    });
    Ok(())
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--services") {
        services::supervise();
    } else if let Err(e) = launch() {
        rfd::MessageDialog::new()
            .set_title("Закупки Петербурга")
            .set_description(format!("{e:#}"))
            .show();
    }
}
