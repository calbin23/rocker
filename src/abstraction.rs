//! Card abstraction: groups strategically similar hands into buckets, per street.
//!
//! * River: hands are compared by their equity against each of eight groups of starting
//!   hands ("opponent cluster hand strength").
//! * Flop and turn: hands are compared by the distribution of their equity on the river,
//!   given as 16 quantile means. The Euclidean distance between two such vectors is the
//!   Wasserstein-2 distance between the distributions, so draws and made hands of equal
//!   average equity are told apart.
//!
//! Every canonical board has a list of the buckets that occur on it and one row with the place
//! of each of the 1326 hole-card combinations in that list. Building all rows takes seconds;
//! they are cached on disk and memory-mapped.

use crate::betting::{FLOP, RIVER, STREET_NAMES, TURN};
use crate::cards::*;
use crate::eval::evaluator;
use crate::iso::BoardIndex;
use crate::kmeans::{Centroids, kmeans};
use crate::rng::Rng;
use crate::simd::{F8, LANES};
use crate::table::as_bytes;
use rayon::prelude::*;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

/// Marks hands that share a card with the board.
pub const BLOCKED: u16 = u16::MAX;
const VERSION: u32 = 2;
/// River equities are stored in steps of 1/239.
const LEVELS: usize = 240;
const NO_EQUITY: u8 = 255;
const QUANTILES: usize = 16;
const OPPONENT_CLUSTERS: usize = 8;
const TRAINING_POINTS: usize = 400_000;

static INDICES: [LazyLock<BoardIndex>; 3] =
    [LazyLock::new(|| BoardIndex::new(3)), LazyLock::new(|| BoardIndex::new(4)), LazyLock::new(|| BoardIndex::new(5))];

/// Canonical boards of a postflop street.
pub fn boards(street: u8) -> &'static BoardIndex {
    &INDICES[street as usize - 1]
}

/// Which bucket every combo is in on every one of a set of boards.
#[derive(Clone, Default)]
pub struct Assignment {
    /// Start of each board's part of `lists`, and the end.
    pub starts: Vec<u32>,
    /// Buckets that occur on each board, in ascending order.
    pub lists: Vec<u16>,
    /// `[board][combo]`: place of the combo's bucket in the board's list.
    pub places: Vec<u16>,
}

impl Assignment {
    /// From `[board][combo]` buckets.
    fn new(mut buckets: Vec<u16>) -> Assignment {
        let lists: Vec<Vec<u16>> = buckets
            .par_chunks_mut(NUM_COMBOS)
            .map(|row| {
                let mut list: Vec<u16> = row.iter().copied().filter(|&b| b != BLOCKED).collect();
                list.sort_unstable();
                list.dedup();
                for b in row.iter_mut().filter(|b| **b != BLOCKED) {
                    *b = list.binary_search(b).unwrap() as u16;
                }
                list
            })
            .collect();
        let mut starts = vec![0u32];
        lists.iter().for_each(|l| starts.push(starts.last().unwrap() + l.len() as u32));
        Assignment { starts, lists: lists.concat(), places: buckets }
    }

    /// Whether all places and buckets exist, for assignments that come from a file.
    pub fn is_sound(&self, count: usize) -> bool {
        self.starts.first() == Some(&0)
            && self.starts.last() == Some(&(self.lists.len() as u32))
            && self.places.len() == (self.starts.len() - 1) * NUM_COMBOS
            && self.lists.iter().all(|&b| (b as usize) < count)
            && self.starts.windows(2).zip(self.places.chunks_exact(NUM_COMBOS)).all(|(range, places)| {
                range[0] <= range[1] && places.iter().all(|&p| p == BLOCKED || (p as u32) < range[1] - range[0])
            })
    }

    fn view(&self) -> AssignmentView<'_> {
        AssignmentView { starts: &self.starts, lists: &self.lists, places: &self.places }
    }
}

#[derive(Clone, Copy)]
struct AssignmentView<'a> {
    starts: &'a [u32],
    lists: &'a [u16],
    places: &'a [u16],
}

impl<'a> AssignmentView<'a> {
    #[inline]
    fn board(&self, id: usize, order: &'static [u16; NUM_COMBOS]) -> BoardBuckets<'a> {
        BoardBuckets {
            present: &self.lists[self.starts[id] as usize..self.starts[id + 1] as usize],
            places: self.places[id * NUM_COMBOS..][..NUM_COMBOS].try_into().unwrap(),
            order,
        }
    }
}

enum Storage {
    Memory(Assignment),
    File { map: memmap2::Mmap, header: Header },
}

/// The buckets of one street.
pub struct Buckets {
    pub street: u8,
    pub centroids: Centroids,
    storage: Storage,
}

/// Buckets of all hands on one concrete board.
#[derive(Clone, Copy)]
pub struct BoardBuckets<'a> {
    /// Buckets that occur on the board, in ascending order.
    pub present: &'a [u16],
    /// Place in `present`, by position of a combo in `order`.
    places: &'a [u16; NUM_COMBOS],
    order: &'static [u16; NUM_COMBOS],
}

impl BoardBuckets<'_> {
    /// Place of a combo's bucket in `present`, or [`BLOCKED`].
    #[inline(always)]
    pub fn place(&self, combo: usize) -> u16 {
        self.places[self.order[combo] as usize]
    }

    /// Bucket of a combo, or [`BLOCKED`].
    #[inline(always)]
    pub fn get(&self, combo: usize) -> u16 {
        match self.place(combo) {
            BLOCKED => BLOCKED,
            place => self.present[place as usize],
        }
    }

    /// Asks for the data early; it comes from tables far larger than the caches.
    pub fn prefetch(&self) {
        self.places.chunks(32).for_each(|line| crate::simd::prefetch(line.as_ptr(), false));
    }
}

impl Buckets {
    pub fn len(&self) -> usize {
        self.centroids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.centroids.is_empty()
    }

    fn view(&self) -> AssignmentView<'_> {
        match &self.storage {
            Storage::Memory(a) => a.view(),
            Storage::File { map, header } => header.view(map),
        }
    }

    #[inline]
    pub fn board(&self, board: &[Card]) -> BoardBuckets<'_> {
        let (id, perm) = boards(self.street).lookup(board);
        self.view().board(id, &COMBO_PERMS[perm])
    }
}

/// Buckets made for the runouts of one starting board only. All of them describe situations
/// that can come up, so a few of them tell hands apart as well as many general ones.
pub struct LocalBuckets {
    known: usize,
    count: usize,
    /// By runout, that is its cards as digits in base 52.
    assignment: Assignment,
}

impl LocalBuckets {
    /// Groups the hands of a later street after `board`. `weights` says how likely each hand
    /// is to be held by anyone at the start.
    pub fn new(board: &[Card], street: u8, count: usize, weights: &[f32; NUM_COMBOS]) -> LocalBuckets {
        let known = board.len();
        let extra = street as usize + 2 - known;
        assert!((1..=2).contains(&extra), "there are runouts to group");
        let mask = cards_mask(board);
        let deck: Vec<Card> = (0..52).map(Card).filter(|c| c.mask() & mask == 0).collect();
        // The order of the cards does not matter, so each set is only looked at once.
        let mut runouts: Vec<Vec<Card>> = deck.iter().map(|&c| vec![c]).collect();
        if extra == 2 {
            runouts = deck.iter().flat_map(|&a| deck.iter().filter(move |b| b.0 > a.0).map(move |&b| vec![a, b])).collect();
        }
        let lanes = opponents_on(board, weights);
        let dims = dims(street);
        let features = |scratch: &mut Scratch, runout: &[Card]| {
            let mut full = [board, runout].concat();
            if street == RIVER {
                scratch.river_features(full.try_into().unwrap(), &lanes);
                return;
            }
            let mask = cards_mask(&full);
            scratch.histogram.fill([0; 256]);
            for c in (0..52).map(Card).filter(|c| c.mask() & mask == 0) {
                full.push(c);
                scratch.equity_by_group(full[..].try_into().unwrap(), &lanes);
                full.pop();
                for &hand in &scratch.live {
                    let level = (mean(scratch.equity[hand as usize]) * (LEVELS - 1) as f32).round() as usize;
                    scratch.histogram[hand as usize][level] += 1;
                }
            }
            scratch.live.clear();
            scratch.live.extend((0..NUM_COMBOS as u16).filter(|&c| COMBO_MASKS[c as usize] & mask == 0));
            scratch.quantile_features();
        };
        // Every hand counts in proportion to its weight; all of them if there is room.
        let largest = weights.iter().copied().fold(0.0, f32::max);
        let expected = weights.iter().sum::<f32>() / largest * runouts.len() as f32;
        let rate = (TRAINING_POINTS as f32 / expected).min(1.0) / largest;
        let points: Vec<Vec<f32>> = runouts
            .par_iter()
            .enumerate()
            .map_init(Scratch::new, |scratch, (i, runout)| {
                features(scratch, runout);
                let mut rng = Rng::new(i as u64, 0x6c6f);
                let mut points = Vec::new();
                for &hand in &scratch.live {
                    if rng.uniform() < rate * weights[hand as usize] {
                        points.extend_from_slice(scratch.feature(hand as usize, dims));
                    }
                }
                points
            })
            .collect();
        let points = points.concat();
        let centroids = kmeans(&points, dims, count.min(points.len() / dims), 40, street as u64);

        let mut rows = vec![BLOCKED; NUM_CARDS.pow(extra as u32) * NUM_COMBOS];
        let found: Vec<Vec<u16>> = runouts
            .par_iter()
            .map_init(Scratch::new, |scratch, runout| {
                features(scratch, runout);
                let mut row = vec![BLOCKED; NUM_COMBOS];
                for &hand in &scratch.live {
                    row[hand as usize] = centroids.nearest(scratch.feature(hand as usize, dims)).0 as u16;
                }
                row
            })
            .collect();
        for (runout, row) in runouts.iter_mut().zip(found) {
            rows[runout_index(runout) * NUM_COMBOS..][..NUM_COMBOS].copy_from_slice(&row);
            runout.reverse();
            rows[runout_index(runout) * NUM_COMBOS..][..NUM_COMBOS].copy_from_slice(&row);
        }
        LocalBuckets { known, count: centroids.len(), assignment: Assignment::new(rows) }
    }

    /// Puts stored buckets back together. `known` is the number of cards of the starting board.
    pub fn from_assignment(known: usize, count: usize, assignment: Assignment) -> LocalBuckets {
        LocalBuckets { known, count, assignment }
    }

    pub fn assignment(&self) -> &Assignment {
        &self.assignment
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    #[inline]
    pub fn board(&self, board: &[Card]) -> BoardBuckets<'_> {
        // The first permutation changes nothing.
        self.assignment.view().board(runout_index(&board[self.known..]), &COMBO_PERMS[0])
    }
}

fn runout_index(cards: &[Card]) -> usize {
    cards.iter().fold(0, |i, c| i * NUM_CARDS + c.0 as usize)
}

/// Sorts the hands that may be held on a flop or turn into eight groups by how their equity
/// is distributed over the rivers. Vectors as for [`OPPONENT_LANES`], times the weights.
fn opponents_on(board: &[Card], weights: &[f32; NUM_COMBOS]) -> Box<[F8; NUM_COMBOS]> {
    let even = Box::new(std::array::from_fn(|c| F8::splat(weights[c])));
    let mask = cards_mask(board);
    let mut s = Scratch::new();
    let mut full = board.to_vec();
    let deck = || (0..52).map(Card).filter(|c| c.mask() & mask == 0);
    let mut count = |full: &[Card]| {
        s.equity_by_group(full.try_into().unwrap(), &even);
        for &hand in &s.live {
            let level = (s.equity[hand as usize].to_array()[0] * (LEVELS - 1) as f32).round() as usize;
            s.histogram[hand as usize][level] += 1;
        }
    };
    for a in deck() {
        full.push(a);
        if full.len() == 5 {
            count(&full);
        } else {
            for b in deck().filter(|b| b.0 > a.0) {
                full.push(b);
                count(&full);
                full.pop();
            }
        }
        full.pop();
    }
    s.live.clear();
    s.live.extend((0..NUM_COMBOS as u16).filter(|&c| COMBO_MASKS[c as usize] & mask == 0));
    s.quantile_features();
    let held: Vec<usize> = s.live.iter().map(|&h| h as usize).filter(|&h| weights[h] > 0.0).collect();
    let points: Vec<f32> = held.iter().flat_map(|&h| s.feature(h, QUANTILES).to_vec()).collect();
    let clusters = kmeans(&points, QUANTILES, OPPONENT_CLUSTERS.min(held.len()), 100, 0);
    let mut lanes = Box::new([F8::zero(); NUM_COMBOS]);
    for h in held {
        let cluster = clusters.nearest(s.feature(h, QUANTILES)).0;
        lanes[h] = F8::from(std::array::from_fn(|lane| if lane == cluster { weights[h] } else { 0.0 }));
    }
    lanes
}

fn mean(v: F8) -> f32 {
    v.sum() / LANES as f32
}

/// Finds or builds the buckets for the requested sizes (one per postflop street, 0 to skip).
/// `progress` receives a message before every slow step.
pub fn prepare(counts: [usize; 3], progress: &dyn Fn(&str)) -> Result<[Option<Arc<Buckets>>; 3], String> {
    let mut result = [None, None, None];
    let mut builder = Builder::default();
    for street in [RIVER, TURN, FLOP] {
        let i = street as usize - 1;
        if counts[i] == 0 {
            continue;
        }
        if !(2..BLOCKED as usize).contains(&counts[i]) {
            return Err(format!("the number of {} buckets must be between 2 and 65534", STREET_NAMES[street as usize]));
        }
        let path = cache_path(street, counts[i]);
        let buckets = match path.as_ref().and_then(|p| read(p, street)) {
            Some(b) => b,
            None => {
                progress(&format!("grouping {} hands into {} buckets", STREET_NAMES[street as usize], counts[i]));
                let b = builder.build(street, counts[i]);
                store(b, path)
            }
        };
        result[i] = Some(Arc::new(buckets));
    }
    Ok(result)
}

/// Buckets with given centroids, as stored in a solve. Uses the cache if it matches.
pub fn restore(street: u8, rows: &[f32], progress: &dyn Fn(&str)) -> Buckets {
    let centroids = Centroids::new(rows, dims(street));
    if let Some(b) = cache_path(street, centroids.len()).and_then(|p| read(&p, street))
        && b.centroids.rows() == rows
    {
        return b;
    }
    progress(&format!("restoring {} {} buckets", centroids.len(), STREET_NAMES[street as usize]));
    Builder::default().assign(street, centroids)
}

fn dims(street: u8) -> usize {
    if street == RIVER { OPPONENT_CLUSTERS } else { QUANTILES }
}

/// `$ROKER_CACHE`, or `roker` in the user's cache directory.
pub fn cache_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    var("ROKER_CACHE")
        .or_else(|| var("XDG_CACHE_HOME").map(|d| d.join("roker")))
        .or_else(|| var("HOME").map(|d| d.join(".cache/roker")))
        .or_else(|| var("LOCALAPPDATA").map(|d| d.join("roker")))
}

fn cache_path(street: u8, count: usize) -> Option<PathBuf> {
    Some(cache_dir()?.join(format!("{}-{count}.buckets", STREET_NAMES[street as usize])))
}

const MAGIC: &[u8; 8] = b"ROKERBKT";

/// A cache file is the magic followed by these numbers (as `u64`), the centroids, and the
/// parts of the [`Assignment`], each part starting at a multiple of 64 bytes.
#[derive(Clone, Copy)]
struct Header {
    version: usize,
    count: usize,
    dims: usize,
    boards: usize,
    listed: usize,
    checksum: u64,
}

impl Header {
    fn read(bytes: &[u8]) -> Option<Header> {
        let number = |i: usize| Some(u64::from_le_bytes(bytes.get(8 * i..8 * i + 8)?.try_into().ok()?));
        let size = |i: usize| number(i).and_then(|n| usize::try_from(n).ok());
        Some(Header { version: size(1)?, count: size(2)?, dims: size(3)?, boards: size(4)?, listed: size(5)?, checksum: number(6)? })
    }

    /// Where the centroids, starts, lists and places are, in bytes.
    fn parts(&self) -> [std::ops::Range<usize>; 4] {
        let mut at: usize = 56;
        [self.count * self.dims * 4, (self.boards + 1) * 4, self.listed * 2, self.boards * NUM_COMBOS * 2].map(|len| {
            let start = at.next_multiple_of(64);
            at = start + len;
            start..at
        })
    }

    fn view<'a>(&self, map: &'a [u8]) -> AssignmentView<'a> {
        let [_, starts, lists, places] = self.parts();
        // SAFETY: parts are aligned to 64 bytes within a page-aligned map, and every bit
        // pattern is a valid integer.
        unsafe {
            AssignmentView {
                starts: std::slice::from_raw_parts(map[starts].as_ptr().cast(), self.boards + 1),
                lists: std::slice::from_raw_parts(map[lists].as_ptr().cast(), self.listed),
                places: std::slice::from_raw_parts(map[places].as_ptr().cast(), self.boards * NUM_COMBOS),
            }
        }
    }
}

fn checksum(a: AssignmentView) -> u64 {
    let sum = |values: &[u8]| -> u64 {
        let parts: Vec<u64> = values
            .par_chunks(1 << 21)
            .map(|c| {
                c.chunks_exact(2).fold(0xcbf2_9ce4_8422_2325u64, |h, x| {
                    (h ^ u16::from_le_bytes([x[0], x[1]]) as u64).wrapping_mul(0x100_0000_01b3)
                })
            })
            .collect();
        parts.into_iter().fold(0, |h, x| h.rotate_left(5) ^ x)
    };
    [as_bytes(a.starts), as_bytes(a.lists), as_bytes(a.places)].into_iter().fold(0, |h, part| h.rotate_left(17) ^ sum(part))
}

fn read(path: &std::path::Path, street: u8) -> Option<Buckets> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: cache files are replaced atomically and never modified in place.
    let map = unsafe { memmap2::Mmap::map(&file) }.ok()?;
    if !map.starts_with(MAGIC) {
        return None;
    }
    let header = Header::read(&map)?;
    let fits = header.version == VERSION as usize && header.dims == dims(street) && header.boards == boards(street).len();
    if !fits || header.count > u16::MAX as usize || header.listed > map.len() || map.len() != header.parts()[3].end {
        return None;
    }
    let floats = map[header.parts()[0].clone()].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
    let centroids = Centroids::new(&floats.collect::<Vec<_>>(), header.dims);
    let intact = checksum(header.view(&map)) == header.checksum;
    intact.then_some(Buckets { street, centroids, storage: Storage::File { map, header } })
}

/// Writes new buckets to the cache and maps them. Without a usable cache they stay in memory.
fn store(buckets: Buckets, path: Option<PathBuf>) -> Buckets {
    let write = |path: &PathBuf, temporary: &PathBuf| -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let mut out = std::io::BufWriter::new(std::fs::File::create(temporary)?);
        let a = buckets.view();
        let header = Header {
            version: VERSION as usize,
            count: buckets.len(),
            dims: dims(buckets.street),
            boards: a.starts.len() - 1,
            listed: a.lists.len(),
            checksum: checksum(a),
        };
        out.write_all(MAGIC)?;
        for x in [header.version, header.count, header.dims, header.boards, header.listed] {
            out.write_all(&(x as u64).to_le_bytes())?;
        }
        out.write_all(&header.checksum.to_le_bytes())?;
        let centroids = buckets.centroids.rows();
        let contents = [as_bytes(&centroids), as_bytes(a.starts), as_bytes(a.lists), as_bytes(a.places)];
        let mut at = 56;
        for (part, bytes) in header.parts().into_iter().zip(contents) {
            out.write_all(&vec![0; part.start - at])?;
            out.write_all(bytes)?;
            at = part.end;
        }
        out.flush()?;
        drop(out);
        std::fs::rename(temporary, path)
    };
    let Some(path) = path.filter(|_| cfg!(target_endian = "little")) else { return buckets };
    let temporary = path.with_extension(format!("tmp{}", std::process::id()));
    if write(&path, &temporary).is_err() {
        // Probably the disk is full, which half a file would only make worse.
        let _ = std::fs::remove_file(&temporary);
        return buckets;
    }
    read(&path, buckets.street).unwrap_or(buckets)
}

/// Shares the river equities between streets.
#[derive(Default)]
struct Builder {
    /// Equity against a random hand per canonical river board and combo.
    equities: Vec<u8>,
}

impl Builder {
    fn build(&mut self, street: u8, count: usize) -> Buckets {
        self.prepare(street);
        let index = boards(street);
        // Draw boards by how many concrete boards they stand for, and a few hands on each.
        let total: u64 = (0..index.len()).map(|i| index.weight(i) as u64).sum();
        let hands_per_board = match street {
            FLOP => 256,
            TURN => 32,
            _ => 8,
        };
        let draws = TRAINING_POINTS / hands_per_board;
        let mut chosen = vec![0u32; index.len()];
        let mut rng = Rng::new(street as u64, 0x7472);
        let mut picks: Vec<u64> = (0..draws).map(|_| (rng.uniform64() * total as f64) as u64).collect();
        picks.sort_unstable();
        let (mut board, mut upto) = (0, index.weight(0) as u64);
        for p in picks {
            while p >= upto {
                board += 1;
                upto += index.weight(board) as u64;
            }
            chosen[board] += 1;
        }
        let jobs: Vec<(usize, u32)> = chosen.into_iter().enumerate().filter(|j| j.1 > 0).collect();
        let points: Vec<Vec<f32>> = jobs
            .par_iter()
            .map_init(Scratch::new, |scratch, &(id, times)| {
                let mut rng = Rng::new(id as u64, 0x6861);
                self.features(street, index.board(id), scratch);
                let mut points = Vec::new();
                for _ in 0..times as usize * hands_per_board {
                    let hand = scratch.live[rng.below(scratch.live.len())] as usize;
                    points.extend_from_slice(scratch.feature(hand, dims(street)));
                }
                points
            })
            .collect();
        let centroids = kmeans(&points.concat(), dims(street), count, 40, street as u64);
        self.assign(street, centroids)
    }

    /// Puts every hand on every board into the bucket of the nearest centroid.
    fn assign(&mut self, street: u8, centroids: Centroids) -> Buckets {
        self.prepare(street);
        let index = boards(street);
        let mut rows = vec![BLOCKED; index.len() * NUM_COMBOS];
        rows.par_chunks_mut(NUM_COMBOS).enumerate().for_each_init(Scratch::new, |scratch, (id, row)| {
            self.features(street, index.board(id), scratch);
            for &hand in &scratch.live {
                row[hand as usize] = centroids.nearest(scratch.feature(hand as usize, dims(street))).0 as u16;
            }
        });
        Buckets { street, centroids, storage: Storage::Memory(Assignment::new(rows)) }
    }

    fn prepare(&mut self, street: u8) {
        if street != RIVER && self.equities.is_empty() {
            self.equities = river_equities();
        }
    }

    /// Fills `scratch.live` and `scratch.features` for one canonical board.
    fn features(&self, street: u8, board: &[Card], s: &mut Scratch) {
        if street == RIVER {
            s.river_features(board.try_into().unwrap(), &OPPONENT_LANES);
            return;
        }
        let mask = cards_mask(board);
        s.live.clear();
        s.live.extend((0..NUM_COMBOS as u16).filter(|&c| COMBO_MASKS[c as usize] & mask == 0));
        s.histogram.fill([0; 256]);
        let rivers = boards(RIVER);
        let mut full = board.to_vec();
        let deal = |full: &[Card], s: &mut Scratch| {
            let (id, perm) = rivers.lookup(full);
            let row = &self.equities[id * NUM_COMBOS..][..NUM_COMBOS];
            let perm = &COMBO_PERMS[perm];
            for &hand in &s.live {
                s.histogram[hand as usize][row[perm[hand as usize] as usize] as usize] += 1;
            }
        };
        let deck = || (0..52).map(Card).filter(|c| mask & c.mask() == 0);
        for a in deck() {
            full.push(a);
            if street == TURN {
                deal(&full, s);
            } else {
                for b in deck().filter(|b| b.0 > a.0) {
                    full.push(b);
                    deal(&full, s);
                    full.pop();
                }
            }
            full.pop();
        }
        s.quantile_features();
    }
}

/// Mean value within each of `QUANTILES` equally likely slices of a distribution over
/// equity levels, scaled to `0..=1`.
fn quantiles(histogram: &[u16; 256], out: &mut [f32]) {
    let total: u32 = histogram[..LEVELS].iter().map(|&n| n as u32).sum();
    // Counting in units of 1/QUANTILES keeps the slices exact.
    let slice = total;
    let (mut filled, mut sum, mut k) = (0u32, 0u64, 0);
    for (block, counts) in histogram[..LEVELS].chunks_exact(4).enumerate() {
        if counts == [0; 4] {
            continue;
        }
        for (i, &n) in counts.iter().enumerate() {
            let level = (block * 4 + i) as u64;
            let mut left = n as u32 * QUANTILES as u32;
            while left > 0 {
                let take = left.min(slice - filled);
                filled += take;
                sum += take as u64 * level;
                left -= take;
                if filled == slice {
                    out[k] = sum as f32 / (slice as f32 * (LEVELS - 1) as f32);
                    (filled, sum, k) = (0, 0, k + 1);
                }
            }
        }
    }
    debug_assert_eq!(k, QUANTILES);
}

struct Scratch {
    strength: Box<[u16; NUM_COMBOS]>,
    /// Hands not blocked by the board; sorted by strength after `equity_by_group`.
    live: Vec<u16>,
    keys: [Vec<u32>; 2],
    equity: Vec<F8>,
    features: Vec<f32>,
    histogram: Vec<[u16; 256]>,
}

impl Scratch {
    fn new() -> Scratch {
        Scratch {
            strength: Box::new([0; NUM_COMBOS]),
            live: Vec::with_capacity(NUM_COMBOS),
            keys: [Vec::with_capacity(NUM_COMBOS), vec![0; NUM_COMBOS]],
            equity: vec![F8::zero(); NUM_COMBOS],
            features: vec![0.0; NUM_COMBOS * QUANTILES],
            histogram: vec![[0; 256]; NUM_COMBOS],
        }
    }

    fn feature(&self, hand: usize, dims: usize) -> &[f32] {
        &self.features[hand * dims..][..dims]
    }

    /// Equities against eight sets of hands on a full board.
    fn river_features(&mut self, board: [Card; 5], lanes: &[F8; NUM_COMBOS]) {
        self.equity_by_group(board, lanes);
        for &hand in &self.live {
            let at = hand as usize * OPPONENT_CLUSTERS;
            self.features[at..at + OPPONENT_CLUSTERS].copy_from_slice(&self.equity[hand as usize].to_array());
        }
    }

    /// Turns the histograms of all live hands into quantile means.
    fn quantile_features(&mut self) {
        for &hand in &self.live {
            let hand = hand as usize;
            quantiles(&self.histogram[hand], &mut self.features[hand * QUANTILES..][..QUANTILES]);
        }
    }

    /// Equity of every live hand on a full board against eight sets of opponent hands;
    /// `lanes[c]` says which sets contain combo `c`.
    fn equity_by_group(&mut self, board: [Card; 5], lanes: &[F8; NUM_COMBOS]) {
        evaluator().eval_all(board, &mut self.strength);
        // Radix sort by strength (13 bits).
        let [keys, other] = &mut self.keys;
        keys.clear();
        keys.extend(self.strength.iter().enumerate().filter(|(_, s)| **s > 0).map(|(c, &s)| (s as u32) << 16 | c as u32));
        let n = keys.len();
        for shift in [16, 23] {
            let digit = |k: u32| (k >> shift & 127) as usize;
            let mut ends = [0u32; 128];
            keys.iter().for_each(|&k| ends[digit(k)] += 1);
            let mut start = 0;
            for e in &mut ends {
                (*e, start) = (start, start + *e);
            }
            for &k in keys.iter() {
                let to = &mut ends[digit(k)];
                other[*to as usize] = k;
                *to += 1;
            }
            keys.copy_from_slice(&other[..n]);
        }
        self.live.clear();
        self.live.extend(keys.iter().map(|&k| k as u16));

        let sum_over = |all: &F8, by_card: &[F8; NUM_CARDS], hand: usize| {
            let [a, b] = COMBOS[hand].map(usize::from);
            *all - by_card[a] - by_card[b]
        };
        let add = |all: &mut F8, by_card: &mut [F8; NUM_CARDS], hand: usize| {
            *all += lanes[hand];
            COMBOS[hand].iter().for_each(|&c| by_card[c as usize] += lanes[hand]);
        };
        let empty = || (F8::zero(), [F8::zero(); NUM_CARDS]);
        let (mut every, mut every_card) = empty();
        self.live.iter().for_each(|&h| add(&mut every, &mut every_card, h as usize));
        let (mut below, mut below_card) = empty();
        let mut start = 0;
        while start < n {
            let strength = keys[start] >> 16;
            let end = start + keys[start..].iter().take_while(|&&k| k >> 16 == strength).count();
            let group = &self.live[start..end];
            for &h in group {
                self.equity[h as usize] = sum_over(&below, &below_card, h as usize);
            }
            group.iter().for_each(|&h| add(&mut below, &mut below_card, h as usize));
            for &h in group {
                let h = h as usize;
                // The hand itself was subtracted twice, once per card.
                let not_losing = sum_over(&below, &below_card, h) + lanes[h];
                let total = sum_over(&every, &every_card, h) + lanes[h];
                let equity = (self.equity[h] + not_losing) / (total + total);
                self.equity[h] = total.if_positive(equity, F8::splat(0.5));
            }
            start = end;
        }
    }
}

/// Equity against a random hand on every canonical river board, in steps of
/// `1 / (LEVELS - 1)`.
fn river_equities() -> Vec<u8> {
    let index = boards(RIVER);
    let one_group: Box<[F8; NUM_COMBOS]> = Box::new([F8::splat(1.0); NUM_COMBOS]);
    let mut table = vec![NO_EQUITY; index.len() * NUM_COMBOS];
    table.par_chunks_mut(NUM_COMBOS).enumerate().for_each_init(Scratch::new, |s, (id, row)| {
        s.equity_by_group(index.board(id).try_into().unwrap(), &one_group);
        for &h in &s.live {
            let equity = s.equity[h as usize].to_array()[0];
            row[h as usize] = (equity * (LEVELS - 1) as f32).round() as u8;
        }
    });
    table
}

/// Which of the eight opponent groups each combo belongs to, as one-hot vectors. The groups
/// come from clustering starting hands by their equity distribution over random boards.
static OPPONENT_LANES: LazyLock<Box<[F8; NUM_COMBOS]>> = LazyLock::new(|| {
    let index = boards(RIVER);
    let one_group: Box<[F8; NUM_COMBOS]> = Box::new([F8::splat(1.0); NUM_COMBOS]);
    // Every 16th board (about 8,400) pins the distributions down well enough.
    let ids: Vec<usize> = (0..index.len()).step_by(16).collect();
    let parts: Vec<Vec<[u32; LEVELS]>> = ids
        .par_chunks(ids.len().div_ceil(32))
        .map(|ids| {
            let mut s = Scratch::new();
            let mut counts = vec![[0u32; LEVELS]; NUM_CLASSES];
            for &id in ids {
                s.equity_by_group(index.board(id).try_into().unwrap(), &one_group);
                for &h in &s.live {
                    let level = (s.equity[h as usize].to_array()[0] * (LEVELS - 1) as f32).round() as usize;
                    counts[COMBO_CLASS[h as usize] as usize][level] += index.weight(id);
                }
            }
            counts
        })
        .collect();
    let mut points = Vec::new();
    for class in 0..NUM_CLASSES {
        let counts: [u64; LEVELS] = std::array::from_fn(|l| parts.iter().map(|p| p[class][l] as u64).sum());
        let total: u64 = counts.iter().sum();
        let mut histogram = [0u16; 256];
        // Rescaled to fit the quantile function's integers; rounding is irrelevant here.
        counts.iter().zip(&mut histogram).for_each(|(&n, h)| *h = (n * 40_000 / total) as u16);
        let mut features = [0.0; QUANTILES];
        quantiles(&histogram, &mut features);
        points.push(features);
    }
    let by_combo: Vec<f32> = COMBO_CLASS.iter().flat_map(|&c| points[c as usize]).collect();
    let clusters = kmeans(&by_combo, QUANTILES, OPPONENT_CLUSTERS, 100, 0);
    Box::new(std::array::from_fn(|c| {
        let cluster = clusters.nearest(&points[COMBO_CLASS[c] as usize]).0;
        F8::from(std::array::from_fn(|lane| (lane == cluster) as u8 as f32))
    }))
});

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(name: &str) -> usize {
        let c = parse_cards(name).unwrap();
        combo_index(c[0], c[1])
    }

    #[test]
    fn quantile_means() {
        let mut h = [0u16; 256];
        // Half the mass at 0, a quarter at 100, a quarter at 239; blocked runouts ignored.
        (h[0], h[100], h[239], h[255]) = (6, 3, 3, 9);
        let mut q = [0.0; QUANTILES];
        quantiles(&h, &mut q);
        assert_eq!(q[..8], [0.0; 8]);
        assert!(q[8..12].iter().all(|x| (x - 100.0 / 239.0).abs() < 1e-6));
        assert!(q[12..].iter().all(|x| (x - 1.0).abs() < 1e-6));
    }

    #[test]
    fn equity_against_groups_matches_enumeration() {
        let board: [Card; 5] = parse_cards("AsKd7h7c2d").unwrap().try_into().unwrap();
        let mut s = Scratch::new();
        s.equity_by_group(board, &OPPONENT_LANES);
        for hand in ["AhKh", "7s2s", "JcTc", "2c2h", "7d6d"].map(combo) {
            let (mut won, mut total) = ([0.0; 8], [0.0; 8]);
            for o in (0..NUM_COMBOS).filter(|&o| COMBO_MASKS[o] & (cards_mask(&board) | COMBO_MASKS[hand]) == 0) {
                let lane = OPPONENT_LANES[o].to_array().iter().position(|&x| x == 1.0).unwrap();
                total[lane] += 1.0;
                won[lane] += match s.strength[hand].cmp(&s.strength[o]) {
                    std::cmp::Ordering::Greater => 1.0,
                    std::cmp::Ordering::Equal => 0.5,
                    std::cmp::Ordering::Less => 0.0,
                };
            }
            for (lane, equity) in s.equity[hand].to_array().into_iter().enumerate() {
                assert!((equity - won[lane] / total[lane]).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn opponent_groups_are_ordered_by_strength() {
        let group = |name: &str| OPPONENT_LANES[combo(name)].to_array().iter().position(|&x| x == 1.0).unwrap();
        assert_eq!(group("AsAh"), 7);
        assert_eq!(group("2s7h"), 0);
        assert!(group("AsKs") > group("Ts9s") && group("Ts9s") > group("8s3h"));
    }

    #[test]
    fn nothing_is_left_of_a_file_that_cannot_be_stored() {
        let folder = std::env::temp_dir().join(format!("roker-{}-buckets", std::process::id()));
        // A folder in its place keeps the file from getting its name.
        let path = folder.join("flop-2.buckets");
        std::fs::create_dir_all(&path).unwrap();
        let none = Assignment { starts: vec![0], lists: Vec::new(), places: Vec::new() };
        let centroids = Centroids::new(&[0.0; 2 * QUANTILES], QUANTILES);
        let kept = store(Buckets { street: FLOP, centroids, storage: Storage::Memory(none) }, Some(path));
        let left = std::fs::read_dir(&folder).unwrap().count();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(matches!(kept.storage, Storage::Memory(_)) && left == 1);
    }

    /// Buckets for a few boards only; building everything is covered by `roker abstraction`.
    #[test]
    fn flop_buckets_separate_draws_from_made_hands() {
        let mut builder = Builder::default();
        builder.prepare(FLOP);
        let mut s = Scratch::new();
        builder.features(FLOP, &parse_cards("9s8s2d").unwrap(), &mut s);
        let f = |hand: &str, s: &Scratch| s.feature(combo(hand), QUANTILES).to_vec();
        let mean = |v: &[f32]| v.iter().sum::<f32>() / QUANTILES as f32;
        let distance = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum::<f32>().sqrt();
        let (draw, pair) = (f("KsQs", &s), f("Kd9c", &s));
        assert!((mean(&draw) - 0.66).abs() < 0.03, "{}", mean(&draw));
        // The draw ends up either strong or weak, top pair in between.
        assert!(draw[0] < 0.2 && draw[15] > 0.98 && pair[0] > draw[0] + 0.1);
        // Suit-isomorphic and near-identical hands are close, draws and pairs are not.
        assert!(distance(&f("Kc9h", &s), &pair) < 0.02);
        assert!(distance(&draw, &pair) > 0.3);
    }
}
