//! Keeps the voice running, on a thread of its own. Everything else sends it commands.

use std::{
    collections::HashMap,
    error::Error,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use cable::{Cable, Switched};
use engine::{Chain, Chains, Controls, How, Live, Pick, Running, Sound, Switches};
use listen::Listening;
use plugin_host::Host;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;

use crate::{
    account::{Account, Request},
    hotkeys::{self, Hotkeys, Wanted},
    overlay,
    plugins::Plugin,
    settings::{BoardPedal, SOURCES, Settings, Source},
    sounds::Sounds,
    tray,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const FRAME: Duration = Duration::from_millis(33);
const RETRY: Duration = Duration::from_secs(3);
/// How many bytes of sounds stay in memory.
const MAX_LOADED: usize = 200 << 20;

pub enum Command {
    Change(Box<dyn FnOnce(&mut Settings) + Send>),
    /// What the account has. The board is only used if the user hasn't changed it since `edits`.
    Plugins {
        plugins: Vec<Plugin>,
        /// Whether any of them plays sounds, so the user has to hear them.
        sounds: bool,
        board: Vec<BoardPedal>,
        edits: u64,
    },
    /// One of the app's own hotkeys went down or up.
    Hotkey(String, bool),
    /// Beeps instead of the voice, or stops doing it.
    Bleep(bool),
    /// Plays one of the user's sounds.
    Play(String, How),
    /// Pauses one, or goes on.
    Pause(String),
    /// Stops one, or all.
    Stop(Option<String>),
    /// Forgets what a sound was like, because it's gone.
    Forget(String),
    /// Lets the others hear a program, or stops that.
    Share(Option<(Sharing, Listening)>),
    HowToShare(HowToShare),
    /// Installs the microphone.
    Setup,
    Quit,
}

#[derive(Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Whether the Stompbox microphone is.
    pub installed: bool,
    pub installing: bool,
    pub running: bool,
    pub error: Option<String>,
    /// Pedals that crashed, like "mic/robot".
    pub broken: Vec<String>,
    /// Whether it beeps instead of the voice.
    pub bleep: bool,
}

/// A program the others hear.
#[derive(Clone, PartialEq, Serialize)]
pub struct Sharing {
    /// Of its window, or 0 for everything.
    pub id: isize,
    pub title: String,
    pub program: String,
    #[serde(flatten)]
    pub how: HowToShare,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HowToShare {
    /// In percent.
    pub volume: u32,
    pub paused: bool,
    /// Nobody hears the user meanwhile.
    pub mute_voice: bool,
}

/// What the window needs to know.
#[derive(Clone, Serialize)]
pub struct Now {
    pub settings: Settings,
    pub status: Status,
    pub sharing: Option<Sharing>,
}

pub struct Voice {
    commands: Sender<Command>,
    thread: Mutex<Option<JoinHandle<()>>>,
    now: Arc<Mutex<Now>>,
    /// Set it with the window. Nobody needs the levels when it's hidden.
    pub visible: Arc<AtomicBool>,
    /// How many times the user has changed the board here.
    pub board_edits: Arc<AtomicU64>,
}

impl Voice {
    pub fn start(app: AppHandle, file: PathBuf, plugins: Vec<Plugin>, sounds: bool) -> Self {
        let mut settings = Settings::load(&file).checked(&plugins);
        settings.autostart = app.autolaunch().is_enabled().unwrap_or(false);
        let now = Arc::new(Mutex::new(Now { settings: settings.clone(), status: Status::default(), sharing: None }));
        let visible = Arc::new(AtomicBool::new(false));
        let board_edits = Arc::new(AtomicU64::new(0));
        let (commands, received) = channel();
        let thread = {
            let (now, visible, board_edits) = (now.clone(), visible.clone(), board_edits.clone());
            thread::spawn(move || {
                let host = Host::new().expect("the sandbox always starts on a PC that can run the app");
                let worker = Worker {
                    app,
                    file,
                    plugins,
                    sounds,
                    loaded: HashMap::new(),
                    playing: Vec::new(),
                    shared: None,
                    settings,
                    now,
                    visible,
                    board_edits,
                    host,
                    controls: Default::default(),
                    switches: Arc::default(),
                    cable: None,
                    rate: 0,
                    running: None,
                    switched: None,
                    status: Status::default(),
                    retry: None,
                    looked: Instant::now(),
                    unsaved: None,
                    held: HashMap::new(),
                };
                worker.run(&received);
            })
        };
        Self { commands, thread: Mutex::new(Some(thread)), now, visible, board_edits }
    }

    pub fn send(&self, command: Command) {
        // Only fails while the app is closing.
        let _ = self.commands.send(command);
    }

    pub fn change(&self, change: impl FnOnce(&mut Settings) + Send + 'static) {
        self.send(Command::Change(Box::new(change)));
    }

    pub fn now(&self) -> Now {
        self.now.lock().unwrap().clone()
    }

    /// Waits until the settings are saved and the user's own microphone is back.
    pub fn quit(&self) {
        self.send(Command::Quit);
        if let Some(thread) = self.thread.lock().unwrap().take() {
            let _ = thread.join();
        }
    }
}

/// What the window shows as blocks and cables, and can change without it.
fn boards(settings: &Settings) -> Value {
    let Settings { board, sounds_board, programs_board, loose, .. } = settings;
    json!({ "board": board, "soundsBoard": sounds_board, "programsBoard": programs_board, "loose": loose })
}

/// The source in hotkeys like "random" and "random:sounds".
fn source_after(name: &str, what: &str) -> Option<Source> {
    let source = what.strip_prefix(name)?;
    if source.is_empty() { Some(Source::Mic) } else { serde_json::from_value(source.strip_prefix(':')?.into()).ok() }
}

struct Worker {
    app: AppHandle,
    file: PathBuf,
    plugins: Vec<Plugin>,
    sounds: bool,
    /// Sounds that were played before.
    loaded: HashMap<String, Arc<Sound>>,
    playing: Vec<String>,
    shared: Option<(Sharing, Listening)>,
    settings: Settings,
    now: Arc<Mutex<Now>>,
    visible: Arc<AtomicBool>,
    board_edits: Arc<AtomicU64>,
    host: Host,
    /// One for each pedal on the boards.
    controls: [Vec<Arc<Controls>>; engine::SOURCES],
    switches: Arc<Switches>,
    cable: Option<Cable>,
    rate: u32,
    running: Option<Running>,
    switched: Option<Switched>,
    status: Status,
    retry: Option<Instant>,
    /// When it last looked for the headphones.
    looked: Instant,
    unsaved: Option<Instant>,
    /// The voices from before a key was held, by what it does.
    held: HashMap<String, Settings>,
}

impl Worker {
    fn run(mut self, commands: &Receiver<Command>) {
        self.set_hotkeys();
        self.set_switches();
        if self.settings.overlay {
            overlay::show(&self.app, Some(self.settings.corner));
        }
        if let Err(problem) = self.find_cable() {
            self.status.error = Some(problem.to_string());
        }
        self.start();
        let mut frame = Instant::now();
        loop {
            match commands.recv_timeout(frame.saturating_duration_since(Instant::now())) {
                Ok(Command::Change(change)) => self.edit(change),
                Ok(Command::Hotkey(what, down)) => self.hotkey(&what, down),
                Ok(Command::Bleep(on)) => self.bleep(on),
                Ok(Command::Plugins { plugins, sounds, board, edits }) => {
                    let had = std::mem::replace(&mut self.sounds, sounds);
                    self.take_over(plugins, board, edits);
                    if had != sounds {
                        self.start();
                    }
                }
                Ok(Command::Play(id, how)) => self.play(&id, how),
                Ok(Command::Pause(id)) => {
                    if let Some(running) = &mut self.running {
                        running.player.pause(&id);
                    }
                }
                Ok(Command::Stop(id)) => {
                    if let Some(running) = &mut self.running {
                        running.player.stop(id.as_deref());
                    }
                }
                Ok(Command::Forget(id)) => drop(self.loaded.remove(&id)),
                Ok(Command::Share(shared)) => {
                    self.shared = shared;
                    self.set_switches();
                }
                Ok(Command::HowToShare(how)) => {
                    if let Some((sharing, _)) = &mut self.shared {
                        sharing.how = how;
                    }
                    self.set_switches();
                }
                Ok(Command::Setup) => self.setup(),
                Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    frame = Instant::now() + if self.visible.load(Relaxed) { FRAME } else { FRAME * 10 };
                    self.watch();
                }
            }
            self.tell();
        }
        self.save();
    }

    /// Something the user changed here.
    fn edit(&mut self, change: impl FnOnce(&mut Settings)) {
        let mut new = self.settings.clone();
        change(&mut new);
        let board = self.settings.board.clone();
        self.change(new, false);
        if self.settings.board != board {
            self.board_edits.fetch_add(1, Relaxed);
            self.app.state::<Account>().send(Request::BoardChanged);
        }
    }

    fn set_hotkeys(&self) {
        let wanted: Vec<_> = self.settings.hotkeys.iter().map(|(id, keys)| Wanted { id: id.clone(), keys: keys.clone() }).collect();
        self.app.state::<Hotkeys>().set(hotkeys::APP, &wanted);
    }

    fn hotkey(&mut self, what: &str, down: bool) {
        let what = match (what, down) {
            ("bleep", _) => return self.bleep(down),
            ("stop", true) => {
                if let Some(running) = &mut self.running {
                    running.player.stop(None);
                }
                self.shared = None;
                return self.set_switches();
            }
            // Only for the microphone, or for "clean:sounds" and the like.
            (_, true) if let Some(source) = source_after("clean", what) => return self.choose(|settings| settings.clear(source)),
            (_, true) if let Some(source) = source_after("random", what) => {
                let number = getrandom::u32().unwrap_or_default();
                return self.choose(|settings| _ = settings.random(source, number));
            }
            // Choosing a voice can take others away, so toggling it again isn't enough to go back.
            (_, true) if what.starts_with("hold:pedal:") => {
                self.held.insert(what.to_owned(), self.settings.clone());
                &what["hold:".len()..]
            }
            (_, false) if let Some(before) = self.held.remove(what) => {
                return self.choose(|settings| {
                    for source in SOURCES {
                        for pedal in settings.board_mut(source) {
                            if let Some(old) = before.board_of(source).iter().find(|old| old.id == pedal.id) {
                                (pedal.on, pedal.on_board) = (old.on, old.on_board);
                            }
                        }
                    }
                    settings.loose = before.loose;
                });
            }
            // Changes it back when the key goes up. So someone who's muted can talk while they hold it.
            (_, _) if let Some(what) = what.strip_prefix("hold:") => what,
            (_, true) => what,
            (_, false) => return,
        };
        self.choose(|settings| _ = settings.toggle(what));
    }

    /// The window doesn't expect the board to change by itself.
    fn choose(&mut self, change: impl FnOnce(&mut Settings)) {
        let before = boards(&self.settings);
        self.edit(change);
        self.tell_boards(&before);
    }

    fn tell_boards(&self, before: &Value) {
        let now = boards(&self.settings);
        if now != *before {
            let _ = self.app.emit("boards", now);
        }
    }

    fn bleep(&mut self, on: bool) {
        self.status.bleep = on;
        self.switches.bleep.store(on, Relaxed);
    }

    /// Everything that can change while it plays.
    fn set_switches(&self) {
        let (switches, settings) = (&self.switches, &self.settings);
        switches.effects.store(settings.effects, Relaxed);
        switches.muted.store(settings.muted, Relaxed);
        switches.monitor.store(settings.monitor, Relaxed);
        switches.hear_sounds.store(settings.hear_sounds, Relaxed);
        let part = |percent: u32| percent as f32 / 100.0;
        switches.mic.set(part(settings.volumes.mic));
        switches.voice.set(part(settings.volumes.voice));
        switches.sounds.set(part(settings.volumes.sounds));
        switches.headphones.set(part(settings.volumes.headphones));
        switches.out.set(part(settings.volumes.out));
        switches.gate.set(settings.gate_level());
        switches.clean.set(part(settings.clean));
        for source in SOURCES {
            switches.cut[source as usize].store(settings.cut.contains(&source), Relaxed);
        }
        let how = self.shared.as_ref().map(|(sharing, _)| sharing.how).filter(|how| !how.paused);
        switches.shared.set(how.map_or(0.0, |how| part(how.volume.min(100))));
        switches.shared_alone.store(how.is_some_and(|how| how.mute_voice), Relaxed);
    }

    fn play(&mut self, id: &str, how: How) {
        if !self.loaded.contains_key(id) {
            match self.app.state::<Sounds>().load(id) {
                Ok(sound) => {
                    let size = |sound: &Sound| sound.samples.len() * 4;
                    if self.loaded.values().map(|s| size(s)).sum::<usize>() + size(&sound) > MAX_LOADED {
                        self.loaded.clear();
                    }
                    self.loaded.insert(id.to_owned(), Arc::new(sound));
                }
                Err(problem) => return eprintln!("Can't play {id}: {problem}"),
            }
        }
        if let (Some(running), Some(sound)) = (&mut self.running, self.loaded.get(id)) {
            let how = How { volume: how.volume.clamp(0.0, 1.0), pitch: how.pitch.clamp(-24.0, 24.0), ..how };
            running.player.play(id, sound.clone(), how);
            // At once, because pressing it again can mean something else.
            self.tell_playing();
        }
    }

    fn find_cable(&mut self) -> Result<()> {
        cable::restore()?;
        // Only when it's there, because otherwise this asks the user for permission.
        if cable::find()?.is_some() {
            self.cable = Some(cable::install()?);
        }
        Ok(())
    }

    fn setup(&mut self) {
        self.status.installing = true;
        self.status.error = None;
        self.tell();
        match cable::install() {
            Ok(cable) => {
                self.cable = Some(cable);
                self.start();
            }
            Err(problem) => self.status.error = Some(problem.to_string()),
        }
        self.status.installing = false;
    }

    /// Starts listening, or starts again with other devices.
    fn start(&mut self) {
        self.running = None;
        self.retry = None;
        if self.cable.is_none() {
            return;
        }
        self.status.error = match self.try_start() {
            Ok(()) => None,
            Err(problem) => {
                // The microphone may be unplugged, or in use. It could be back any moment.
                self.retry = Some(Instant::now() + RETRY);
                Some(problem.to_string())
            }
        };
        self.stand_in();
    }

    fn try_start(&mut self) -> Result<()> {
        let cable = self.cable.as_ref().ok_or("the Stompbox microphone isn't installed")?;
        let usual = || cable::usual_mics().map(|[mic, ..]| mic);
        let mic = match &self.settings.mic {
            Some(mic) => mic.clone(),
            None => usual()?.ok_or("Windows has no default microphone")?,
        };
        if mic == cable.mic {
            return Err("Stompbox can't listen to its own microphone".into());
        }
        let live = Live::new(Pick::Id(&mic), Pick::Id(&cable.speaker))?.hidden();
        self.rate = live.sample_rate();
        let mut chains = Chains::default();
        for source in SOURCES {
            chains[source as usize] = self.chain(source)?;
        }
        let headphones = self.settings.headphones.as_deref().map_or(Pick::Default, Pick::Id);
        let ears = (self.settings.monitor || self.sounds).then_some(headphones);
        self.running = Some(live.start(chains, self.switches.clone(), ears)?);
        Ok(())
    }

    /// Makes Stompbox the default microphone, or stops being it.
    fn stand_in(&mut self) {
        if !self.settings.default_mic {
            self.switched = None;
        } else if let (None, Some(_), Some(cable)) = (&self.switched, &self.running, &self.cable) {
            match Switched::to(cable) {
                Ok(switched) => self.switched = Some(switched),
                Err(problem) => self.status.error = Some(problem.to_string()),
            }
        }
    }

    /// The pedals on the board, freshly loaded.
    fn chain(&mut self, source: Source) -> Result<Chain> {
        let mut chain = Chain::default();
        let all = &mut self.controls[source as usize];
        all.clear();
        for item in self.settings.chain(source) {
            let plugin = self.plugins.iter().find(|p| p.manifest.id == item.id).ok_or("a plugin is missing")?;
            let controls = Controls::new(&item.knob_values(&plugin.manifest));
            controls.set_on(item.on);
            chain.add(self.host.load(&plugin.code, self.rate as f32)?, controls.clone());
            all.push(controls);
        }
        Ok(chain)
    }

    fn turn_knobs(&self) {
        let all = SOURCES.into_iter().flat_map(|source| self.settings.chain(source).zip(&self.controls[source as usize]));
        for (item, controls) in all {
            controls.set_on(item.on);
            let plugin = self.plugins.iter().find(|p| p.manifest.id == item.id);
            for (i, value) in plugin.map(|p| item.knob_values(&p.manifest)).into_iter().flatten().enumerate() {
                controls.set_knob(i, value);
            }
        }
    }

    fn take_over(&mut self, plugins: Vec<Plugin>, board: Vec<BoardPedal>, edits: u64) {
        let hashes = |plugins: &[Plugin]| plugins.iter().map(|p| p.sha256.clone()).collect::<Vec<_>>();
        let updated = hashes(&self.plugins) != hashes(&plugins);
        self.plugins = plugins;
        let mut new = self.settings.clone();
        if self.board_edits.load(Relaxed) == edits {
            new.board = board;
        }
        let (old, before) = (self.settings.board.clone(), boards(&self.settings));
        // A new one waits until it's chosen, or it would come on top of the voice they have.
        let is_new = |id: &str| !old.is_empty() && !old.iter().any(|p| p.id == id);
        let mut waiting = false;
        for pedal in new.board.iter_mut().filter(|p| new.one_voice && (p.on || p.on_board) && is_new(&p.id)) {
            (pedal.on, pedal.on_board, waiting) = (false, false, true);
        }
        self.change(new, updated);
        self.tell_boards(&before);
        if waiting {
            self.board_edits.fetch_add(1, Relaxed);
            self.app.state::<Account>().send(Request::BoardChanged);
        }
    }

    /// `reload` is for when the plugins themselves are different.
    fn change(&mut self, new: Settings, reload: bool) {
        let new = new.checked(&self.plugins);
        if new == self.settings && !reload {
            return;
        }
        let old = std::mem::replace(&mut self.settings, new);
        self.unsaved = Some(Instant::now());
        self.set_switches();

        // Those of a source that has the same ones go on as they are.
        let different = |source: &Source| {
            let (before, now) = (old.chain(*source), self.settings.chain(*source));
            let same = !reload && before.map(|p| &p.id).eq(now.map(|p| &p.id));
            // Switching a crashed one on again gives it another chance.
            let mut both = old.chain(*source).zip(self.settings.chain(*source)).zip(&self.controls[*source as usize]);
            !same || both.any(|((old, new), c)| !old.on && new.on && c.broken())
        };
        let different: Vec<_> = SOURCES.into_iter().filter(different).collect();
        if old.mic != self.settings.mic || old.headphones != self.settings.headphones || (old.monitor != self.settings.monitor && !self.sounds) {
            self.start();
        } else if self.running.is_some() {
            for source in different {
                let replaced = self.chain(source).map(|chain| self.running.as_mut().is_some_and(|r| r.replace(source as usize, chain).is_ok()));
                match replaced {
                    Ok(true) => {}
                    Ok(false) => {
                        self.start();
                        break;
                    }
                    Err(problem) => self.status.error = Some(problem.to_string()),
                }
            }
            self.turn_knobs();
        }
        if old.hotkeys != self.settings.hotkeys {
            self.set_hotkeys();
        }
        if (old.overlay, old.corner) != (self.settings.overlay, self.settings.corner) {
            overlay::show(&self.app, self.settings.overlay.then_some(self.settings.corner));
        }
        if old.default_mic != self.settings.default_mic {
            self.stand_in();
        }
        if old.autostart != self.settings.autostart {
            let autostart = self.app.autolaunch();
            if let Err(problem) = if self.settings.autostart { autostart.enable() } else { autostart.disable() } {
                self.settings.autostart = old.autostart;
                self.status.error = Some(problem.to_string());
            }
        }
    }

    /// Sends the window what the voice sounds like, and notices when something went wrong.
    fn watch(&mut self) {
        if let Some(running) = &mut self.running {
            // Shorter numbers, because they're sent as text.
            let round = |x: f32| (x * 1000.0).round() / 1000.0;
            let levels: Vec<_> = running.levels().map(|l| [l.before, l.after, l.voice, l.sounds, l.headphones, l.shared].map(round)).collect();
            if self.visible.load(Relaxed) && !levels.is_empty() {
                let _ = self.app.emit("levels", levels);
            }
            if running.lost() {
                self.start();
            }
        }
        self.tell_playing();
        if let Some((_, listening)) = &self.shared {
            if listening.over() {
                self.shared = None;
                self.set_switches();
            } else if let Some(running) = &mut self.running {
                listening.taps().for_each(|tap| running.sharer.add(tap));
            }
        }
        // The headphones they chose may be back.
        if let (Some(id), Some(running)) = (&self.settings.headphones, &self.running)
            && !running.hears
            && (self.settings.monitor || self.sounds)
            && self.looked.elapsed() > RETRY
        {
            self.looked = Instant::now();
            if engine::outputs().is_ok_and(|all| all.iter().any(|(other, _)| other == id)) {
                self.start();
            }
        }
        if self.retry.is_some_and(|at| Instant::now() >= at) {
            self.start();
        }
        if self.unsaved.is_some_and(|since| since.elapsed() > Duration::from_millis(500)) {
            self.save();
        }
    }

    fn tell_playing(&mut self) {
        let playing = self.running.as_mut().map(|r| r.player.playing()).unwrap_or_default();
        if playing != self.playing {
            let _ = self.app.emit("playing", &playing);
            self.playing = playing;
        }
    }

    fn save(&mut self) {
        if self.unsaved.take().is_some()
            && let Err(problem) = self.settings.save(&self.file)
        {
            self.status.error = Some(problem.to_string());
        }
    }

    /// Passes on what changed since the last time.
    fn tell(&mut self) {
        self.status.installed = self.cable.is_some();
        self.status.running = self.running.is_some();
        let broken = |source: Source| {
            let all = self.settings.chain(source).zip(&self.controls[source as usize]);
            all.filter(|(_, c)| c.broken()).map(move |(p, _)| source.key(&p.id))
        };
        self.status.broken = SOURCES.into_iter().flat_map(broken).collect();

        let mut now = self.now.lock().unwrap();
        if now.status != self.status {
            now.status = self.status.clone();
            let _ = self.app.emit("status", &now.status);
        }
        if now.settings != self.settings {
            now.settings = self.settings.clone();
            let _ = self.app.emit("settings", &now.settings);
            tray::show(&self.app, &now.settings);
        }
        let sharing = self.shared.as_ref().map(|(sharing, _)| sharing);
        if now.sharing.as_ref() != sharing {
            now.sharing = sharing.cloned();
            let _ = self.app.emit("sharing", &now.sharing);
        }
    }
}
