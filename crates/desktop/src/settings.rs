use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::Path,
};

use plugin_format::Manifest;
use serde::{Deserialize, Serialize};

use crate::{
    overlay::Corner,
    plugins::{Plugin, write_json},
};

/// Everything the user can change. The window sends all of it back after each change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Windows' id for it, or None for the default one.
    pub mic: Option<String>,
    /// Where the user hears themselves and their sounds. The same.
    pub headphones: Option<String>,
    /// How loud everything is, in percent.
    pub volumes: Volumes,
    /// What's quieter than this isn't let through, from 0 (off) to 100, see [`Settings::gate_level`].
    pub gate: u32,
    /// How much noise to take out of the voice, in percent.
    pub clean: u32,
    pub effects: bool,
    pub muted: bool,
    /// Whether the user hears themselves.
    pub monitor: bool,
    /// Whether they hear their sounds.
    pub hear_sounds: bool,
    /// Whether choosing a voice takes the others off the board.
    pub one_voice: bool,
    /// In the order the voice goes through them.
    pub board: Vec<BoardPedal>,
    /// Whether Stompbox is Windows' default microphone while it's open.
    pub default_mic: bool,
    pub keep_running: bool,
    pub autostart: bool,
    pub start_hidden: bool,
    /// Whether a new version installs itself when the app opens.
    pub auto_update: bool,
    /// Whether something shows over games, and where.
    pub overlay: bool,
    pub corner: Corner,
    /// Like "Ctrl+1", by what [`Settings::toggle`] knows, "stop", "bleep", or "hold:" and what to toggle meanwhile.
    pub hotkeys: BTreeMap<String, String>,
    /// None for the one Windows is in.
    pub language: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Volumes {
    /// Up to 200, for quiet microphones.
    pub mic: u32,
    pub voice: u32,
    pub sounds: u32,
    pub headphones: u32,
    /// What the others hear.
    pub out: u32,
}

impl Default for Volumes {
    fn default() -> Self {
        Self { mic: 100, voice: 100, sounds: 100, headphones: 100, out: 100 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardPedal {
    pub id: String,
    pub on: bool,
    /// Those taken off stay installed, and keep their knobs and their place.
    #[serde(default = "yes")]
    pub on_board: bool,
    /// By the id of the knob. Missing ones are where the plugin starts them.
    #[serde(default)]
    pub knobs: BTreeMap<String, f32>,
}

fn yes() -> bool {
    true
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
            headphones: None,
            volumes: Volumes::default(),
            gate: 0,
            clean: 0,
            effects: true,
            muted: false,
            monitor: false,
            hear_sounds: true,
            board: Vec::new(),
            default_mic: true,
            keep_running: true,
            autostart: false,
            start_hidden: true,
            auto_update: true,
            overlay: false,
            corner: Corner::default(),
            one_voice: true,
            hotkeys: BTreeMap::new(),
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

    /// What the voice goes through.
    pub fn chain(&self) -> impl Iterator<Item = &BoardPedal> {
        self.board.iter().filter(|p| p.on_board)
    }

    /// How loud the voice has to be, from 0 to 1. The setting is a place on the window's meters, which go from -60 to 0 dB.
    pub fn gate_level(&self) -> f32 {
        if self.gate == 0 { 0.0 } else { 10_f32.powf((self.gate as f32 * 0.6 - 60.0) / 20.0) }
    }

    /// For a hotkey. Whether it exists.
    pub fn toggle(&mut self, what: &str) -> bool {
        let switch = match what {
            "effects" => &mut self.effects,
            "monitor" => &mut self.monitor,
            "muted" => &mut self.muted,
            "hearSounds" => &mut self.hear_sounds,
            "overlay" => &mut self.overlay,
            _ => {
                let Some(id) = what.strip_prefix("pedal:") else { return false };
                return self.choose(id, self.one_voice);
            }
        };
        *switch = !*switch;
        true
    }

    /// Puts a voice on, or takes it off if it was. `alone` takes the others off the board. Whether it exists.
    /// The same as `chooseVoice` in ui/main.js.
    pub fn choose(&mut self, id: &str, alone: bool) -> bool {
        let Some(was) = self.board.iter().find(|p| p.id == id).map(|p| p.on_board && p.on) else { return false };
        for pedal in &mut self.board {
            if pedal.id == id {
                (pedal.on, pedal.on_board) = (!was, true);
            } else if alone {
                (pedal.on, pedal.on_board) = (false, false);
            }
        }
        true
    }

    /// Only the user's own voice.
    pub fn clear(&mut self) {
        self.board.iter_mut().for_each(|pedal| pedal.on = false);
    }

    /// One of the voices that aren't on, for any number.
    pub fn random(&mut self, number: u32) -> bool {
        let others: Vec<_> = self.board.iter().filter(|p| !(p.on_board && p.on)).map(|p| p.id.clone()).collect();
        !others.is_empty() && self.choose(&others[number as usize % others.len()], true)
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
        self.volumes.mic = self.volumes.mic.min(200);
        let Volumes { voice, sounds, headphones, out, .. } = &mut self.volumes;
        for percent in [voice, sounds, headphones, out, &mut self.gate, &mut self.clean] {
            *percent = (*percent).min(100);
        }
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
        let robot = BoardPedal { id: "robot".into(), on: true, on_board: true, knobs: [("tone".into(), 400.0)].into() };
        assert_eq!(settings.board, [robot]);
        assert_eq!(settings.board[0].knob_values(&plugins[0].manifest), [400.0, 100.0], "the plugin gets every knob");
        assert!(settings.effects, "what's missing starts as usual");
    }

    #[test]
    fn choosing_a_voice_takes_the_others_away() {
        let pedal = |id: &str, on_board| BoardPedal { id: id.into(), on: on_board, on_board, knobs: BTreeMap::new() };
        let board = vec![pedal("robot", true), pedal("cave", false), pedal("echo", false)];
        let mut settings = Settings { board, ..Default::default() };
        let on = |settings: &Settings| settings.chain().filter(|p| p.on).map(|p| p.id.clone()).collect::<Vec<_>>().join(" ");
        assert!(settings.toggle("pedal:cave") && settings.toggle("muted"));
        assert_eq!((on(&settings).as_str(), settings.chain().count(), settings.muted), ("cave", 1, true));
        settings.toggle("pedal:cave");
        assert_eq!((on(&settings).as_str(), settings.chain().count()), ("", 1), "off, and still on the board");
        settings.one_voice = false;
        settings.toggle("pedal:robot");
        settings.toggle("pedal:cave");
        assert_eq!(on(&settings), "robot cave");
        for nothing in ["pedal:gone", "robot", ""] {
            assert!(!settings.toggle(nothing), "{nothing:?}");
        }
    }

    #[test]
    fn a_random_voice_is_always_another_one() {
        let pedal = |id: &str| BoardPedal { id: id.into(), on: true, on_board: false, knobs: BTreeMap::new() };
        let mut settings = Settings { board: ["a", "b", "c"].map(pedal).into(), one_voice: false, ..Default::default() };
        let mut before = String::new();
        for number in [0, 7, u32::MAX, 4, 1, 1, 1] {
            assert!(settings.random(number));
            let now: Vec<_> = settings.chain().filter(|p| p.on).map(|p| p.id.clone()).collect();
            assert!(now.len() == 1 && now[0] != before);
            before.clone_from(&now[0]);
        }
        settings.clear();
        assert!(settings.chain().all(|p| !p.on));
        assert!(!Settings::default().random(3));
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

    #[test]
    fn volumes_have_limits_and_settings_from_before_have_none() {
        let old: Settings = serde_json::from_str(r#"{"effects": false, "monitor": true}"#).unwrap();
        assert_eq!((old.volumes, old.hear_sounds, old.gate), (Volumes::default(), true, 0));
        let wild: Settings = serde_json::from_str(r#"{"volumes": {"mic": 900, "out": 900}, "gate": 900, "corner": "bottomRight"}"#).unwrap();
        let wild = wild.checked(&[]);
        assert_eq!((wild.volumes.mic, wild.volumes.out, wild.volumes.voice, wild.gate), (200, 100, 100, 100));
        assert!((wild.gate_level() - 1.0).abs() < 0.001 && wild.corner == Corner::BottomRight);
        assert!((Settings { gate: 50, ..Default::default() }.gate_level() - 0.0316).abs() < 0.001);
    }
}
