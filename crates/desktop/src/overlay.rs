//! What shows over games: how the user sounds right now, in a corner of the screen. Clicks go through it.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const LABEL: &str = "overlay";
const SIZE: (f64, f64) = (340.0, 150.0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Opens it, moves it, or closes it. Doesn't wait for that, as the main thread may be waiting for the caller.
pub fn show(app: &AppHandle, corner: Option<Corner>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let window = app.get_webview_window(LABEL);
        let done = match (window, corner) {
            (None, None) => Ok(()),
            (Some(window), None) => window.destroy(),
            (Some(window), Some(corner)) => place(&window, corner),
            (None, Some(corner)) => open(&app).and_then(|window| {
                place(&window, corner)?;
                window.show()
            }),
        };
        if let Err(problem) = done {
            eprintln!("The overlay has a problem: {problem}");
        }
    });
}

fn open(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("overlay.html".into()))
        .title("Stompbox overlay")
        .inner_size(SIZE.0, SIZE.1)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // Otherwise the game would lose the keyboard.
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    window.set_ignore_cursor_events(true)?;
    Ok(window)
}

fn place(window: &WebviewWindow, corner: Corner) -> tauri::Result<()> {
    let Some(screen) = window.primary_monitor()? else { return Ok(()) };
    let size = LogicalSize::new(SIZE.0, SIZE.1).to_physical::<i32>(screen.scale_factor());
    let (at, area) = (screen.position(), screen.size());
    let right = at.x + area.width as i32 - size.width;
    let bottom = at.y + area.height as i32 - size.height;
    let (x, y) = match corner {
        Corner::TopLeft => (at.x, at.y),
        Corner::TopRight => (right, at.y),
        Corner::BottomLeft => (at.x, bottom),
        Corner::BottomRight => (right, bottom),
    };
    window.set_position(PhysicalPosition::new(x, y))
}
