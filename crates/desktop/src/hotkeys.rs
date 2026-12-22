//! Notices the plugins' hotkeys wherever the user is. It only looks at the keys of those hotkeys, and the game still
//! gets them.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Sender, channel},
    },
    thread,
    time::Duration,
};

use serde::Deserialize;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, MAPVK_VSC_TO_VK_EX, MapVirtualKeyW};

/// Whose hotkeys are the app's own. No plugin has an empty id.
pub const APP: &str = "";

const LOOK_EVERY: Duration = Duration::from_millis(8);

/// Like "Ctrl+Shift+1", as the website writes them too.
#[derive(Clone, Deserialize)]
pub struct Wanted {
    pub id: String,
    pub keys: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Hotkey {
    plugin: String,
    id: String,
    /// Ctrl, Alt and Shift.
    held: [bool; 3],
    key: i32,
}

pub struct Hotkeys {
    all: Arc<Mutex<Vec<Hotkey>>>,
    wake: Sender<()>,
    /// While the user types in the app, letters are just letters.
    pub typing: Arc<AtomicBool>,
}

impl Hotkeys {
    /// `changed` gets the plugin, the id it gave the hotkey, and whether the key went down or up.
    pub fn start(changed: impl Fn(&str, &str, bool) + Send + 'static) -> Self {
        let all = Arc::new(Mutex::new(Vec::<Hotkey>::new()));
        let typing = Arc::new(AtomicBool::new(false));
        let (wake, woken) = channel();
        let (shared, quiet) = (all.clone(), typing.clone());
        thread::spawn(move || {
            // Sleeps until there are hotkeys.
            while woken.recv().is_ok() {
                let mut down = Vec::new();
                // Those that went down and have to go up, even if they're changed or someone types meanwhile.
                let mut held_down: Vec<Hotkey> = Vec::new();
                loop {
                    let hotkeys = shared.lock().unwrap().clone();
                    if hotkeys.is_empty() {
                        held_down.iter().for_each(|h| changed(&h.plugin, &h.id, false));
                        break;
                    }
                    let held = [0x11, 0x12, 0x10].map(|key| look(key).0);
                    let mut now = Vec::new();
                    let mut new = Vec::new();
                    for hotkey in &hotkeys {
                        if now.contains(&hotkey.key) || new.contains(&hotkey.key) {
                            continue;
                        }
                        let (is_down, was_pressed) = look(hotkey.key);
                        // `was_pressed` catches taps that are over before we look.
                        if (is_down || was_pressed) && !down.contains(&hotkey.key) {
                            new.push(hotkey.key);
                        }
                        if is_down {
                            now.push(hotkey.key);
                        }
                    }
                    down = now;
                    if !quiet.load(Relaxed) {
                        for hotkey in new.iter().filter_map(|key| meant(&hotkeys, *key, held)) {
                            changed(&hotkey.plugin, &hotkey.id, true);
                            held_down.push(hotkey.clone());
                        }
                    }
                    held_down.retain(|hotkey| {
                        let still = look(hotkey.key).0;
                        if !still {
                            changed(&hotkey.plugin, &hotkey.id, false);
                        }
                        still
                    });
                    thread::sleep(LOOK_EVERY);
                }
            }
        });
        Self { all, wake, typing }
    }

    /// Replaces a plugin's hotkeys. Ones this keyboard doesn't have are left out.
    pub fn set(&self, plugin: &str, wanted: &[Wanted]) {
        let new: Vec<_> = wanted.iter().filter_map(|w| parse(plugin, w)).collect();
        // Forgets presses from before.
        for hotkey in &new {
            look(hotkey.key);
        }
        let mut all = self.all.lock().unwrap();
        all.retain(|hotkey| hotkey.plugin != plugin);
        all.extend(new);
        let _ = self.wake.send(());
    }

    /// Forgets those of all plugins.
    pub fn clear(&self) {
        self.all.lock().unwrap().retain(|hotkey| hotkey.plugin == APP);
    }
}

/// Whether the key is down, and whether it was pressed since the last look.
fn look(key: i32) -> (bool, bool) {
    let state = unsafe { GetAsyncKeyState(key) };
    (state < 0, state & 1 != 0)
}

/// The hotkey with this key that fits best. Holding more than it needs is fine, because people run and crouch in games.
fn meant(hotkeys: &[Hotkey], key: i32, held: [bool; 3]) -> Option<&Hotkey> {
    let fits = |h: &&Hotkey| h.key == key && h.held.iter().zip(held).all(|(needed, held)| !needed || held);
    hotkeys.iter().filter(fits).max_by_key(|h| h.held.iter().filter(|needed| **needed).count())
}

fn parse(plugin: &str, Wanted { id, keys }: &Wanted) -> Option<Hotkey> {
    let mut parts: Vec<_> = keys.split('+').collect();
    let key = key_code(parts.pop()?)?;
    let held = ["Ctrl", "Alt", "Shift"].map(|name| parts.contains(&name));
    (held.iter().filter(|h| **h).count() == parts.len()).then(|| Hotkey { plugin: plugin.into(), id: id.clone(), held, key })
}

/// Windows' number for a key named like in browsers' `KeyboardEvent.code`, without "Key" or "Digit".
fn key_code(name: &str) -> Option<i32> {
    // Named after where they are on an American keyboard, so Windows has to say which key that is on this one.
    const ROWS: [(&[&str], u32); 4] = [
        (&["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "Minus", "Equal"], 0x02),
        (&["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "BracketLeft", "BracketRight"], 0x10),
        (&["A", "S", "D", "F", "G", "H", "J", "K", "L", "Semicolon", "Quote", "Backquote"], 0x1e),
        (&["Backslash", "Z", "X", "C", "V", "B", "N", "M", "Comma", "Period", "Slash"], 0x2b),
    ];
    let place = ROWS.iter().find_map(|(names, first)| Some(first + names.iter().position(|n| *n == name)? as u32));
    if let Some(place) = place.or((name == "IntlBackslash").then_some(0x56)) {
        let key = unsafe { MapVirtualKeyW(place, MAPVK_VSC_TO_VK_EX) };
        return (key != 0).then_some(key as i32);
    }
    let number = |prefix: &str| name.strip_prefix(prefix)?.parse::<i32>().ok();
    if let Some(n @ 1..=24) = number("F") {
        return Some(0x6f + n);
    }
    if let Some(n @ 0..=9) = number("Numpad") {
        return Some(0x60 + n);
    }
    Some(match name {
        "Space" => 0x20, "Enter" => 0x0d, "Escape" => 0x1b, "Pause" => 0x13, "CapsLock" => 0x14, "ScrollLock" => 0x91,
        "PageUp" => 0x21, "PageDown" => 0x22, "End" => 0x23, "Home" => 0x24, "Insert" => 0x2d,
        "ArrowLeft" => 0x25, "ArrowUp" => 0x26, "ArrowRight" => 0x27, "ArrowDown" => 0x28,
        "NumpadMultiply" => 0x6a, "NumpadAdd" => 0x6b, "NumpadSubtract" => 0x6d, "NumpadDecimal" => 0x6e, "NumpadDivide" => 0x6f,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hotkey(keys: &str) -> Option<Hotkey> {
        parse("soundboard", &Wanted { id: keys.into(), keys: keys.into() })
    }

    #[test]
    fn hotkeys_are_read_like_the_website_writes_them() {
        assert_eq!(hotkey("Ctrl+Shift+1").map(|h| (h.held, h.key)), Some(([true, false, true], 0x31)));
        assert_eq!(hotkey("F5").unwrap().key, 0x74);
        assert_eq!(hotkey("Numpad0").unwrap().key, 0x60);
        for bad in ["", "Ctrl+", "Ctrl", "Super+1", "F99", "Nothing"] {
            assert_eq!(hotkey(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_closest_hotkey_is_the_one_meant() {
        let all = [hotkey("1").unwrap(), hotkey("Ctrl+1").unwrap(), hotkey("Alt+2").unwrap()];
        let id = |key, held| meant(&all, key, held).map(|h| h.id.as_str());
        assert_eq!(id(0x31, [false; 3]), Some("1"));
        assert_eq!(id(0x31, [false, false, true]), Some("1"), "running");
        assert_eq!(id(0x31, [true, false, false]), Some("Ctrl+1"));
        assert_eq!(id(0x32, [false; 3]), None);
    }
}
