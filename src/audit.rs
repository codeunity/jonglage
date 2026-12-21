//! Read-only native tracking audit. The original scorer's automatic decisions
//! describe the reference output only. They never drive the replay clock.
use crate::{
    Result,
    game::Game,
    packets::{Ball, Observation, Player, Stamp},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

mod labels;
mod report;
#[cfg(test)]
mod tests;
use labels::{Labels, Window};
use report::{Decision, Evidence, Totals, Trail};

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Event {
    Start {
        at: f64,
        version: u32,
        #[serde(default)]
        score: u32,
        team: Option<bool>,
        #[serde(rename = "tickVersion")]
        tick_version: Option<u32>,
        #[serde(default)]
        paused: bool,
        model: Option<String>,
    },
    Camera {
        camera: u32,
        width: u16,
        height: u16,
        #[serde(default)]
        epoch: u64,
        #[serde(default)]
        name: String,
        #[serde(rename = "sourceOrder")]
        source_order: Option<u32>,
    },
    Ball {
        camera: u32,
        at: f64,
        time: f64,
        value: Option<Ball>,
    },
    Pose {
        camera: u32,
        at: f64,
        time: f64,
        value: Vec<Player>,
    },
    Decision(Decision),
    Tick {
        at: f64,
        #[serde(default)]
        shadow: Vec<Value>,
    },
    Remove {
        camera: u32,
        at: f64,
    },
    Mode {
        at: f64,
        team: bool,
    },
    Stop {
        at: f64,
    },
    #[serde(other)]
    Other,
}

// Inspect just the selected log in native ZIPs, never the movie. Snapshot
// the length for tracking files that are still open in the recorder.
fn with_log<T>(path: &Path, read: impl FnOnce(&mut dyn BufRead) -> Result<T>) -> Result<T> {
    let file = File::open(path)?;
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
    {
        let mut zip = zip::ZipArchive::new(file)?;
        let name = zip
            .file_names()
            .find(|s| s.ends_with(".tracking.jsonl"))
            .ok_or("Archive has no native tracking log")?
            .to_owned();
        let log = zip.by_name(&name)?;
        read(&mut BufReader::new(log))
    } else {
        let len = file.metadata()?.len();
        read(&mut BufReader::new(file.take(len)))
    }
}

fn next_row(reader: &mut dyn BufRead, buf: &mut Vec<u8>) -> Result<Option<Event>> {
    const LIMIT: u64 = 1024 * 1024;
    loop {
        buf.clear();
        if reader.take(LIMIT).read_until(b'\n', buf)? == 0 {
            return Ok(None);
        }
        if buf.len() as u64 == LIMIT {
            return Err("Oversized audit row".into());
        }
        if buf.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        return match serde_json::from_slice(buf) {
            Ok(event) => Ok(Some(event)),
            Err(e) if e.is_eof() && buf.last() != Some(&b'\n') => Ok(None),
            Err(e) => Err(e.into()),
        };
    }
}

struct Take {
    path: PathBuf,
    start: f64,
    score: u32,
    team: bool,
    zip: bool,
    ticked: bool,
    paused: bool,
    personal: bool,
}
impl Take {
    fn identify(path: PathBuf) -> Result<Self> {
        let Some(Event::Start {
            at: start,
            version: 1,
            score,
            team,
            tick_version,
            paused,
            model,
        }) = with_log(&path, |r| next_row(r, &mut Vec::new()))?
        else {
            return Err("Expected native version 1 tracking header".into());
        };
        let zip = path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("zip"));
        Ok(Self {
            path,
            start,
            score,
            team: team.unwrap_or(true),
            zip,
            ticked: tick_version == Some(1),
            paused,
            personal: model.is_some(),
        })
    }
}

#[derive(Default)]
struct Replay {
    game: Game,
    recorded: Trail,
    replayed: Trail,
    evidence: Evidence,
    ids: BTreeMap<String, u32>,
    epochs: BTreeMap<u32, u64>,
    cameras: BTreeMap<u32, (u32, Stamp)>,
    start: f64,
    end: f64,
    parts: Vec<i64>,
    stop: Option<f64>,
    labels: Vec<Window>,
    manual: usize,
    ticked: bool,
    ticks: usize,
    shadow: Vec<Value>,
    mixed: bool,
}

impl Replay {
    fn new(take: &Take) -> Self {
        let mut replay = Self {
            start: take.start,
            end: take.start,
            ..Self::default()
        };
        replay.game.score = take.score;
        replay.game.paused = take.paused;
        replay.recorded.seed(take.start, take.score);
        replay.replayed.seed(take.start, take.score);
        replay
    }

    fn continues(&self, take: &Take) -> bool {
        // Auto-save rotates every 15 minutes. Its last stop time can be a
        // little later than the next file's first packet as the writer drains.
        take.score > 0
            && self.recorded.score == take.score
            && self
                .stop
                .is_some_and(|stop| (stop - take.start).abs() <= 500.)
    }

    fn play(&mut self, take: &Take) -> Result<()> {
        self.ticked = take.ticked;
        self.game.team = take.team;
        self.parts.push((take.start - self.start).round() as i64);
        self.cameras.clear();
        self.stop = None;
        with_log(&take.path, |reader| {
            let mut buf = Vec::new();
            let mut n = 0;
            while let Some(row) = next_row(reader, &mut buf)? {
                n += 1;
                if n > 1 {
                    self.apply(row)?
                }
            }
            Ok(())
        })?;
        if self.game.learning.trace.is_none()
            && let Some(labels) = Labels::read(&take.path)?
        {
            self.labels
                .extend(labels.absolute(take.start, self.stop.unwrap_or(self.end))?);
        }
        Ok(())
    }

    fn apply(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Start { .. } => return Err("Duplicate tracking header".into()),
            Event::Camera {
                camera,
                width,
                height,
                epoch,
                name,
                source_order,
            } => {
                if width == 0 || height == 0 {
                    return Err("Invalid camera dimensions".into());
                }
                // IDs in the writer are local to a file and follow first
                // arrival. Restore stable IDs across a mid-round rotation.
                let key = if name.is_empty() {
                    format!("#{camera}")
                } else {
                    name
                };
                let next = self.ids.len() as u32 + 1;
                let id = source_order.filter(|_| self.ticked).unwrap_or_else(|| {
                    *self
                        .ids
                        .entry(key.clone())
                        .or_insert(if key == "Laptop" { 0 } else { next })
                });
                // A reconnected camera may reuse its friendly name but
                // restart the sender's epoch. Release its prior tracker so
                // Game does not discard the new stream as out of order.
                let restarted = self
                    .epochs
                    .insert(id, epoch)
                    .is_some_and(|last| last > epoch);
                if restarted
                    || self
                        .cameras
                        .iter()
                        .any(|(other, (n, _))| *other != camera && *n == id)
                {
                    self.game.remove(id);
                    self.cameras.retain(|_, (n, _)| *n != id);
                }
                self.cameras.insert(
                    camera,
                    (
                        id,
                        Stamp {
                            width,
                            height,
                            epoch,
                            captured_at: 0.,
                        },
                    ),
                );
            }
            Event::Mode { at, team } => {
                self.mixed |= self.game.team != team;
                self.before(at);
                self.game.team = team;
            }
            Event::Tick { at, shadow } if self.ticked => {
                self.ticks += 1;
                self.end = self.end.max(at);
                self.advance(at);
                if self.game.learning.trace.is_some() {
                    self.shadow.extend(shadow);
                }
            }
            Event::Remove { camera, at } if self.ticked => {
                self.end = self.end.max(at);
                if let Some((id, _)) = self.cameras.remove(&camera) {
                    self.game.remove(id);
                    self.epochs.remove(&id);
                }
            }
            Event::Tick { .. } | Event::Remove { .. } => {}
            Event::Ball {
                camera,
                at,
                time,
                value,
            } => {
                let (id, stamp) = self.stamp(camera, time)?;
                self.evidence.ball(
                    id,
                    time,
                    at,
                    value
                        .as_ref()
                        .is_some_and(|v| v.confidence >= 0.60 && v.r > 0.),
                );
                self.input(
                    id,
                    at,
                    Observation::Frame {
                        stamp,
                        result: value,
                        stats: None,
                    },
                );
            }
            Event::Pose {
                camera,
                at,
                time,
                value,
            } => {
                let (id, stamp) = self.stamp(camera, time)?;
                if !value.is_empty() {
                    self.evidence.pose(id, time, at)
                }
                self.input(
                    id,
                    at,
                    Observation::Pose {
                        stamp,
                        players: value,
                    },
                );
            }
            Event::Decision(c) => {
                if c.manual() {
                    self.manual += 1;
                    self.before(c.at);
                    match c.kind.as_str() {
                        "undo" => self.game.undo(c.time),
                        "pause" | "resume" if self.game.paused != (c.kind == "pause") => {
                            self.game.pause(c.time)
                        }
                        "correction" => {
                            // Apply the original button delta to the replay's
                            // score, never overwrite a divergent replay score.
                            let delta = i64::from(c.score) - i64::from(self.recorded.score);
                            self.game.adjust(c.time, delta.try_into()?);
                        }
                        "reset" => self.game.reset(c.time, "reset", 0),
                        "hand" => self.game.reset(c.time, "hand", 0),
                        "floor" => self.game.reset(c.time, "floor", 0),
                        _ => {}
                    }
                    self.drain(c.at);
                }
                self.recorded.push(c);
            }
            Event::Stop { at } => self.stop = Some(at),
            Event::Other => {}
        }
        Ok(())
    }

    fn stamp(&self, camera: u32, time: f64) -> Result<(u32, Stamp)> {
        let (id, mut stamp) = self
            .cameras
            .get(&camera)
            .cloned()
            .ok_or("Missing camera row")?;
        stamp.captured_at = time;
        Ok((id, stamp))
    }

    fn input(&mut self, id: u32, at: f64, obs: Observation) {
        self.before(at);
        self.game.input(id, &obs);
        if !self.ticked {
            self.advance(at);
        }
    }

    fn before(&mut self, at: f64) {
        if self.ticked {
            self.end = self.end.max(at);
            return;
        }
        // Honor timer wakes inside gaps. At equal timestamps, queued input
        // wins, consistent with the desktop pump.
        while let Some(deadline) = self.game.decision_due().filter(|d| *d < at) {
            self.advance(deadline);
        }
        self.end = self.end.max(at);
    }

    fn advance(&mut self, at: f64) {
        self.game.advance(at);
        self.drain(at);
    }

    fn drain(&mut self, at: f64) {
        for c in self.game.calls.drain(..) {
            self.replayed.push(Decision {
                time: c.time,
                at,
                kind: c.kind.into(),
                score: c.score,
                views: c.views,
            });
        }
    }

    fn finish(mut self, totals: &mut Totals) -> Result<Value> {
        if let Some(stop) = self.stop {
            self.before(stop);
            if !self.ticked {
                self.advance(stop);
            }
        }
        // No lookahead past the final captured moment or the end of a
        // still-growing file. Keep unfinished rounds visible as partial.
        self.recorded.finish(self.end);
        self.replayed.finish(self.end);
        let mut differences = report::compare(&self.recorded, &self.replayed, self.start, totals);
        differences["partsMs"] = json!(self.parts);
        differences["manualActions"] = json!(self.manual);
        differences["openFile"] = json!(self.stop.is_none());
        differences["durationMs"] = json!((self.end - self.start).round() as i64);
        differences["availability"] = json!(self.evidence.sweep(&self.recorded));
        differences["independentLabels"] =
            labels::evaluate(&self.labels, &self.recorded, &self.replayed)?;
        Ok(differences)
    }
}

/// One full sequential replay per classifier. Stored automatic calls are used
/// exclusively to verify baseline parity, never to generate input features.
pub fn export(path: &Path, model: Option<&Path>) -> Result<()> {
    let take = Take::identify(path.into())?;
    let mut replay = Replay::new(&take);
    replay.game.learning.experiment(model)?;
    replay.play(&take)?;
    if let Some(stop) = replay.stop
        && !replay.ticked
    {
        replay.before(stop);
        replay.advance(stop);
    }
    let recorded = &replay.recorded.decisions;
    let calls = &replay.replayed.decisions;
    let parity = replay.ticks > 0
        && !take.personal
        && recorded.len() == calls.len()
        && recorded.iter().zip(calls).all(|(a, b)| {
            a.kind == b.kind
                && a.score == b.score
                && a.views == b.views
                && (a.time - b.time).abs() <= 0.001
                && (a.at - b.at).abs() <= 0.001
        });
    let output: Vec<_> = calls.iter().map(|d| {
        json!({"ms":d.time-take.start,"kind":d.kind,"delay":d.at-d.time,"manual":d.manual()})
    }).collect();
    serde_json::to_writer(
        std::io::stdout().lock(),
        &json!({
            "version":1,"features":crate::learning::FEATURES,"start": take.start,
            "duration":replay.stop.map(|at| at-take.start),"parity":parity,
            "cleanTeam": take.team && !replay.mixed && replay.manual == 0 && !take.personal,
            "candidates": replay.game.learning.trace,"calls":output, "shadow":replay.shadow
        }),
    )?;
    Ok(())
}

fn audit(path: &Path) -> Result<Value> {
    let mut takes = Vec::new();
    let mut skipped = 0;
    if path.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !name.ends_with(".tracking.jsonl") && !name.ends_with(".zip") {
                continue;
            }
            match Take::identify(entry.path()) {
                Ok(t) => takes.push(t),
                Err(_) => skipped += 1,
            }
        }
    } else {
        takes.push(Take::identify(path.to_owned())?);
    }
    if takes.is_empty() {
        return Err("No native tracking files found".into());
    }
    // Prefer original archives over derived tracking copies with the exact
    // same start instant. An explicit file selection always uses that file.
    takes.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then_with(|| b.zip.cmp(&a.zip))
            .then_with(|| a.path.cmp(&b.path))
    });
    let n = takes.len();
    takes.dedup_by(|a, b| a.start == b.start);
    let mut totals = Totals::default();
    let mut sessions = Vec::new();
    let mut replay: Option<Replay> = None;
    for take in &takes {
        if replay.as_ref().is_some_and(|r| !r.continues(take)) {
            sessions.push(replay.take().unwrap().finish(&mut totals)?);
        }
        replay.get_or_insert_with(|| Replay::new(take)).play(take)?;
    }
    if let Some(last) = replay {
        sessions.push(last.finish(&mut totals)?)
    }
    Ok(
        json!({"version":1,"files":takes.len(),"excludedDuplicateStarts":n-takes.len(),
        "unreadableOrNonNativeHeaders":skipped,"totals":totals,"sessions":sessions}),
    )
}

pub fn run(path: &Path) -> Result<()> {
    serde_json::to_writer(std::io::stdout().lock(), &audit(path)?)?;
    println!();
    Ok(())
}
