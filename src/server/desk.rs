//! The solves in a folder, and the work on them: one thread carries out one job after the other,
//! while anybody may look at any solve, including the one that is running.

use super::hands::Hands;
use crate::accuracy::Checker;
use crate::config::Config;
use crate::solve::{Kind, Limits, Progress, Solution, Solver};
use crate::store::{EXTENSION, Header};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// How long the solver works before it looks up.
const SLICE: Duration = Duration::from_millis(500);
/// Pause before a finished solve that could not be stored is tried again.
const RETRY: Duration = Duration::from_secs(5);
/// Solves that are kept in memory besides the one that is worked on, and how large their tables
/// may be together.
const KEPT: usize = 3;
const KEPT_BYTES: usize = 1 << 30;
/// How long a new solve waits for memory that somebody still looks at.
const PATIENCE: Duration = Duration::from_secs(12);

#[derive(Clone, Debug)]
pub enum Task {
    /// Start a new solve. With `compact` only its strategies are kept once it has finished; if
    /// it is stopped before, everything is, so that it can go on.
    New { compact: bool, then: Vec<Next> },
    /// Go on with a stored one, for some more seconds, until it reaches a target or until it has
    /// done a number of steps in all.
    Continue { seconds: Option<f64>, target: Option<f64>, steps: Option<u64> },
    /// Find out what the players could gain by deviating.
    Test { seconds: f64 },
}

/// What to do after a solve about a hand that was played: solve the next street, on the board
/// that came and with the ranges that were found.
#[derive(Clone, Debug)]
pub struct Next {
    pub name: String,
    /// Everything but the spot itself.
    pub settings: Config,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Queued,
    Preparing,
    Solving,
    Testing,
    Saving,
}

/// How a job is going.
#[derive(Clone, Debug, Serialize)]
pub struct Live {
    pub phase: Phase,
    /// Latest message about a slow step or an automatic choice.
    pub note: String,
    pub seconds: f64,
    pub steps: u64,
    /// Steps per second at the moment.
    pub rate: f64,
    /// Seconds at which the solve ends, unless something else ends it.
    pub time_limit: Option<f64>,
    pub step_limit: Option<u64>,
    /// Exploitability in percent of the pot at which it ends.
    pub target: Option<f64>,
    pub exploitability: Option<f64>,
    /// Seconds at which the target will probably be reached (sampling engine).
    pub expected_end: Option<f64>,
    pub engine: Option<Kind>,
    pub nodes: Option<u64>,
    pub table_bytes: Option<u64>,
    #[serde(skip)]
    pub history: Vec<Progress>,
}

pub struct Job {
    pub name: String,
    pub config: Config,
    pub task: Task,
    /// How often somebody asked to stop: once to stop working, twice not to store it either.
    stops: AtomicUsize,
    live: Mutex<Live>,
}

impl Job {
    fn new(name: &str, config: Config, task: Task) -> Arc<Job> {
        let live = Live {
            phase: Phase::Queued,
            note: String::new(),
            seconds: 0.0,
            steps: 0,
            rate: 0.0,
            time_limit: None,
            step_limit: None,
            target: None,
            exploitability: None,
            expected_end: None,
            engine: None,
            nodes: None,
            table_bytes: None,
            history: Vec::new(),
        };
        Arc::new(Job { name: name.into(), config, task, stops: AtomicUsize::new(0), live: Mutex::new(live) })
    }

    pub fn live(&self) -> Live {
        lock(&self.live).clone()
    }

    fn stops(&self) -> usize {
        self.stops.load(Ordering::Relaxed)
    }

    fn stopped(&self) -> bool {
        self.stops() > 0
    }

    pub fn is_about_a_hand(&self) -> bool {
        is_about_a_hand(&self.config)
    }

    fn enter(&self, phase: Phase) {
        let mut live = lock(&self.live);
        (live.phase, live.rate) = (phase, 0.0);
    }

    fn note(&self, text: &str) {
        lock(&self.live).note = text.into();
    }

    fn update(&self, s: &Solution) {
        let mut live = lock(&self.live);
        let (seconds, steps) = (s.seconds - live.seconds, s.steps().saturating_sub(live.steps));
        // Slices are cut short when somebody wants to look at the solve, so average over a few.
        if live.steps > 0 && seconds > 0.0 && steps > 0 {
            let now = steps as f64 / seconds;
            let share = (seconds / 2.0).min(1.0);
            live.rate = if live.rate > 0.0 { live.rate + (now - live.rate) * share } else { now };
        }
        let Limits { target, steps, seconds } = s.limits;
        live.seconds = s.seconds;
        live.steps = s.steps();
        live.time_limit = seconds.is_finite().then_some(seconds);
        live.step_limit = (steps < u64::MAX).then_some(steps);
        live.target = (target > 0.0 || !matches!(s.solver, Solver::Sampling(_))).then_some(target);
        live.expected_end = s.expected_end();
        live.exploitability = s.history.iter().rev().find_map(|p| p.exploitability);
        live.engine = Some(s.kind());
        live.nodes = Some(s.tree.nodes.len() as u64);
        // Looking for the target takes a third table, see accuracy::Checker.
        let looks = target > 0.0 && matches!(s.solver, Solver::Sampling(_));
        live.table_bytes = Some(s.table_bytes() as u64 / 2 * if looks { 3 } else { 2 });
        live.history.clone_from(&s.history);
    }
}

/// Tells whether a file is still the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    modified: SystemTime,
    len: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Stamp> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Stamp { modified: meta.modified().ok()?, len: meta.len() })
    }
}

/// A solve in memory.
pub struct Open {
    name: String,
    bytes: usize,
    /// The file it was read from or written to.
    stamp: Mutex<Option<Stamp>>,
    solution: RwLock<Solution>,
    /// Requests that would like to look at it. The solver lets them go first.
    waiting: AtomicUsize,
}

impl Open {
    pub fn read(&self) -> Result<RwLockReadGuard<'_, Solution>, String> {
        self.waiting.fetch_add(1, Ordering::Relaxed);
        let guard = self.solution.read();
        self.waiting.fetch_sub(1, Ordering::Relaxed);
        guard.map_err(|_| "the solver failed while it was working on this solve".into())
    }

    fn write(&self) -> Result<RwLockWriteGuard<'_, Solution>, String> {
        while self.wanted() {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.solution.write().map_err(|_| "the solver failed while it was working on this solve".into())
    }

    fn wanted(&self) -> bool {
        self.waiting.load(Ordering::Relaxed) > 0
    }
}

/// A job that did not work out.
#[derive(Clone, Debug)]
pub struct Failure {
    pub config: Config,
    pub message: String,
}

#[derive(Default)]
struct State {
    /// The first job is being worked on.
    queue: VecDeque<Arc<Job>>,
    /// The solve that was used last comes last.
    open: Vec<Arc<Open>>,
    failures: BTreeMap<String, Failure>,
    headers: BTreeMap<String, (Stamp, Result<Arc<Header>, String>)>,
    closing: bool,
}

pub struct Desk {
    pub folder: PathBuf,
    state: Mutex<State>,
    wake: Condvar,
    /// Held while a solve is read from disk, so that nobody else reads it as well.
    loading: Mutex<()>,
    log: Box<dyn Fn(&str) + Send + Sync>,
    /// Files with hands that were played.
    pub hands: Hands,
    worker: Mutex<Option<JoinHandle<()>>>,
}

/// Why something cannot be done.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// There is no such solve.
    Unknown(String),
    /// Something is in the way right now.
    Conflict(String),
    Invalid(String),
}

impl Refusal {
    pub fn text(self) -> String {
        match self {
            Refusal::Unknown(m) | Refusal::Conflict(m) | Refusal::Invalid(m) => m,
        }
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // What the mutexes guard is changed in one go, so it is sound even after a panic.
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// A solve that is stored, being worked on, or both.
pub struct Found {
    pub name: String,
    pub header: Option<Arc<Header>>,
    pub size: u64,
    pub job: Option<Arc<Job>>,
    pub failure: Option<Failure>,
    /// Why the file cannot be read.
    pub damage: Option<String>,
}

/// Whether a solve judges a hand from a list of those that were played.
fn is_about_a_hand(config: &Config) -> bool {
    config.played.as_ref().is_some_and(|p| !p.id.is_empty())
}

impl Found {
    pub fn is_about_a_hand(&self) -> bool {
        self.config().is_some_and(is_about_a_hand)
    }

    pub fn config(&self) -> Option<&Config> {
        let stored = self.header.as_ref().map(|h| &h.config);
        stored.or(self.job.as_ref().map(|j| &j.config)).or(self.failure.as_ref().map(|f| &f.config))
    }
}

impl Desk {
    pub fn new(folder: &Path, log: impl Fn(&str) + Send + Sync + 'static) -> Result<Arc<Desk>, String> {
        std::fs::create_dir_all(folder).map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
        let folder = folder.canonicalize().map_err(|e| format!("cannot open {}: {e}", folder.display()))?;
        let desk = Arc::new(Desk {
            folder,
            state: Mutex::default(),
            wake: Condvar::new(),
            loading: Mutex::new(()),
            log: Box::new(log),
            hands: Hands::default(),
            worker: Mutex::new(None),
        });
        let worker = desk.clone();
        let handle = std::thread::Builder::new().name("solver".into()).spawn(move || worker.work());
        *lock(&desk.worker) = Some(handle.map_err(|e| e.to_string())?);
        Ok(desk)
    }

    /// File of a solve. Names cannot leave the folder.
    fn path(&self, name: &str) -> Result<PathBuf, Refusal> {
        let odd = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
        let fine = !name.is_empty() && name.len() <= 120 && !name.contains(odd) && !name.starts_with('.') && name.trim() == name;
        if !fine {
            let rule = "a name has 1 to 120 characters, does not start with a dot and has none of / \\ : * ? \" < > |";
            return Err(Refusal::Invalid(rule.into()));
        }
        Ok(self.folder.join(format!("{name}.{EXTENSION}")))
    }

    pub fn jobs(&self) -> Vec<Arc<Job>> {
        lock(&self.state).queue.iter().cloned().collect()
    }

    fn job(&self, name: &str) -> Option<Arc<Job>> {
        lock(&self.state).queue.iter().find(|j| j.name == name).cloned()
    }

    /// Header of a file, read again only if the file has changed.
    fn header(&self, name: &str) -> Result<Option<(Stamp, Arc<Header>)>, String> {
        let path = self.path(name).map_err(|_| "strange name")?;
        let Some(stamp) = Stamp::of(&path) else { return Ok(None) };
        if let Some((known, header)) = lock(&self.state).headers.get(name)
            && *known == stamp
        {
            return header.clone().map(|h| Some((stamp, h)));
        }
        let header = Header::read(&path).map(Arc::new);
        lock(&self.state).headers.insert(name.into(), (stamp, header.clone()));
        header.map(|h| Some((stamp, h)))
    }

    pub fn list(&self) -> Result<Vec<Found>, String> {
        let entries = std::fs::read_dir(&self.folder).map_err(|e| format!("cannot read {}: {e}", self.folder.display()))?;
        let mut names: Vec<String> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == EXTENSION))
            .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
            .filter(|n| self.path(n).is_ok())
            .collect();
        {
            let state = lock(&self.state);
            names.extend(state.queue.iter().map(|j| j.name.clone()));
            names.extend(state.failures.keys().cloned());
        }
        names.sort();
        names.dedup();
        Ok(names.iter().filter_map(|n| self.find(n).ok()).collect())
    }

    pub fn find(&self, name: &str) -> Result<Found, Refusal> {
        self.path(name)?;
        let (header, damage) = match self.header(name) {
            Ok(header) => (header, None),
            Err(damage) => (None, Some(damage)),
        };
        let found = Found {
            name: name.into(),
            size: header.as_ref().map_or(0, |(stamp, _)| stamp.len),
            header: header.map(|h| h.1),
            job: self.job(name),
            failure: lock(&self.state).failures.get(name).cloned(),
            damage,
        };
        if found.header.is_none() && found.job.is_none() && found.failure.is_none() && found.damage.is_none() {
            return Err(Refusal::Unknown(format!("there is no solve called '{name}'")));
        }
        Ok(found)
    }

    fn enqueue(&self, job: Arc<Job>) -> Result<(), Refusal> {
        let mut state = lock(&self.state);
        if state.closing {
            return Err(Refusal::Conflict("the server is shutting down".into()));
        }
        if state.queue.iter().any(|j| j.name == job.name) {
            return Err(Refusal::Conflict(format!("'{}' is being worked on already", job.name)));
        }
        state.failures.remove(&job.name);
        state.queue.push_back(job);
        self.wake.notify_all();
        Ok(())
    }

    /// Starts a new solve, or puts it at the end of the queue. The streets of a hand that come
    /// after it are solved before everything else that waits.
    pub fn start(&self, name: &str, config: Config, compact: bool, then: Vec<Next>) -> Result<(), Refusal> {
        config.validate().map_err(Refusal::Invalid)?;
        for name in std::iter::once(name).chain(then.iter().map(|n| &n.name[..])) {
            if self.path(name)?.exists() {
                return Err(Refusal::Conflict(format!("there is a solve called '{name}' already")));
            }
        }
        if !then.is_empty() && config.played.is_none() {
            return Err(Refusal::Invalid("only a hand that was played can go on by itself".into()));
        }
        self.enqueue(Job::new(name, config, Task::New { compact, then }))
    }

    /// Keeps only the results of a stored solve, which can no longer be looked at then.
    pub fn strip(&self, name: &str) -> Result<(), Refusal> {
        let path = self.path(name)?;
        self.idle(name)?;
        lock(&self.state).open.retain(|o| o.name != name);
        Header::strip(&path).map_err(Refusal::Conflict)
    }

    /// Goes on with the next street of a hand that was played, right after the current job.
    fn go_on_with(&self, solution: &Solution, next: &Next, then: &[Next]) -> Result<(), String> {
        let Some(config) = solution.next_street(&next.settings)? else { return Ok(()) };
        let mut state = lock(&self.state);
        if state.closing || state.queue.iter().any(|j| j.name == next.name) {
            return Ok(());
        }
        state.failures.remove(&next.name);
        let at = state.queue.len().min(1);
        state.queue.insert(at, Job::new(&next.name, config, Task::New { compact: true, then: then.to_vec() }));
        Ok(())
    }

    /// Goes on with a stored solve or tests it.
    pub fn resume(&self, name: &str, task: Task) -> Result<(), Refusal> {
        let header = self.find(name)?.header.ok_or_else(|| Refusal::Conflict(format!("'{name}' has not been stored yet")))?;
        if !header.resumable && matches!(task, Task::Continue { .. }) {
            return Err(Refusal::Conflict("only the strategies were kept of this solve, so it cannot go on".into()));
        }
        self.enqueue(Job::new(name, header.config.clone(), task))
    }

    /// Ends a job, or takes it out of the queue. What has been solved so far is stored.
    pub fn stop(&self, name: &str) -> Result<(), Refusal> {
        let mut state = lock(&self.state);
        let at = state.queue.iter().position(|j| j.name == name);
        let at = at.ok_or_else(|| Refusal::Conflict(format!("nobody is working on '{name}'")))?;
        state.queue[at].stops.fetch_add(1, Ordering::Relaxed);
        if at > 0 {
            state.queue.remove(at);
        }
        Ok(())
    }

    fn idle(&self, name: &str) -> Result<(), Refusal> {
        match self.job(name) {
            Some(_) => Err(Refusal::Conflict(format!("'{name}' is being worked on; stop it first"))),
            None => Ok(()),
        }
    }

    pub fn delete(&self, name: &str) -> Result<(), Refusal> {
        let path = self.path(name)?;
        self.idle(name)?;
        let mut state = lock(&self.state);
        let failed = state.failures.remove(name).is_some();
        state.open.retain(|o| o.name != name);
        state.headers.remove(name);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(_) if failed && !path.exists() => Ok(()),
            Err(_) if !path.exists() => Err(Refusal::Unknown(format!("there is no solve called '{name}'"))),
            Err(e) => Err(Refusal::Conflict(format!("cannot delete {}: {e}", path.display()))),
        }
    }

    pub fn rename(&self, name: &str, new: &str) -> Result<(), Refusal> {
        let (from, to) = (self.path(name)?, self.path(new)?);
        self.idle(name)?;
        self.idle(new)?;
        if !from.exists() {
            return Err(Refusal::Unknown(format!("there is no solve called '{name}'")));
        }
        if to.exists() {
            return Err(Refusal::Conflict(format!("there is a solve called '{new}' already")));
        }
        {
            let mut state = lock(&self.state);
            state.open.retain(|o| o.name != name);
            state.headers.remove(name);
            // Otherwise the old name would stay in the list.
            state.failures.remove(name);
        }
        std::fs::rename(&from, &to).map_err(|e| Refusal::Conflict(format!("cannot rename {}: {e}", from.display())))
    }

    /// Keeps only the strategies of a stored solve.
    pub fn compact(&self, name: &str) -> Result<(), Refusal> {
        self.idle(name)?;
        let open = self.open(name)?;
        let result = open.read().and_then(|s| s.save(&self.path(name).expect("checked"), true));
        lock(&self.state).open.retain(|o| o.name != name);
        result.map_err(Refusal::Conflict)
    }

    /// The solve with this name, read from disk if necessary.
    pub fn open(&self, name: &str) -> Result<Arc<Open>, Refusal> {
        self.open_trusting(name, true)
    }

    /// What is in memory is used if the file has not been changed by somebody else, or, with
    /// `trust`, if it is being worked on.
    fn open_trusting(&self, name: &str, trust: bool) -> Result<Arc<Open>, Refusal> {
        let path = self.path(name)?;
        let _alone = lock(&self.loading);
        let active = trust && lock(&self.state).queue.front().is_some_and(|j| j.name == name);
        let stamp = Stamp::of(&path);
        {
            let mut state = lock(&self.state);
            if let Some(at) = state.open.iter().position(|o| o.name == name) {
                let open = state.open.remove(at);
                if active || *lock(&open.stamp) == stamp {
                    state.open.push(open.clone());
                    return Ok(open);
                }
            }
        }
        if stamp.is_none() {
            return Err(match self.job(name) {
                Some(_) => Refusal::Conflict(format!("'{name}' has not been set up yet")),
                None => Refusal::Unknown(format!("there is no solve called '{name}'")),
            });
        }
        self.make_room(KEPT - 1);
        let solution = Solution::load(&path, None, &|_| {}).map_err(Refusal::Conflict)?;
        Ok(self.shelve(name, solution, stamp))
    }

    fn shelve(&self, name: &str, solution: Solution, stamp: Option<Stamp>) -> Arc<Open> {
        let open = Arc::new(Open {
            name: name.into(),
            bytes: solution.table_bytes(),
            stamp: Mutex::new(stamp),
            solution: RwLock::new(solution),
            waiting: AtomicUsize::new(0),
        });
        let mut state = lock(&self.state);
        state.open.retain(|o| o.name != name);
        state.open.push(open.clone());
        open
    }

    /// Forgets all but a few small solves that were used lately, and the one being worked on.
    /// Returns those that were forgotten.
    fn make_room(&self, keep: usize) -> Vec<Weak<Open>> {
        let mut forgotten: Vec<Arc<Open>> = Vec::new();
        let mut state = lock(&self.state);
        let active = state.queue.front().map(|j| j.name.clone());
        let (mut count, mut bytes) = (0, 0);
        let mut kept: Vec<Arc<Open>> = Vec::new();
        for open in state.open.drain(..).rev() {
            if active.as_ref() != Some(&open.name) {
                (count, bytes) = (count + 1, bytes + open.bytes);
                if count > keep || bytes > KEPT_BYTES {
                    forgotten.push(open);
                    continue;
                }
            }
            kept.push(open);
        }
        kept.reverse();
        state.open = kept;
        // Giving memory back takes a while, and nobody should have to wait for it.
        drop(state);
        forgotten.iter().map(Arc::downgrade).collect()
    }

    fn work(&self) {
        loop {
            let job = {
                let mut state = lock(&self.state);
                loop {
                    if state.closing {
                        return;
                    }
                    match state.queue.front() {
                        Some(job) => break job.clone(),
                        None => state = self.wake.wait(state).unwrap_or_else(|e| e.into_inner()),
                    }
                }
            };
            let result = catch_unwind(AssertUnwindSafe(|| self.carry_out(&job)));
            let result = result.unwrap_or_else(|panic| Err(format!("the solver failed: {}", message(&*panic))));
            let mut state = lock(&self.state);
            state.queue.pop_front();
            if let Err(message) = result {
                (self.log)(&format!("{}: {message}", job.name));
                // Whatever is in memory may be half done.
                state.open.retain(|o| o.name != job.name);
                state.failures.insert(job.name.clone(), Failure { config: job.config.clone(), message });
            }
        }
    }

    fn carry_out(&self, job: &Job) -> Result<(), String> {
        let say = |text: &str| (self.log)(&format!("{}: {text}", job.name));
        job.enter(Phase::Preparing);
        let path = self.path(&job.name).map_err(Refusal::text)?;
        let forgotten = self.make_room(0);
        // Its engine is chosen by the memory that is free, so all of it should be.
        let start = Instant::now();
        while forgotten.iter().any(|o| o.strong_count() > 0) && start.elapsed() < PATIENCE && !job.stopped() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let open = match job.task {
            Task::New { .. } => {
                let solution = Solution::new(&job.config, &|text| job.note(text))?;
                if job.stopped() {
                    say("stopped before it began");
                    return Ok(());
                }
                self.shelve(&job.name, solution, None)
            }
            _ => self.open_trusting(&job.name, false).map_err(Refusal::text)?,
        };
        if let Task::Test { seconds } = job.task {
            job.update(&*open.read()?);
            job.enter(Phase::Testing);
            say("testing");
            let gains = open.read()?.measure_gains(Duration::from_secs_f64(seconds), &|| job.stopped())?;
            if job.stopped() {
                say("test stopped");
                return Ok(());
            }
            job.enter(Phase::Saving);
            open.write()?.gains = Some(gains.clone());
            Header::note_gains(&path, gains)?;
            *lock(&open.stamp) = Stamp::of(&path);
            say("tested");
            return Ok(());
        }

        if let Task::Continue { seconds, target, steps } = job.task {
            open.write()?.go_on(seconds, target, steps);
        }
        let mut checker = Checker::new(&*open.read()?)?;
        job.update(&*open.read()?);
        // What was said about getting ready is over.
        job.note("");
        job.enter(Phase::Solving);
        say("solving");
        let every = Duration::from_secs_f64(job.config.solve.checkpoint.min(1e9));
        let mut saved = Instant::now();
        let finish = loop {
            let mut finish = {
                let mut solution = open.write()?;
                let finish = solution.advance(SLICE, &|| job.stopped() || open.wanted());
                job.update(&solution);
                finish
            };
            // Others may go on looking at the solve while its strategies are tested.
            if let Some(checker) = &mut checker
                && !job.stopped()
                && checker.due(&*open.read()?)
            {
                let before = job.live().note;
                job.note("finding out how exploitable it is");
                let found = checker.check(&*open.read()?, &|| job.stopped());
                job.note(&before);
                if let Some(found) = found {
                    let mut solution = open.write()?;
                    solution.note(found);
                    job.update(&solution);
                    finish = solution.reached();
                }
            }
            if finish.is_some() || job.stopped() {
                break finish;
            }
            if !every.is_zero() && saved.elapsed() > every {
                job.enter(Phase::Saving);
                match open.read()?.save(&path, false) {
                    Ok(()) => {
                        *lock(&open.stamp) = Stamp::of(&path);
                        job.note("");
                    }
                    Err(problem) => job.note(&problem),
                }
                job.enter(Phase::Solving);
                saved = Instant::now();
            }
        };
        drop(checker);
        if finish.is_none() && job.is_about_a_hand() {
            // Half a judgement is none, and nobody goes on with it.
            say("stopped");
            lock(&self.state).open.retain(|o| o.name != job.name);
            return Ok(());
        }
        job.enter(Phase::Saving);
        if open.read()?.steps() == 0 {
            say("stopped before it began");
            lock(&self.state).open.retain(|o| o.name != job.name);
            return Ok(());
        }
        {
            let mut solution = open.write()?;
            solution.check();
            if let Err(problem) = solution.judge(&|| job.stops() > 1) {
                say(&format!("the hand cannot be judged: {problem}"));
            }
        }
        let solution = open.read()?;
        job.update(&solution);
        // A full disk should not cost the whole solve.
        let compact = finish.is_some() && matches!(job.task, Task::New { compact: true, .. });
        let stops = job.stops();
        while let Err(problem) = solution.save(&path, compact) {
            if job.stops() > stops || lock(&self.state).closing {
                return Err(problem);
            }
            job.note(&format!("{problem}. Trying again until it works; stop once more to give up"));
            let failed = Instant::now();
            while failed.elapsed() < RETRY && job.stops() == stops {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        match compact {
            // What is in memory could go on, but the file cannot.
            true => lock(&self.state).open.retain(|o| o.name != job.name),
            false => *lock(&open.stamp) = Stamp::of(&path),
        }
        say(&format!("stored in {} ({})", path.display(), crate::solve::gib(std::fs::metadata(&path).map_or(0, |m| m.len()))));
        if let (Some(_), Task::New { then, .. }) = (finish, &job.task)
            && let Some((next, then)) = then.split_first()
            && let Err(problem) = self.go_on_with(&solution, next, then)
        {
            lock(&self.state).failures.insert(next.name.clone(), Failure { config: next.settings.clone(), message: problem });
        }
        Ok(())
    }

    /// Stops and stores the running solve. Returns the names of solves that were still waiting.
    pub fn close(&self) -> Vec<String> {
        let waiting = {
            let mut state = lock(&self.state);
            state.closing = true;
            let waiting = state.queue.iter().skip(1).map(|j| j.name.clone()).collect();
            state.queue.truncate(1);
            state.queue.iter().for_each(|j| _ = j.stops.fetch_add(1, Ordering::Relaxed));
            waiting
        };
        self.wake.notify_all();
        let worker = lock(&self.worker).take();
        if let Some(worker) = worker {
            let _ = worker.join();
        }
        waiting
    }
}

/// Text of a panic.
pub fn message(panic: &(dyn std::any::Any + Send)) -> String {
    let text = panic.downcast_ref::<&str>().map(|s| s.to_string());
    text.or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_else(|| "unknown reason".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Kind as NodeKind;

    /// A folder of its own that is removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            Folder(std::env::temp_dir().join(format!("roker-{}-{name}", std::process::id())))
        }

        fn desk(&self) -> Arc<Desk> {
            Desk::new(&self.0, |_| {}).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const TURN: &str = "[spot]\nboard = \"Ks9s4d3h\"\npot = 6\nstacks = [20, 20]\nnames = [\"BB\", \"BTN\"]\n\
        ranges = [\"99-66,AJs-A9s,KTs+,QTs+,T9s\", \"99+,ATs+,KTs+,QJs,T8s+\"]\n[postflop]\nbet = [\"75%\"]\nmax_raises = 1\n";
    const PUSH_FOLD: &str = "[game]\nstacks = [8, 5, 14]\n[preflop]\nopen = \"allin\"\nlimp = \"none\"\n[solve]\nthreads = 2\ntime = 0.3\n";

    fn config(toml: &str) -> Config {
        Config::from_toml(toml).unwrap()
    }

    #[track_caller]
    fn wait(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(60), "waited too long until {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn conflict<T>(result: Result<T, Refusal>) -> bool {
        matches!(result, Err(Refusal::Conflict(_)))
    }

    #[test]
    fn solves_run_one_after_the_other() {
        let folder = Folder::new("queue");
        let desk = folder.desk();
        // This one goes on until it is stopped.
        desk.start("turn", config(&format!("{TURN}[solve]\ntarget = 0\nmax_iterations = 4000000000\nthreads = 2\n")), false, Vec::new()).unwrap();
        desk.start("short stacks", config(PUSH_FOLD), true, Vec::new()).unwrap();
        desk.start("never", config(PUSH_FOLD), false, Vec::new()).unwrap();
        assert!(conflict(desk.start("turn", config(TURN), false, Vec::new())));
        assert!(conflict(desk.delete("turn")) && conflict(desk.rename("turn", "x")) && conflict(desk.compact("turn")));
        desk.stop("never").unwrap();

        // The running solve can be looked at.
        wait("the solve gets going", || desk.jobs()[0].live().steps > 20);
        let live = desk.jobs()[0].live();
        assert!(live.phase == Phase::Solving && live.exploitability.is_some() && !live.history.is_empty());
        assert_eq!(desk.jobs()[1].live().phase, Phase::Queued);
        let steps = |name: &str| desk.open(name).unwrap().read().unwrap().steps();
        let first = steps("turn");
        wait("it makes progress while it is watched", || steps("turn") > first + 20);
        let view = {
            let open = desk.open("turn").unwrap();
            let solution = open.read().unwrap();
            solution.view(0, &solution.starting_board(), Duration::ZERO).unwrap()
        };
        assert!(view.kind == NodeKind::Decision && view.made.len() == 1326);

        desk.stop("turn").unwrap();
        wait("everything is done", || desk.jobs().is_empty());
        assert!(conflict(desk.stop("turn")));
        let found = desk.list().unwrap();
        assert_eq!(found.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["short stacks", "turn"]);
        // A finished solve is reduced to its strategies if asked for, a stopped one is not.
        let resumable = |i: usize| found[i].header.as_ref().unwrap().resumable;
        assert!(!resumable(0) && resumable(1));
        assert!(conflict(desk.resume("short stacks", Task::Continue { seconds: None, target: None, steps: None })));
        assert_eq!(steps("turn"), found[1].header.as_ref().unwrap().steps);
    }

    #[test]
    fn notes_about_getting_ready_end_with_it() {
        let folder = Folder::new("notes");
        let desk = folder.desk();
        // Groups hands on the river first, and says so.
        let setup = format!("{TURN}[solve]\nengine = \"sampling\"\ntime = 600\nthreads = 2\n");
        desk.start("a", config(&setup), false, Vec::new()).unwrap();
        wait("the solve gets going", || desk.jobs()[0].live().steps > 0);
        assert_eq!(desk.jobs()[0].live().note, "");
        desk.stop("a").unwrap();
        wait("it is stored", || desk.jobs().is_empty());
        assert!(desk.find("a").unwrap().header.is_some());
    }

    #[test]
    fn stored_solves_go_on() {
        let folder = Folder::new("resume");
        let desk = folder.desk();
        desk.start("a", config(&format!("{TURN}[solve]\ntarget = 5\nthreads = 2\n")), false, Vec::new()).unwrap();
        let header = || desk.find("a").unwrap().header.unwrap();
        wait("the target is reached", || desk.jobs().is_empty());
        let quality = |h: &Header| h.result.as_ref().unwrap().exploitability.unwrap();
        let first = header();
        assert!(quality(&first) <= 5.0);
        desk.resume("a", Task::Continue { seconds: None, target: Some(0.5), steps: None }).unwrap();
        wait("the next target is reached", || desk.jobs().is_empty());
        let second = header();
        assert!(quality(&second) <= 0.5 && second.steps > first.steps && second.seconds > first.seconds);

        // A test is noted in the file, which otherwise stays as it was.
        desk.resume("a", Task::Test { seconds: 1.0 }).unwrap();
        wait("the test is done", || desk.jobs().is_empty());
        let third = header();
        let gains = third.gains.as_ref().unwrap();
        assert!(gains.steps == second.steps && gains.gain.iter().all(|&g| g > 0.0 && g < 0.5));
        // Pots of 6 big blinds: percent of the pot and big blinds agree.
        assert!((gains.gain.iter().sum::<f64>() / 2.0 / 6.0 * 100.0 - quality(&third)).abs() < 1e-3);

        desk.compact("a").unwrap();
        assert!(!header().resumable && header().gains.is_some());
        desk.rename("a", "b").unwrap();
        assert!(desk.find("a").is_err() && desk.open("b").is_ok());
        desk.delete("b").unwrap();
        assert_eq!(desk.delete("b"), Err(Refusal::Unknown("there is no solve called 'b'".into())));
        assert!(desk.list().unwrap().is_empty() && desk.open("b").is_err());
    }

    #[test]
    fn stored_solves_go_on_to_a_number_of_steps() {
        let folder = Folder::new("steps");
        let desk = folder.desk();
        for (name, engine, first, then) in [("a", "exact", 10, 25), ("b", "sampling", 3_000, 8_000)] {
            let solve = format!("[solve]\nengine = \"{engine}\"\ntarget = 0\nmax_iterations = {first}\nmax_deals = {first}\nthreads = 2\n");
            desk.start(name, config(&format!("{TURN}{solve}")), false, Vec::new()).unwrap();
            wait("the first steps are done", || desk.jobs().is_empty());
            let steps = || desk.find(name).unwrap().header.unwrap().steps;
            let before = steps();
            assert!(before >= first && before < then, "{name}: {before}");
            desk.resume(name, Task::Continue { seconds: None, target: None, steps: Some(then) }).unwrap();
            // Without a time limit, which the sampling engine has if there is no other.
            wait("the rest is done", || desk.jobs().is_empty());
            assert!(steps() >= then && steps() < then + first, "{name}: {}", steps());
        }
    }

    #[test]
    fn sampled_solves_go_on_to_a_target() {
        let folder = Folder::new("target");
        let desk = folder.desk();
        let solve = "[solve]\nengine = \"sampling\"\nsampling_target = 4\nthreads = 4\n[abstraction]\nriver = 20\n";
        desk.start("a", config(&format!("{TURN}{solve}")), false, Vec::new()).unwrap();
        wait("the target is reached", || desk.jobs().is_empty());
        let found = || desk.find("a").unwrap();
        let quality = || found().header.unwrap().history.iter().rev().find_map(|p| p.exploitability).unwrap();
        assert!(found().failure.is_none() && quality() <= 4.0);
        let steps = || found().header.unwrap().steps;
        // It is as good as that already.
        let before = steps();
        desk.resume("a", Task::Continue { seconds: None, target: Some(4.0), steps: None }).unwrap();
        wait("it notices", || desk.jobs().is_empty());
        assert_eq!(steps(), before);
        let better = quality() * 0.7;
        desk.resume("a", Task::Continue { seconds: None, target: Some(better), steps: None }).unwrap();
        wait("the next target is reached", || desk.jobs().is_empty());
        assert!(quality() <= better && steps() > before, "{} after {} steps, {better} wanted", quality(), steps());
    }

    #[test]
    fn failures_and_changed_files_are_noticed() {
        let folder = Folder::new("failures");
        let desk = folder.desk();
        desk.start("too large", config(&format!("{TURN}[solve]\nengine = \"exact\"\nmax_memory = 0.00001\n")), false, Vec::new()).unwrap();
        wait("it fails", || desk.jobs().is_empty());
        let found = desk.find("too large").unwrap();
        assert!(found.header.is_none() && found.failure.unwrap().message.contains("needs"));
        desk.delete("too large").unwrap();

        std::fs::write(folder.0.join(format!("broken.{EXTENSION}")), "nonsense").unwrap();
        assert!(desk.list().unwrap()[0].damage.is_some() && desk.open("broken").is_err());

        // Somebody else puts another solve in the place of one that is open.
        for (name, steps) in [("one", 10), ("two", 20)] {
            desk.start(name, config(&format!("{TURN}[solve]\ntarget = 0\nmax_iterations = {steps}\nthreads = 2\n")), false, Vec::new()).unwrap();
        }
        wait("both are done", || desk.jobs().is_empty());
        let steps = || desk.open("one").unwrap().read().unwrap().steps();
        assert_eq!(steps(), 10);
        std::fs::copy(folder.0.join(format!("two.{EXTENSION}")), folder.0.join(format!("one.{EXTENSION}"))).unwrap();
        assert_eq!(steps(), 20);
    }

    #[test]
    fn old_failures_go_with_the_old_name() {
        let folder = Folder::new("untested");
        let desk = folder.desk();
        desk.start("a", config(PUSH_FOLD), false, Vec::new()).unwrap();
        wait("it is solved", || desk.jobs().is_empty());
        let path = folder.0.join(format!("a.{EXTENSION}"));
        let whole = std::fs::read(&path).unwrap();
        std::fs::write(&path, &whole[..whole.len() - 1]).unwrap();
        desk.resume("a", Task::Test { seconds: 0.1 }).unwrap();
        wait("the test fails", || desk.jobs().is_empty());
        let found = desk.find("a").unwrap();
        assert!(found.header.is_some() && found.failure.is_some());
        desk.rename("a", "b").unwrap();
        assert_eq!(desk.list().unwrap().iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn new_solves_wait_for_the_memory_of_old_ones() {
        let folder = Folder::new("memory");
        let desk = folder.desk();
        desk.start("old", config(PUSH_FOLD), false, Vec::new()).unwrap();
        wait("the first one is done", || desk.jobs().is_empty());
        let looking = desk.open("old").unwrap();
        desk.start("new", config(PUSH_FOLD), false, Vec::new()).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        assert!(desk.jobs()[0].live().phase == Phase::Preparing && Arc::strong_count(&looking) == 1);
        drop(looking);
        wait("the second one is done", || desk.jobs().is_empty());
        assert!(desk.find("new").unwrap().header.is_some());
    }

    #[test]
    fn played_hands_go_on_street_by_street() {
        let folder = Folder::new("played");
        let desk = folder.desk();
        let hand = |line: &str| {
            let start = "[game]\nstacks = [12, 12]\n[preflop]\nopen = \"2bb\"\n[postflop]\nmax_raises = 0\n[solve]\nmax_deals = 3000\nthreads = 2\n";
            config(&format!("{start}[played]\nline = \"{line}\"\nplayer = \"BB\"\nhand = \"8h7h\"\nboard = \"Kh6h4s2d\"\n"))
        };
        let next = |name: &str, line: &str| {
            let mut settings = config(&format!("{TURN}[solve]\nengine = \"sampling\"\nmax_deals = 2000\nthreads = 2\n"));
            (settings.spot, settings.played) = (None, hand(line).played);
            Next { name: name.into(), settings }
        };
        // Something else is waiting already when the first solve ends.
        desk.start("hand", hand("r2 c"), true, vec![next("flop", "x b2 c"), next("turn", "x")]).unwrap();
        desk.start("other", config(PUSH_FOLD), false, Vec::new()).unwrap();
        desk.start("folded", hand("r2 f"), true, vec![next("no flop", "x")]).unwrap();
        assert!(matches!(desk.start("x", config(PUSH_FOLD), true, vec![next("y", "x")]), Err(Refusal::Invalid(_))));
        for street in ["flop", "turn"] {
            wait("the street is next", || desk.jobs().iter().map(|j| &j.name[..]).eq([street, "other", "folded"]));
        }
        wait("everything is done", || desk.jobs().is_empty());
        let header = |name: &str| desk.find(name).unwrap().header.unwrap();
        let judged = |name: &str| {
            let judged = header(name).judged.clone().unwrap().decisions;
            judged.iter().map(|d| (d.street, d.step, d.options[d.played].kind.clone())).collect::<Vec<_>>()
        };
        assert_eq!(judged("hand"), [(0, 1, "call".into())]);
        assert_eq!(judged("flop"), [(1, 0, "check".into()), (1, 2, "call".into())]);
        assert_eq!(judged("turn"), [(2, 0, "check".into())]);
        let spot = |name: &str| header(name).config.spot.clone().unwrap();
        assert_eq!((&spot("flop").board[..], &spot("flop").names[..]), ("Kh 6h 4s", &["BB".to_string(), "SB".into()][..]));
        assert_eq!((&spot("turn").board[..], spot("turn").pot, spot("turn").stacks), ("Kh 6h 4s 2d", 8.0, vec![8.0, 8.0]));
        // Every option is worth something, and stays so in the file.
        assert!(header("flop").judged.clone().unwrap().decisions.iter().flat_map(|d| &d.options).all(|o| o.ev.is_some()));
        // A hand that ends before the flop has none.
        assert!(judged("folded") == [(0, 1, "fold".into())] && desk.find("no flop").is_err());
    }

    #[test]
    fn closing_stores_the_running_solve() {
        let folder = Folder::new("closing");
        let desk = folder.desk();
        desk.start("a", config(&format!("{TURN}[solve]\ntarget = 0\nmax_iterations = 4000000000\nthreads = 2\n")), true, Vec::new()).unwrap();
        desk.start("b", config(PUSH_FOLD), false, Vec::new()).unwrap();
        wait("the solve gets going", || desk.jobs()[0].live().steps > 5);
        assert_eq!(desk.close(), ["b"]);
        assert!(conflict(desk.start("c", config(PUSH_FOLD), false, Vec::new())));
        let again = folder.desk();
        assert!(again.find("a").unwrap().header.unwrap().resumable && again.find("b").is_err());
    }

    #[test]
    fn names_stay_in_the_folder() {
        let folder = Folder::new("names");
        let desk = folder.desk();
        for bad in ["", " a", "a ", ".a", "..", "../a", "a/b", "a\\b", "a:b", "a\nb", &"x".repeat(121)] {
            assert!(matches!(desk.path(bad), Err(Refusal::Invalid(_))), "{bad:?}");
        }
        for good in ["a", "BTN vs BB, K72 (100bb)", "Übung 1", "a.b"] {
            assert_eq!(desk.path(good).unwrap(), desk.folder.join(format!("{good}.rkr")));
        }
    }
}
