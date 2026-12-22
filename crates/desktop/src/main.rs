#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod key;
mod plugins;
mod settings;
mod site;
mod tray;
mod voice;

use std::sync::atomic::Ordering::Relaxed;

use serde::Serialize;
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use account::{Account, Request, Shown};
use settings::Settings;
use voice::{Command, Now, Voice};

/// How Windows starts it by itself.
const BY_WINDOWS: &str = "--with-windows";

fn main() {
    let first = std::env::args().nth(1).unwrap_or_default();
    let done = match first.as_str() {
        // The app starting itself as administrator, see the cable crate.
        cable::INSTALL => Some(cable::install_as_admin()),
        cable::UNINSTALL => Some(cable::uninstall_as_admin()),
        // The uninstaller, see installer.nsh.
        "remove-mic" => Some(cable::find().and_then(|cable| cable.map_or(Ok(()), |_| cable::uninstall()))),
        _ => None,
    };
    if let Some(done) = done {
        std::process::exit(done.map_or_else(|e| e.code().0, |()| 0));
    }

    tauri::Builder::default()
        // Has to be the first plugin.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_window(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![BY_WINDOWS])))
        .invoke_handler(tauri::generate_handler![load, update, microphones, add_microphone, ask, translate])
        .setup(move |app| {
            let mut folder = app.path().app_config_dir()?;
            if !site::address().starts_with("https:") {
                folder.push("development");
            }
            let (known, plugins) = account::last_known(&folder);
            let file = folder.join("settings.json");
            let unsent = known.differs(&Settings::load(&file).checked(&plugins), &plugins);
            app.manage(Voice::start(app.handle().clone(), file, plugins));
            app.manage(Account::start(app.handle().clone(), folder, known, unsent));
            tray::create(app)?;
            if !(first == BY_WINDOWS && app.state::<Voice>().now().settings.start_hidden) {
                show_window(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(true) = event {
                // Back from the website, perhaps.
                window.state::<Account>().send(Request::Refresh);
            }
            let voice = window.state::<Voice>();
            if let WindowEvent::CloseRequested { api, .. } = event
                && voice.now().settings.keep_running
            {
                api.prevent_close();
                voice.visible.store(false, Relaxed);
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("the window can't open")
        .run(|app, event| {
            // Also when Windows shuts down.
            if let RunEvent::Exit = event {
                app.state::<Voice>().quit();
            }
        });
}

fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        app.state::<Voice>().visible.store(true, Relaxed);
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[derive(Serialize)]
struct Everything {
    account: Shown,
    #[serde(flatten)]
    now: Now,
}

#[tauri::command]
fn load(voice: State<Voice>, account: State<Account>) -> Everything {
    Everything { account: account.shown(), now: voice.now() }
}

#[tauri::command]
fn update(voice: State<Voice>, settings: Settings) {
    voice.change(|now| *now = settings);
}

/// Ids and names, without Stompbox itself.
#[tauri::command(async)]
fn microphones() -> Result<Vec<(String, String)>, String> {
    let own = cable::find().map_err(|e| e.to_string())?.map(|cable| cable.mic);
    let all = engine::microphones().map_err(|e| e.to_string())?;
    Ok(all.into_iter().filter(|(id, _)| Some(id) != own.as_ref()).collect())
}

/// Things to do with the account. `id` is for those about a plugin.
#[tauri::command]
fn ask(account: State<Account>, what: &str, id: String) {
    account.send(match what {
        "login" => Request::LogIn,
        "cancel" => Request::Cancel,
        "logout" => Request::LogOut,
        "install" => Request::Install(id),
        "remove" => Request::Remove(id),
        _ => return,
    });
}

/// The window has the translations, so it sends what's needed outside of it.
#[tauri::command]
fn translate(account: State<Account>, tray: State<tray::Tray>, language: String, texts: [&str; 4]) -> tauri::Result<()> {
    account.send(Request::Language(language));
    tray.translate(texts)
}

#[tauri::command]
fn add_microphone(voice: State<Voice>) {
    voice.send(Command::Setup);
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, fs};

    #[test]
    fn every_text_is_translated() {
        let code = include_str!("../ui/main.js");
        let parts = code.split("t(\"").skip(1).zip(code.split("t(\"")).filter(|(_, before)| !before.ends_with(|c: char| c.is_alphanumeric()));
        let used: Vec<_> = parts.map(|(text, _)| text.split_once('"').unwrap().0).collect();
        assert!(used.contains(&"Settings"));
        for file in fs::read_dir("ui/locales").unwrap() {
            let file = file.unwrap().path();
            let texts: BTreeMap<String, String> = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            for text in &used {
                assert!(texts.contains_key(*text), "{} doesn't have {text:?}", file.display());
            }
            let old: Vec<_> = texts.keys().filter(|text| !used.contains(&text.as_str())).collect();
            assert!(old.is_empty(), "{} has texts nobody uses: {old:?}", file.display());
        }
    }
}
