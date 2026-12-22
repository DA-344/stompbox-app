use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::Path,
};

use plugin_format::Manifest;
use serde::{Deserialize, Serialize};

use crate::plugins::{Plugin, write_json};

/// Everything the user can change. The window sends all of it back after each change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Windows' id for it, or None for the default one.
    pub mic: Option<String>,
    pub effects: bool,
    pub muted: bool,
    /// Whether the user hears themselves.
    pub monitor: bool,
    /// In the order the voice goes through them.
    pub board: Vec<BoardPedal>,
    /// Whether Stompbox is Windows' default microphone while it's open.
    pub default_mic: bool,
    pub keep_running: bool,
    pub autostart: bool,
    pub start_hidden: bool,
    /// Whether a new version installs itself when the app opens.
    pub auto_update: bool,
    /// None for the one Windows is in.
    pub language: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardPedal {
    pub id: String,
    pub on: bool,
    /// By the id of the knob. Missing ones are where the plugin starts them.
    #[serde(default)]
    pub knobs: BTreeMap<String, f32>,
}

impl BoardPedal {
    /// Where every knob is, in the order the plugin has them.
    pub fn knob_values(&self, plugin: &Manifest) -> Vec<f32> {
        let knobs = plugin.pedal.iter().flat_map(|pedal| &pedal.controls);
        knobs.map(|knob| self.knobs.get(&knob.id).copied().unwrap_or(knob.default)).collect()
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mic: None,
            effects: true,
            muted: false,
            monitor: false,
            board: Vec::new(),
            default_mic: true,
            keep_running: true,
            autostart: false,
            start_hidden: true,
            auto_update: true,
            language: None,
        }
    }
}

impl Settings {
    pub fn load(file: &Path) -> Self {
        let saved = fs::read(file).ok().and_then(|json| serde_json::from_slice(&json).ok());
        // Opening the app muted, or with your own voice in your ears, would be a surprise.
        Self { muted: false, monitor: false, ..saved.unwrap_or_default() }
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        write_json(file, self)
    }

    /// Leaves out pedals this app can't run, repeated ones, and values outside a knob's range.
    pub fn checked(mut self, plugins: &[Plugin]) -> Self {
        let mut seen = HashSet::new();
        self.board.retain_mut(|item| {
            let plugin = plugins.iter().find(|p| p.manifest.id == item.id);
            let Some(pedal) = plugin.and_then(|p| p.manifest.pedal.as_ref()) else { return false };
            item.knobs.retain(|id, value| match pedal.controls.iter().find(|c| c.id == *id) {
                Some(c) if value.is_finite() => {
                    *value = value.clamp(c.min, c.max);
                    true
                }
                _ => false,
            });
            seen.insert(item.id.clone())
        });
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_that_makes_no_sense_is_cleaned_up() {
        let json = r#"{"board": [
            {"id": "robot", "on": true, "knobs": {"tone": 9000, "nothing": 1}},
            {"id": "robot", "on": false},
            {"id": "sound-editor", "on": true},
            {"id": "gone", "on": true}
        ]}"#;
        let plugin = |json| Plugin { manifest: Manifest::parse(json).unwrap(), sha256: String::new(), code: Vec::new() };
        let plugins = [
            plugin(include_str!("../../../plugins/robot/plugin.json")),
            plugin(include_str!("../../../plugins/sound-editor/plugin.json")),
        ];
        let settings = serde_json::from_str::<Settings>(json).unwrap().checked(&plugins);
        let robot = BoardPedal { id: "robot".into(), on: true, knobs: [("tone".into(), 400.0)].into() };
        assert_eq!(settings.board, [robot]);
        assert_eq!(settings.board[0].knob_values(&plugins[0].manifest), [400.0, 100.0], "the plugin gets every knob");
        assert!(settings.effects, "what's missing starts as usual");
    }

    #[test]
    fn saved_settings_come_back_without_mute() {
        let file = std::env::temp_dir().join(format!("stompbox-test-{}", std::process::id())).join("settings.json");
        let settings = Settings { muted: true, monitor: true, default_mic: false, ..Default::default() };
        settings.save(&file).unwrap();
        assert_eq!(Settings::load(&file), Settings { default_mic: false, ..Default::default() });
        fs::write(&file, "{ broken").unwrap();
        assert_eq!(Settings::load(&file), Settings::default());
        fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}
