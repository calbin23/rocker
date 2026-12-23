//! Solves on disk: everything needed to look at a solution or to go on solving.
//!
//! A file is the magic, the length of the header, the header (JSON), and one section after the
//! other in the order the header lists them. A section is a number of parts, and a part is the
//! length of its content, the length it is stored with, and a zstd frame, which carries a
//! checksum. Parts are packed and unpacked in parallel.

use crate::abstraction::{Assignment, LocalBuckets, restore};
use crate::betting::{Action, RIVER, STREET_NAMES};
use crate::config::Config;
use crate::exact::Schedule;
use crate::review::Judged;
use crate::sampled::{CardModel, Grouping};
use crate::simd::BLOCK;
use crate::solve::{Gains, Kind, Progress, Solution, Solver, dispatch, read_spot};
use crate::table::{as_bytes, from_bytes};
use crate::tree::Tree;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const _: () = assert!(cfg!(target_endian = "little"), "files hold numbers in little-endian order");

const MAGIC: &[u8; 8] = b"ROKERSLV";
const VERSION: u32 = 1;
/// Content of one part of a table.
const PART: usize = 1 << 22;
/// Higher levels take much longer and save next to nothing on tables of numbers.
const LEVEL: i32 = 1;
/// Usual extension of the files.
pub const EXTENSION: &str = "rkr";

/// What can be known about a stored solve without reading its tables.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Header {
    pub version: u32,
    pub config: Config,
    pub kind: Kind,
    /// False if only the average strategies were kept.
    pub resumable: bool,
    pub steps: u64,
    pub seconds: f64,
    pub history: Vec<Progress>,
    pub result: Option<Progress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gains: Option<Gains>,
    /// What the decisions of a hand that was played were worth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judged: Option<Judged>,
    /// When the file was written, in seconds since 1970.
    pub saved: u64,
    pub nodes: u64,
    /// Tells whether the betting tree is still built the same way.
    tree: u64,
    schedule: Option<Schedule>,
    groupings: Vec<StoredGrouping>,
    /// Block size of the exact engine, which determines how its tables are laid out.
    block: usize,
    sections: Vec<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum StoredGrouping {
    Classes,
    Hands { known: usize },
    /// Followed by a section with the centroids.
    Buckets,
    /// Followed by sections with the parts of the assignment.
    Local { known: usize, count: usize },
    Unused,
}

/// Hash (FNV-1a) of all nodes and actions.
fn fingerprint(tree: &Tree) -> u64 {
    tree.nodes.iter().zip(&tree.actions).fold(0xcbf2_9ce4_8422_2325, |h, (node, action)| {
        let (kind, amount) = match *action {
            Action::Fold => (0, 0),
            Action::Check => (1, 0),
            Action::Call => (2, 0),
            Action::Bet(to) => (3, to),
            Action::Raise(to) => (4, to),
            Action::AllIn(to) => (5, to),
        };
        [kind, amount as u64, node.parent as u64, node.street as u64 * 256 + node.player as u64]
            .into_iter()
            .fold(h, |h, x| (h ^ x).wrapping_mul(0x100_0000_01b3))
    })
}

/// Reads one part of a section.
type Reader<'a> = Box<dyn Fn(usize) -> Cow<'a, [u8]> + Sync + 'a>;

struct Section<'a> {
    name: String,
    parts: usize,
    read: Reader<'a>,
}

impl<'a> Section<'a> {
    fn bytes(name: impl Into<String>, bytes: &'a [u8]) -> Section<'a> {
        let read = move |part: usize| Cow::Borrowed(&bytes[part * PART..((part + 1) * PART).min(bytes.len())]);
        Section { name: name.into(), parts: bytes.len().div_ceil(PART), read: Box::new(read) }
    }

    fn write(&self, out: &mut impl Write) -> std::io::Result<()> {
        out.write_all(&(self.parts as u64).to_le_bytes())?;
        let batch = 2 * rayon::current_num_threads();
        for start in (0..self.parts).step_by(batch) {
            let packed: Vec<std::io::Result<(usize, Vec<u8>)>> = (start..(start + batch).min(self.parts))
                .into_par_iter()
                .map_init(packer, |packer, part| {
                    let content = (self.read)(part);
                    let packer = packer.as_mut().map_err(|e| std::io::Error::other(e.to_string()))?;
                    Ok((content.len(), packer.compress(&content)?))
                })
                .collect();
            for part in packed {
                let (len, packed) = part?;
                out.write_all(&(len as u32).to_le_bytes())?;
                out.write_all(&(packed.len() as u32).to_le_bytes())?;
                out.write_all(&packed)?;
            }
        }
        Ok(())
    }
}

fn packer() -> std::io::Result<zstd::bulk::Compressor<'static>> {
    let mut c = zstd::bulk::Compressor::new(LEVEL)?;
    c.include_checksum(true)?;
    Ok(c)
}

impl Solution {
    /// Writes the solve to a file, replacing it only once everything is written. With
    /// `only_strategies` the result is much smaller but can only be looked at.
    pub fn save(&self, path: &Path, only_strategies: bool) -> Result<(), String> {
        let resumable = self.resumable && !only_strategies;
        let mut centroids: Vec<(usize, Vec<f32>)> = Vec::new();
        let mut groupings = Vec::new();
        let mut schedule = None;
        dispatch!(&self.solver, e => schedule = Some(e.schedule()), s => {
            for (street, g) in s.cards.groupings.iter().enumerate() {
                groupings.push(match g {
                    Grouping::Classes => StoredGrouping::Classes,
                    Grouping::Hands { known } => StoredGrouping::Hands { known: *known },
                    Grouping::Local(b) => StoredGrouping::Local { known: s.cards.board.len(), count: b.len() },
                    Grouping::Buckets(b) => {
                        centroids.push((street, b.centroids.rows()));
                        StoredGrouping::Buckets
                    }
                    Grouping::Unused => StoredGrouping::Unused,
                });
            }
        });

        let mut sections: Vec<Section> = Vec::new();
        for (street, rows) in &centroids {
            sections.push(Section::bytes(format!("{}.centroids", STREET_NAMES[*street]), as_bytes(rows)));
        }
        if let Solver::Sampling(s) = &self.solver {
            for (street, g) in s.cards.groupings.iter().enumerate() {
                if let Grouping::Local(b) = g {
                    let Assignment { starts, lists, places } = b.assignment();
                    for (part, bytes) in [("starts", as_bytes(starts)), ("lists", as_bytes(lists)), ("places", as_bytes(places))] {
                        sections.push(Section::bytes(format!("{}.{part}", STREET_NAMES[street]), bytes));
                    }
                }
            }
        }
        dispatch!(&self.solver, e => {
            if resumable {
                sections.extend(e.tables().map(|(name, bytes)| Section::bytes(name, bytes)));
            } else {
                for p in 0..2 {
                    let s = e.strategies(p);
                    let parts = s.parts();
                    sections.push(Section { name: format!("strategies{p}"), parts, read: Box::new(move |i| s.read(i).into()) });
                }
            }
        }, s => {
            if resumable {
                sections.extend(s.tables().into_iter().map(|(name, bytes)| Section::bytes(name, bytes)));
            } else {
                sections.extend(s.slip_table().map(|(name, bytes)| Section::bytes(name, bytes)));
                let s = s.strategies();
                let parts = s.parts();
                sections.push(Section { name: "strategies".into(), parts, read: Box::new(move |i| s.read(i).into()) });
            }
        });

        let header = Header {
            version: VERSION,
            config: self.config.clone(),
            kind: self.kind(),
            resumable,
            steps: self.steps(),
            seconds: self.seconds,
            history: self.history.clone(),
            result: self.result.clone(),
            gains: self.gains.clone(),
            judged: self.judged.clone(),
            saved: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            nodes: self.tree.nodes.len() as u64,
            tree: fingerprint(&self.tree),
            schedule,
            groupings,
            block: BLOCK,
            sections: sections.iter().map(|s| s.name.clone()).collect(),
        };
        header.write(path, |out| sections.iter().try_for_each(|s| s.write(out)))
    }

    /// Reads a stored solve. `threads` replaces the number of threads it was made with.
    pub fn load(path: &Path, threads: Option<usize>, note: &dyn Fn(&str)) -> Result<Solution, String> {
        let archive = Archive::open(path)?;
        let header = &archive.header;
        let mut config = header.config.clone();
        if let Some(threads) = threads {
            config.solve.threads = threads;
        }
        let bad = |what: &str| format!("{}: {what}", path.display());
        let tree_differs = || bad("made by a version of the solver that builds different betting trees");

        let only_strategies = !header.resumable;
        let mut solution = Solution::blank(&config, header.kind, only_strategies, |rules| {
            let groupings: Vec<Grouping> = (0..4)
                .map(|street| {
                    let name = |part: &str| format!("{}.{part}", STREET_NAMES[street]);
                    Ok(match header.groupings.get(street).ok_or_else(|| bad("incomplete header"))? {
                        StoredGrouping::Classes => Grouping::Classes,
                        StoredGrouping::Hands { known } => Grouping::Hands { known: *known },
                        StoredGrouping::Unused => Grouping::Unused,
                        StoredGrouping::Buckets => {
                            let rows: Vec<f32> = from_bytes(&archive.section(&name("centroids"))?);
                            let width = if street == RIVER as usize { 8 } else { 16 };
                            if rows.is_empty() || !rows.len().is_multiple_of(width) {
                                return Err(bad("damaged hand groups"));
                            }
                            Grouping::Buckets(Arc::new(restore(street as u8, &rows, note)))
                        }
                        StoredGrouping::Local { known, count } => {
                            let assignment = Assignment {
                                starts: from_bytes(&archive.section(&name("starts"))?),
                                lists: from_bytes(&archive.section(&name("lists"))?),
                                places: from_bytes(&archive.section(&name("places"))?),
                            };
                            if !assignment.is_sound(*count) {
                                return Err(bad("damaged hand groups"));
                            }
                            Grouping::Local(Arc::new(LocalBuckets::from_assignment(*known, *count, assignment)))
                        }
                    })
                })
                .collect::<Result<_, String>>()?;
            let (board, ranges) = match &config.spot {
                Some(spot) => read_spot(spot)?,
                None => (Vec::new(), (0..rules.num_players).map(|_| crate::range::Range::full()).collect()),
            };
            let ranges = ranges.into_iter().map(|r| r.weights).collect();
            let groupings = groupings.try_into().map_err(|_| "four streets").unwrap();
            CardModel::new(rules.num_players, board, ranges, groupings)
        })?;
        if (solution.tree.nodes.len() as u64, fingerprint(&solution.tree)) != (header.nodes, header.tree) {
            return Err(tree_differs());
        }
        if header.kind != Kind::Sampling && header.block != BLOCK {
            return Err(bad("made by a version of the solver with another table layout"));
        }

        dispatch!(&mut solution.solver, e => {
            if only_strategies {
                for p in 0..2 {
                    let s = e.strategies(p);
                    // SAFETY: nobody else knows the solver yet, and every part is written once.
                    archive.each_part(&format!("strategies{p}"), s.parts(), |part, bytes| unsafe { s.write(part, bytes) })?;
                }
            } else {
                for (name, table) in e.tables_mut() {
                    archive.copy(name, table)?;
                }
                e.resume_at(header.steps as u32, header.schedule.ok_or_else(|| bad("incomplete header"))?);
            }
        }, s => {
            if only_strategies {
                if let Some((name, table)) = s.slip_table_mut() {
                    archive.copy(name, table)?;
                }
                let all = s.strategies();
                // SAFETY: as above.
                archive.each_part("strategies", all.parts(), |part, bytes| unsafe { all.write(part, bytes) })?;
            } else {
                for (name, table) in s.tables_mut() {
                    archive.copy(name, table)?;
                }
            }
            s.resume_at(header.steps);
        });
        solution.resumable = header.resumable;
        solution.history = header.history.clone();
        solution.result = header.result.clone();
        solution.gains = header.gains.clone();
        solution.judged = header.judged.clone();
        solution.seconds = header.seconds;
        solution.set_stored_steps(header.steps);
        Ok(solution)
    }
}

fn temporary(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".tmp{}", std::process::id()));
    path.with_file_name(name)
}

impl Header {
    pub fn read(path: &Path) -> Result<Header, String> {
        let mut file = File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        let mut start = [0; 16];
        file.read_exact(&mut start).map_err(|_| format!("{} is not a stored solve", path.display()))?;
        let len = Self::length(&start).ok_or_else(|| format!("{} is not a stored solve", path.display()))?;
        let mut json = Vec::new();
        file.take(len as u64).read_to_end(&mut json).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Self::parse(&json).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Writes a file with this header, replacing it only once everything is written.
    fn write(&self, path: &Path, rest: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>) -> Result<(), String> {
        let json = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        let temporary = temporary(path);
        let write = || -> std::io::Result<()> {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = BufWriter::with_capacity(1 << 20, File::create(&temporary)?);
            out.write_all(MAGIC)?;
            out.write_all(&(json.len() as u64).to_le_bytes())?;
            out.write_all(&json)?;
            rest(&mut out)?;
            let file = out.into_inner().map_err(|e| e.into_error())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temporary, path)
        };
        write().map_err(|e| {
            let _ = std::fs::remove_file(&temporary);
            format!("cannot write {}: {e}", path.display())
        })
    }

    /// Whether there are strategies to look at, and not just results.
    pub fn is_complete(&self) -> bool {
        !self.sections.is_empty()
    }

    /// Drops everything from a file but what is in the header.
    pub fn strip(path: &Path) -> Result<(), String> {
        let mut header = Self::read(path)?;
        (header.resumable, header.sections) = (false, Vec::new());
        header.write(path, |_| Ok(()))
    }

    /// Notes in a file what deviating from its strategies is worth.
    pub fn note_gains(path: &Path, gains: Gains) -> Result<(), String> {
        let mut header = Self::read(path)?;
        header.gains = Some(gains);
        let fail = |e: std::io::Error| format!("cannot read {}: {e}", path.display());
        let mut file = File::open(path).map_err(fail)?;
        let mut start = [0; 16];
        file.read_exact(&mut start).map_err(fail)?;
        file.seek_relative(Self::length(&start).unwrap_or(0) as i64).map_err(fail)?;
        header.write(path, |out| std::io::copy(&mut file, out).map(|_| ()))
    }

    fn length(start: &[u8]) -> Option<usize> {
        let len = u64::from_le_bytes(start.get(8..16)?.try_into().unwrap());
        (start.starts_with(MAGIC) && len < 1 << 30).then_some(len as usize)
    }

    fn parse(json: &[u8]) -> Result<Header, String> {
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        let Version { version } = serde_json::from_slice(json).map_err(|e| format!("damaged header ({e})"))?;
        if version != VERSION {
            return Err(format!("file format {version} is not supported (this version reads {VERSION})"));
        }
        serde_json::from_slice(json).map_err(|e| format!("damaged header ({e})"))
    }
}

/// A file with the places of all parts.
struct Archive {
    path: PathBuf,
    map: memmap2::Mmap,
    header: Header,
    /// Content length and stored bytes of every part.
    sections: HashMap<String, Vec<(usize, Range<usize>)>>,
}

impl Archive {
    fn open(path: &Path) -> Result<Archive, String> {
        if !Header::read(path)?.is_complete() {
            return Err(format!("{}: only the results were kept of this solve", path.display()));
        }
        let file = File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        // SAFETY: files are replaced as a whole and never changed in place.
        let map = unsafe { memmap2::Mmap::map(&file) }.map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let bad = |what: &str| format!("{}: {what}", path.display());
        let len = Header::length(&map).ok_or_else(|| bad("not a stored solve"))?;
        let header = Header::parse(map.get(16..16 + len).ok_or_else(|| bad("incomplete file"))?).map_err(|e| bad(&e))?;
        let mut at = 16 + len;
        let mut take = |n: usize| -> Result<Range<usize>, String> {
            let range = at..at.checked_add(n).filter(|&end| end <= map.len()).ok_or_else(|| bad("incomplete file"))?;
            at = range.end;
            Ok(range)
        };
        let mut sections = HashMap::new();
        for name in &header.sections {
            let count = u64::from_le_bytes(map[take(8)?].try_into().unwrap()) as usize;
            let mut parts = Vec::new();
            for _ in 0..count {
                let [content, stored] = [take(4)?, take(4)?].map(|r| u32::from_le_bytes(map[r].try_into().unwrap()) as usize);
                parts.push((content, take(stored)?));
            }
            sections.insert(name.clone(), parts);
        }
        Ok(Archive { path: path.to_path_buf(), map, header, sections })
    }

    /// Calls `f(part, content)` for all parts of a section, in parallel.
    fn each_part(&self, name: &str, parts: usize, f: impl Fn(usize, &[u8]) -> Result<(), String> + Sync) -> Result<(), String> {
        let bad = |what: &str| format!("{}: {what} in section {name}", self.path.display());
        let found = self.sections.get(name).ok_or_else(|| bad("nothing"))?;
        if found.len() != parts {
            return Err(bad("wrong amount of data"));
        }
        found.par_iter().enumerate().try_for_each_init(
            || (zstd::bulk::Decompressor::new(), Vec::new()),
            |(unpacker, buffer), (part, (len, stored))| {
                let unpacker = unpacker.as_mut().map_err(|e| e.to_string())?;
                buffer.clear();
                buffer.reserve(*len);
                match unpacker.decompress_to_buffer(&self.map[stored.clone()], buffer) {
                    Ok(n) if n == *len => f(part, buffer),
                    _ => Err(bad("damaged data")),
                }
            },
        )
    }

    /// Fills a table with the content of a section.
    fn copy(&self, name: &str, table: &mut [u8]) -> Result<(), String> {
        struct Target(*mut u8);
        // SAFETY: every part writes to its own range.
        unsafe impl Sync for Target {}
        let (target, len) = (Target(table.as_mut_ptr()), table.len());
        self.each_part(name, len.div_ceil(PART), |part, bytes| {
            let target = &target;
            let range = part * PART..((part + 1) * PART).min(len);
            if range.len() != bytes.len() {
                return Err(format!("{}: wrong amount of data in section {name}", self.path.display()));
            }
            // Untouched memory is zero already and need not be claimed.
            if bytes.iter().any(|&b| b != 0) {
                // SAFETY: the range lies within the table.
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), target.0.add(range.start), bytes.len()) };
            }
            Ok(())
        })
    }

    /// The whole content of a small section.
    fn section(&self, name: &str) -> Result<Vec<u8>, String> {
        let len = self.sections.get(name).map_or(0, |parts| parts.iter().map(|p| p.0).sum());
        let mut all = vec![0; len];
        self.copy(name, &mut all)?;
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::MAX_PLAYERS;
    use crate::cards::{NUM_COMBOS, parse_cards};
    use std::time::Duration;

    /// A file name of its own; the file is removed at the end.
    struct Temporary(PathBuf);

    impl Temporary {
        fn new(name: &str) -> Temporary {
            Temporary(std::env::temp_dir().join(format!("roker-{}-{name}.{EXTENSION}", std::process::id())))
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    const TURN: &str = "[spot]\nboard = \"Ks9s4d3h\"\npot = 6\nstacks = [20, 20]\nnames = [\"BB\", \"BTN\"]\n\
        ranges = [\"99-66,AJs-A9s,KTs+,QTs+,T9s\", \"99+,ATs+,KTs+,QJs,T8s+\"]\n\
        [postflop]\nbet = [\"33%\", \"75%\"]\nraise = [\"60%\"]\nmax_raises = 1\n";
    const PUSH_FOLD: &str = "[game]\nstacks = [8, 5, 14]\nante = 0.125\n[preflop]\nopen = \"allin\"\nlimp = \"none\"\n";

    fn new(toml: &str) -> Solution {
        Solution::new(&Config::from_toml(toml).unwrap(), &|_| {}).unwrap()
    }

    fn load(path: &Path) -> Result<Solution, String> {
        Solution::load(path, None, &|_| {})
    }

    /// Works on a solve until it has done so many steps in total.
    fn solve_to(solution: &mut Solution, steps: u64) {
        solution.limits.steps = steps;
        solution.advance(Duration::from_secs(600), &|| false);
        assert_eq!(solution.steps(), steps);
    }

    fn tables(s: &Solution) -> Vec<Vec<u8>> {
        dispatch!(&s.solver, e => e.tables().map(|t| t.1.to_vec()).into(), s => s.tables().into_iter().map(|t| t.1.to_vec()).collect())
    }

    /// Stopping, storing, loading and going on must lead to exactly the same tables as going on
    /// without a break.
    #[track_caller]
    fn check_resuming(name: &str, toml: &str, steps: [u64; 2]) {
        let file = Temporary::new(name);
        let mut whole = new(toml);
        solve_to(&mut whole, steps[1]);
        let mut part = new(toml);
        solve_to(&mut part, steps[0]);
        part.save(&file.0, false).unwrap();
        let header = Header::read(&file.0).unwrap();
        assert_eq!((header.steps, header.kind, header.resumable), (steps[0], part.kind(), true));
        drop(part);
        let mut rest = load(&file.0).unwrap();
        assert_eq!((rest.steps(), rest.kind()), (steps[0], whole.kind()));
        assert!(tables(&rest) != tables(&whole));
        solve_to(&mut rest, steps[1]);
        assert!(tables(&rest) == tables(&whole), "tables differ after resuming {name}");
    }

    #[test]
    fn exact_solves_continue_where_they_stopped() {
        for compress in [true, false] {
            let toml = format!("{TURN}[solve]\ntarget = 0\ncompress = {compress}\n");
            check_resuming(&format!("exact-{compress}"), &toml, [9, 24]);
        }
    }

    /// With a single thread, sampling is reproducible too.
    #[test]
    fn sampled_solves_continue_where_they_stopped() {
        let alone = "[solve]\nengine = \"sampling\"\nthreads = 1\n";
        check_resuming("local", &format!("{TURN}[abstraction]\nriver = 20\n{alone}"), [1500, 3000]);
        check_resuming("lossless", &format!("{TURN}[abstraction]\nriver = 0\n{alone}"), [1500, 3000]);
        check_resuming("push-fold", &format!("{PUSH_FOLD}{alone}"), [1500, 3000]);
    }

    #[test]
    fn gains_are_noted_without_touching_the_rest() {
        let file = Temporary::new("gains");
        let mut solution = new(&format!("{TURN}[solve]\ntarget = 0\n"));
        solve_to(&mut solution, 12);
        solution.save(&file.0, false).unwrap();
        let gains = solution.measure_gains(Duration::ZERO, &|| false).unwrap();
        Header::note_gains(&file.0, gains.clone()).unwrap();
        let again = load(&file.0).unwrap();
        assert!(tables(&again) == tables(&solution));
        assert_eq!(again.gains.unwrap().gain, gains.gain);
    }

    #[test]
    fn strategies_can_be_kept_alone() {
        for (name, extra, steps) in [("exact", "", 30), ("sampled", "engine = \"sampling\"", 20_000)] {
            let (full, small) = (Temporary::new(&format!("{name}-full")), Temporary::new(&format!("{name}-small")));
            let mut whole = new(&format!("{TURN}[solve]\ntarget = 0\n{extra}\n"));
            solve_to(&mut whole, steps);
            whole.save(&full.0, false).unwrap();
            whole.save(&small.0, true).unwrap();
            let size = |f: &Temporary| std::fs::metadata(&f.0).unwrap().len();
            assert!(size(&small) * 2 < size(&full), "{name}: {} and {} bytes", size(&small), size(&full));

            let kept = load(&small.0).unwrap();
            assert!(!kept.resumable && kept.steps() == steps && kept.history.len() == whole.history.len());
            for (line, board) in [("", "Ks9s4d3h"), ("x b75%", "Ks9s4d3h"), ("x b33% c / x b75%", "Ks9s4d3hAc")] {
                let board = parse_cards(board).unwrap();
                let views = [&whole, &kept].map(|s| s.view(s.follow(line).unwrap(), &board, Duration::ZERO).unwrap());
                let hero = views[0].player.unwrap();
                let mut compared = 0;
                for (a, b) in views[0].choices.iter().zip(&views[1].choices) {
                    assert!((a.frequency - b.frequency).abs() < 0.01, "{name} {line}: {} {}", a.frequency, b.frequency);
                    for c in (0..NUM_COMBOS).filter(|&c| views[0].seats[hero].reach[c] > 0.0) {
                        assert!((a.strategy[c] - b.strategy[c]).abs() < 0.006);
                        compared += 1;
                    }
                }
                assert!(compared > 100);
            }
        }
    }

    #[test]
    fn stored_games_keep_everybody() {
        let file = Temporary::new("players");
        let mut s = new(PUSH_FOLD);
        solve_to(&mut s, 5_000);
        s.save(&file.0, true).unwrap();
        let kept = load(&file.0).unwrap();
        for line in ["", "f", "a f", "a a"] {
            let [a, b] = [&s, &kept].map(|s| s.view(s.follow(line).unwrap(), &[], Duration::ZERO).unwrap());
            assert!(a.seats.len() <= MAX_PLAYERS && a.seats.len() == b.seats.len());
            for (x, y) in a.choices.iter().zip(&b.choices) {
                assert!(x.option.label == y.option.label && (x.frequency - y.frequency).abs() < 0.01);
            }
        }
    }

    #[test]
    fn damage_is_noticed() {
        let file = Temporary::new("damaged");
        let river = "[spot]\nboard = \"KsQd7h4c2s\"\npot = 4\nstacks = [9, 9]\nranges = [\"AA,KQ,87s\", \"KK,AQ,JTs\"]\n\
            [postflop]\nbet = [\"50%\", \"100%\"]\n";
        let mut s = new(river);
        solve_to(&mut s, 5);
        s.save(&file.0, false).unwrap();
        let good = std::fs::read(&file.0).unwrap();
        assert!(load(&file.0).is_ok());
        let content = 16 + Header::length(&good).unwrap();
        let try_with = |bytes: &[u8]| {
            std::fs::write(&file.0, bytes).unwrap();
            load(&file.0).err()
        };
        for len in [0, 7, 16, 100, content, content + 3, (content + good.len()) / 2, good.len() - 1] {
            assert!(try_with(&good[..len]).is_some(), "cut off at {len} of {}", good.len());
        }
        let mut harmless = 0;
        for at in content..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 0x10;
            std::fs::write(&file.0, &bad).unwrap();
            // There are a few bits in a file that mean nothing.
            if let Ok(loaded) = load(&file.0) {
                assert!(tables(&loaded) == tables(&s), "byte {at} of {}", good.len());
                harmless += 1;
            }
        }
        assert!(harmless < 20, "{harmless} changes went unnoticed");
        // Other bet sizes make another tree, which the tables do not fit.
        let json = String::from_utf8(good[16..content].to_vec()).unwrap();
        for (from, to, complaint) in
            [("\"100%\"", "\"120%\"", "different betting trees"), ("\"version\":1", "\"version\":9", "not supported")]
        {
            assert!(json.contains(from));
            let changed = json.replace(from, to);
            let bytes = [&good[..8], &(changed.len() as u64).to_le_bytes()[..], changed.as_bytes(), &good[content..]].concat();
            let error = try_with(&bytes).unwrap();
            assert!(error.contains(complaint), "{error}");
        }
    }

    #[test]
    fn files_are_replaced_as_a_whole() {
        let file = Temporary::new("replaced");
        let mut s = new(PUSH_FOLD);
        solve_to(&mut s, 100);
        std::fs::write(&file.0, "something else").unwrap();
        s.save(&file.0, true).unwrap();
        assert!(Header::read(&file.0).is_ok() && !temporary(&file.0).exists());
        // A folder that cannot be made is reported, not ignored.
        assert!(s.save(&file.0.join("inside.rkr"), true).is_err());
    }
}
