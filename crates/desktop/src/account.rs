//! Keeps this PC and the user's account on the website the same, on a thread of its own.

use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::Ordering::Relaxed,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    key,
    plugins::{Listed, Plugin, Store, board, write_json},
    settings::Settings,
    show_window,
    site::{self, Problem, Site},
    voice::{Command, Voice},
};

/// How long to wait for more changes before sending them.
const SETTLE: Duration = Duration::from_secs(1);
const SOON: Duration = Duration::from_secs(60);
const LATER: Duration = Duration::from_secs(600);

pub enum Request {
    LogIn,
    Cancel,
    LogOut,
    Install(String),
    Remove(String),
    /// The user changed it in the app.
    BoardChanged,
    /// The user is looking, so it should be up to date.
    Refresh,
    Language(String),
}

/// What the window shows.
#[derive(Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    /// None when logged out.
    pub name: Option<String>,
    /// Whether it's waiting for the browser.
    pub connecting: bool,
    /// The plugin being installed or removed.
    pub busy: Option<String>,
    /// "offline", "ended", or a text from the website.
    pub error: Option<String>,
    pub plugins: Vec<Listed>,
}

/// The last the website said, for when there's no internet.
#[derive(Default, Serialize, Deserialize)]
pub struct Known {
    name: Option<String>,
    plugins: Vec<Listed>,
}

pub struct Account {
    requests: Sender<Request>,
    shown: Arc<Mutex<Shown>>,
}

impl Known {
    /// Whether the board here has changes that never got to the website, for example because the app was closed first.
    pub fn differs(&self, settings: &Settings, plugins: &[Plugin]) -> bool {
        let known = Settings { board: board(&self.plugins), ..Settings::default() };
        known.checked(plugins).board != settings.board
    }
}

/// What was known when the app was last open, and the plugins that can run with it.
pub fn last_known(folder: &std::path::Path) -> (Known, Vec<Plugin>) {
    let mut known: Known = fs::read(folder.join("account.json")).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default();
    if key::read().is_none() {
        known = Known::default();
    }
    let ready = Store::new(folder.join("plugins")).load(&known.plugins).0;
    (known, ready)
}

impl Account {
    pub fn start(app: AppHandle, folder: PathBuf, known: Known, unsent: bool) -> Self {
        let (requests, received) = channel();
        let shown = Shown { name: known.name.clone(), plugins: known.plugins.clone(), ..Default::default() };
        let shown = Arc::new(Mutex::new(shown));
        let worker = Worker {
            app,
            store: Store::new(folder.join("plugins")),
            file: folder.join("account.json"),
            site: Site::new(key::read().unwrap_or_default()),
            now: shown.lock().unwrap().clone(),
            shown: shown.clone(),
            unsent: unsent.then(Instant::now),
            next: Instant::now(),
        };
        thread::spawn(move || worker.run(&received));
        Self { requests, shown }
    }

    pub fn send(&self, request: Request) {
        let _ = self.requests.send(request);
    }

    pub fn shown(&self) -> Shown {
        self.shown.lock().unwrap().clone()
    }
}

struct Worker {
    app: AppHandle,
    store: Store,
    file: PathBuf,
    site: Site,
    now: Shown,
    shown: Arc<Mutex<Shown>>,
    /// Since when the board has changes to send.
    unsent: Option<Instant>,
    /// When to ask the website again.
    next: Instant,
}

impl Worker {
    fn run(mut self, requests: &Receiver<Request>) {
        loop {
            let logged_in = !self.site.key.is_empty();
            let due = self.unsent.map_or(self.next, |since| self.next.min(since + SETTLE));
            let wait = if logged_in { due.saturating_duration_since(Instant::now()) } else { LATER };
            match requests.recv_timeout(wait) {
                Ok(Request::LogIn) if !logged_in => self.log_in(requests),
                Ok(Request::LogOut) if logged_in => {
                    // Without internet the key stays valid on the website, until it hasn't been used for a while.
                    let _ = self.site.log_out();
                    self.forget();
                }
                Ok(Request::Install(id)) if logged_in => self.act(id, Site::install),
                Ok(Request::Remove(id)) if logged_in => self.act(id, Site::remove),
                Ok(Request::BoardChanged) if logged_in => {
                    self.unsent = Some(Instant::now());
                }
                Ok(Request::Refresh) => self.next = self.next.min(Instant::now() + Duration::from_millis(100)),
                Ok(Request::Language(language)) => self.site.language = language,
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) if logged_in => {
                    let done = self.sync();
                    self.report(done, false);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.tell();
        }
    }

    fn log_in(&mut self, requests: &Receiver<Request>) {
        self.now.connecting = true;
        self.now.error = None;
        self.tell();
        let key = site::log_in(|| requests.try_iter().any(|r| matches!(r, Request::Cancel)));
        self.now.connecting = false;
        match key {
            Ok(Some(key)) => {
                if let Err(problem) = key::save(&key) {
                    self.now.error = Some(problem.to_string());
                }
                self.site.key = key;
                self.unsent = None;
                let done = self.sync();
                self.report(done, true);
                show_window(&self.app);
            }
            Ok(None) => {}
            Err(Problem::LoggedOut) => self.now.error = Some("offline".into()),
            Err(problem) => self.report(Err(problem), true),
        }
    }

    fn act(&mut self, id: String, action: fn(&Site, &str) -> Result<(), Problem>) {
        self.now.busy = Some(id.clone());
        self.now.error = None;
        self.tell();
        let done = action(&self.site, &id).and_then(|()| self.sync());
        self.now.busy = None;
        self.report(done, true);
    }

    /// Sends what changed here, then takes over everything the website has.
    fn sync(&mut self) -> Result<(), Problem> {
        self.next = Instant::now() + if self.app.state::<Voice>().visible.load(Relaxed) { SOON } else { LATER };
        let voice = self.app.state::<Voice>();
        // Changes made from here on aren't in what's sent now, so they mustn't be replaced by the answer.
        let edits = voice.board_edits.load(Relaxed);
        if self.unsent.is_some() {
            let board: Vec<_> = voice.now().settings.board.iter().map(|p| json!({ "id": p.id, "enabled": p.on, "settings": p.knobs })).collect();
            self.site.save(json!({ "board": board }))?;
            self.unsent = None;
        }
        let everything = self.site.everything()?;

        let (_, missing) = self.store.load(&everything.plugins);
        let mut damaged = None;
        for plugin in missing {
            let code = self.site.download(plugin.id())?;
            // The website can be a minute behind with either one. The next time they match again.
            if let Err(problem) = self.store.save(plugin.sha256.as_deref().unwrap_or_default(), &code) {
                damaged = Some(Problem::Refused(problem.to_string()));
            }
        }
        let (ready, _) = self.store.load(&everything.plugins);
        self.store.clean(&ready);
        let new: Vec<_> = everything.plugins.iter().filter(|p| !p.on_pc && ready.iter().any(|r| r.manifest.id == p.id())).map(Listed::id).collect();
        if !new.is_empty() {
            self.site.save(json!({ "installed": new }))?;
        }

        self.now.name = Some(everything.user.name);
        self.now.plugins = everything.plugins;
        self.remember();
        // The window first needs to know the plugins, then where they are.
        self.tell();
        voice.send(Command::Plugins { plugins: ready, board: board(&self.now.plugins), edits });
        damaged.map_or(Ok(()), Err)
    }

    /// `asked` is for things the user is waiting for. The rest fails quietly and gets tried again.
    fn report(&mut self, done: Result<(), Problem>, asked: bool) {
        match done {
            Ok(()) => self.now.error = None,
            Err(Problem::LoggedOut) => {
                self.forget();
                self.now.error = Some("ended".into());
            }
            Err(Problem::Offline) if asked => self.now.error = Some("offline".into()),
            Err(Problem::Refused(why)) if asked => self.now.error = Some(why),
            Err(problem) => eprintln!("Syncing failed: {problem:?}"),
        }
        if self.unsent.is_some() {
            self.unsent = Some(Instant::now() + SOON);
        }
    }

    fn forget(&mut self) {
        key::delete();
        self.site.key.clear();
        self.unsent = None;
        self.now = Shown::default();
        self.remember();
        self.store.clean(&[]);
        let voice = self.app.state::<Voice>();
        voice.send(Command::Plugins { plugins: Vec::new(), board: Vec::new(), edits: voice.board_edits.load(Relaxed) });
    }

    fn remember(&self) {
        let known = Known { name: self.now.name.clone(), plugins: self.now.plugins.clone() };
        if let Err(problem) = write_json(&self.file, &known) {
            eprintln!("Couldn't save the account: {problem}");
        }
    }

    fn tell(&self) {
        let mut shown = self.shown.lock().unwrap();
        if *shown != self.now {
            *shown = self.now.clone();
            let _ = self.app.emit("account", &*shown);
        }
    }
}
