//! Keeps this PC and the user's account on the website the same, on a thread of its own.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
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
    pages::Served,
    plugins::{Listed, Pages, Plugin, Store, Version, along, board, plan, write_json},
    settings::Settings,
    show_window,
    site::{self, Problem, Site},
    sounds::Sounds,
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
    /// One plugin, or all when empty.
    Update(String),
    /// Whether to install what was added on the website.
    Answer(bool),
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
    /// What's on this PC.
    pub here: Vec<Version>,
    /// Added on the website. The user has to say whether they go on this PC.
    pub waiting: Vec<String>,
    /// On this PC, with a newer version.
    pub updates: Vec<String>,
}

/// The last the website said, for when there's no internet.
#[derive(Default, Serialize, Deserialize)]
pub struct Known {
    name: Option<String>,
    plugins: Vec<Listed>,
    /// Missing in files from Stompbox 0.1, which always had the newest of everything.
    here: Option<Vec<Version>>,
}

pub struct Account {
    requests: Sender<Request>,
    shown: Arc<Mutex<Shown>>,
}

impl Known {
    pub fn has_sounds(&self) -> bool {
        has_sounds(self.here.as_deref().unwrap_or_default())
    }

    /// Whether the board here has changes that never got to the website, for example because the app was closed first.
    pub fn differs(&self, settings: &Settings, plugins: &[Plugin]) -> bool {
        let known = Settings { board: board(&self.plugins, self.here.as_deref().unwrap_or_default()), ..Settings::default() };
        known.checked(plugins).board != settings.board
    }
}

/// What was known when the app was last open, and the plugins that can run with it.
pub fn last_known(folder: &Path) -> (Known, Vec<Plugin>, Vec<Pages>) {
    let mut known: Known = fs::read(folder.join("account.json")).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default();
    if key::read().is_none() {
        known = Known::default();
    }
    let store = Store::new(folder.join("plugins"));
    let here = known.here.take().unwrap_or_else(|| known.plugins.iter().filter(|p| p.installed).map(|p| p.newest.clone()).collect());
    let here: Vec<_> = here.into_iter().filter(|version| version.exists() && store.can_run(version)).collect();
    let (pedals, pages) = store.load(&here);
    known.here = Some(here);
    (known, pedals, pages)
}

/// Whether any of these plays the user's sounds.
fn has_sounds(here: &[Version]) -> bool {
    here.iter().any(|version| version.pages.is_some() && version.may("files"))
}

impl Account {
    pub fn start(app: AppHandle, folder: PathBuf, known: Known, unsent: bool) -> Self {
        let here = known.here.clone().unwrap_or_default();
        let (requests, received) = channel();
        let shown = Shown { name: known.name.clone(), plugins: known.plugins.clone(), here, ..Default::default() };
        let shown = Arc::new(Mutex::new(shown));
        let worker = Worker {
            app,
            store: Store::new(folder.join("plugins")),
            file: folder.join("account.json"),
            site: Site::new(key::read().unwrap_or_default()),
            now: shown.lock().unwrap().clone(),
            shown: shown.clone(),
            unsent: unsent.then(Instant::now),
            sent: 0,
            next: Instant::now(),
            agreed: HashSet::new(),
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
    /// `board_edits` when the website last had the same board. Hearing about an edit can take longer than the next sync.
    sent: u64,
    /// When to ask the website again.
    next: Instant,
    /// Plugins the user has said yes to, until they're here.
    agreed: HashSet<String>,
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
                Ok(Request::Install(id)) if logged_in => self.act(id.clone(), |it| {
                    it.site.install(&id)?;
                    it.now.plugins = it.site.everything()?.plugins;
                    it.agreed.extend(along(&[id], &it.now.plugins, false));
                    Ok(())
                }),
                Ok(Request::Remove(id)) if logged_in => self.act(id.clone(), |it| it.site.remove(&id)),
                Ok(Request::Update(id)) if logged_in => self.act(id.clone(), |it| {
                    let ids = if id.is_empty() { it.now.updates.clone() } else { vec![id] };
                    it.agreed.extend(along(&ids, &it.now.plugins, true));
                    Ok(())
                }),
                Ok(Request::Answer(yes)) if logged_in => {
                    let waiting = std::mem::take(&mut self.now.waiting);
                    self.act(waiting.first().cloned().unwrap_or_default(), |it| {
                        if yes {
                            it.agreed.extend(along(&waiting, &it.now.plugins, false));
                            return Ok(());
                        }
                        waiting.iter().try_for_each(|id| it.site.remove(id))
                    });
                }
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
                self.sent = self.app.state::<Voice>().board_edits.load(Relaxed);
                let done = self.sync();
                self.report(done, true);
                show_window(&self.app);
            }
            Ok(None) => {}
            Err(Problem::LoggedOut) => self.now.error = Some("offline".into()),
            Err(problem) => self.report(Err(problem), true),
        }
    }

    fn act(&mut self, id: String, action: impl FnOnce(&mut Self) -> Result<(), Problem>) {
        self.now.busy = Some(id.clone());
        self.now.error = None;
        self.tell();
        let done = action(self).and_then(|()| self.sync());
        self.now.busy = None;
        self.report(done, true);
    }

    /// Sends what changed here, then takes over everything the website has.
    fn sync(&mut self) -> Result<(), Problem> {
        self.next = Instant::now() + if self.app.state::<Voice>().visible.load(Relaxed) { SOON } else { LATER };
        let voice = self.app.state::<Voice>();
        // Changes made from here on aren't in what's sent now, so they mustn't be replaced by the answer.
        let edits = voice.board_edits.load(Relaxed);
        if self.unsent.is_some() || edits != self.sent {
            let board: Vec<_> = voice.now().settings.board.iter().map(|p| json!({ "id": p.id, "enabled": p.on, "onBoard": p.on_board, "settings": p.knobs })).collect();
            self.site.save(json!({ "board": board }))?;
            self.unsent = None;
            self.sent = edits;
        }
        let everything = self.site.everything()?;

        let mut plan = plan(&everything.plugins, &self.now.here, &self.agreed);
        let mut damaged = None;
        for version in &plan.here {
            for (sha256, part) in [(&version.sha256, "code"), (&version.pages, "pages")] {
                let Some(sha256) = sha256.as_ref().filter(|sha256| !self.store.has(sha256)) else { continue };
                let file = self.site.download(&format!("/plugins/{}?part={part}", version.id()))?;
                // The website can be a minute behind with either one. The next time they match again.
                if let Err(problem) = self.store.save(sha256, &file) {
                    damaged = Some(Problem::Refused(problem.to_string()));
                }
            }
        }
        // Until the new version is complete, the old one stays.
        let old = std::mem::take(&mut self.now.here);
        plan.here = plan.here.into_iter().filter_map(|new| {
            if self.store.can_run(&new) { Some(new) } else { old.iter().find(|v| v.id() == new.id()).cloned() }
        }).collect();

        let report: Vec<_> = plan.here.iter().filter(|here| {
            let known = everything.plugins.iter().find(|p| p.id() == here.id());
            let news = known.is_some_and(|p| !p.on_pc || p.version.is_none() || p.update_requested && here.number() == p.newest.number());
            news || !old.iter().any(|v| v.id() == here.id() && v.number() == here.number())
        }).map(|here| json!({ "id": here.id(), "version": here.number() })).collect();
        self.agreed.retain(|id| !plan.here.iter().any(|v| v.id() == id && everything.plugins.iter().any(|p| p.newest == *v)));

        self.now.name = Some(everything.user.name);
        self.now.plugins = everything.plugins;
        (self.now.here, self.now.waiting, self.now.updates) = (plan.here, plan.waiting, plan.updates);
        self.remember();
        let (pedals, pages) = self.store.load(&self.now.here);
        self.app.state::<Served>().set(pages);
        // The window first needs to know the plugins, then where they are.
        self.tell();
        let sounds = has_sounds(&self.now.here);
        voice.send(Command::Plugins { plugins: pedals, sounds, board: board(&self.now.plugins, &self.now.here), edits });
        self.store.clean(&self.now.here);
        if !report.is_empty() {
            self.site.save(json!({ "installed": report }))?;
        }
        if sounds {
            self.look_for_sounds()?;
        }
        damaged.map_or(Ok(()), Err)
    }

    /// Tells the window which sounds were uploaded on the website, because it's the one that can read every format.
    fn look_for_sounds(&self) -> Result<(), Problem> {
        let mut uploaded = self.site.sounds()?;
        let ids: Vec<_> = uploaded.iter().map(|s| s.id.clone()).collect();
        let new = self.app.state::<Sounds>().new_from_website(&ids);
        uploaded.retain(|s| new.contains(&s.id));
        if !uploaded.is_empty() {
            let _ = self.app.emit("uploaded", uploaded);
        }
        Ok(())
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
        self.agreed.clear();
        self.now = Shown::default();
        self.remember();
        self.store.clean(&[]);
        let voice = self.app.state::<Voice>();
        self.app.state::<Served>().set(Vec::new());
        voice.send(Command::Plugins { plugins: Vec::new(), sounds: false, board: Vec::new(), edits: voice.board_edits.load(Relaxed) });
    }

    fn remember(&self) {
        let known = Known { name: self.now.name.clone(), plugins: self.now.plugins.clone(), here: Some(self.now.here.clone()) };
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
