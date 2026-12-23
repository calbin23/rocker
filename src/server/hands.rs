//! The hands that were played on this computer, from the files that the poker client writes.

use super::desk::{Desk, Found, Next, Refusal, Stamp, lock};
use crate::betting::STREET_NAMES;
use crate::config::Config;
use crate::history::{Hand, Plan, Summary, Table};
use crate::winamax::{self, File, Outcome};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Somebody who plays on this computer.
#[derive(Clone, Debug, Serialize)]
pub struct Account {
    pub name: String,
    pub folder: PathBuf,
}

/// A tournament, or an evening at a table.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub file: String,
    pub name: String,
    pub number: Option<String>,
    pub buy_in: Option<String>,
    pub place: Option<u32>,
    pub entrants: Option<u32>,
    pub prize: Option<String>,
    pub hands: Vec<Summary>,
    pub problems: Vec<String>,
}

/// A hand with everything about it.
#[derive(Clone, Debug, Serialize)]
pub struct Details {
    #[serde(flatten)]
    pub hand: Hand,
    /// Who sits where, unless that makes no sense.
    pub order: Option<Table>,
    /// Players who fold before anything happens. A solve of the hand starts after them.
    pub gone: usize,
}

/// Files that were read already.
#[derive(Default)]
pub struct Hands {
    files: Mutex<HashMap<PathBuf, (Stamp, Arc<File>)>>,
    summaries: Mutex<HashMap<PathBuf, (Stamp, Outcome)>>,
}

const ENDING: &str = ".txt";
const SUMMARY: &str = "_summary.txt";

/// Folders in which clients keep what belongs to their users.
fn roots() -> Vec<PathBuf> {
    let from = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let mut roots: Vec<PathBuf> = from("APPDATA").into_iter().collect();
    roots.extend(from("HOME").map(|home| home.join("Library/Application Support")));
    // Windows, seen from a Linux that runs in it.
    let users = std::fs::read_dir("/mnt/c/Users").into_iter().flatten().flatten();
    roots.extend(users.map(|user| user.path().join("AppData/Roaming")));
    roots
}

/// Everybody who has played, the last one first.
pub fn accounts() -> Vec<Account> {
    let mut found = Vec::new();
    for root in roots() {
        for account in std::fs::read_dir(root.join("winamax/documents/accounts")).into_iter().flatten().flatten() {
            let folder = account.path().join("history");
            if let Some(used) = std::fs::metadata(&folder).ok().filter(|m| m.is_dir()) {
                let name = account.file_name().to_string_lossy().into_owned();
                found.push((used.modified().ok(), Account { name, folder }));
            }
        }
    }
    found.sort_by_key(|(used, _)| std::cmp::Reverse(*used));
    found.into_iter().map(|(_, account)| account).collect()
}

/// The folder that somebody means, who may write it as Windows does, or name the one of the
/// account instead of the one with the hands in it.
pub fn locate(text: &str) -> Result<PathBuf, String> {
    let text = text.trim().trim_matches('"');
    let mut folder = PathBuf::from(text);
    let bytes = text.as_bytes();
    if !folder.is_dir() && bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        folder = PathBuf::from(format!("/mnt/{drive}/{}", text[2..].replace('\\', "/").trim_start_matches('/')));
    }
    if folder.join("history").is_dir() {
        folder.push("history");
    }
    if folder.is_dir() { Ok(folder) } else { Err(format!("there is no folder '{text}'")) }
}

impl Hands {
    /// What a file says, read again only if it has changed.
    fn cached<T: Clone>(known: &Mutex<HashMap<PathBuf, (Stamp, T)>>, path: &Path, read: impl Fn(&str) -> T) -> Result<T, String> {
        let stamp = Stamp::of(path).ok_or_else(|| format!("there is no file {}", path.display()))?;
        if let Some((at, file)) = lock(known).get(path)
            && *at == stamp
        {
            return Ok(file.clone());
        }
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let file = read(&String::from_utf8_lossy(&bytes));
        lock(known).insert(path.into(), (stamp, file.clone()));
        Ok(file)
    }

    fn file(&self, folder: &Path, name: &str) -> Result<Arc<File>, String> {
        // Nothing outside of the folder, and nothing else in it.
        if Path::new(name).file_name() != Some(name.as_ref()) || !name.ends_with(ENDING) || name.ends_with(SUMMARY) {
            return Err(format!("'{name}' is not a file with hands"));
        }
        Self::cached(&self.files, &folder.join(name), |text| Arc::new(winamax::read(text)))
    }

    /// All sessions in a folder, the latest first.
    pub fn sessions(&self, folder: &Path) -> Result<Vec<Session>, String> {
        let entries = std::fs::read_dir(folder).map_err(|e| format!("cannot read {}: {e}", folder.display()))?;
        let mut sessions = Vec::new();
        for name in entries.flatten().filter_map(|e| e.file_name().into_string().ok()) {
            // The names tell the game. Other files may be anything.
            if !name.ends_with(ENDING) || name.ends_with(SUMMARY) || name.to_lowercase().contains("omaha") {
                continue;
            }
            let Ok(file) = self.file(folder, &name) else { continue };
            if file.hands.is_empty() && file.problems.is_empty() {
                continue;
            }
            let summary = folder.join(name.replace(ENDING, SUMMARY));
            let outcome = Self::cached(&self.summaries, &summary, winamax::read_summary).unwrap_or_default();
            sessions.push(Session {
                name: file.name.clone(),
                number: file.number.clone(),
                buy_in: file.buy_in.clone(),
                place: outcome.place,
                entrants: outcome.entrants,
                prize: outcome.prize,
                hands: file.hands.iter().map(Hand::summary).collect(),
                problems: file.problems.clone(),
                file: name,
            });
        }
        let latest = |s: &Session| s.hands.iter().map(|h| h.time).max();
        sessions.sort_by(|a, b| latest(b).cmp(&latest(a)).then_with(|| b.file.cmp(&a.file)));
        Ok(sessions)
    }

    /// The hands of a session in full.
    pub fn details(&self, folder: &Path, name: &str) -> Result<Vec<Details>, String> {
        let file = self.file(folder, name)?;
        Ok(file.hands.iter().map(|h| Details { hand: h.clone(), order: h.table().ok(), gone: h.gone() }).collect())
    }
}

/// What became of a request to judge some hands.
#[derive(Debug, Default, Serialize)]
pub struct Started {
    /// Numbers of the hands that are solved now or later.
    pub started: Vec<String>,
    /// Those that cannot be, with the reason.
    pub refused: Vec<(String, String)>,
}

/// Longest name of a solve, in bytes, leaving room for what tells one of a later street.
const NAME: usize = 100;

/// What the solve of a hand is called: where and when it was played, and with what.
fn name_of(file: &File, hand: &Hand) -> String {
    let Summary { cards, position, .. } = hand.summary();
    let place = file.hands.iter().position(|h| h.id == hand.id).map_or(0, |i| i + 1);
    let number = file.number.as_ref().map_or(String::new(), |n| format!(" {n}"));
    let rest = format!("{number} hand {place}, {} {}", cards.unwrap_or_default(), position.unwrap_or("?"));
    let fine = |c: char| !c.is_control() && !"/\\:*?\"<>|".contains(c);
    let mut name: String = file.name.chars().filter(|&c| fine(c)).collect();
    while name.len() + rest.len() > NAME {
        name.pop();
    }
    format!("{}{rest}", name.trim_start_matches('.').trim()).trim().into()
}

impl Desk {
    /// Puts hands of a session into the queue, to find out what their decisions were worth. With
    /// `again`, those that were judged already are judged anew.
    pub fn review(&self, folder: &Path, file: &str, ids: &[String], seconds: f64, again: bool) -> Result<Started, String> {
        let file = self.hands.file(folder, file)?;
        let known = self.list()?;
        let mut out = Started::default();
        for id in ids {
            if out.started.contains(id) {
                continue;
            }
            let start = || -> Result<(), String> {
                let hand = file.hands.iter().find(|h| h.id == *id).ok_or("there is no such hand")?;
                let about = |c: &Config| c.played.as_ref().is_some_and(|p| p.id == *id);
                let old: Vec<_> = known.iter().filter(|f| f.config().is_some_and(about)).collect();
                let Plan { whole, later } = hand.plan(seconds)?;
                // One that was stopped half way does not count.
                let judged = |f: &&&Found| f.header.as_ref().is_some_and(|h| h.judged.is_some());
                if old.iter().any(|f| f.job.is_some()) || !again && old.iter().filter(judged).count() > later.len() {
                    return Ok(());
                }
                for f in old {
                    self.delete(&f.name).map_err(Refusal::text)?;
                }
                let name = name_of(&file, hand);
                let street = |c: &Config| STREET_NAMES[c.spot.as_ref().map_or(0, |s| s.board.len() / 2 - 2)];
                let then = later.into_iter().map(|settings| Next { name: format!("{name}, {}", street(&settings)), settings }).collect();
                self.start(&name, whole, true, then).map_err(Refusal::text)
            };
            match start() {
                Ok(()) => out.started.push(id.clone()),
                Err(reason) => out.refused.push((id.clone(), reason)),
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A folder like the one of an account, removed at the end.
    struct Account(PathBuf);

    const FILE: &str = "20261009_Sunday(123456789)_real_holdem_no-limit.txt";

    impl Account {
        fn new(name: &str) -> Account {
            let folder = std::env::temp_dir().join(format!("roker-{}-{name}", std::process::id()));
            let history = folder.join("history");
            std::fs::create_dir_all(&history).unwrap();
            let hands = include_str!("../../tests/winamax.txt");
            std::fs::write(history.join(FILE), hands).unwrap();
            std::fs::write(history.join(FILE.replace(".txt", "_summary.txt")), "Registered players : 12\nYou finished in 3rd place\nYou won 1.50€\n").unwrap();
            std::fs::write(history.join("20261010_Sunday(5)_real_omaha_pot-limit.txt"), hands).unwrap();
            std::fs::write(folder.join("secret.txt"), hands).unwrap();
            Account(folder)
        }
    }

    impl Drop for Account {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn folders_are_found_as_people_write_them() {
        let account = Account::new("locate");
        let history = account.0.join("history");
        let text = account.0.display().to_string();
        assert_eq!(locate(&text), Ok(history.clone()));
        assert_eq!(locate(&format!(" \"{}\" ", history.display())), Ok(history));
        assert!(locate("C:\\no\\such\\folder").unwrap_err().contains("C:\\no\\such"));
        assert!(locate("").is_err());
    }

    #[test]
    fn sessions_are_listed_and_opened() {
        let account = Account::new("sessions");
        let folder = locate(&account.0.display().to_string()).unwrap();
        let hands = Hands::default();
        let sessions = hands.sessions(&folder).unwrap();
        let [s] = &sessions[..] else { panic!("{sessions:?}") };
        assert_eq!((&s.file[..], s.hands.len(), s.place, s.prize.as_deref()), (FILE, 3, Some(3), Some("1.50€")));
        let details = hands.details(&folder, FILE).unwrap();
        assert_eq!((details[0].gone, details[1].order.as_ref().unwrap().seats[2]), (1, None));
        // What the client adds is there the next time.
        let path = folder.join(FILE);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.split_once("HandId: #42-51").unwrap().0).unwrap();
        assert_eq!(hands.sessions(&folder).unwrap()[0].hands.len(), 2);
        for bad in ["../secret.txt", "..", "", "nothing.txt", "20261009_Sunday(123456789)_real_holdem_no-limit_summary.txt"] {
            assert!(hands.details(&folder, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn hands_are_judged() {
        let account = Account::new("review");
        let folder = locate(&account.0.display().to_string()).unwrap();
        let desk = Desk::new(&account.0.join("solves"), |_| {}).unwrap();
        let ids = ["42-51-1791565000", "42-1-1", "42-51-1791565000"].map(String::from);
        let started = desk.review(&folder, FILE, &ids, 0.3, false).unwrap();
        // It is started once, however often it is asked for.
        assert_eq!((started.started.len(), &started.refused[..]), (1, &[("42-1-1".into(), "there is no such hand".to_string())][..]));
        assert_eq!(desk.jobs().len(), 1);
        let wait = || {
            let start = Instant::now();
            while !desk.jobs().is_empty() {
                assert!(start.elapsed() < Duration::from_secs(60));
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        wait();
        let found = || desk.list().unwrap().remove(0);
        assert_eq!(found().name, "Sunday Big Déj 123456789 hand 3, KcKd CO");
        let header = found().header.unwrap();
        let [call] = &header.judged.as_ref().unwrap().decisions[..] else { panic!("{:?}", header.judged) };
        assert_eq!((call.step, &call.options[call.played].kind[..], header.resumable), (2, "call", false));
        // Nothing happens to it unless it is asked for again.
        let saved = std::fs::metadata(desk.folder.join(format!("{}.rkr", found().name))).unwrap().modified().unwrap();
        desk.review(&folder, FILE, &ids[..1], 0.3, false).unwrap();
        assert!(desk.jobs().is_empty());
        desk.review(&folder, FILE, &ids[..1], 0.3, true).unwrap();
        wait();
        assert!(std::fs::metadata(desk.folder.join(format!("{}.rkr", found().name))).unwrap().modified().unwrap() > saved);
        assert_eq!(desk.list().unwrap().len(), 1);

        // Only the results are kept if the space is needed.
        let full = found().size;
        assert!(desk.open(&found().name).is_ok());
        desk.strip(&found().name).unwrap();
        let header = found().header.unwrap();
        assert!(found().size < full / 10 && header.judged.is_some() && !header.is_complete());
        let Err(Refusal::Conflict(problem)) = desk.open(&found().name) else { panic!("there is nothing to open") };
        assert!(problem.contains("only the results"), "{problem}");

        // Whoever stops in the middle has nothing: neither this street nor the next one.
        desk.review(&folder, FILE, &["42-7-1791561229".into()], 60.0, false).unwrap();
        while desk.jobs().first().is_some_and(|j| j.live().steps == 0) {
            std::thread::sleep(Duration::from_millis(10));
        }
        desk.stop(&desk.jobs()[0].name).unwrap();
        wait();
        assert_eq!(desk.list().unwrap().len(), 1);
    }
}
