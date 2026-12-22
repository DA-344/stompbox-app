//! The icon by the clock.

use tauri::{
    App, AppHandle, Manager, Wry,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::{settings::Settings, show_window, voice::Voice};

pub struct Tray {
    open: MenuItem<Wry>,
    effects: CheckMenuItem<Wry>,
    muted: CheckMenuItem<Wry>,
    quit: MenuItem<Wry>,
}

pub fn create(app: &App) -> tauri::Result<()> {
    let settings = app.state::<Voice>().now().settings;
    let open = MenuItem::with_id(app, "open", "Open Stompbox", true, None::<&str>)?;
    let effects = CheckMenuItem::with_id(app, "effects", "Voice effects", true, settings.effects, None::<&str>)?;
    let muted = CheckMenuItem::with_id(app, "muted", "Mute", true, settings.muted, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let line = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &line, &effects, &muted, &PredefinedMenuItem::separator(app)?, &quit])?;
    TrayIconBuilder::new()
        .icon(app.default_window_icon().expect("tauri.conf.json has one").clone())
        .tooltip("Stompbox")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "effects" => app.state::<Voice>().change(|s| s.effects = !s.effects),
            "muted" => app.state::<Voice>().change(|s| s.muted = !s.muted),
            _ => app.exit(0),
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_window(tray.app_handle());
            }
        })
        .build(app)?;
    app.manage(Tray { open, effects, muted, quit });
    Ok(())
}

/// Ticks what's on. Doesn't wait for it, as the main thread may be waiting for the caller.
pub fn show(app: &AppHandle, settings: &Settings) {
    let (effects, muted) = (settings.effects, settings.muted);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(tray) = handle.try_state::<Tray>() {
            let _ = tray.effects.set_checked(effects);
            let _ = tray.muted.set_checked(muted);
        }
    });
}

impl Tray {
    /// Open, effects, mute and quit.
    pub fn translate(&self, [open, effects, muted, quit]: [&str; 4]) -> tauri::Result<()> {
        self.open.set_text(open)?;
        self.effects.set_text(effects)?;
        self.muted.set_text(muted)?;
        self.quit.set_text(quit)
    }
}
