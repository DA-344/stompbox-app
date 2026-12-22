//! The user's sounds: WAV files in a folder on this PC, and a list with their names and hotkeys.

use std::{fs, io, path::PathBuf, sync::Mutex};

use serde::{Deserialize, Serialize};

use crate::plugins::write_json;

/// What the window turns every file into.
pub const RATE: u32 = 48_000;
/// Ten minutes.
const LONGEST: usize = RATE as usize * 600;
const MOST: usize = 500;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    pub id: String,
    pub name: String,
    /// Like "Ctrl+1", or empty.
    #[serde(default)]
    pub hotkey: String,
    /// From 0 to 100.
    pub volume: u32,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Index {
    sounds: Vec<Sound>,
    /// Ones from the website that were added before. They don't come back after deleting them here.
    from_website: Vec<String>,
}

pub struct Sounds {
    folder: PathBuf,
    index: Mutex<Index>,
}

impl Sounds {
    pub fn open(folder: PathBuf) -> Self {
        let index = fs::read(folder.join("sounds.json")).ok().and_then(|json| serde_json::from_slice(&json).ok());
        Self { folder, index: Mutex::new(index.unwrap_or_default()) }
    }

    pub fn list(&self) -> Vec<Sound> {
        self.index.lock().unwrap().sounds.clone()
    }

    fn edit<T>(&self, change: impl FnOnce(&mut Index) -> io::Result<T>) -> io::Result<T> {
        let mut index = self.index.lock().unwrap();
        let result = change(&mut index)?;
        write_json(&self.folder.join("sounds.json"), &*index)?;
        Ok(result)
    }

    /// `samples` are 16 bit numbers at [`RATE`]. `website` is its id there, if that's where it comes from.
    pub fn add(&self, sound: Sound, samples: &[u8], website: Option<String>) -> io::Result<Sound> {
        let count = samples.len() / 2;
        if count == 0 || count > LONGEST {
            return Err(io::Error::other(if count == 0 { "that sound is empty" } else { "that sound is longer than 10 minutes" }));
        }
        let mut random = [0; 8];
        getrandom::fill(&mut random).map_err(io::Error::other)?;
        let sound = tidy(Sound { id: random.iter().map(|b| format!("{b:02x}")).collect(), ..sound });
        self.edit(|index| {
            if website.as_ref().is_some_and(|id| index.from_website.contains(id)) {
                return Err(io::Error::other("that sound is already here"));
            }
            if index.sounds.len() >= MOST {
                return Err(io::Error::other(format!("there's room for {MOST} sounds")));
            }
            fs::create_dir_all(&self.folder)?;
            let spec = hound::WavSpec { channels: 1, sample_rate: RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
            let mut file = hound::WavWriter::create(self.file(&sound.id), spec).map_err(io::Error::other)?;
            for sample in samples.as_chunks().0 {
                file.write_sample(i16::from_le_bytes(*sample)).map_err(io::Error::other)?;
            }
            file.finalize().map_err(io::Error::other)?;
            index.sounds.push(sound.clone());
            index.from_website.extend(website);
            Ok(sound)
        })
    }

    pub fn change(&self, sound: Sound) -> io::Result<()> {
        self.edit(|index| {
            let sound = tidy(sound);
            let found = index.sounds.iter_mut().find(|s| s.id == sound.id).ok_or_else(gone)?;
            *found = sound;
            Ok(())
        })
    }

    pub fn remove(&self, id: &str) -> io::Result<()> {
        self.edit(|index| {
            let at = index.sounds.iter().position(|s| s.id == id).ok_or_else(gone)?;
            index.sounds.remove(at);
            fs::remove_file(self.file(id))
        })
    }

    /// The WAV file.
    pub fn read(&self, id: &str) -> io::Result<Vec<u8>> {
        // Only ids from the list become part of a path.
        if !self.list().iter().any(|s| s.id == id) {
            return Err(gone());
        }
        fs::read(self.file(id))
    }

    pub fn load(&self, id: &str) -> io::Result<engine::Sound> {
        let mut file = hound::WavReader::new(io::Cursor::new(self.read(id)?)).map_err(io::Error::other)?;
        let samples = file.samples::<i16>().map(|s| s.map(|s| f32::from(s) / 32_768.0)).collect::<Result<_, _>>();
        Ok(engine::Sound { samples: samples.map_err(io::Error::other)?, rate: file.spec().sample_rate })
    }

    /// Which of these from the website were never added here.
    pub fn new_from_website(&self, ids: &[String]) -> Vec<String> {
        let index = self.index.lock().unwrap();
        ids.iter().filter(|id| !index.from_website.contains(id)).cloned().collect()
    }

    fn file(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.wav"))
    }
}

fn gone() -> io::Error {
    io::Error::other("that sound is gone")
}

fn tidy(mut sound: Sound) -> Sound {
    sound.name = sound.name.trim().chars().take(40).collect();
    if sound.name.is_empty() {
        sound.name = "Sound".into();
    }
    sound.hotkey.truncate(if sound.hotkey.is_ascii() { 40 } else { 0 });
    sound.volume = sound.volume.min(100);
    sound
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_kept_and_deleted_ones_stay_away() {
        let folder = std::env::temp_dir().join(format!("stompbox-sounds-{}", std::process::id()));
        let sounds = Sounds::open(folder.clone());
        let new = Sound { id: "../evil".into(), name: "  Horn ".into(), hotkey: "Ctrl+1".into(), volume: 900 };
        let horn = sounds.add(new, &[0, 64, 0, 192], Some("web-1".into())).unwrap();
        assert_eq!((horn.name.as_str(), horn.volume, horn.id.len()), ("Horn", 100, 16));

        let again = Sounds::open(folder.clone());
        assert_eq!(again.list(), std::slice::from_ref(&horn));
        assert_eq!(again.load(&horn.id).unwrap().samples, [0.5, -0.5]);
        assert!(again.read("../sounds").is_err());
        assert!(again.change(Sound { id: "other".into(), ..horn.clone() }).is_err());

        again.remove(&horn.id).unwrap();
        assert!(again.list().is_empty() && again.read(&horn.id).is_err());
        assert_eq!(again.new_from_website(&["web-1".into(), "web-2".into()]), ["web-2"]);
        assert!(again.add(horn, &[], None).is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
