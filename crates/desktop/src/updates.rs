//! Newer versions of the app itself. Plugins have their own updates, see account.rs.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    BY_WINDOWS,
    plugins::hash,
    site::{self, File, Release},
    voice::Voice,
};

const EVERY: Duration = Duration::from_secs(3600);
/// Coming back to the window looks again, but not each time.
const AT_MOST: Duration = Duration::from_secs(600);
/// Windows can open the app before there's a connection.
const OPENING: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_secs(10);

/// What the window shows.
#[derive(Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    /// The one that's open.
    pub current: String,
    /// A newer one.
    pub newest: Option<String>,
    /// How much of it is here, from 0 to 100, while it's being installed.
    pub progress: Option<u8>,
    pub failed: bool,
}

enum Request {
    Look,
    Install,
}

pub struct Updates {
    requests: Sender<Request>,
    cancelled: Arc<AtomicBool>,
    shown: Arc<Mutex<Shown>>,
    /// What to start once the app has closed.
    next: Arc<Mutex<Option<Command>>>,
}

impl Updates {
    pub fn start(app: AppHandle, folder: PathBuf) -> Self {
        let (requests, received) = channel();
        let shown = Arc::new(Mutex::new(Shown { current: app.package_info().version.to_string(), ..Default::default() }));
        let updates = Self { requests, cancelled: Default::default(), shown, next: Default::default() };
        let worker = Worker {
            app,
            folder: folder.join("update"),
            cancelled: updates.cancelled.clone(),
            shown: updates.shown.clone(),
            next: updates.next.clone(),
            release: None,
        };
        // While developing there's nothing to update, except when trying this out with a website on this PC.
        if !(cfg!(debug_assertions) && site::address().starts_with("https:")) {
            thread::spawn(move || worker.run(received));
        }
        updates
    }

    pub fn shown(&self) -> Shown {
        self.shown.lock().unwrap().clone()
    }

    pub fn look(&self) {
        let _ = self.requests.send(Request::Look);
    }

    pub fn install(&self) {
        self.cancelled.store(false, Relaxed);
        let _ = self.requests.send(Request::Install);
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
    }

    /// The very last thing the app does.
    pub fn finish(&self) {
        if let Some(mut next) = self.next.lock().unwrap().take()
            && let Err(error) = next.spawn()
        {
            eprintln!("The update doesn't start: {error}");
        }
    }
}

struct Worker {
    app: AppHandle,
    folder: PathBuf,
    cancelled: Arc<AtomicBool>,
    shown: Arc<Mutex<Shown>>,
    next: Arc<Mutex<Option<Command>>>,
    release: Option<Release>,
}

impl Worker {
    fn run(mut self, requests: Receiver<Request>) {
        let Ok(exe) = env::current_exe() else { return };
        clean(&self.folder, &exe);

        let opened = Instant::now();
        while !self.look() && opened.elapsed() < OPENING {
            thread::sleep(RETRY);
        }
        // Each version is only tried once by itself. If one doesn't install, the app would open and close forever.
        let tried = self.folder.join("tried");
        if let Some(release) = &self.release
            && self.app.state::<Voice>().now().settings.auto_update
            && fs::read_to_string(&tried).ok().as_deref() != Some(&release.version)
            && fs::create_dir_all(&self.folder).and_then(|()| fs::write(&tried, &release.version)).is_ok()
        {
            self.install(&exe);
        }

        let mut looked = Instant::now();
        loop {
            match requests.recv_timeout(EVERY) {
                Ok(Request::Install) => self.install(&exe),
                Ok(Request::Look) if looked.elapsed() < AT_MOST => {}
                Ok(Request::Look) | Err(RecvTimeoutError::Timeout) => {
                    self.look();
                    looked = Instant::now();
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn show(&self, change: impl FnOnce(&mut Shown)) {
        let mut shown = self.shown.lock().unwrap();
        let before = shown.clone();
        change(&mut shown);
        if *shown != before {
            let _ = self.app.emit("app-update", &*shown);
        }
    }

    /// Whether the website answered.
    fn look(&mut self) -> bool {
        let Ok(newest) = site::newest() else { return false };
        self.release = newest.filter(|release| newer(&release.version, &self.shown.lock().unwrap().current));
        self.show(|s| s.newest = self.release.as_ref().map(|r| r.version.clone()));
        true
    }

    /// Closes the app if it went well.
    fn install(&self, exe: &Path) {
        let Some(release) = &self.release else { return };
        self.show(|s| (s.progress, s.failed) = (Some(0), false));
        let result = self.prepare(release, exe);
        if let Err(error) = &result {
            eprintln!("Updating to {}: {error}", release.version);
        }
        match result {
            Ok(next) => {
                *self.next.lock().unwrap() = Some(next);
                self.app.exit(0);
            }
            Err(_) => self.show(|s| (s.progress, s.failed) = (None, !self.cancelled.load(Relaxed))),
        }
    }

    /// Gets everything ready, and returns what to start once the app is closed.
    fn prepare(&self, release: &Release, exe: &Path) -> io::Result<Command> {
        let hidden = !self.app.state::<Voice>().visible.load(Relaxed);
        let get = |kind: &str, file: &Option<File>| {
            let file = file.as_ref().ok_or_else(|| io::Error::other(format!("there's no {kind}")))?;
            let bytes = site::download_app(&release.version, kind, file.size, |percent| {
                self.show(|s| s.progress = Some(percent));
                !self.cancelled.load(Relaxed)
            })?;
            check(&bytes, file)?;
            Ok::<_, io::Error>(bytes)
        };
        if installed(exe) {
            let setup = get("setup", &release.setup)?;
            fs::create_dir_all(&self.folder)?;
            let file = self.folder.join("setup.exe");
            fs::write(&file, setup)?;
            let mut next = Command::new(file);
            // Only with its progress when there was a window. /R opens the app again.
            next.args([if hidden { "/S" } else { "/P" }, "/UPDATE", "/R"]);
            if hidden {
                next.args(["/ARGS", BY_WINDOWS]);
            }
            return Ok(next);
        }
        replace(exe, &get("portable", &release.portable)?)?;
        let mut next = Command::new(exe);
        if hidden {
            next.arg(BY_WINDOWS);
        }
        Ok(next)
    }
}

/// The installer puts its uninstaller next to the app. The portable one is alone.
pub fn installed(exe: &Path) -> bool {
    exe.with_file_name("uninstall.exe").exists()
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let numbers: Option<Vec<_>> = version.split('.').map(|n| n.parse().ok()).collect();
    numbers?.try_into().ok()
}

fn newer(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(a), Some(b)) if a > b)
}

/// Whether it's exactly the file that GitHub built.
fn check(bytes: &[u8], file: &File) -> io::Result<()> {
    if hash(bytes) != file.sha256 {
        return Err(io::Error::other("the file is damaged"));
    }
    Ok(())
}

fn beside(exe: &Path, end: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// Windows doesn't let anyone change a program that's open, but it can be renamed.
fn replace(exe: &Path, bytes: &[u8]) -> io::Result<()> {
    let (new, old) = (beside(exe, ".new"), beside(exe, ".old"));
    fs::write(&new, bytes)?;
    fs::rename(exe, &old)?;
    fs::rename(&new, exe).inspect_err(|_| {
        let _ = fs::rename(&old, exe);
    })
}

/// What the last update left.
fn clean(folder: &Path, exe: &Path) {
    for file in [folder.join("setup.exe"), beside(exe, ".old"), beside(exe, ".new")] {
        let _ = fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_higher_versions_are_newer() {
        for (a, b) in [("0.2.1", "0.2.0"), ("0.10.0", "0.9.9"), ("1.0.0", "0.99.99")] {
            assert!(newer(a, b) && !newer(b, a), "{a} {b}");
        }
        for odd in ["0.2.0", "", "9", "9.0", "9.0.0.0", "9.0.0-beta", "../9.0.0"] {
            assert!(!newer(odd, "0.2.0"), "{odd}");
        }
    }

    #[test]
    fn a_portable_app_is_replaced_and_cleaned_up() {
        let folder = env::temp_dir().join(format!("stompbox-update-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("Stompbox-0.2.0-portable.exe");
        fs::write(&exe, "old").unwrap();
        replace(&exe, b"new").unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        clean(&folder, &exe);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "only the app is left");
        assert!(!installed(&exe));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn damaged_files_are_refused() {
        let file = File { sha256: hash(b"fine"), size: 4 };
        assert!(check(b"fine", &file).is_ok());
        assert!(check(b"evil", &file).is_err());
    }
}
