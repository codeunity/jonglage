use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) const TOLERANCE: f64 = 125.;

#[derive(Deserialize)]
pub(super) struct Decision {
    pub time: f64,
    pub at: f64,
    pub score: u32,
    pub views: usize,
    pub kind: String,
}

impl Decision {
    pub fn manual(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "correction" | "undo" | "pause" | "resume" | "reset"
        ) || self.views == 0 && matches!(self.kind.as_str(), "floor" | "hand")
    }
}

#[derive(Default)]
pub(super) struct Trail {
    pub score: u32,
    pub decisions: Vec<Decision>,
    pub rounds: Vec<Round>,
    active: Option<Round>,
}

#[derive(Default)]
pub(super) struct Round {
    pub first: f64,
    pub last: f64,
    score: u32,
    end: f64,
    reason: String,
    partial: bool,
}

impl Trail {
    pub fn seed(&mut self, at: f64, score: u32) {
        if score > 0 {
            self.score = score;
            self.active = Some(Round {
                first: at,
                last: at,
                score,
                partial: true,
                ..Round::default()
            });
        }
    }

    fn close(&mut self, time: f64, reason: &str) {
        if let Some(mut round) = self.active.take() {
            round.end = time;
            round.reason = reason.into();
            if round.score > 0 {
                self.rounds.push(round)
            }
        }
        self.score = 0;
    }

    pub fn push(&mut self, c: Decision) {
        match c.kind.as_str() {
            "floor" | "hand" | "lost" | "reset" | "retrieved" => self.close(c.time, &c.kind),
            "undo" => {
                self.active = self.rounds.pop();
                if self.active.is_none() {
                    self.seed(c.time, c.score)
                }
                self.score = c.score;
            }
            "count" | "correction" => {
                self.score = c.score;
                if c.score > 0 {
                    let r = self.active.get_or_insert_with(|| Round {
                        first: c.time,
                        ..Round::default()
                    });
                    r.last = c.time.max(r.first);
                    r.score = c.score;
                } else {
                    self.active = None;
                }
            }
            _ => {}
        }
        self.decisions.push(c);
    }

    pub fn finish(&mut self, time: f64) {
        if let Some(open) = &mut self.active {
            open.partial = true;
        }
        self.close(time, "open");
        self.decisions.sort_by(|a, b| a.time.total_cmp(&b.time));
    }

    pub fn counts(&self) -> impl Iterator<Item = f64> + '_ {
        self.decisions
            .iter()
            .filter(|d| d.kind == "count")
            .map(|d| d.time)
    }

    fn median_delay(&self) -> Option<i64> {
        let mut delays: Vec<_> = self
            .decisions
            .iter()
            .filter(|d| d.kind == "count")
            .map(|d| d.at - d.time)
            .collect();
        delays.sort_by(f64::total_cmp);
        delays.get(delays.len() / 2).map(|d| d.round() as i64)
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Totals {
    pub recorded_rounds: usize,
    pub replay_rounds: usize,
    recorded_score: u64,
    replay_score: u64,
    pub equal_score: usize,
    pub changed_score: usize,
    pub split_or_merged: usize,
    pub recorded_only: usize,
    pub replay_only: usize,
    pub recorded_counts: usize,
    pub replay_counts: usize,
    pub paired_counts: usize,
}

// A replay shouldn't echo arbitrary strings or camera names from a log.
fn kind(d: &Decision) -> &str {
    match d.kind.as_str() {
        k @ ("floor" | "hand" | "lost" | "reset" | "retrieved" | "pause" | "resume" | "undo"
        | "correction" | "unknown" | "count" | "repeat" | "ignored" | "ceiling") => k,
        _ => "other",
    }
}

fn changes(a: &Trail, b: &Trail, start: f64) -> (BTreeMap<String, usize>, Vec<Value>) {
    let mut result = BTreeMap::new();
    let mut changed = Vec::new();
    let detail = |d: &Decision| {
        json!({
            "timeMs":(d.time-start).round() as i64,"kind":kind(d),"score":d.score,"views":d.views
        })
    };
    let (mut aa, mut bb) = (a.decisions.iter().peekable(), b.decisions.iter().peekable());
    loop {
        let (old, new) = match (aa.peek(), bb.peek()) {
            (Some(x), Some(y)) if (x.time - y.time).abs() <= TOLERANCE => (aa.next(), bb.next()),
            (Some(x), other) if other.is_none_or(|y| x.time < y.time) => (aa.next(), None),
            (_, Some(_)) => (None, bb.next()),
            _ => break,
        };
        let from = old.map_or("none", kind);
        let to = new.map_or("none", kind);
        if from != to {
            changed.push(json!({"recorded":old.map(detail),"replayed":new.map(detail)}));
        }
        let pair = format!("{from}->{to}");
        *result.entry(pair).or_default() += 1;
    }
    (result, changed)
}

// Monotonic one-to-one contact matching. A single true contact cannot
// explain two counts even if both lie within the timing tolerance.
pub(super) fn matched(a: &[f64], b: &[f64]) -> usize {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        if (a[i] - b[j]).abs() <= TOLERANCE {
            i += 1;
            j += 1;
            n += 1;
        } else if a[i] < b[j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    n
}

pub(super) fn compare(a: &Trail, b: &Trail, start: f64, totals: &mut Totals) -> Value {
    let offset = |t: f64| (t - start).round() as i64;
    let describe = |r: &Round, n: usize| {
        json!({
            "round":n+1,"firstMs":offset(r.first),"lastMs":offset(r.last),"endMs":offset(r.end),
            "score":r.score,"ending":r.reason,"partial":r.partial
        })
    };
    let mut alignment = Vec::new();
    let (mut i, mut j) = (0, 0);
    let (ar, br) = (&a.rounds, &b.rounds);
    // Connected components of overlapping first-to-last scoring windows.
    // A missed reset can merge two rallies. A false early reset can split
    // one. Neither may shift the comparison of every later round.
    while i < ar.len() || j < br.len() {
        let (x, y) = (i, j);
        let (mut a_end, mut b_end) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        if j == br.len() || i < ar.len() && ar[i].first <= br[j].first {
            a_end = ar[i].last;
            i += 1;
        } else {
            b_end = br[j].last;
            j += 1;
        }
        loop {
            if i < ar.len() && ar[i].first <= b_end + TOLERANCE {
                a_end = a_end.max(ar[i].last);
                i += 1;
            } else if j < br.len() && br[j].first <= a_end + TOLERANCE {
                b_end = b_end.max(br[j].last);
                j += 1;
            } else {
                break;
            }
        }
        let status = match (i - x, j - y) {
            (1, 1) if ar[x].score == br[y].score => {
                totals.equal_score += 1;
                "equalScore"
            }
            (1, 1) => {
                totals.changed_score += 1;
                "changedScore"
            }
            (1, 0) => {
                totals.recorded_only += 1;
                "recordedOnly"
            }
            (0, 1) => {
                totals.replay_only += 1;
                "replayOnly"
            }
            _ => {
                totals.split_or_merged += 1;
                "splitOrMerged"
            }
        };
        alignment.push(json!({"status":status,
            "recorded":(x..i).map(|k|describe(&ar[k],k+totals.recorded_rounds)).collect::<Vec<_>>(),
            "replayed":(y..j).map(|k|describe(&br[k],k+totals.replay_rounds)).collect::<Vec<_>>() }));
    }
    totals.recorded_rounds += ar.len();
    totals.replay_rounds += br.len();
    totals.recorded_score += ar.iter().map(|r| u64::from(r.score)).sum::<u64>();
    totals.replay_score += br.iter().map(|r| u64::from(r.score)).sum::<u64>();
    let old: Vec<_> = a.counts().collect();
    let new: Vec<_> = b.counts().collect();
    let paired = matched(&old, &new);
    totals.recorded_counts += old.len();
    totals.replay_counts += new.len();
    totals.paired_counts += paired;
    let (transitions, differences) = changes(a, b, start);
    json!({"rounds":alignment,"decisionTransitions":transitions,"changedDecisions":differences,"toleranceMs":TOLERANCE,
        "countEvents":{"recorded":old.len(),"replayed":new.len(),"paired":paired},
        "medianCallDelayMs":{"recorded":a.median_delay(),"replayed":b.median_delay()}})
}

#[derive(Default)]
pub(super) struct Evidence {
    // Keep only timestamps and a pass/fail bit. Pose images and the players
    // themselves are never copied here.
    balls: BTreeMap<u32, Vec<(f64, f64, bool)>>,
    poses: BTreeMap<u32, Vec<(f64, f64)>>,
}

impl Evidence {
    pub fn pose(&mut self, id: u32, time: f64, at: f64) {
        self.poses.entry(id).or_default().push((time, at))
    }
    pub fn ball(&mut self, id: u32, time: f64, at: f64, seen: bool) {
        self.balls.entry(id).or_default().push((time, at, seen))
    }

    pub fn sweep(&mut self, recorded: &Trail) -> Vec<Value> {
        for poses in self.poses.values_mut() {
            poses.sort_by(|a, b| a.0.total_cmp(&b.0))
        }
        for balls in self.balls.values_mut() {
            balls.sort_by(|a, b| a.0.total_cmp(&b.0))
        }
        // at = first usable host processing time. A packet already in the
        // network queue at a deadline is still unavailable to the renderer.
        [75, 120, 200, 300, 350, 420, 500, i32::MAX]
            .into_iter()
            .map(|ms| {
                let mut people = 0;
                let mut flight = 0;
                let mut any_ball = 0;
                let mut n = 0;
                for t in recorded.counts() {
                    n += 1;
                    let latest = if ms == i32::MAX {
                        f64::INFINITY
                    } else {
                        t + f64::from(ms)
                    };
                    let poses = self
                        .poses
                        .values()
                        .filter(|v| {
                            let i = v.partition_point(|p| p.0 < t - 60.);
                            v[i..]
                                .iter()
                                .take_while(|p| p.0 <= t + 60.)
                                .any(|p| p.1 <= latest)
                        })
                        .take(2)
                        .count();
                    let balls = self
                        .balls
                        .values()
                        .filter(|v| {
                            let i = v.partition_point(|p| p.0 <= t);
                            v[..i]
                                .iter()
                                .rev()
                                .take_while(|p| p.0 >= t - 50.)
                                .find(|p| p.1 <= latest)
                                .is_some_and(|p| p.2)
                        })
                        .take(2)
                        .count();
                    if poses >= 2 {
                        people += 1
                    }
                    if balls >= 2 {
                        flight += 1
                    }
                    if balls >= 1 {
                        any_ball += 1
                    }
                }
                json!({"delayMs":(ms!=i32::MAX).then_some(ms),"recordedContacts":n,
                "twoViewPose":people,"twoViewBall":flight,"ball":any_ball})
            })
            .collect()
    }
}
