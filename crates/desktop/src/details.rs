//! What people copy when something doesn't work. In English for whoever fixes it, and without anything personal: no names,
//! folders, sounds or devices.

use std::env;

use windows_registry::LOCAL_MACHINE;

use crate::{account::Shown, settings::SOURCES, updates, voice::Now};

pub fn text(app: &updates::Shown, now: &Now, account: &Shown) -> String {
    let kind = match env::current_exe() {
        _ if cfg!(debug_assertions) => "development",
        Ok(exe) if updates::installed(&exe) => "installed",
        _ => "portable",
    };
    let (settings, status) = (&now.settings, &now.status);
    let volumes = &settings.volumes;
    let yes = |on| if on { "on" } else { "off" };
    let list = |all: Vec<String>| if all.is_empty() { "none".to_owned() } else { all.join(", ") };
    let microphone = match (status.installed, status.running) {
        (false, _) => "not installed",
        (true, false) => "installed, not running",
        (true, true) => "running",
    };
    let mut lines = vec![
        format!("Stompbox {} ({kind})", app.current),
        format!("Build {}", env!("STOMPBOX_COMMIT")),
        format!("Windows {}", windows()),
        format!("WebView2 {}", tauri::webview_version().unwrap_or_else(|_| "unknown".into())),
        format!("Microphone {microphone}"),
        format!("Effects {}, hear myself {}, mute {}", yes(settings.effects), yes(settings.monitor), yes(settings.muted)),
        format!(
            "Volumes mic {}, voice {}, sounds {}, headphones {}, out {}, noise gate {}, noise reduction {}",
            volumes.mic, volumes.voice, volumes.sounds, volumes.headphones, volumes.out, settings.gate, settings.clean
        ),
        format!("Plugins {}", list(account.here.iter().map(|p| format!("{} {}", p.id(), p.number())).collect())),
    ];
    for source in SOURCES {
        let pedals = list(settings.chain(source).map(|p| format!("{} {}", p.id, yes(p.on))).collect());
        lines.push(format!("{source:?} board {pedals}{}", if settings.cut.contains(&source) { ", cut" } else { "" }));
    }
    if let Some(newest) = &app.newest {
        lines.push(format!("Newest version {newest}{}", if app.failed { ", which didn't install" } else { "" }));
    }
    if !status.broken.is_empty() {
        lines.push(format!("Crashed plugins {}", status.broken.join(", ")));
    }
    lines.extend(status.error.iter().map(|error| format!("Sound error: {error}")));
    lines.extend(account.error.iter().map(|error| format!("Account error: {error}")));
    lines.join("\n")
}

/// Like "25H2, build 26200.1234". Its own name for itself still says 10 on 11.
fn windows() -> String {
    let read = || {
        let key = LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").ok()?;
        let build = key.get_string("CurrentBuild").ok()?;
        let name = key.get_string("DisplayVersion").unwrap_or_default();
        Some(format!("{name}, build {build}.{}", key.get_u32("UBR").unwrap_or_default()))
    };
    read().unwrap_or_else(|| "unknown".into())
}
