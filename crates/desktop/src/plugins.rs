//! The user's plugins, as the website sends them and as they're kept on this PC.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use plugin_format::Manifest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::settings::BoardPedal;

/// A plugin ready to run.
pub struct Plugin {
    pub manifest: Manifest,
    pub sha256: String,
    pub code: Vec<u8>,
}

/// What the website says about a plugin.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    pub manifest: Value,
    /// Of its code, or None while nobody has written it.
    pub sha256: Option<String>,
    pub installed: bool,
    /// Whether the website knows that this account has it on a PC.
    pub on_pc: bool,
    pub enabled: bool,
    pub settings: BTreeMap<String, f32>,
}

impl Listed {
    pub fn id(&self) -> &str {
        self.manifest["id"].as_str().unwrap_or_default()
    }
}

/// The pedals on the user's board, in order.
pub fn board(plugins: &[Listed]) -> Vec<BoardPedal> {
    let pedals = plugins.iter().filter(|p| p.installed && p.sha256.is_some() && !p.manifest["pedal"].is_null());
    pedals.map(|p| BoardPedal { id: p.id().to_owned(), on: p.enabled, knobs: p.settings.clone() }).collect()
}

/// Downloaded code, in files named after their own hash.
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

    /// The installed ones that can run now, and those whose code has to be downloaded first.
    pub fn load<'a>(&self, plugins: &'a [Listed]) -> (Vec<Plugin>, Vec<&'a Listed>) {
        let (mut ready, mut missing) = (Vec::new(), Vec::new());
        for listed in plugins.iter().filter(|p| p.installed) {
            let Some(sha256) = &listed.sha256 else { continue };
            // Made for a newer app. Leaving it out is better than running it wrong.
            let Ok(manifest) = Manifest::parse(&listed.manifest.to_string()) else { continue };
            match self.read(sha256) {
                Some(code) => ready.push(Plugin { manifest, sha256: sha256.clone(), code }),
                None => missing.push(listed),
            }
        }
        (ready, missing)
    }

    /// Deletes code that nothing uses any more.
    pub fn clean(&self, plugins: &[Plugin]) {
        for file in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let name = file.file_name();
            if is_hash(&name.to_string_lossy()) && !plugins.iter().any(|p| *p.sha256 == *name) {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

/// Hashes become file names, so nothing else may pass for one.
fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn hash(code: &[u8]) -> String {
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
pub mod tests {
    use super::*;

    pub fn robot(sha256: &str) -> Listed {
        let manifest = include_str!("../../../plugins/robot/plugin.json");
        Listed {
            manifest: serde_json::from_str(manifest).unwrap(),
            sha256: Some(sha256.into()),
            installed: true,
            on_pc: false,
            enabled: true,
            settings: BTreeMap::new(),
        }
    }

    #[test]
    fn only_undamaged_code_is_kept_and_run() {
        let folder = std::env::temp_dir().join(format!("stompbox-store-{}", std::process::id()));
        let store = Store::new(folder.clone());
        let good = hash(b"code");
        assert!(store.save(&good, b"other").is_err());
        assert!(store.save("../../evil", b"code").is_err());
        assert_eq!(store.load(&[robot(&good)]).1.len(), 1, "not here yet");

        store.save(&good, b"code").unwrap();
        let list = [robot(&good)];
        let (ready, missing) = store.load(&list);
        assert_eq!((ready[0].code.as_slice(), missing.len()), (&b"code"[..], 0));
        store.clean(&ready);
        assert!(folder.join(&good).exists());

        fs::write(folder.join(&good), b"changed").unwrap();
        assert_eq!(store.load(&[robot(&good)]).1.len(), 1, "damaged, so downloaded again");
        store.clean(&[]);
        assert!(!folder.join(&good).exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_board_has_only_pedals_that_can_run() {
        let robot = robot("x");
        let list = [
            Listed { sha256: None, ..robot.clone() },
            Listed { installed: false, ..robot.clone() },
            Listed { enabled: false, settings: [("tone".into(), 50.0)].into(), ..robot },
        ];
        assert_eq!(board(&list), [BoardPedal { id: "robot".into(), on: false, knobs: [("tone".into(), 50.0)].into() }]);
    }
}
