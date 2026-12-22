//! The user's plugins, as the website sends them and as they're kept on this PC.

use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

use plugin_format::Manifest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::settings::BoardPedal;

/// A pedal ready to run.
pub struct Plugin {
    pub manifest: Manifest,
    pub sha256: String,
    pub code: Vec<u8>,
}

/// What a plugin adds to the window: its files by path, like "pages/sounds.html".
pub struct Pages {
    pub id: String,
    pub files: BTreeMap<String, String>,
}

/// What the website says about a plugin.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    #[serde(flatten)]
    pub newest: Version,
    pub installed: bool,
    /// Whether the website knows that this account has it on a PC. Until then, the user is asked first.
    pub on_pc: bool,
    /// The one it knows about.
    #[serde(default)]
    pub version: Option<String>,
    /// Asked for on the website.
    #[serde(default)]
    pub update_requested: bool,
    pub enabled: bool,
    /// False for pedals that are installed, but taken off the board.
    #[serde(default = "yes")]
    pub on_board: bool,
    pub settings: BTreeMap<String, f32>,
}

fn yes() -> bool {
    true
}

/// One version of a plugin. The hashes are None for what it doesn't have.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub manifest: Value,
    /// Of its pedal's code.
    pub sha256: Option<String>,
    /// Of its pages.
    #[serde(default)]
    pub pages: Option<String>,
}

impl Version {
    pub fn id(&self) -> &str {
        self.manifest["id"].as_str().unwrap_or_default()
    }

    pub fn number(&self) -> &str {
        self.manifest["version"].as_str().unwrap_or_default()
    }

    /// False while nobody has written it.
    pub fn exists(&self) -> bool {
        self.sha256.is_some() || self.pages.is_some()
    }

    fn needs(&self, id: &str) -> bool {
        self.manifest["requires"].as_array().is_some_and(|all| all.iter().any(|r| r["id"] == id))
    }

    pub fn may(&self, permission: &str) -> bool {
        self.manifest["permissions"].as_array().is_some_and(|all| all.iter().any(|p| p == permission))
    }
}

impl Listed {
    pub fn id(&self) -> &str {
        self.newest.id()
    }
}

/// The pedals on the user's board, in order.
pub fn board(plugins: &[Listed], here: &[Version]) -> Vec<BoardPedal> {
    let pedals = plugins.iter().filter(|p| p.installed && here.iter().any(|h| h.id() == p.id() && h.sha256.is_some()));
    pedals.map(|p| BoardPedal { id: p.id().to_owned(), on: p.enabled, on_board: p.on_board, knobs: p.settings.clone() }).collect()
}

/// What to do so this PC has what the account has.
#[derive(Default)]
pub struct Plan {
    /// The versions this PC should have now.
    pub here: Vec<Version>,
    /// Added on the website, and waiting for the user to say yes.
    pub waiting: Vec<String>,
    /// Those with a newer version.
    pub updates: Vec<String>,
}

/// `agreed` are those the user has said yes to, for installing or for updating.
pub fn plan(plugins: &[Listed], here: &[Version], agreed: &HashSet<String>) -> Plan {
    let mut plan = Plan::default();
    for p in plugins.iter().filter(|p| p.installed) {
        let (id, yes) = (p.id(), p.update_requested || agreed.contains(p.id()));
        match here.iter().find(|h| h.id() == id) {
            // Taken out of the store for a while, perhaps.
            Some(have) if !p.newest.exists() => plan.here.push(have.clone()),
            // The same version can be built again, which isn't worth asking about.
            Some(have) if have.number() != p.newest.number() && !yes => {
                plan.here.push(have.clone());
                plan.updates.push(id.to_owned());
            }
            None if !p.newest.exists() => {}
            None if !p.on_pc && !yes => plan.waiting.push(id.to_owned()),
            _ => plan.here.push(p.newest.clone()),
        }
    }
    plan
}

/// Everything that has to go along with these: what they need, and for updates also what needs them.
pub fn along(ids: &[String], plugins: &[Listed], both_ways: bool) -> HashSet<String> {
    let mut found: HashSet<_> = ids.iter().cloned().collect();
    loop {
        let more: Vec<_> = plugins.iter().filter(|p| p.installed && !found.contains(p.id())).filter(|p| {
            let needed = plugins.iter().any(|other| found.contains(other.id()) && other.newest.needs(p.id()));
            needed || both_ways && found.iter().any(|id| p.newest.needs(id))
        }).map(|p| p.id().to_owned()).collect();
        if more.is_empty() {
            return found;
        }
        found.extend(more);
    }
}

/// Downloaded files, named after their own hash.
pub struct Store(PathBuf);

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    /// None if it isn't here, or isn't what it should be.
    fn read(&self, sha256: &str) -> Option<Vec<u8>> {
        is_hash(sha256).then(|| fs::read(self.0.join(sha256)).ok()).flatten().filter(|code| hash(code) == sha256)
    }

    pub fn save(&self, sha256: &str, code: &[u8]) -> io::Result<()> {
        if !is_hash(sha256) || hash(code) != sha256 {
            return Err(io::Error::other("a plugin was damaged on the way"));
        }
        fs::create_dir_all(&self.0)?;
        fs::write(self.0.join(sha256), code)
    }

    pub fn has(&self, sha256: &str) -> bool {
        self.read(sha256).is_some()
    }

    /// Whether everything of it is here and this app can run it.
    pub fn can_run(&self, version: &Version) -> bool {
        let files = [&version.sha256, &version.pages].into_iter().flatten().all(|sha256| self.has(sha256));
        files && Manifest::parse(&version.manifest.to_string()).is_ok()
    }

    /// Reads those that can run.
    pub fn load(&self, here: &[Version]) -> (Vec<Plugin>, Vec<Pages>) {
        let (mut pedals, mut pages) = (Vec::new(), Vec::new());
        for version in here {
            // Made for a newer app. Leaving it out is better than running it wrong.
            let Ok(manifest) = Manifest::parse(&version.manifest.to_string()) else { continue };
            if let Some(files) = version.pages.as_ref().and_then(|sha256| serde_json::from_slice(&self.read(sha256)?).ok()) {
                pages.push(Pages { id: manifest.id.clone(), files });
            }
            if let Some((sha256, code)) = version.sha256.as_ref().and_then(|sha256| Some((sha256, self.read(sha256)?))) {
                pedals.push(Plugin { manifest, sha256: sha256.clone(), code });
            }
        }
        (pedals, pages)
    }

    /// Deletes what nothing uses any more.
    pub fn clean(&self, here: &[Version]) {
        for file in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let used = |v: &Version| [&v.sha256, &v.pages].into_iter().flatten().any(|sha256| *sha256 == name);
            if is_hash(&name) && !here.iter().any(used) {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

/// Hashes become file names, so nothing else may pass for one.
fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn hash(code: &[u8]) -> String {
    Sha256::digest(code).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Writes in two steps, so a crash halfway can't leave a broken file.
pub fn write_json(file: &Path, value: &impl Serialize) -> io::Result<()> {
    fs::create_dir_all(file.parent().expect("it's in a folder"))?;
    let new = file.with_extension("new");
    fs::write(&new, serde_json::to_vec_pretty(value)?)?;
    fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(id: &str, number: &str, needs: &[&str]) -> Version {
        let requires: Vec<_> = needs.iter().map(|id| serde_json::json!({ "id": id, "version": "1.0.0" })).collect();
        let manifest = serde_json::json!({ "apiVersion": 2, "id": id, "name": id, "version": number, "pedal": null, "requires": requires });
        Version { manifest, sha256: None, pages: Some(format!("{id} {number}")) }
    }

    fn listed(newest: Version, on_pc: bool) -> Listed {
        Listed { newest, installed: true, on_pc, version: None, update_requested: false, enabled: true, on_board: true, settings: BTreeMap::new() }
    }

    fn ids(set: impl IntoIterator<Item = String>) -> Vec<String> {
        let mut ids: Vec<_> = set.into_iter().collect();
        ids.sort();
        ids
    }

    #[test]
    fn only_undamaged_files_are_kept_and_run() {
        let folder = std::env::temp_dir().join(format!("stompbox-store-{}", std::process::id()));
        let store = Store::new(folder.clone());
        let files = br#"{"pages/main.js":"1"}"#;
        let good = hash(files);
        let plugin = Version { pages: Some(good.clone()), ..version("a", "1.0.0", &[]) };
        assert!(store.save(&good, b"other").is_err());
        assert!(store.save("../../evil", files).is_err());
        assert!(!store.can_run(&plugin), "not here yet");

        store.save(&good, files).unwrap();
        assert!(store.can_run(&plugin));
        assert_eq!(store.load(std::slice::from_ref(&plugin)).1[0].files["pages/main.js"], "1");
        let mut newer = plugin.clone();
        newer.manifest["apiVersion"] = 3.into();
        assert!(!store.can_run(&newer));
        store.clean(std::slice::from_ref(&plugin));
        assert!(folder.join(&good).exists());

        fs::write(folder.join(&good), b"changed").unwrap();
        assert!(!store.can_run(&plugin), "damaged");
        store.clean(&[]);
        assert!(!folder.join(&good).exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_new_gets_in_without_a_yes() {
        let old = version("old", "1.0.0", &[]);
        let list = [
            listed(version("new", "1.0.0", &[]), false),
            listed(version("elsewhere", "1.0.0", &[]), true),
            listed(version("old", "1.1.0", &[]), true),
            listed(Version { pages: None, ..version("unwritten", "1.0.0", &[]) }, false),
            Listed { installed: false, ..listed(version("store", "1.0.0", &[]), false) },
        ];
        let before = plan(&list, &[old, version("removed", "1.0.0", &[])], &HashSet::new());
        assert_eq!(before.waiting, ["new"]);
        assert_eq!(before.updates, ["old"]);
        assert_eq!(before.here.iter().map(|v| (v.id(), v.number())).collect::<Vec<_>>(), [("elsewhere", "1.0.0"), ("old", "1.0.0")]);

        let after = plan(&list, &before.here, &["new".to_owned(), "old".to_owned()].into());
        assert!(after.waiting.is_empty() && after.updates.is_empty());
        assert_eq!(after.here.len(), 3);
        assert_eq!(after.here[2].number(), "1.1.0");
    }

    #[test]
    fn a_rebuild_or_a_request_from_the_website_needs_no_question() {
        let old = version("a", "1.0.0", &[]);
        let rebuilt = listed(Version { pages: Some("other".into()), ..old.clone() }, true);
        assert_eq!(plan(&[rebuilt], std::slice::from_ref(&old), &HashSet::new()).here[0].pages.as_deref(), Some("other"));
        let asked = Listed { update_requested: true, ..listed(version("a", "2.0.0", &[]), true) };
        assert_eq!(plan(&[asked], &[old], &HashSet::new()).here[0].number(), "2.0.0");
    }

    #[test]
    fn plugins_that_belong_together_move_together() {
        let list = [
            listed(version("board", "2.0.0", &[]), true),
            listed(version("pitch", "2.0.0", &["board"]), true),
            listed(version("extra", "1.0.0", &["pitch"]), true),
            listed(version("robot", "1.0.0", &[]), true),
        ];
        assert_eq!(ids(along(&["board".into()], &list, true)), ["board", "extra", "pitch"]);
        assert_eq!(ids(along(&["pitch".into()], &list, false)), ["board", "pitch"]);
    }

    #[test]
    fn the_board_has_only_pedals_that_are_here() {
        let pedal = Version { sha256: Some("x".into()), ..version("robot", "1.0.0", &[]) };
        let on = Listed { enabled: false, settings: [("tone".into(), 50.0)].into(), ..listed(pedal.clone(), true) };
        let list = [on.clone(), listed(version("page", "1.0.0", &[]), true), listed(Version { manifest: serde_json::json!({ "id": "away" }), ..pedal.clone() }, true)];
        let expected = [BoardPedal { id: "robot".into(), on: false, on_board: true, knobs: [("tone".into(), 50.0)].into() }];
        assert_eq!(board(&list, &[pedal, version("page", "1.0.0", &[])]), expected);
        assert_eq!(board(&[Listed { installed: false, ..on }], &[]), []);
    }
}
