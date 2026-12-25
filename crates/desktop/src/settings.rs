use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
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
    /// In the order the voice goes through them. This one is in the account too.
    pub board: Vec<BoardPedal>,
    /// The same for the sounds and other programs, only on this PC.
    pub sounds_board: Vec<BoardPedal>,
    pub programs_board: Vec<BoardPedal>,
    /// Pedals that are on a board without being connected, like "sounds/robot".
    pub loose: BTreeSet<String>,
    /// What doesn't get to the others, because its cable is out.
    pub cut: BTreeSet<Source>,
    /// Whether Stompbox is Windows' default microphone while it's open.
    pub default_mic: bool,
    pub keep_running: bool,
    pub autostart: bool,
    pub start_hidden: bool,
    /// Whether a new version installs itself when the app opens.
    pub auto_update: bool,
    /// Whether the window tells what's new after an update.
    pub show_changelog: bool,
    /// The version whose news they've seen. Empty if it was one from before there were any.
    pub last_version: String,
    /// Whether something shows over games, and where.
    pub overlay: bool,
    pub corner: Corner,
    /// Whether the window dresses up at Christmas, see ui/christmas.js.
    pub christmas: bool,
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

/// Where sound comes from, in the order of the engine's `Chains`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Mic,
    Sounds,
    Programs,
}

pub const SOURCES: [Source; engine::SOURCES] = [Source::Mic, Source::Sounds, Source::Programs];

impl Source {
    fn name(self) -> &'static str {
        ["mic", "sounds", "programs"][self as usize]
    }

    /// How the window and hotkeys call one of its pedals.
    pub fn key(self, id: &str) -> String {
        format!("{}/{id}", self.name())
    }

    /// From a key, or only an id for the microphone's.
    fn of(key: &str) -> Option<(Self, &str)> {
        let Some((name, id)) = key.split_once('/') else { return Some((Self::Mic, key)) };
        SOURCES.into_iter().find(|source| source.name() == name).map(|source| (source, id))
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
            sounds_board: Vec::new(),
            programs_board: Vec::new(),
            loose: BTreeSet::new(),
            cut: BTreeSet::new(),
            default_mic: true,
            keep_running: true,
            autostart: false,
            start_hidden: true,
            auto_update: true,
            show_changelog: true,
            last_version: String::new(),
            overlay: false,
            corner: Corner::default(),
            christmas: true,
            one_voice: true,
            hotkeys: BTreeMap::new(),
            language: None,
        }
    }
}

impl Settings {
    pub fn load(file: &Path) -> Self {
        let saved = fs::read(file).ok().and_then(|json| serde_json::from_slice(&json).ok());
        // Nothing is new to someone who just got the app.
        let first = || Self { last_version: env!("CARGO_PKG_VERSION").into(), ..Self::default() };
        // Opening the app muted, or with your own voice in your ears, would be a surprise.
        Self { muted: false, monitor: false, ..saved.unwrap_or_else(first) }
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        write_json(file, self)
    }

    pub fn board_of(&self, source: Source) -> &Vec<BoardPedal> {
        [&self.board, &self.sounds_board, &self.programs_board][source as usize]
    }

    pub fn board_mut(&mut self, source: Source) -> &mut Vec<BoardPedal> {
        [&mut self.board, &mut self.sounds_board, &mut self.programs_board].into_iter().nth(source as usize).unwrap()
    }

    /// What the voice, or something else, goes through.
    pub fn chain(&self, source: Source) -> impl Iterator<Item = &BoardPedal> {
        self.board_of(source).iter().filter(move |p| p.on_board && !self.loose.contains(&source.key(&p.id)))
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
                let Some((source, id)) = what.strip_prefix("pedal:").and_then(Source::of) else { return false };
                return self.choose(source, id, self.one_voice);
            }
        };
        *switch = !*switch;
        true
    }

    /// Puts a voice on, or takes it off if it was. `alone` takes the others off the board. Whether it exists.
    /// The same as `choose` in ui/lanes.js.
    pub fn choose(&mut self, source: Source, id: &str, alone: bool) -> bool {
        if !self.board_of(source).iter().any(|p| p.id == id) {
            return false;
        }
        let was = self.chain(source).any(|p| p.id == id && p.on);
        self.loose.remove(&source.key(id));
        for pedal in self.board_mut(source) {
            if pedal.id == id {
                (pedal.on, pedal.on_board) = (!was, true);
            } else if alone {
                (pedal.on, pedal.on_board) = (false, false);
            }
        }
        true
    }

    /// Only the user's own voice.
    pub fn clear(&mut self, source: Source) {
        self.board_mut(source).iter_mut().for_each(|pedal| pedal.on = false);
    }

    /// One of the voices that aren't on, for any number.
    pub fn random(&mut self, source: Source, number: u32) -> bool {
        let now: Vec<_> = self.chain(source).filter(|p| p.on).map(|p| &p.id).collect();
        let others: Vec<_> = self.board_of(source).iter().map(|p| &p.id).filter(|id| !now.contains(id)).cloned().collect();
        !others.is_empty() && self.choose(source, &others[number as usize % others.len()], true)
    }

    /// Leaves out pedals this app can't run, repeated ones, and values outside a knob's range.
    pub fn checked(mut self, plugins: &[Plugin]) -> Self {
        for source in SOURCES {
            check(self.board_mut(source), plugins);
        }
        // Every pedal can go on every board.
        for board in [&mut self.sounds_board, &mut self.programs_board] {
            let missing = self.board.iter().filter(|p| !board.iter().any(|other| other.id == p.id)).map(|p| p.id.clone());
            let missing: Vec<_> = missing.map(|id| BoardPedal { id, on: false, on_board: false, knobs: BTreeMap::new() }).collect();
            board.extend(missing);
        }
        let loose = std::mem::take(&mut self.loose);
        let there = |key: &String| Source::of(key).is_some_and(|(source, id)| self.board_of(source).iter().any(|p| p.id == id && p.on_board));
        self.loose = loose.into_iter().filter(there).collect();
        self.volumes.mic = self.volumes.mic.min(200);
        let Volumes { voice, sounds, headphones, out, .. } = &mut self.volumes;
        for percent in [voice, sounds, headphones, out, &mut self.gate, &mut self.clean] {
            *percent = (*percent).min(100);
        }
        self
    }
}

/// Takes out what this PC can't run, and what makes no sense.
fn check(board: &mut Vec<BoardPedal>, plugins: &[Plugin]) {
    let mut seen = HashSet::new();
    board.retain_mut(|item| {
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
        let on = |settings: &Settings| settings.chain(Source::Mic).filter(|p| p.on).map(|p| p.id.clone()).collect::<Vec<_>>().join(" ");
        assert!(settings.toggle("pedal:cave") && settings.toggle("muted"));
        assert_eq!((on(&settings).as_str(), settings.chain(Source::Mic).count(), settings.muted), ("cave", 1, true));
        settings.toggle("pedal:cave");
        assert_eq!((on(&settings).as_str(), settings.chain(Source::Mic).count()), ("", 1), "off, and still on the board");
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
            assert!(settings.random(Source::Mic, number));
            let now: Vec<_> = settings.chain(Source::Mic).filter(|p| p.on).map(|p| p.id.clone()).collect();
            assert!(now.len() == 1 && now[0] != before);
            before.clone_from(&now[0]);
        }
        settings.clear(Source::Mic);
        assert!(settings.chain(Source::Mic).all(|p| !p.on));
        assert!(!Settings::default().random(Source::Mic, 3));
    }

    #[test]
    fn saved_settings_come_back_without_mute() {
        let file = std::env::temp_dir().join(format!("stompbox-test-{}", std::process::id())).join("settings.json");
        let settings = Settings { muted: true, monitor: true, default_mic: false, ..Default::default() };
        settings.save(&file).unwrap();
        assert_eq!(Settings::load(&file), Settings { default_mic: false, ..Default::default() });
        fs::write(&file, "{ broken").unwrap();
        assert_eq!(Settings::load(&file), Settings { last_version: env!("CARGO_PKG_VERSION").into(), ..Default::default() });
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

    #[test]
    fn sounds_have_their_own_pedals() {
        let plugins = [Plugin { manifest: Manifest::parse(include_str!("../../../plugins/robot/plugin.json")).unwrap(), sha256: String::new(), code: Vec::new() }];
        let json = r#"{"board": [{"id": "robot", "on": true}], "loose": ["mic/robot", "sounds/robot", "moon/robot"], "cut": ["sounds"]}"#;
        let mut settings = serde_json::from_str::<Settings>(json).unwrap().checked(&plugins);
        assert_eq!(settings.loose.iter().collect::<Vec<_>>(), ["mic/robot"], "the others aren't there");
        assert_eq!(settings.chain(Source::Mic).count(), 0, "it isn't connected");
        assert!(settings.toggle("pedal:sounds/robot") && !settings.toggle("pedal:moon/robot"));
        assert_eq!((settings.chain(Source::Sounds).count(), settings.chain(Source::Programs).count()), (1, 0));
        assert!(settings.toggle("pedal:robot"));
        assert!(settings.loose.is_empty() && settings.chain(Source::Mic).all(|p| p.on), "choosing it connects it");
        assert_eq!(serde_json::to_value(&settings).unwrap()["cut"], serde_json::json!(["sounds"]));
    }
}
