//! Makes Stompbox the default microphone while it runs, so apps that use the default one need no setting up.

use std::{env, fs, io, path::PathBuf};

use windows::{Win32::System::Console::SetConsoleCtrlHandler, core::BOOL};

use crate::{Cable, Result, devices};

/// Puts the user's own microphone back when dropped, or when the terminal is closed.
pub struct Switched(());

impl Switched {
    pub fn to(cable: &Cable) -> Result<Self> {
        restore()?;
        let before = devices::default_mics()?;
        // On disk, so it can still be put back if the app or the PC dies.
        let file = file();
        fs::create_dir_all(file.parent().expect("it's in a folder"))?;
        fs::write(file, before.each_ref().map(|id| id.as_deref().unwrap_or("")).join("\n"))?;
        let switched = Self(());
        unsafe { SetConsoleCtrlHandler(Some(closing), true)? };
        devices::set_defaults(&[(); 3].map(|()| Some(cable.mic.clone())))?;
        Ok(switched)
    }
}

impl Drop for Switched {
    fn drop(&mut self) {
        if let Err(problem) = restore() {
            eprintln!("Couldn't put your default microphone back: {problem}");
        }
    }
}

unsafe extern "system" fn closing(_: u32) -> BOOL {
    let _ = restore();
    false.into() // Now close as usual.
}

/// The user's default microphone for each of Windows' three uses, also while Stompbox stands in for it.
pub fn usual_mics() -> Result<[Option<String>; 3]> {
    saved()?.map_or_else(devices::default_mics, Ok)
}

fn saved() -> Result<Option<[Option<String>; 3]>> {
    let saved = match fs::read_to_string(file()) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        saved => saved?,
    };
    let mut ids = saved.lines().map(|id| Some(id.to_owned()).filter(|id| !id.is_empty()));
    Ok(Some([(); 3].map(|()| ids.next().flatten())))
}

/// Puts the default microphone back if a previous run couldn't. Call it when the app starts.
pub fn restore() -> Result<()> {
    let Some(before) = saved()? else { return Ok(()) };
    // Only what is still ours: the user may have chosen another one meanwhile.
    if let Some(cable) = crate::find()? {
        let now = devices::default_mics()?;
        let mut before = before.into_iter();
        let back = now.map(|now| before.next().flatten().filter(|_| now.as_ref() == Some(&cable.mic)));
        // Fails if that microphone was unplugged. Trying again later wouldn't help, so the file goes either way.
        let _ = devices::set_defaults(&back);
    }
    Ok(fs::remove_file(file())?)
}

fn file() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Stompbox").join("previous-microphone.txt")
}
