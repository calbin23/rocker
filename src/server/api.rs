//! What the interface can ask for. All answers are JSON, and errors look like `{"error": "..."}`.

use super::desk::{Desk, Found, Job, Live, Refusal, Task, message};
use super::hands::{Account, accounts, locate};
use crate::betting::{MAX_PLAYERS, Rules};
use crate::cards::*;
use crate::category::{Draw, Made};
use crate::config::{Config, EXAMPLES};
use crate::icm::Icm;
use crate::range::Range;
use crate::review::Judged;
use crate::solve::{Forecast, Gains, Kind, Progress, Solution, compromise, forecast, held_memory};
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub fn router(desk: Arc<Desk>) -> Router {
    Router::new()
        .route("/api/status", get(status))
        .route("/api/terms", get(terms))
        .route("/api/examples", get(examples))
        .route("/api/check", post(check))
        .route("/api/range", post(range))
        .route("/api/equity", post(equity))
        .route("/api/icm", post(icm))
        .route("/api/hands", get(hands))
        .route("/api/hands/session", get(session))
        .route("/api/hands/reviews", get(reviews).post(review))
        .route("/api/hands/reviews/strip", post(strip))
        .route("/api/solves", get(list).post(start))
        .route("/api/solves/{name}", get(details).delete(delete))
        .route("/api/solves/{name}/continue", post(go_on))
        .route("/api/solves/{name}/test", post(test))
        .route("/api/solves/{name}/stop", post(stop))
        .route("/api/solves/{name}/compact", post(compact))
        .route("/api/solves/{name}/rename", post(rename))
        .route("/api/solves/{name}/view", get(view))
        .route("/api/solves/{name}/runouts", get(runouts))
        .route("/api/solves/{name}/flops", get(flops))
        .route("/api/solves/{name}/spot", get(spot))
        .with_state(desk)
}

pub struct Failure(StatusCode, String);

pub fn problem(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        problem(self.0, &self.1)
    }
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Failure {
        match refusal {
            Refusal::Unknown(m) => Failure(StatusCode::NOT_FOUND, m),
            Refusal::Conflict(m) => Failure(StatusCode::CONFLICT, m),
            Refusal::Invalid(m) => Failure(StatusCode::UNPROCESSABLE_ENTITY, m),
        }
    }
}

/// Mistakes in what was asked for.
impl From<String> for Failure {
    fn from(message: String) -> Failure {
        Failure(StatusCode::UNPROCESSABLE_ENTITY, message)
    }
}

impl From<JsonRejection> for Failure {
    fn from(r: JsonRejection) -> Failure {
        Failure(r.status(), r.body_text())
    }
}

impl From<QueryRejection> for Failure {
    fn from(r: QueryRejection) -> Failure {
        Failure(r.status(), r.body_text())
    }
}

type Answer = Result<Response, Failure>;
type Body<T> = Result<Json<T>, JsonRejection>;
type Shared = State<Arc<Desk>>;

/// Runs something that takes a while and turns its result into JSON. The closure is told when
/// nobody waits for the answer any more.
async fn compute<T, F>(work: F) -> Answer
where
    T: Serialize,
    F: FnOnce(&(dyn Fn() -> bool + Sync)) -> Result<T, Failure> + Send + 'static,
{
    struct Gone(Arc<AtomicBool>);
    impl Drop for Gone {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let gone = Arc::new(AtomicBool::new(false));
    let _guard = Gone(gone.clone());
    let task = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, Failure> {
        let value = work(&|| gone.load(Ordering::Relaxed))?;
        serde_json::to_vec(&value).map_err(|e| Failure(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
    });
    let bytes = task.await.map_err(|e| {
        let text = e.try_into_panic().map_or("cancelled".into(), |p| message(&*p));
        Failure(StatusCode::INTERNAL_SERVER_ERROR, format!("the solver failed: {text}"))
    })??;
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store")], bytes).into_response())
}

fn read_config(value: Value) -> Result<Config, Failure> {
    let config: Config = serde_json::from_value(value).map_err(|e| e.to_string())?;
    config.validate()?;
    Ok(config)
}

#[derive(Serialize)]
struct JobInfo {
    task: &'static str,
    #[serde(flatten)]
    live: Live,
}

impl JobInfo {
    fn new(job: &Job) -> JobInfo {
        let task = match job.task {
            Task::New { .. } => "new",
            Task::Continue { .. } => "continue",
            Task::Test { .. } => "test",
        };
        JobInfo { task, live: job.live() }
    }
}

/// A solve in the list.
#[derive(Serialize)]
struct Entry {
    name: String,
    title: String,
    players: Vec<String>,
    street: u8,
    /// `bb` or `prize`.
    unit: &'static str,
    engine: Option<Kind>,
    resumable: bool,
    steps: u64,
    seconds: f64,
    /// When it was stored, in seconds since 1970, and the size of the file.
    saved: Option<u64>,
    size: u64,
    nodes: Option<u64>,
    exploitability: Option<f64>,
    gains: Option<Gains>,
    job: Option<JobInfo>,
    error: Option<String>,
    /// Why it could not be tested or go on. What is stored is as good as before.
    warning: Option<String>,
    config: Option<Config>,
}

impl Entry {
    fn new(found: &Found) -> Entry {
        let header = found.header.as_deref();
        let job = found.job.as_deref().map(JobInfo::new);
        let config = found.config();
        let rules = config.and_then(|c| Rules::new(c).ok());
        // What is in memory is newer than the file.
        let live = job.as_ref().map(|j| &j.live).filter(|l| l.steps > 0);
        let failure = |stored| found.failure.as_ref().filter(|_| header.is_some() == stored).map(|f| f.message.clone());
        let quality = |history: &[Progress]| history.iter().rev().find_map(|p| p.exploitability);
        Entry {
            name: found.name.clone(),
            title: config.map_or(String::new(), Solution::title),
            players: rules.as_ref().map_or(Vec::new(), |r| r.names.clone()),
            street: rules.as_ref().map_or(0, |r| r.first_street),
            unit: if config.is_some_and(|c| c.icm.is_some()) { "prize" } else { "bb" },
            engine: live.and_then(|l| l.engine).or(header.map(|h| h.kind)),
            resumable: header.is_none_or(|h| h.resumable),
            steps: live.map(|l| l.steps).or(header.map(|h| h.steps)).unwrap_or(0),
            seconds: live.map(|l| l.seconds).or(header.map(|h| h.seconds)).unwrap_or(0.0),
            saved: header.map(|h| h.saved),
            size: found.size,
            nodes: live.and_then(|l| l.nodes).or(header.map(|h| h.nodes)),
            exploitability: live.and_then(|l| l.exploitability).or(header.and_then(|h| quality(&h.history))),
            gains: header.and_then(|h| h.gains.clone()),
            job,
            error: failure(false).or(found.damage.clone()),
            warning: failure(true),
            config: config.cloned(),
        }
    }
}

async fn status(State(desk): Shared) -> Answer {
    compute(move |_| {
        let jobs: Vec<Value> = (desk.jobs().iter())
            .map(|j| json!({ "name": j.name, "job": JobInfo::new(j), "played": j.is_about_a_hand() }))
            .collect();
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "threads": std::thread::available_parallelism().map_or(1, |n| n.get()),
            "folder": desk.folder.display().to_string(),
            "jobs": jobs,
        }))
    })
    .await
}

/// Names of everything that answers refer to by number.
async fn terms() -> Answer {
    compute(|_| {
        Ok(json!({
            "combos": (0..NUM_COMBOS).map(combo_name).collect::<Vec<_>>(),
            "classes": (0..NUM_CLASSES as u8).map(class_name).collect::<Vec<_>>(),
            "combo_class": COMBO_CLASS.to_vec(),
            "made": Made::ALL.map(Made::name),
            "draws": Draw::ALL.map(Draw::name),
        }))
    })
    .await
}

async fn examples() -> Answer {
    compute(|_| {
        let list = EXAMPLES.map(|(name, text)| {
            let about: Vec<&str> = text.lines().map_while(|l| l.strip_prefix('#')).map(str::trim).collect();
            let config = Config::from_toml(text).expect("tested");
            json!({ "name": name, "about": about.join(" "), "title": Solution::title(&config), "config": config, "toml": text })
        });
        Ok(list)
    })
    .await
}

#[derive(Deserialize)]
struct Draft {
    config: Option<Value>,
    toml: Option<String>,
}

#[derive(Serialize)]
struct Checked {
    toml: String,
    title: String,
    players: Vec<String>,
    config: Config,
    forecast: Forecast,
}

/// Reads a configuration in either form and says how large the solve would be.
async fn check(body: Body<Draft>) -> Answer {
    let Json(draft) = body?;
    compute(move |_| {
        let config = match draft {
            Draft { toml: Some(text), .. } => Config::from_toml(&text)?,
            Draft { config: Some(value), .. } => read_config(value)?,
            _ => return Err("a configuration is missing".to_string().into()),
        };
        Ok(Checked {
            toml: config.to_toml(),
            title: Solution::title(&config),
            players: Rules::new(&config)?.names,
            // Before a solve starts, everything else is forgotten.
            forecast: forecast(&config, held_memory())?,
            config,
        })
    })
    .await
}

#[derive(Deserialize)]
struct RangeBody {
    text: Option<String>,
    weights: Option<Vec<f32>>,
}

/// Translates a range from text to weights or back.
async fn range(body: Body<RangeBody>) -> Answer {
    let Json(body) = body?;
    compute(move |_| {
        let range = match body {
            RangeBody { text: Some(text), .. } => Range::parse(&text)?,
            RangeBody { weights: Some(w), .. } if w.len() == NUM_COMBOS && w.iter().all(|w| (0.0..=1.0).contains(w)) => {
                Range { weights: w.into_boxed_slice().try_into().expect("checked") }
            }
            _ => return Err(format!("give a text, or {NUM_COMBOS} weights between 0 and 1").into()),
        };
        Ok(json!({ "text": range.to_string(), "combos": range.combos(), "weights": range.weights.to_vec() }))
    })
    .await
}

#[derive(Deserialize)]
struct EquityBody {
    ranges: Vec<String>,
    #[serde(default)]
    board: String,
}

async fn equity(body: Body<EquityBody>) -> Answer {
    let Json(body) = body?;
    compute(move |_| {
        if !(2..=MAX_PLAYERS).contains(&body.ranges.len()) {
            return Err(format!("give 2 to {MAX_PLAYERS} ranges").into());
        }
        let board = parse_cards(&body.board)?;
        if board.len() > 5 {
            return Err("a board has at most five cards".to_string().into());
        }
        let ranges: Vec<Range> = body.ranges.iter().map(|r| Range::parse(r)).collect::<Result<_, _>>()?;
        let weights: Vec<&[f32; NUM_COMBOS]> = ranges.iter().map(|r| &*r.weights).collect();
        let e = crate::equity::range_equities(&weights, &board, 2_000_000, 1)?;
        let dead = cards_mask(&board);
        let live = |r: &Range| (0..NUM_COMBOS).filter(|&c| COMBO_MASKS[c] & dead == 0).map(|c| r.weights[c] as f64).sum::<f64>();
        Ok(json!({ "share": e.share, "error": e.error, "combos": ranges.iter().map(live).collect::<Vec<_>>() }))
    })
    .await
}

#[derive(Deserialize)]
struct IcmBody {
    payouts: Vec<f64>,
    stacks: Vec<f64>,
    #[serde(default)]
    others: Vec<f64>,
}

/// Prize equities, and for every pair of players the bubble factor: how much more losing an
/// all-in for the smaller stack costs than winning it brings.
async fn icm(body: Body<IcmBody>) -> Answer {
    let Json(IcmBody { payouts, stacks, others }) = body?;
    compute(move |_| {
        let n = stacks.len();
        if !(2..=MAX_PLAYERS).contains(&n) {
            return Err(format!("give the stacks of 2 to {MAX_PLAYERS} players at the table").into());
        }
        if stacks.iter().any(|s| !s.is_finite() || *s <= 0.0) {
            return Err("stacks must be positive".to_string().into());
        }
        let model = Icm::new(&payouts, &others, stacks.iter().sum())?;
        let worth = |after: &[f64]| {
            let mut out = vec![0.0; n];
            model.equities(after, &stacks, &mut out);
            out
        };
        let now = worth(&stacks);
        let factor = |i: usize, j: usize| {
            let risk = stacks[i].min(stacks[j]);
            let moved = |chips: f64| {
                let mut after = stacks.clone();
                (after[i], after[j]) = (after[i] + chips, after[j] - chips);
                worth(&after)[i]
            };
            let (win, lose) = (moved(risk) - now[i], now[i] - moved(-risk));
            (i != j && win > 1e-12).then(|| lose / win)
        };
        let factors: Vec<Vec<Option<f64>>> = (0..n).map(|i| (0..n).map(|j| factor(i, j)).collect()).collect();
        Ok(json!({ "equities": now, "factors": factors }))
    })
    .await
}

fn all(desk: &Desk) -> Result<Vec<Found>, Failure> {
    desk.list().map_err(|e| Failure(StatusCode::INTERNAL_SERVER_ERROR, e))
}

/// All solves but those of hands that were played, which have a list of their own.
async fn list(State(desk): Shared) -> Answer {
    compute(move |_| Ok(all(&desk)?.iter().filter(|f| !f.is_about_a_hand()).map(Entry::new).collect::<Vec<_>>())).await
}

/// A solve that judges a hand.
#[derive(Serialize)]
struct Review {
    id: String,
    name: String,
    /// The street that it judges. The first solve of a hand is about the time before the flop.
    street: usize,
    engine: Option<Kind>,
    steps: u64,
    size: u64,
    /// When it was stored, in seconds since 1970.
    saved: Option<u64>,
    /// Whether there is more to see than the results.
    complete: bool,
    job: Option<JobInfo>,
    error: Option<String>,
    judged: Option<Judged>,
}

#[derive(Deserialize)]
struct Since {
    /// Leaves out what is older, unless somebody works on it or it failed.
    #[serde(default)]
    since: u64,
}

async fn reviews(State(desk): Shared, since: Result<Query<Since>, QueryRejection>) -> Answer {
    let Query(Since { since }) = since?;
    compute(move |_| {
        let review = |f: &Found| {
            let config = f.config()?;
            let header = f.header.as_deref();
            Some(Review {
                id: config.played.as_ref()?.id.clone(),
                name: f.name.clone(),
                street: config.spot.as_ref().and_then(|s| parse_cards(&s.board).ok()).map_or(0, |b| b.len() - 2),
                engine: header.map(|h| h.kind),
                steps: header.map_or(0, |h| h.steps),
                size: f.size,
                saved: header.map(|h| h.saved),
                complete: header.is_some_and(|h| h.is_complete()),
                job: f.job.as_deref().map(JobInfo::new),
                error: f.failure.as_ref().map(|x| x.message.clone()).or(f.damage.clone()),
                judged: header.and_then(|h| h.judged.clone()),
            })
        };
        let recent = |r: &Review| r.job.is_some() || r.error.is_some() || r.saved.is_some_and(|s| s >= since);
        Ok(all(&desk)?.iter().filter(|f| f.is_about_a_hand()).filter_map(review).filter(recent).collect::<Vec<_>>())
    })
    .await
}

/// Frees the space that solves of hands take, and keeps what they say about the decisions.
async fn strip(State(desk): Shared) -> Answer {
    compute(move |_| {
        let found = all(&desk)?;
        let full = |f: &&Found| f.is_about_a_hand() && f.job.is_none() && f.header.as_ref().is_some_and(|h| h.is_complete());
        for f in found.iter().filter(full) {
            desk.strip(&f.name)?;
        }
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
struct Files {
    /// Where the hands are; by default those of whoever has played last.
    #[serde(default)]
    folder: String,
    #[serde(default)]
    file: String,
}

/// The folder with the hands, if there is any.
fn folder_of(given: &str, accounts: &[Account]) -> Result<Option<PathBuf>, String> {
    match given.trim() {
        "" => Ok(accounts.first().map(|a| a.folder.clone())),
        given => locate(given).map(Some),
    }
}

/// What was played, session by session.
async fn hands(State(desk): Shared, at: Result<Query<Files>, QueryRejection>) -> Answer {
    let Query(Files { folder, .. }) = at?;
    compute(move |_| {
        let accounts = accounts();
        let folder = folder_of(&folder, &accounts)?;
        let sessions = folder.as_ref().map(|f| desk.hands.sessions(f)).transpose()?;
        Ok(json!({ "accounts": accounts, "folder": folder, "sessions": sessions.unwrap_or_default() }))
    })
    .await
}

/// The hands of a session in full.
async fn session(State(desk): Shared, at: Result<Query<Files>, QueryRejection>) -> Answer {
    let Query(Files { folder, file }) = at?;
    compute(move |_| {
        let folder = folder_of(&folder, &accounts())?.ok_or("there is no folder with hands".to_string())?;
        Ok(desk.hands.details(&folder, &file)?)
    })
    .await
}

#[derive(Deserialize)]
struct ReviewBody {
    #[serde(flatten)]
    at: Files,
    ids: Vec<String>,
    /// For each solve.
    seconds: f64,
    #[serde(default)]
    again: bool,
}

async fn review(State(desk): Shared, body: Body<ReviewBody>) -> Answer {
    let Json(ReviewBody { at, ids, seconds, again }) = body?;
    positive("the time", Some(seconds))?;
    compute(move |_| {
        let folder = folder_of(&at.folder, &accounts())?.ok_or("there is no folder with hands".to_string())?;
        Ok(desk.review(&folder, &at.file, &ids, seconds, again)?)
    })
    .await
}

#[derive(Serialize)]
struct Details {
    #[serde(flatten)]
    entry: Entry,
    toml: Option<String>,
    /// Why it did not get the engine that suits it best.
    compromise: Option<&'static str>,
    history: Vec<Progress>,
    result: Option<Progress>,
}

async fn details(State(desk): Shared, Path(name): Path<String>) -> Answer {
    compute(move |_| {
        let found = desk.find(&name)?;
        let header = found.header.as_ref();
        let live = found.job.as_ref().map(|j| j.live().history).filter(|h| !h.is_empty());
        let entry = Entry::new(&found);
        let config = entry.config.as_ref();
        Ok(Details {
            toml: config.map(Config::to_toml),
            compromise: config.zip(entry.engine).and_then(|(c, chosen)| compromise(c, chosen)),
            entry,
            history: live.or(header.map(|h| h.history.clone())).unwrap_or_default(),
            result: header.and_then(|h| h.result.clone()),
        })
    })
    .await
}

#[derive(Deserialize)]
struct StartBody {
    name: String,
    config: Value,
    /// Keep only the strategies in the end.
    #[serde(default)]
    compact: bool,
}

async fn start(State(desk): Shared, body: Body<StartBody>) -> Answer {
    let Json(StartBody { name, config, compact }) = body?;
    compute(move |_| Ok(desk.start(&name, read_config(config)?, compact, Vec::new())?)).await
}

async fn delete(State(desk): Shared, Path(name): Path<String>) -> Answer {
    compute(move |_| Ok(desk.delete(&name)?)).await
}

fn positive(name: &str, value: Option<f64>) -> Result<(), Failure> {
    match value {
        Some(v) if !(v > 0.0 && v < 1e9) => Err(format!("{name} must be positive").into()),
        _ => Ok(()),
    }
}

#[derive(Deserialize)]
struct ContinueBody {
    seconds: Option<f64>,
    target: Option<f64>,
    /// Iterations or deals in all, with those done before.
    steps: Option<u64>,
}

async fn go_on(State(desk): Shared, Path(name): Path<String>, body: Body<ContinueBody>) -> Answer {
    let Json(ContinueBody { seconds, target, steps }) = body?;
    positive("the time", seconds)?;
    positive("the target", target)?;
    compute(move |_| Ok(desk.resume(&name, Task::Continue { seconds, target, steps })?)).await
}

#[derive(Deserialize)]
struct TestBody {
    seconds: f64,
}

async fn test(State(desk): Shared, Path(name): Path<String>, body: Body<TestBody>) -> Answer {
    let Json(TestBody { seconds }) = body?;
    positive("the time", Some(seconds))?;
    compute(move |_| Ok(desk.resume(&name, Task::Test { seconds })?)).await
}

async fn stop(State(desk): Shared, Path(name): Path<String>) -> Answer {
    compute(move |_| Ok(desk.stop(&name)?)).await
}

async fn compact(State(desk): Shared, Path(name): Path<String>) -> Answer {
    compute(move |_| Ok(desk.compact(&name)?)).await
}

#[derive(Deserialize)]
struct RenameBody {
    name: String,
}

async fn rename(State(desk): Shared, Path(name): Path<String>, body: Body<RenameBody>) -> Answer {
    let Json(body) = body?;
    compute(move |_| Ok(desk.rename(&name, &body.name)?)).await
}

/// A place in a solve.
#[derive(Deserialize)]
struct At {
    #[serde(default)]
    node: usize,
    #[serde(default)]
    board: String,
    /// Milliseconds for estimating values with the sampling engine.
    #[serde(default)]
    effort: u64,
    /// Only the strategy, without values and equities. This takes no time.
    #[serde(default)]
    brief: bool,
}

/// Answers a question about a solve. `steps` tells how far the solve was.
async fn ask<T, F>(desk: Arc<Desk>, name: String, at: Result<Query<At>, QueryRejection>, question: F) -> Answer
where
    T: Serialize,
    F: FnOnce(&Solution, &At, &[Card], &(dyn Fn() -> bool + Sync)) -> Result<T, String> + Send + 'static,
{
    #[derive(Serialize)]
    struct Stamped<T> {
        steps: u64,
        #[serde(flatten)]
        content: T,
    }
    let Query(at) = at?;
    compute(move |gone| {
        let board = parse_cards(&at.board)?;
        let open = desk.open(&name)?;
        let solution = open.read().map_err(|m| Failure(StatusCode::INTERNAL_SERVER_ERROR, m))?;
        if at.node >= solution.tree.nodes.len() {
            return Err(Failure(StatusCode::NOT_FOUND, "there is no such node".into()));
        }
        Ok(Stamped { steps: solution.steps(), content: question(&solution, &at, &board, gone)? })
    })
    .await
}

type Place = Result<Query<At>, QueryRejection>;

async fn view(State(desk): Shared, Path(name): Path<String>, at: Place) -> Answer {
    ask(desk, name, at, |s, at, board, gone| match at.brief {
        true => s.strategy(at.node, board),
        false => s.view_until(at.node, board, Duration::from_millis(at.effort.min(10_000)), gone),
    })
    .await
}

#[derive(Serialize)]
struct Report {
    rows: Vec<crate::view::Runout>,
}

async fn runouts(State(desk): Shared, Path(name): Path<String>, at: Place) -> Answer {
    ask(desk, name, at, |s, at, board, _| Ok(Report { rows: s.runouts(at.node, board)? })).await
}

async fn flops(State(desk): Shared, Path(name): Path<String>, at: Place) -> Answer {
    ask(desk, name, at, |s, at, _, _| Ok(Report { rows: s.flops(at.node)? })).await
}

#[derive(Serialize)]
struct SpotAnswer {
    config: Config,
    toml: String,
}

async fn spot(State(desk): Shared, Path(name): Path<String>, at: Place) -> Answer {
    ask(desk, name, at, |s, at, board, _| {
        let config = s.spot_at(at.node, board)?;
        Ok(SpotAnswer { toml: config.to_toml(), config })
    })
    .await
}
