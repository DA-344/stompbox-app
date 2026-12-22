#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod details;
mod hotkeys;
mod key;
mod online;
mod overlay;
mod pages;
mod plugins;
mod settings;
mod site;
mod sounds;
mod tray;
mod updates;
mod voice;

use std::{fs, path::PathBuf, sync::atomic::Ordering::Relaxed};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use account::{Account, Request, Shown};
use hotkeys::{Hotkeys, Wanted};
use pages::Served;
use settings::Settings;
use sounds::{Sound, Sounds};
use updates::Updates;
use voice::{Command, HowToShare, Now, Sharing, Voice};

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
        .invoke_handler(tauri::generate_handler![load, update, microphones, add_microphone, ask, translate, sounds, add_sound, find_sounds, online_sound,
            change_sound, remove_sound, read_sound, uploaded_sound, play_sound, pause_sound, stop_sound, bleep, outputs, set_hotkeys, typing, plugin_data, save_plugin_data,
            windows, window_preview, window_icon, share, change_sharing, stop_sharing, install_update, cancel_update, details])
        .manage(Served::default())
        .register_uri_scheme_protocol("plugin", |context, request| context.app_handle().state::<Served>().answer(&request))
        .setup(move |app| {
            let mut folder = app.path().app_config_dir()?;
            if !site::address().starts_with("https:") {
                folder.push("development");
            }
            let (known, plugins, pages) = account::last_known(&folder);
            app.state::<Served>().set(pages);
            app.manage(Sounds::open(folder.join("sounds")));
            app.manage(PluginData(folder.join("plugin-data")));
            let handle = app.handle().clone();
            app.manage(Hotkeys::start(move |plugin, id, down| {
                if plugin == hotkeys::APP {
                    handle.state::<Voice>().send(Command::Hotkey(id.to_owned(), down));
                } else {
                    let _ = handle.emit("hotkey", json!({ "plugin": plugin, "id": id, "down": down }));
                }
            }));
            let file = folder.join("settings.json");
            let unsent = known.differs(&Settings::load(&file).checked(&plugins), &plugins);
            app.manage(Voice::start(app.handle().clone(), file, plugins, known.has_sounds()));
            app.manage(Updates::start(app.handle().clone(), folder.clone()));
            app.manage(Account::start(app.handle().clone(), folder, known, unsent));
            tray::create(app)?;
            if !(first == BY_WINDOWS && app.state::<Voice>().now().settings.start_hidden) {
                show_window(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // The overlay isn't a window to the user.
            if window.label() != "main" {
                return;
            }
            if let WindowEvent::Focused(true) = event {
                // Back from the website, perhaps.
                window.state::<Account>().send(Request::Refresh);
                window.state::<Updates>().look();
            }
            let voice = window.state::<Voice>();
            if let WindowEvent::CloseRequested { api, .. } = event {
                if !voice.now().settings.keep_running {
                    // The overlay would keep it open.
                    return window.app_handle().exit(0);
                }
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
                app.state::<Updates>().finish();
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
    app: updates::Shown,
    #[serde(flatten)]
    now: Now,
}

#[tauri::command]
fn load(voice: State<Voice>, account: State<Account>, updates: State<Updates>) -> Everything {
    Everything { account: account.shown(), app: updates.shown(), now: voice.now() }
}

#[tauri::command]
fn update(voice: State<Voice>, settings: Settings) {
    voice.change(|now| *now = settings);
}

/// What helps to find out what's wrong.
#[tauri::command(async)]
fn details(voice: State<Voice>, account: State<Account>, updates: State<Updates>) -> String {
    details::text(&updates.shown(), &voice.now(), &account.shown())
}

/// Closes the app, and opens the new version.
#[tauri::command]
fn install_update(updates: State<Updates>) {
    updates.install();
}

#[tauri::command]
fn cancel_update(updates: State<Updates>) {
    updates.cancel();
}

/// Ids and names, without Stompbox itself.
#[tauri::command(async)]
fn microphones() -> Result<Vec<(String, String)>, String> {
    let own = cable::find().map_err(|e| e.to_string())?.map(|cable| cable.mic);
    let all = engine::microphones().map_err(|e| e.to_string())?;
    Ok(all.into_iter().filter(|(id, _)| Some(id) != own.as_ref()).collect())
}

/// Where the user can hear themselves. Without Stompbox itself.
#[tauri::command(async)]
fn outputs() -> Result<Vec<(String, String)>, String> {
    let own = cable::find().map_err(|e| e.to_string())?.map(|cable| cable.speaker);
    let all = engine::outputs().map_err(|e| e.to_string())?;
    Ok(all.into_iter().filter(|(id, _)| Some(id) != own.as_ref()).collect())
}

/// Things to do with the account. `id` is for those about a plugin.
#[tauri::command]
fn ask(account: State<Account>, hotkeys: State<Hotkeys>, what: &str, id: String) {
    if what == "logout" {
        hotkeys.clear();
    }
    account.send(match what {
        "login" => Request::LogIn,
        "cancel" => Request::Cancel,
        "logout" => Request::LogOut,
        "install" => Request::Install(id),
        "remove" => Request::Remove(id),
        "update" => Request::Update(id),
        "accept" => Request::Answer(true),
        "decline" => Request::Answer(false),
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

// What the window does for plugins. It checks what each of them may do, see ui/plugins.js.

type Answer<T> = Result<T, String>;

fn told<T>(result: std::io::Result<T>) -> Answer<T> {
    result.map_err(|e| e.to_string())
}

#[tauri::command]
fn sounds(sounds: State<Sounds>) -> Vec<Sound> {
    sounds.list()
}

/// The samples are the body. The rest comes in headers, in the form of a link's query, as names can have any letter.
#[tauri::command(async)]
fn add_sound(app: AppHandle, sounds: State<Sounds>, request: tauri::ipc::Request) -> Answer<Sound> {
    let tauri::ipc::InvokeBody::Raw(samples) = request.body() else { return Err("no samples".into()) };
    let about = request.headers().get("about").and_then(|v| v.to_str().ok()).ok_or("nothing about the sound")?;
    let about = percent_decode(about).ok_or("that isn't text")?;
    let about: Value = serde_json::from_str(&about).map_err(|e| e.to_string())?;
    let sound = serde_json::from_value(about["sound"].clone()).map_err(|e| e.to_string())?;
    let sound = told(sounds.add(sound, samples, about["website"].as_str().map(str::to_owned)))?;
    let _ = app.emit("sounds", ());
    Ok(sound)
}

/// On the internet. What's popular, if there's no text.
#[tauri::command(async)]
fn find_sounds(text: &str, page: u32, language: &str) -> Answer<Vec<online::Found>> {
    told(online::find(text, page, language))
}

/// The file of one that was found.
#[tauri::command(async)]
fn online_sound(file: &str) -> Answer<tauri::ipc::Response> {
    told(online::get(file)).map(tauri::ipc::Response::new)
}

/// Undoes JavaScript's `encodeURIComponent`.
fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(if byte == b'%' {
            let mut digit = || char::from(rest.next()?).to_digit(16);
            (digit()? * 16 + digit()?) as u8
        } else {
            byte
        });
    }
    String::from_utf8(bytes).ok()
}

#[tauri::command]
fn change_sound(app: AppHandle, sounds: State<Sounds>, sound: Sound) -> Answer<()> {
    told(sounds.change(sound))?;
    let _ = app.emit("sounds", ());
    Ok(())
}

#[tauri::command]
fn remove_sound(app: AppHandle, sounds: State<Sounds>, voice: State<Voice>, id: String) -> Answer<()> {
    told(sounds.remove(&id))?;
    voice.send(Command::Stop(Some(id.clone())));
    voice.send(Command::Forget(id));
    let _ = app.emit("sounds", ());
    Ok(())
}

/// The WAV file.
#[tauri::command(async)]
fn read_sound(sounds: State<Sounds>, id: &str) -> Answer<tauri::ipc::Response> {
    told(sounds.read(id)).map(tauri::ipc::Response::new)
}

/// A file from the website, in whatever format it was uploaded.
#[tauri::command(async)]
fn uploaded_sound(id: &str) -> Answer<tauri::ipc::Response> {
    // The id is the website's own, but it ends up in an address.
    if !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err("that isn't an id".into());
    }
    let site = site::Site::new(key::read().ok_or("logged out")?);
    site.download(&format!("/sounds/{id}")).map(tauri::ipc::Response::new).map_err(|e| format!("{e:?}"))
}

#[tauri::command]
fn play_sound(voice: State<Voice>, id: String, how: HowToPlay) {
    let HowToPlay { volume, pitch, looped, overlap, mute_others, mute_voice } = how;
    voice.send(Command::Play(id, engine::How { volume, pitch, looped, overlap, mute_others, mute_voice }));
}

/// The engine's `How`, as the window writes it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HowToPlay {
    volume: f32,
    pitch: f32,
    looped: bool,
    overlap: bool,
    mute_others: bool,
    mute_voice: bool,
}

#[tauri::command]
fn pause_sound(voice: State<Voice>, id: String) {
    voice.send(Command::Pause(id));
}

#[tauri::command]
fn bleep(voice: State<Voice>, on: bool) {
    voice.send(Command::Bleep(on));
}

#[tauri::command]
fn stop_sound(voice: State<Voice>, id: Option<String>) {
    voice.send(Command::Stop(id));
}

/// A window whose program can be shared.
#[derive(Serialize)]
struct Window {
    id: isize,
    title: String,
    program: String,
}

#[tauri::command(async)]
fn windows() -> Vec<Window> {
    listen::open().into_iter().map(|listen::Window { id, title, program, .. }| Window { id, title, program }).collect()
}

/// A small BMP file, empty when there's nothing to see. 0 is the whole screen.
#[tauri::command(async)]
fn window_preview(id: isize) -> tauri::ipc::Response {
    let picture = if id == 0 { listen::screen() } else { listen::find(id).and_then(|window| listen::preview(window.id)) };
    tauri::ipc::Response::new(picture.unwrap_or_default())
}

#[tauri::command(async)]
fn window_icon(id: isize) -> tauri::ipc::Response {
    tauri::ipc::Response::new(listen::find(id).and_then(|window| listen::icon(window.id)).unwrap_or_default())
}

/// Lets the others hear a window's program, or everything with 0.
#[tauri::command(async)]
fn share(voice: State<Voice>, id: isize, how: HowToShare) -> Answer<()> {
    let (target, title, program) = if id == 0 {
        (listen::Target::Everything, String::new(), String::new())
    } else {
        let window = listen::find(id).ok_or("gone")?;
        (listen::Target::Program(window.process), window.title, window.program)
    };
    let listening = listen::Listening::start(target).map_err(|e| e.to_string())?;
    voice.send(Command::Share(Some((Sharing { id, title, program, how }, listening))));
    Ok(())
}

#[tauri::command]
fn change_sharing(voice: State<Voice>, how: HowToShare) {
    voice.send(Command::HowToShare(how));
}

#[tauri::command]
fn stop_sharing(voice: State<Voice>) {
    voice.send(Command::Share(None));
}

#[tauri::command]
fn set_hotkeys(hotkeys: State<Hotkeys>, plugin: &str, wanted: Vec<Wanted>) {
    hotkeys.set(plugin, &wanted);
}

/// Hotkeys wait while the user types in the window.
#[tauri::command]
fn typing(hotkeys: State<Hotkeys>, on: bool) {
    hotkeys.typing.store(on, Relaxed);
}

/// What plugins remember, a file for each.
struct PluginData(PathBuf);

impl PluginData {
    fn file(&self, plugin: &str) -> Answer<PathBuf> {
        let safe = !plugin.is_empty() && plugin.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        safe.then(|| self.0.join(format!("{plugin}.json"))).ok_or_else(|| "that isn't a plugin".into())
    }
}

#[tauri::command]
fn plugin_data(data: State<PluginData>, plugin: &str) -> Answer<Value> {
    Ok(fs::read(data.file(plugin)?).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default())
}

#[tauri::command]
fn save_plugin_data(data: State<PluginData>, plugin: &str, value: Value) -> Answer<()> {
    if value.to_string().len() > 1 << 20 {
        return Err("a plugin can remember 1 MB at most".into());
    }
    told(plugins::write_json(&data.file(plugin)?, &value))
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, fs};

    #[test]
    fn every_text_is_translated() {
        let code = concat!(include_str!("../ui/main.js"), include_str!("../ui/graph.js"));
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

    #[test]
    fn this_version_has_its_changes_in_every_language() {
        #[derive(serde::Deserialize)]
        struct Version {
            version: String,
            changes: BTreeMap<String, Vec<String>>,
        }
        let log: Vec<Version> = serde_json::from_str(include_str!("../ui/changelog.json")).unwrap();
        assert_eq!(log[0].version, env!("CARGO_PKG_VERSION"), "ui/changelog.json starts with another version");
        let mut languages: Vec<_> = fs::read_dir("ui/locales").unwrap().map(|file| file.unwrap().path().file_stem().unwrap().to_str().unwrap().to_owned()).collect();
        languages.push("en".into());
        languages.sort();
        for Version { version, changes } in &log {
            assert_eq!(changes.keys().collect::<Vec<_>>(), languages.iter().collect::<Vec<_>>(), "{version}");
            assert!(changes.values().all(|points| !points.is_empty() && points.len() == changes["en"].len()), "{version}");
        }
    }
}
