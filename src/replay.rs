//! Calibrated live and recorded views share a capture-time world tracker.
//! Older takes and uncalibrated angles retain camera-local depth estimates.
use crate::calibration::Lens;
use std::sync::Arc;
mod estimate;
mod fusion_report;
pub(crate) use fusion_report::report as fusion_report;
mod library;
mod panel;
mod world;
use crate::desktop::theme::{Assets, Control};
use crate::packets::{Appearance, Ball, Observation, Player, Stamp};
pub(crate) use world::report as shadow_report;
mod ball_shader;
mod office;
mod people;
mod stage;
use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui::{self, Color32, Sense, Ui, vec2};
use serde::Deserialize;
use stage::{Graphics, LiveView, Orbit, RoomPose, Stage};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

const HISTORY: f64 = 30_000.;
// At 3-4 pose scans/second a single slow scan used to erase every player
// for part of the interval. Bound the hold independently of ball timing.
const POSE_GAP: f64 = 550.;
const BALL_RADIUS: f32 = 0.082;
const JOINTS: [usize; 17] = [
    0, 11, 12, 23, 24, 13, 14, 15, 16, 19, 20, 25, 26, 27, 28, 31, 32,
];
type Xyz = [f32; 3];

#[derive(Clone, Deserialize)]
struct Skeleton {
    id: i64,
    k: Vec<Option<Xyz>>,
    #[serde(default)]
    faded: bool,
    #[serde(skip)]
    color: Option<Color32>,
    #[serde(default)]
    appearance: Option<Appearance>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Frame {
    #[serde(skip)]
    views: world::Views,
    t: f64,
    players: Vec<Skeleton>,
    ball: Option<[f32; 4]>,
    ball_estimated: bool,
    cut: bool,
}

#[derive(Clone, Deserialize)]
struct Rally {
    start: f64,
    stop: f64,
    points: Vec<f64>,
    // Rotation can split a rally. Earlier points have no timestamps in
    // this file and must never be treated as new contacts by the 3D audit.
    #[serde(skip)]
    carried: usize,
    #[serde(skip)]
    unfinished: bool,
}

impl Rally {
    fn total(&self) -> usize {
        self.carried + self.points.len()
    }

    fn score_at(&self, time: f64) -> String {
        let count = self.carried + self.points.partition_point(|t| *t <= time);
        let total = self.total();
        let noun = if total == 1 { "touch" } else { "touches" };
        if self.unfinished {
            let unit = if count == 1 { "touch" } else { "touches" };
            return format!("{count} {unit} so far");
        }
        if count < total {
            format!("{count} of {total} {noun}")
        } else {
            format!("{total} {noun}")
        }
    }
}

// A single clipped ankle can bias a distant ball's height by more than
// half a metre. Require consistent support across separate pose frames.
#[derive(Clone, Default)]
struct Horizon {
    samples: VecDeque<(f64, f32)>,
    estimate: Option<(f64, f32)>,
}

impl Horizon {
    fn observe(&mut self, time: f64, value: f32) {
        if self.samples.back().is_some_and(|p| p.0 >= time) {
            return;
        }
        while self.samples.len() >= 9 || self.samples.front().is_some_and(|p| time - p.0 > 3000.) {
            self.samples.pop_front();
        }
        self.samples.push_back((time, value));
        if self.samples.len() < 3 {
            return;
        }
        let mut values = [0.; 9];
        let recent = &mut values[..self.samples.len()];
        for (out, sample) in recent.iter_mut().zip(&self.samples) {
            *out = sample.1;
        }
        recent.sort_unstable_by(f32::total_cmp);
        let median = recent[recent.len() / 2];
        if recent
            .iter()
            .filter(|v| (**v - median).abs() < 0.06)
            .count()
            >= 3
        {
            let previous = self.at(time);
            self.estimate = Some((time, previous + 0.12 * (median - previous)));
        }
    }

    fn at(&self, time: f64) -> f32 {
        let Some((last, value)) = self.estimate else {
            return 0.5;
        };
        // A brief occlusion is normal. After four seconds without support,
        // blend back to the neutral camera instead of freezing a stale fit.
        let weight = ((last + 8000. - time) / 4000.).clamp(0., 1.) as f32;
        0.5 + weight * (value - 0.5)
    }
}

// Display only. A quarter pixel of radius noise on a distant 4 px ball
// can otherwise turn into tens of centimetres of apparent depth motion.
#[derive(Clone, Copy)]
struct StillBall {
    since: f64,
    last: f64,
    count: u32,
    origin: [f32; 3],
    mean: [f32; 3],
}

impl StillBall {
    fn sample(state: &mut Option<Self>, b: &Ball, t: f64, aspect: f32) -> Option<[f32; 3]> {
        let current = [b.x as f32, b.y as f32, b.r as f32];
        if let Some(s) = state {
            let [x, y, r] = s.origin;
            // Compare against a fixed anchor. Comparing only the previous
            // frame would make a slowly rolling ball stick indefinitely.
            if !b.hit
                && t - s.last <= 150.
                && (current[0] - x).hypot((current[1] - y) / aspect) < r * 0.4
                && (current[2] - r).abs() < r * 0.15
            {
                s.last = t;
                if s.count >= 5 && t - s.since >= 250. {
                    return Some(s.mean);
                }
                s.count += 1;
                for (mean, v) in s.mean.iter_mut().zip(current) {
                    *mean += (v - *mean) / s.count as f32;
                }
                return None;
            }
        }
        *state = Some(Self {
            since: t,
            last: t,
            count: 1,
            origin: current,
            mean: current,
        });
        None
    }
}

#[derive(Clone, Default)]
struct Clip {
    // Recording-local order associates a raw feed with its measured room contributions.
    camera_ids: Vec<u32>,
    composite: bool,
    local_people: world::LocalPeople,
    fused: bool,
    estimated: bool,
    drift: bool,
    checks: VecDeque<world::Check>,
    name: String,
    // Only angles from one take in the current archive share a timeline.
    angle_group: Option<usize>,
    frames: VecDeque<Frame>,
    // Keep asynchronous pose arrivals on their capture timeline. A pose
    // finishing late should never move an earlier ball sample forward.
    poses: VecDeque<(f64, Vec<Skeleton>)>,
    rallies: Vec<Rally>,
    geometry: (u16, u16, u64),
    cut_next: bool,
    horizon: Horizon,
    room: Option<RoomPose>,
    pose_lag: Option<f64>,
    depth: Option<(f64, f32)>,
    still: Option<StillBall>,
}

impl Clip {
    fn observe(&mut self, stamp: &Stamp, obs: &Observation, rolling: bool) {
        let t = stamp.captured_at;
        if stamp.epoch < self.geometry.2 || !t.is_finite() || stamp.height == 0 || stamp.width == 0
        {
            return;
        }
        let geometry = (stamp.width, stamp.height, stamp.epoch);
        if geometry != self.geometry {
            // Flight stops at every score reset. Relearn the room and
            // players only on a real image-geometry change.
            let resized = (stamp.width, stamp.height) != (self.geometry.0, self.geometry.1);
            self.cut_next = !self.frames.is_empty();
            self.geometry = geometry;
            self.depth = None;
            self.still = None;
            if resized {
                self.horizon = Horizon::default();
                self.pose_lag = None;
                self.local_people = Default::default();
                if let Some((last, _)) = self.poses.back()
                    && *last < t
                {
                    self.poses.push_back((t.next_down(), vec![]));
                }
            }
        }
        let aspect = stamp.width as f32 / stamp.height as f32;
        let focal = (aspect * 0.67).max(0.85);
        match obs {
            Observation::Pose { players, .. } => {
                if self.poses.back().is_some_and(|(last, _)| *last >= t) {
                    return;
                }
                if let Some(frame) = self.frames.back().filter(|_| !players.is_empty()) {
                    let lag = (frame.t - t).clamp(0., 550.);
                    self.pose_lag = Some(
                        self.pose_lag
                            .map_or(lag, |previous| previous * 0.85 + lag * 0.15),
                    );
                }
                let mut poses = players
                    .iter()
                    .filter_map(|p| self.project(p, aspect, focal, t))
                    .collect();
                self.local_people.update(&mut poses, t);
                self.poses.push_back((t, poses));
            }
            Observation::Frame { result, .. } => {
                if self.frames.back().is_some_and(|f| f.t >= t) {
                    return;
                }
                let ball = result
                    .as_ref()
                    .filter(|b| b.r > 0.)
                    .map(|b| self.ball(b, t, aspect, focal));
                // Preserve the anchor through brief missed reads. A new
                // measurement outside its tolerance releases it immediately.
                if let Some(end) = ball
                    && !self.cut_next
                    && self.frames.back().is_some_and(|f| f.ball.is_none())
                {
                    self.bridge_gap(t, end);
                }
                self.frames.push_back(Frame {
                    t,
                    ball,
                    cut: std::mem::take(&mut self.cut_next),
                    ..Frame::default()
                });
            }
            _ => return,
        }
        if !rolling {
            return;
        }
        while self.poses.len() > 1200 || self.poses.front().is_some_and(|p| p.0 < t - HISTORY) {
            self.poses.pop_front();
        }
        while self.frames.len() > 3601 || self.frames.front().is_some_and(|f| f.t < t - HISTORY) {
            self.frames.pop_front();
        }
    }

    // Review only. Recover at most 150 ms between reliable observations.
    // Never draw through a tracker reset, an implausible jump or a floor
    // contact. Positions remain marked as estimates, outside the scorer.
    fn bridge_gap(&mut self, t: f64, end: [f32; 4]) {
        let Some((i, first)) = self
            .frames
            .iter()
            .enumerate()
            .rev()
            .take_while(|(_, f)| t - f.t <= 150.)
            .find(|(_, f)| f.cut || f.ball.is_some())
        else {
            return;
        };
        let Some(start) = first.ball else { return };
        let dt = (t - first.t) as f32;
        if self.still.is_some_and(|s| t - s.since >= 250.)
            && start[..3] == end[..3]
            && start[3].min(end[3]) >= 0.6
        {
            // Same settled position on both sides. A flight arc across a
            // missed sample would show a bounce that never happened.
            for f in self.frames.range_mut(i + 1..) {
                f.ball = Some(end);
                f.ball_estimated = true;
            }
            return;
        }
        if !(1.0..=150.).contains(&dt)
            || start[3].min(end[3]) < 0.6
            || start[1].min(end[1]) < 0.18
            || (start[0] - end[0])
                .hypot(start[1] - end[1])
                .hypot(start[2] - end[2])
                > 0.10 + 0.010 * dt
        {
            return;
        }
        let begin = first.t;
        for f in self.frames.range_mut(i + 1..) {
            let w = (f.t - begin) as f32 / dt;
            let mut xyz = std::array::from_fn(|j| start[j] + (end[j] - start[j]) * w);
            // A short free-flight arc in metres, with elapsed time in seconds.
            xyz[1] += 4.905 * (dt * 0.001).powi(2) * w * (1. - w);
            f.ball = Some(xyz);
            f.ball_estimated = true;
        }
    }

    fn project(&mut self, p: &Player, aspect: f32, focal: f32, t: f64) -> Option<Skeleton> {
        let visible = |i: usize| p.landmarks.get(i).filter(|v| v.visibility >= 0.3);
        let midpoint = |i| match (visible(i), visible(i + 1)) {
            (Some(a), Some(b)) => Some([
                ((a.x + b.x) * 0.5) as f32 * aspect,
                ((a.y + b.y) * 0.5) as f32,
            ]),
            (Some(a), None) | (None, Some(a)) => Some([a.x as f32 * aspect, a.y as f32]),
            _ => None,
        };
        let [sx, sy] = midpoint(11)?;
        let [hx, hy] = midpoint(23)?;
        let size = (sx - hx).hypot(sy - hy);
        if size < 0.035 || sy - hy > size * 0.5 {
            return None;
        }
        // A foreground object at the bottom edge can also produce very
        // confident ankles at the image boundary. Don't use those ankles
        // to validate an inverted upper body confined to the bottom fifth.
        if sy >= hy && hy > 0.80 && visible(0).is_none_or(|head| head.y > 0.80) {
            return None;
        }
        // MediaPipe gives depth in metres relative to the hips. A torso
        // leaning toward or away from the camera occupies less of the
        // image, even though its actual length has not changed.
        let pair_z = |i| Some(((visible(i)?.z? + visible(i + 1)?.z?) * 0.5) as f32);
        let lean = pair_z(11)
            .zip(pair_z(23))
            .map_or(0., |(s, h)| (s - h).clamp(-0.43, 0.43));
        let projected = (0.51_f32.powi(2) - lean * lean).sqrt();
        let scale = (projected / size).clamp(1.05 / focal, 9. / focal);
        let sole = (27..33)
            .filter_map(visible)
            .map(|p| p.y as f32)
            .reduce(f32::max);
        // The detector can fit a whole, high-confidence body to a narrow
        // strip of the image. Never place a sideways torso with its feet
        // beside its head at the default standing height. A supporting
        // leg still permits a deep bend, a seated lean or a high kick.
        let support = sole.map(|y| (y - hy) * scale + 0.045);
        if hy - sy < 0.45 * size
            && support.is_none_or(|h| h < 0.28)
            && !(25..=26)
                .filter_map(visible)
                .any(|k| k.visibility >= 0.5 && (k.y as f32 - hy) * scale > 0.28)
        {
            return None;
        }
        let raw_depth = scale * focal;
        // A brief occlusion in a crowd can obscure one hip or one entire
        // scan. An empty set also marks a camera cut, so never cross it.
        let previous = self
            .poses
            .iter()
            .rev()
            .take_while(|(time, people)| {
                !people.is_empty() && (0.0..=POSE_GAP).contains(&(t - time))
            })
            .find_map(|(time, people)| {
                let k = &people.iter().find(|q| q.id == p.id)?.k;
                let (a, b) = (k[23]?, k[24]?);
                Some(((t - time) as f32, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5))
            });
        // Torso pixel noise causes much larger errors along the viewing
        // axis than across it. Smooth only range, with a shorter response
        // for sparse phone scans. Preserve lean, limb lengths and kicks.
        let depth = previous.map_or(raw_depth, |(dt, _, last)| {
            let limit = 0.07 + 0.0035 * dt;
            last + (raw_depth - last).clamp(-limit, limit) * (dt / (dt + 95.))
        });
        let mut height = previous.map_or(0.94, |(_, h, _)| h);
        if let Some((y, support)) = sole.zip(support) {
            // In a chair the knees are near hip level with the feet well
            // below them. Never use that posture to calibrate the room.
            let seated = (0.28..0.72).contains(&support)
                && (25..=26).filter_map(visible).any(|k| {
                    k.visibility >= 0.5
                        && (k.y as f32 - hy).abs() * scale < 0.22
                        && (y - k.y as f32) * scale > 0.22
                });
            if seated || (0.60..1.18).contains(&support) {
                height = support;
                // A partly visible person can still be drawn, but should
                // not set the floor for all other objects in this camera.
                let foot = |side: usize| {
                    (27 + side..33)
                        .step_by(2)
                        .filter_map(visible)
                        .any(|q| q.visibility >= 0.55 && y - (q.y as f32) < size * 0.45)
                };
                if lean.abs() < 0.17
                    && hy - sy > size * 0.86
                    && y < 0.985
                    && (0.72..1.12).contains(&support)
                    && foot(0)
                    && foot(1)
                {
                    let horizon = (y - 0.93 / scale).clamp(-0.65, 1.1);
                    self.horizon.observe(t, horizon);
                }
            }
        }
        let mut k = vec![None; 33];
        for i in JOINTS {
            if let Some(q) = visible(i) {
                let dz = (q.z.unwrap_or_default() as f32).clamp(-1.2, 1.2);
                k[i] = Some([
                    (hx - aspect * 0.5) * depth / focal + (q.x as f32 * aspect - hx) * scale,
                    (height + (hy - q.y as f32) * scale).max(0.03),
                    depth + dz,
                ]);
            }
        }
        let color = p
            .appearance
            .as_ref()
            .and_then(|a| a.shirt)
            .or_else(|| p.shirt.map(|rgb| rgb.map(|c| c as u8)))
            .map(people::cloth);
        Some(Skeleton {
            id: p.id,
            k,
            faded: false,
            color,
            appearance: p.appearance.clone(),
        })
    }

    fn ball(&mut self, b: &Ball, t: f64, aspect: f32, focal: f32) -> [f32; 4] {
        let steady = StillBall::sample(&mut self.still, b, t, aspect);
        let [x, y, r] = steady.unwrap_or([b.x as f32, b.y as f32, b.r as f32]);
        let mut z = (BALL_RADIUS * focal / (r * aspect)).clamp(1., 9.);
        if steady.is_none()
            && let Some((last, depth)) = self.depth
            && t - last < 260.
        {
            let step = 0.18 + 0.007 * (t - last) as f32;
            z = depth + 0.48 * (z - depth).clamp(-step, step);
        }
        self.depth = Some((t, z));
        [
            (x - 0.5) * aspect * z / focal,
            (0.93 + (self.horizon.at(t) - y) * z / focal).max(BALL_RADIUS),
            z,
            b.confidence as f32,
        ]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Live(u32),
    Saved(usize),
}

#[derive(Default)]
struct Archive {
    clips: Vec<Clip>,
    errors: Vec<String>,
}

pub struct Replay {
    world: world::World,
    live: BTreeMap<u32, Clip>,
    frozen: Option<BTreeMap<u32, Clip>>,
    archive: Archive,
    loading: Option<mpsc::Receiver<Archive>>,
    panel: panel::Panel,
    recording: Option<PathBuf>,
    source: Option<Source>,
    follow: bool,
    playing: bool,
    rate: f64,
    time: f64,
    last: Option<f64>,
    orbit: Orbit,
    view: LiveView,
    graphics: Graphics,
}

impl Default for Replay {
    fn default() -> Self {
        Self {
            world: world::World::default(),
            live: BTreeMap::new(),
            frozen: None,
            archive: Archive {
                clips: vec![],
                errors: vec![],
            },
            loading: None,
            panel: panel::Panel::default(),
            recording: None,
            source: None,
            follow: true,
            playing: false,
            rate: 1.,
            time: 0.,
            last: None,
            orbit: Orbit::default(),
            view: LiveView::default(),
            graphics: Graphics::default(),
        }
    }
}

impl Replay {
    pub fn review_video(&self) -> Option<&Path> {
        self.recording.as_deref().filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        })
    }

    pub fn health(&self, now: f64) -> Option<serde_json::Value> {
        let c = self.live.get(&world::ID)?;
        let last = c.frames.back()?;
        if now - last.t >= 900. {
            return None;
        }
        let (mut measured, mut estimated, mut missing) = (0, 0, 0);
        for f in c.frames.iter().rev().take(150) {
            if f.ball.is_none() {
                missing += 1;
            } else if f.ball_estimated {
                estimated += 1;
            } else {
                measured += 1;
            }
        }
        Some(
            serde_json::json!({"delayMs":world::DELAY, "measured":measured,"estimated":estimated,
            "missing":missing,"checkCalibration":c.drift,"players":last.players.len()}),
        )
    }
    pub fn reset_room(&mut self) {
        self.world = world::World::default();
        self.live.remove(&world::ID);
    }
    pub fn input(
        &mut self,
        id: u32,
        name: &str,
        obs: &Observation,
        lens: Option<Arc<Lens>>,
        at: f64,
    ) {
        self.observe(id, name, obs);
        if self.world.push(id, obs, lens, at) {
            let clip = self
                .live
                .entry(world::ID)
                .or_insert_with(|| world::clip("Live"));
            self.world.draw(clip, at, true);
        }
    }
    pub fn observe(&mut self, id: u32, name: &str, obs: &Observation) {
        let stamp = match obs {
            Observation::Frame { stamp, .. } | Observation::Pose { stamp, .. } => stamp,
            _ => return,
        };
        // Prune disconnected sources too, including old connection IDs
        // from phones that have rejoined in the meantime.
        self.live.retain(|_, c| {
            let last = c
                .frames
                .back()
                .map(|f| f.t)
                .unwrap_or_default()
                .max(c.poses.back().map_or(0., |p| p.0));
            last >= stamp.captured_at - HISTORY
        });
        self.live
            .entry(id)
            .or_insert_with(|| Clip {
                name: format!("Live · {name}"),
                camera_ids: vec![id],
                room: (id == 0).then(RoomPose::default),
                ..Clip::default()
            })
            .observe(stamp, obs, true);
    }

    fn load(&mut self, read: impl FnOnce() -> Archive + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(read());
        });
    }
}

fn clock(ms: f64) -> String {
    let ms = ms.max(0.) as u64;
    format!("{}:{:02}.{:02}", ms / 60000, ms / 1000 % 60, ms / 10 % 100)
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Outfits {
    Series(Vec<Look>),
    Fixed(Appearance),
}
#[derive(Deserialize)]
struct Look {
    from: f64,
    #[serde(flatten)]
    kit: Appearance,
}
impl Outfits {
    fn at(&self, t: f64) -> Option<&Appearance> {
        match self {
            Self::Fixed(a) => Some(a),
            Self::Series(s) => s
                .iter()
                .rev()
                .find(|look| look.from <= t)
                .map(|look| &look.kit),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Saved {
    name: String,
    frames: VecDeque<Frame>,
    angles: Vec<Saved>,
    archive: Vec<Saved>,
    combined: Option<Box<Saved>>,
    #[serde(rename = "roomPose")]
    room: Option<RoomPose>,
    outfits: HashMap<String, Outfits>,
}

impl Saved {
    fn add(self, clips: &mut Vec<Clip>) {
        self.add_angles(clips, clips.len());
    }

    fn add_angles(mut self, clips: &mut Vec<Clip>, group: usize) {
        if let Some(combined) = self.combined {
            let first = clips.len();
            combined.add_angles(clips, group);
            if let Some(c) = clips.get_mut(first) {
                c.composite = true;
            }
        }
        if !self.frames.is_empty()
            && self.frames.iter().all(|f| f.t.is_finite())
            && self.frames.iter().is_sorted_by(|a, b| a.t <= b.t)
        {
            for frame in &mut self.frames {
                for person in &mut frame.players {
                    if person.appearance.is_none() && !self.outfits.is_empty() {
                        person.appearance = self
                            .outfits
                            .get(&person.id.to_string())
                            .and_then(|a| a.at(frame.t))
                            .cloned();
                    }
                }
            }
            let phone = self.name.to_lowercase().contains("phone");
            clips.push(Clip {
                angle_group: Some(group),
                room: self
                    .room
                    .filter(RoomPose::valid)
                    .or_else(|| (!phone).then(RoomPose::default)),
                name: self.name,
                frames: self.frames,
                ..Clip::default()
            });
        }
        for angle in self.angles {
            angle.add_angles(clips, group);
        }
        for session in self.archive {
            session.add(clips);
        }
    }
}

fn recordings(dirs: &[&Path]) -> Vec<PathBuf> {
    let mut files: Vec<_> = dirs
        .iter()
        .filter_map(|dir| fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            if !name.ends_with(".zip") && !name.ends_with(".tracking.jsonl") {
                return None;
            }
            let metadata = entry.metadata().ok()?;
            metadata.is_file().then(|| (metadata.modified().ok(), path))
        })
        .collect();
    files.sort_unstable_by(|a, b| b.cmp(a));
    files.into_iter().map(|(_, p)| p).collect()
}

// Prefer the standard filename, but keep older exports with a date suffix readable.
fn four_camera_export(dir: &Path) -> Option<PathBuf> {
    let standard = dir.join("four-camera-replays.html");
    if standard.is_file() {
        return Some(standard);
    }
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("four-camera-replays-") && name.ends_with(".html")
                })
                && path.is_file()
        })
        .min()
}

fn load_archive(dir: &Path) -> Archive {
    let mut result = Archive {
        clips: vec![],
        errors: vec![],
    };
    if let Some(four) = four_camera_export(dir) {
        match fs::read_to_string(four)
            .map_err(|e| e.to_string())
            .and_then(|s| read_four(&s))
        {
            Ok(clips) => result.clips.extend(clips),
            Err(e) => result
                .errors
                .push(format!("Could not read the four-camera sessions ({e})")),
        }
    }
    let path = dir.join("latest.json");
    if path.is_file() {
        match fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|data| serde_json::from_slice::<Saved>(&data).map_err(|e| e.to_string()))
        {
            Ok(saved) => saved.add(&mut result.clips),
            Err(e) => result
                .errors
                .push(format!("Could not read latest.json ({e})")),
        }
    }
    if result.clips.is_empty() && result.errors.is_empty() {
        result.errors.push("No saved sessions yet.".into());
    }
    result
}

// Only stream the observations from a native recording. Leave the video
// in the ZIP and use the exact same projection as the live view.
fn read_desktop(path: &Path) -> Result<Vec<Clip>, Box<dyn std::error::Error>> {
    read_native(path, true)
}

// Scoring audits see only measurements embedded by the original recorder.
fn read_measured(path: &Path) -> Result<Vec<Clip>, Box<dyn std::error::Error>> {
    read_native(path, false)
}

fn read_native(
    path: &Path,
    allow_estimates: bool,
) -> Result<Vec<Clip>, Box<dyn std::error::Error>> {
    let file = fs::File::open(path)?;
    let size = file.metadata()?.len();
    let zip = path.extension().is_some_and(|v| v == "zip");
    let fit = if allow_estimates
        && (zip
            || path
                .as_os_str()
                .as_encoded_bytes()
                .ends_with(b".tracking.jsonl"))
    {
        estimate::Plan::load(path, size)
    } else {
        None
    };
    if zip {
        read_zip(file, fit)
    } else {
        // A tracking-only file may still be growing. Review a fixed snapshot.
        read_log_inner(file.take(size), fit)
    }
}

fn read_zip(
    file: impl Read + std::io::Seek,
    fit: Option<estimate::Plan>,
) -> Result<Vec<Clip>, Box<dyn std::error::Error>> {
    let mut archive = zip::ZipArchive::new(file)?;
    let name = archive
        .file_names()
        .find(|s| s.ends_with(".tracking.jsonl"))
        .ok_or("Missing tracking log")?
        .to_owned();
    let log = archive.by_name(&name)?;
    read_log_inner(log, fit)
}

#[cfg(test)]
fn read_log(reader: impl Read) -> Result<Vec<Clip>, Box<dyn std::error::Error>> {
    read_log_inner(reader, None)
}

fn read_log_inner(
    reader: impl Read,
    mut estimate: Option<estimate::Plan>,
) -> Result<Vec<Clip>, Box<dyn std::error::Error>> {
    #[derive(Deserialize)]
    #[serde(tag = "type", rename_all = "camelCase")]
    enum Row {
        Start {
            source: Option<String>,
            at: Option<f64>,
            #[serde(default)]
            score: Option<u32>,
        },
        Camera {
            camera: u32,
            name: String,
            width: u16,
            height: u16,
            epoch: u64,
            #[serde(default, rename = "calibrationV1")]
            lens: Option<Lens>,
            #[serde(default, rename = "sourceOrder")]
            source_order: Option<u32>,
        },
        Ball {
            #[serde(default)]
            at: Option<f64>,
            camera: u32,
            time: f64,
            value: Option<Ball>,
        },
        Pose {
            #[serde(default)]
            at: Option<f64>,
            camera: u32,
            time: f64,
            value: Vec<Player>,
        },
        Decision {
            kind: String,
            time: f64,
            score: Option<usize>,
        },
        #[serde(other)]
        Other,
    }
    let mut desktop = false;
    let mut carried = 0usize;
    let mut tracks = BTreeMap::<u32, (Stamp, usize, Option<Arc<Lens>>, u32)>::new();
    let mut combined = world::clip("Recording");
    let mut world = world::World::default();
    let mut clips = Vec::<Clip>::new();
    let mut rallies = Vec::<Rally>::new();
    let mut points = Vec::<f64>::new();
    let mut reader = BufReader::new(reader);
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        let row: Row = match serde_json::from_str(&line) {
            Err(err) if err.is_eof() && !line.ends_with('\n') => break,
            other => other?,
        };
        let (camera, time) = match &row {
            Row::Start { source, at, score } => {
                desktop = source.as_deref() == Some("Jonglage desktop");
                if let Some(plan) = &mut estimate
                    && !(desktop && tracks.is_empty() && plan.start(*at))
                {
                    estimate = None;
                }
                if desktop {
                    carried = score.unwrap_or_default() as usize;
                }
                continue;
            }
            Row::Decision { kind, time, score } => {
                match kind.as_str() {
                    "count" => points.push(*time),
                    "correction" | "undo" => {
                        if kind == "undo"
                            && let Some(last) = rallies.pop()
                        {
                            carried = last.carried;
                            points = last.points;
                        }
                        if let Some(n) = score.filter(|n| *n <= 10_000) {
                            carried = carried.min(n);
                            points.resize(n - carried, *time);
                        }
                    }
                    "floor" | "hand" | "lost" | "reset" | "retrieved"
                        if carried > 0 || !points.is_empty() =>
                    {
                        rallies.push(Rally {
                            start: points.first().copied().unwrap_or(*time) - 650.,
                            stop: *time,
                            points: std::mem::take(&mut points),
                            carried: std::mem::take(&mut carried),
                            unfinished: false,
                        });
                    }
                    _ => {}
                }
                continue;
            }
            Row::Camera {
                lens,
                source_order,
                camera,
                name,
                width,
                height,
                epoch,
            } => {
                let stamp = Stamp {
                    width: *width,
                    height: *height,
                    epoch: *epoch,
                    captured_at: 0.,
                };
                // Discard the whole speculative track on even one embedded
                // calibration, including one introduced halfway through play.
                if let Some(plan) = &mut estimate
                    && (lens.is_some() || !plan.register(source_order.unwrap_or(*camera), name))
                {
                    estimate = None;
                }
                let lens = lens.clone().filter(Lens::valid).map(Arc::new);
                if let Some((previous, _, cal, _)) = tracks.get_mut(camera) {
                    *previous = stamp;
                    *cal = lens;
                    continue;
                }
                let key = clips.len();
                tracks.insert(*camera, (stamp, key, lens, source_order.unwrap_or(*camera)));
                clips.push(Clip {
                    name: format!("Recording · {name}"),
                    camera_ids: vec![source_order.unwrap_or(*camera)],
                    angle_group: Some(0),
                    room: (name.eq_ignore_ascii_case("laptop")).then(RoomPose::default),
                    ..Clip::default()
                });
                continue;
            }
            Row::Ball { camera, time, .. } | Row::Pose { camera, time, .. } => (*camera, *time),
            Row::Other => continue,
        };
        let Some((stamp, idx, lens, order)) = tracks.get_mut(&camera) else {
            continue;
        };
        let at = match &row {
            Row::Ball { at, .. } | Row::Pose { at, .. } => at.unwrap_or(time),
            _ => unreachable!(),
        };
        stamp.captured_at = time;
        let obs = match row {
            Row::Ball { value, .. } => Observation::Frame {
                stamp: stamp.clone(),
                result: value,
                stats: None,
            },
            Row::Pose { value, .. } => Observation::Pose {
                stamp: stamp.clone(),
                players: value,
            },
            _ => unreachable!(),
        };
        clips[*idx].observe(stamp, &obs, false);
        if let Some(plan) = &mut estimate {
            plan.push(*order, obs, at);
        } else if world.push(*order, &obs, lens.clone(), at) {
            world.draw(&mut combined, at, false);
        }
    }
    clips.retain(|c| !c.frames.is_empty());
    if desktop {
        clips = join_reconnections(clips);
    }
    if clips.is_empty() {
        return Err("No recorded camera frames".into());
    }
    // On a four-camera recording the first packet may come from any
    // angle. Open on the view with the most measured ball samples among
    // those covering the take, keeping every other angle selectable.
    let first = clips
        .iter()
        .map(|c| c.frames[0].t)
        .reduce(f64::min)
        .unwrap();
    let last = clips
        .iter()
        .map(|c| c.frames.back().unwrap().t)
        .reduce(f64::max)
        .unwrap();
    let margin = ((last - first) * 0.01).clamp(50., 500.);
    if let Some((index, _)) = clips
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            c.frames[0].t <= first + margin && c.frames.back().unwrap().t >= last - margin
        })
        .max_by_key(|(i, c)| {
            let seen = c
                .frames
                .iter()
                .filter(|f| f.ball.is_some() && !f.ball_estimated)
                .count();
            (seen, c.room.is_some(), std::cmp::Reverse(*i))
        })
    {
        clips[..=index].rotate_right(1);
    }
    if carried > 0 || !points.is_empty() {
        rallies.push(Rally {
            start: points.first().copied().unwrap_or(first) - 650.,
            stop: last,
            points,
            carried,
            unfinished: true,
        });
    }
    world.draw(&mut combined, last + world::DELAY, false);
    if let Some(estimated) = estimate.and_then(|plan| plan.finish(first, last)) {
        combined = estimated;
    }
    if combined
        .frames
        .front()
        .is_some_and(|f| f.t <= first + margin)
        && combined.frames.back().is_some_and(|f| f.t >= last - margin)
    {
        clips.insert(0, combined);
    } else if !combined.frames.is_empty() {
        clips.push(combined);
    }
    // Rounds belong to the take, including when a camera joined partway through.
    for r in &mut rallies {
        r.start = if r.carried > 0 {
            first
        } else {
            r.start.max(first)
        };
        r.stop = r.stop.max(r.start);
    }
    for clip in &mut clips {
        clip.rallies.clone_from(&rallies);
    }
    Ok(clips)
}

// The desktop relay reserves each Phone N label for one device for its
// lifetime. A reconnect gets a fresh source ID. Join only disjoint segments
// after fusion, so the solver still sees exactly the original observations.
fn join_reconnections(clips: Vec<Clip>) -> Vec<Clip> {
    let mut joined = Vec::<Clip>::with_capacity(clips.len());
    for mut clip in clips {
        let phone = clip
            .short_name()
            .strip_prefix("Phone ")
            .and_then(|n| n.parse::<u32>().ok())
            .is_some();
        let start = clip.frames[0]
            .t
            .min(clip.poses.front().map_or(f64::INFINITY, |p| p.0));
        if phone
            && let Some(prev) = joined.iter_mut().find(|c| c.name == clip.name)
            && prev.frames.back().is_some_and(|f| f.t < start)
            && prev.poses.back().is_none_or(|p| p.0 < start)
        {
            clip.frames[0].cut = true;
            prev.poses.push_back((start.next_down(), vec![]));
            prev.poses.append(&mut clip.poses);
            prev.frames.append(&mut clip.frames);
            prev.camera_ids.append(&mut clip.camera_ids);
        } else {
            joined.push(clip);
        }
    }
    joined
}

// The existing four-camera export embeds two complete calibrated tracks.
// Read only the metadata and gzip payload. Never execute the HTML or script.
fn read_four(html: &str) -> Result<Vec<Clip>, String> {
    #[derive(Deserialize)]
    struct Take {
        frames: usize,
        rallies: Vec<Rally>,
    }
    let metadata = html
        .rsplit_once("const sessions=")
        .and_then(|(_, s)| s.lines().next())
        .ok_or("Missing session index")?;
    let takes: Vec<Take> = serde_json::from_str(metadata).map_err(|e| e.to_string())?;
    let encoded = html
        .split_once("const src=Uint8Array.from(atob('")
        .and_then(|(_, s)| s.split_once("'").map(|s| s.0))
        .ok_or("Missing session data")?;
    let compressed = STANDARD.decode(encoded).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(&compressed[..])
        .take(64 * 1024 * 1024)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    let mut bytes = raw.into_iter();
    // Delta coordinates and times are zigzag-encoded signed varints.
    let mut get = || -> Result<i32, String> {
        let mut value = 0u32;
        for shift in (0..32).step_by(7) {
            let b = bytes.next().ok_or("Truncated replay")?;
            if shift == 28 && b > 15 {
                break;
            }
            value |= ((b & 127) as u32) << shift;
            if b < 128 {
                return Ok(((value >> 1) as i32) ^ -((value & 1) as i32));
            }
        }
        Err("Invalid replay integer".into())
    };
    let mut clips = vec![];
    for (n, take) in takes.into_iter().enumerate() {
        let mut clip = Clip {
            name: format!("Four cameras · Session {}", n + 1),
            composite: true,
            rallies: take.rallies,
            room: Some(RoomPose::default()),
            ..Clip::default()
        };
        let mut prev = HashMap::<i64, [[i32; 3]; 17]>::new();
        let mut colors = HashMap::new();
        let mut time = 0.;
        if !(1..=100_000).contains(&take.frames) {
            return Err("Invalid frame count".into());
        }
        for _ in 0..take.frames {
            let dt = get()?;
            let cameras = get()?;
            if dt < 0 || !(0..=16).contains(&cameras) {
                return Err("Invalid camera sample".into());
            }
            time += dt as f64;
            for _ in 0..4 * cameras {
                get()?;
            }
            let flags = get()?;
            let mut f = Frame {
                t: time,
                cut: flags & 16 != 0,
                ball_estimated: flags & 2 != 0,
                ..Frame::default()
            };
            if flags & 1 != 0 {
                f.ball = Some([
                    get()? as f32 / 1000.,
                    get()? as f32 / 1000.,
                    get()? as f32 / 1000.,
                    1.,
                ]);
                get()?; // Original observation offset.
            }
            let count = get()?;
            if !(0..=24).contains(&count) {
                return Err("Invalid player count".into());
            }
            for _ in 0..count {
                let id = get()? as i64;
                let faded = get()? < 0;
                get()?; // Last seen offset.
                if get()? != 0 {
                    let mut rgb = || -> Result<Option<[u8; 3]>, String> {
                        let c = [get()?, get()?, get()?];
                        Ok(c.iter()
                            .all(|v| (0..=255).contains(v))
                            .then(|| c.map(|v| v as u8)))
                    };
                    let (shirt, pants, shoes) = (rgb()?, rgb()?, rgb()?);
                    let build = get()? as f64 / 100.;
                    let height = get()? as f64 / 100.;
                    let flags = get()?;
                    colors.insert(
                        id,
                        Appearance {
                            shirt,
                            pants,
                            shoes,
                            build: (0.82..=1.2).contains(&build).then_some(build),
                            height: (0.9..=1.1).contains(&height).then_some(height),
                            long_pants: Some(flags & 1 != 0),
                            long_sleeves: Some(flags & 2 != 0),
                        },
                    );
                }
                let mask = get()?;
                let coords = prev.entry(id).or_default();
                let mut k = vec![None; 33];
                for (j, i) in JOINTS.into_iter().enumerate() {
                    if mask & (1 << j) == 0 {
                        continue;
                    }
                    for v in &mut coords[j] {
                        *v = v.checked_add(get()?).ok_or("Invalid joint coordinate")?;
                    }
                    k[i] = Some(coords[j].map(|v| v as f32 / 200.));
                }
                f.players.push(Skeleton {
                    id,
                    k,
                    faded,
                    color: colors.get(&id).and_then(|a| a.shirt).map(people::cloth),
                    appearance: colors.get(&id).cloned(),
                });
            }
            clip.frames.push_back(f);
        }
        clips.push(clip);
    }
    if !bytes.as_slice().is_empty() {
        return Err("Unexpected replay length".into());
    }
    Ok(clips)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    #[test]
    fn teaching_chooses_media_when_the_selected_replay_is_tracking_only() {
        let mut replay = Replay::default();
        assert!(replay.review_video().is_none());
        replay.recording = Some("session.tracking.jsonl".into());
        assert!(replay.review_video().is_none());
        replay.recording = Some("session.zip".into());
        assert_eq!(replay.review_video(), Some(Path::new("session.zip")));
    }

    #[test]
    fn a_folded_fragment_cannot_float_but_one_supporting_leg_allows_a_deep_bend() {
        let mut clip = Clip::default();
        let mut p = Player {
            id: 1,
            shirt: None,
            appearance: None,
            landmarks: vec![
                crate::packets::Point {
                    x: 0.2,
                    y: 0.9,
                    visibility: 0.,
                    z: None
                };
                33
            ],
        };
        // The laptop fitted shoulders, hips and feet to the same strip at
        // the bottom of the picture, with high confidence on both hips.
        for (i, x, y, visibility) in [
            (0, 0.19, 0.88, 0.99),
            (11, 0.20, 0.91, 0.97),
            (12, 0.19, 0.94, 0.99),
            (23, 0.29, 0.87, 0.94),
            (24, 0.28, 0.89, 0.94),
            (26, 0.24, 0.87, 0.63),
            (27, 0.24, 0.84, 0.40),
            (28, 0.18, 0.84, 0.49),
            (32, 0.16, 0.85, 0.54),
        ] {
            p.landmarks[i] = crate::packets::Point {
                x,
                y,
                visibility,
                z: None,
            };
        }
        let mut project = |p: &Player| clip.project(p, 16. / 9., 1.19, 0.);
        assert!(project(&p).is_none());
        // A second false track reported even the extrapolated foot as
        // visible. The same geometry away from the border may be a bend.
        p.landmarks[28].y = 0.995;
        p.landmarks[28].visibility = 0.95;
        assert!(project(&p).is_none());
        for pt in &mut p.landmarks {
            pt.y -= 0.35;
        }
        p.landmarks[28].y = 0.49;
        assert!(project(&p).is_none());
        // The other leg can still be high. One grounded foot is sufficient.
        p.landmarks[28].y = 0.83;
        assert!(project(&p).is_some());
        for pt in &mut p.landmarks[27..] {
            pt.visibility = 0.;
        }
        assert!(project(&p).is_none());
        p.landmarks[26].y = 0.66;
        assert!(project(&p).is_some());
        assert!(clip.horizon.samples.is_empty());
    }

    #[test]
    fn leaning_back_in_a_chair_preserves_the_torso_and_seat_height() {
        let mut clip = Clip::default();
        let mut p = Player {
            id: 2,
            shirt: None,
            appearance: None,
            landmarks: vec![
                crate::packets::Point {
                    x: 0.5,
                    y: 0.68,
                    visibility: 1.,
                    z: Some(0.)
                };
                33
            ],
        };
        for i in 27..33 {
            p.landmarks[i].y = 0.79;
        }
        for (frame, lean) in [0_f64, 0.12, 0.23, 0.35, 0.36, 0.28]
            .into_iter()
            .enumerate()
        {
            let t = frame as f64 * 100.;
            for i in [11, 12] {
                p.landmarks[i].y = 0.68 - (0.51_f64.powi(2) - lean * lean).sqrt() / 4.;
                p.landmarks[i].z = Some(lean);
            }
            if frame == 4 {
                for i in 27..33 {
                    p.landmarks[i].visibility = 0.;
                }
            }
            let pose = clip.project(&p, 1.78, 1.19, t).unwrap();
            let [_, hy, hz] = pose.k[23].unwrap();
            let [_, sy, sz] = pose.k[11].unwrap();
            assert!((hy - 0.485).abs() < 0.001);
            assert!((hz - 4.76).abs() < 0.001);
            assert!(((sy - hy).hypot(sz - hz) - 0.51).abs() < 0.001);
            clip.poses.push_back((t, vec![pose]));
        }
        assert!(clip.horizon.samples.is_empty());
    }

    #[test]
    fn noisy_range_is_filtered_for_the_same_track_and_released_at_a_cut() {
        let mut p = Player {
            id: 4,
            shirt: Some([10., 39., 25.]),
            appearance: None,
            landmarks: vec![
                crate::packets::Point {
                    x: 0.5,
                    y: 0.6,
                    visibility: 1.,
                    z: None
                };
                33
            ],
        };
        let mut clip = Clip::default();
        for i in [11, 12] {
            p.landmarks[i].y = 0.45
        }
        let seen = clip.project(&p, 1.78, 1.19, 100.).unwrap();
        let range = seen.k[23].unwrap()[2];
        assert_eq!(seen.color, Some(people::cloth([10, 39, 25])));
        clip.poses.push_back((100., vec![seen]));
        for i in [11, 12] {
            p.landmarks[i].y = 0.46
        }
        let filtered = clip.project(&p, 1.78, 1.19, 200.).unwrap().k[23].unwrap()[2];
        let raw = Clip::default().project(&p, 1.78, 1.19, 200.).unwrap().k[23].unwrap()[2];
        assert!(filtered > range && filtered - range < (raw - range) * 0.6);
        clip.poses.push_back((200., vec![]));
        assert_eq!(
            clip.project(&p, 1.78, 1.19, 300.).unwrap().k[23].unwrap()[2],
            raw
        );
    }

    #[test]
    fn floor_projection_rejects_clipped_feet_and_forgets_stale_calibration() {
        let mut clip = Clip::default();
        let mut p = Player {
            id: 1,
            shirt: None,
            appearance: None,
            landmarks: vec![
                crate::packets::Point {
                    x: 0.5,
                    y: 0.995,
                    visibility: 0.95,
                    z: None
                };
                33
            ],
        };
        for i in [11, 12] {
            p.landmarks[i].y = 0.695;
        }
        for i in [23, 24] {
            p.landmarks[i].y = 0.795;
        }
        for i in 0..15 {
            clip.project(&p, 1.78, 1.19, i as f64 * 100.);
        }
        assert_eq!(clip.horizon.at(1500.), 0.5);
        for i in 27..33 {
            p.landmarks[i].y = 0.97;
        }
        for i in 15..35 {
            clip.project(&p, 1.78, 1.19, i as f64 * 100.);
        }
        assert!(clip.horizon.at(3500.) > 0.7);
        assert_eq!(clip.horizon.at(12000.), 0.5);
    }

    #[test]
    fn stationary_ball_stays_put_at_floor_or_hand_height_until_motion_or_a_cut() {
        for y in [203., 113.] {
            let mut replay = Replay::default();
            let mut held = None;
            for i in 0..=32 {
                let mut obs = frame(i as f64 * 33., if i == 32 { 2 } else { 1 });
                if let Observation::Frame {
                    result: Some(b), ..
                } = &mut obs
                {
                    b.x = (if i == 31 { 171. } else { 162.5 }) / 480.;
                    b.y = (y + (i % 2) as f64) / 270.;
                    b.r = (4. + (i % 3) as f64 * 0.25) / 480.;
                }
                if i == 16
                    && let Observation::Frame { result, .. } = &mut obs
                {
                    *result = None;
                }
                replay.observe(0, "Laptop", &obs);
                if i == 16 {
                    continue;
                }
                if i == 17 {
                    let gap = &replay.live[&0].frames[16];
                    assert!(gap.ball_estimated);
                    assert_eq!(gap.ball, held);
                }
                let pos = replay.live[&0].frames.back().unwrap().ball.unwrap();
                if i < 10 {
                    continue;
                }
                if y > 200. {
                    assert_eq!(pos[1], BALL_RADIUS);
                } else {
                    assert!(pos[1] > 1.);
                }
                if i <= 30 {
                    assert_eq!(*held.get_or_insert(pos), pos);
                } else {
                    assert_ne!(held.unwrap()[0], pos[0]);
                }
            }
        }
    }

    fn frame(t: f64, epoch: u64) -> Observation {
        Observation::Frame {
            stamp: Stamp {
                captured_at: t,
                width: 480,
                height: 270,
                epoch,
            },
            stats: None,
            result: Some(Ball {
                x: 0.5,
                y: 0.5,
                r: 0.025,
                confidence: 0.9,
                hit: false,
                hit_time: None,
            }),
        }
    }

    fn show(replay: &mut Replay, now: f64) {
        let context = egui::Context::default();
        let assets = Assets::new(&context);
        let output = context.run(Default::default(), |ctx| {
            egui::Window::new("3D replay")
                .default_size([900., 580.])
                .show(ctx, |ui| replay.show(ui, now, &assets));
        });
        assert!(!output.shapes.is_empty());
    }

    #[test]
    fn replay_modal_handles_pause_step_resume_and_seek() {
        let context = egui::Context::default();
        let assets = Assets::new(&context);
        let mut replay = Replay::default();
        let mut clip = Clip {
            name: "Synthetic camera".into(),
            ..Clip::default()
        };
        for i in 0..=200 {
            clip.frames.push_back(Frame {
                t: i as f64 * 33.25,
                ..Default::default()
            });
        }
        replay.archive.clips.push(clip);
        replay.select(Some(Source::Saved(0)));
        let mut now = 123.45;
        let mut draw = |replay: &mut Replay, events| {
            now += 16.67;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(1024., 768.),
                )),
                events,
                ..Default::default()
            };
            context.run(input, |ctx| {
                egui::Modal::new(egui::Id::new("test replay")).show(ctx, |ui| {
                    ui.set_width(850.);
                    ui.set_height(550.);
                    replay.show(ui, now, &assets);
                });
            })
        };
        let mut click = |replay: &mut Replay, label: &str, seek: bool| {
            let mut output = draw(replay, vec![]);
            for _ in 0..3 {
                output = draw(replay, vec![]);
            }
            let mut pos = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing replay control {label}"));
            if seek {
                pos.x = 512.;
                pos.y -= 44.;
            }
            for pressed in [true, false] {
                draw(
                    replay,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        click(&mut replay, "Pause", false);
        assert!(!replay.playing);
        let paused = replay.time;
        click(&mut replay, "›", false);
        assert!(!replay.playing && replay.time > paused);
        click(&mut replay, "Play", false);
        assert!(replay.playing);
        click(&mut replay, "Pause", true);
        assert!(!replay.playing && (replay.time - 3325.).abs() < 60.);
    }

    #[test]
    fn fractional_playback_does_not_pause_without_user_input() {
        let mut replay = Replay::default();
        let mut clip = Clip::default();
        for t in [10.214, 50.314, 105.4, 195.9, 212.1] {
            clip.frames.push_back(Frame {
                t,
                ..Default::default()
            });
        }
        replay.archive.clips.push(clip);
        replay.select(Some(Source::Saved(0)));
        replay.time = 11.;
        replay.last = Some(100.);
        replay.playing = true;
        show(&mut replay, 116.7);
        assert!(replay.playing);
        assert!((replay.time - 27.7).abs() < 0.001);
    }

    #[test]
    fn new_sessions_start_at_zero_while_angles_keep_the_paused_time() {
        let saved: Saved = serde_json::from_str(
            r#"{
                "name":"Camera","frames":[{"t":11.5},{"t":901.75}],
                "combined":{"name":"Combined","frames":[{"t":10.25},{"t":900.5}]},
                "angles":[{"name":"Phone","frames":[{"t":12.5},{"t":903.75}]}],
                "archive":[{"name":"Another take","frames":[{"t":20.25},{"t":700,"ball":[0,1,1,1]},{"t":900}]}]
            }"#,
        ).unwrap();
        let mut replay = Replay::default();
        saved.add(&mut replay.archive.clips);
        replay.select(Some(Source::Saved(0)));
        replay.time = 456.75;
        replay.playing = false;
        for i in [1, 2] {
            replay.select(Some(Source::Saved(i)));
            show(&mut replay, i as f64 * 100.);
            assert_eq!(replay.time, 456.75);
            assert!(!replay.playing);
        }
        replay.select(Some(Source::Saved(3)));
        show(&mut replay, 500.125);
        assert!(replay.playing);
        assert_eq!(replay.time, 20.25);
        show(&mut replay, 516.625);
        assert_eq!(replay.time, 36.75);
    }

    #[test]
    fn replacing_a_recording_restarts_even_when_both_use_the_same_camera_index() {
        let log = br#"{"type":"camera","at":1000,"camera":0,"name":"Laptop","width":480,"height":270,"epoch":1}
{"type":"camera","at":1000,"camera":1,"name":"Phone","width":480,"height":270,"epoch":1}
{"type":"ball","time":1000.25,"camera":0,"value":null}
{"type":"ball","time":1020,"camera":1,"value":null}
{"type":"decision","time":5000,"kind":"count"}
{"type":"ball","time":9000,"camera":0,"value":null}
{"type":"ball","time":9020,"camera":1,"value":null}
"#;
        let mut replay = Replay::default();
        replay.archive.clips = read_log(&log[..]).unwrap();
        replay.select(Some(Source::Saved(0)));
        replay.time = 6400.25;
        replay.playing = false;
        replay.select(Some(Source::Saved(1)));
        assert_eq!(replay.time, 6400.25);
        assert!(!replay.playing);

        let (tx, rx) = mpsc::channel();
        replay.loading = Some(rx);
        tx.send(Archive {
            clips: read_log(&log[..]).unwrap(),
            errors: vec![],
        })
        .unwrap();
        show(&mut replay, 300.5);
        assert!(replay.playing);
        assert_eq!(replay.time, 1000.25);
        show(&mut replay, 316.75);
        assert_eq!(replay.time, 1016.5);
    }

    #[test]
    fn four_camera_export_prefers_the_standard_name() {
        let dir = std::env::temp_dir().join(format!("jonglage-export-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let standard = dir.join("four-camera-replays.html");
        let legacy = dir.join("four-camera-replays-01-jan.html");
        let unrelated = dir.join("other.html");
        fs::write(&unrelated, "").unwrap();
        assert_eq!(four_camera_export(&dir), None);
        fs::write(&legacy, "").unwrap();
        assert_eq!(four_camera_export(&dir).as_ref(), Some(&legacy));
        fs::write(&standard, "").unwrap();
        assert_eq!(four_camera_export(&dir).as_ref(), Some(&standard));
        for path in [standard, legacy, unrelated] {
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn saved_sessions_can_play_when_available() {
        let mut replay = Replay::default();
        let dir = Path::new("recordings");
        if four_camera_export(dir).is_none() {
            return;
        }
        replay.archive = load_archive(dir);
        assert!(
            replay.archive.errors.is_empty(),
            "{:?}",
            replay.archive.errors
        );
        assert!(replay.archive.clips.len() >= 2);
        for i in 0..replay.archive.clips.len() {
            let clip = &replay.archive.clips[i];
            eprintln!("{} {} frames", clip.name, clip.frames.len());
            // Some imports begin their combined track a frame after the first camera.
            let start = replay
                .archive
                .clips
                .iter()
                .enumerate()
                .filter(|(j, other)| {
                    *j == i || (clip.angle_group.is_some() && other.angle_group == clip.angle_group)
                })
                .map(|(_, other)| other.frames[0].t)
                .reduce(f64::min)
                .unwrap();
            let now = 316.2 + i as f64 * 32.2;
            let new_session = i == 0
                || clip.angle_group.is_none()
                || clip.angle_group != replay.archive.clips[i - 1].angle_group;
            replay.select(Some(Source::Saved(i)));
            show(&mut replay, now);
            if new_session {
                assert_eq!(replay.time, start);
            }
            let before = replay.time;
            show(&mut replay, now + 16.1);
            assert!(replay.time > before && replay.playing);
        }
    }

    #[test]
    fn paused_review_keeps_all_angles_when_the_live_buffer_rolls_over() {
        let mut replay = Replay::default();
        for t in (0..=32000).step_by(100) {
            for id in 0..4 {
                replay.observe(id, "View", &frame(t as f64, 1));
            }
        }
        assert_eq!(replay.live[&0].frames.front().unwrap().t, 2000.);
        replay.select(Some(Source::Live(0)));
        replay.follow = false;
        replay.time = 12400.;
        show(&mut replay, 32000.);
        replay.observe(0, "View", &frame(80000., 1));
        replay.select(Some(Source::Live(3)));
        show(&mut replay, 80000.);
        assert_eq!(replay.time, 12400.);
        assert_eq!(replay.live.len(), 1);
        assert!(replay.frozen.as_ref().unwrap()[&3].frames.len() > 200);
    }

    #[test]
    fn fill_only_short_in_flight_gaps_between_observations_in_the_same_epoch() {
        for (end, epoch, expected) in [(100., 1, true), (200., 1, false), (100., 2, false)] {
            let mut replay = Replay::default();
            let mut missing = frame(50., 1);
            if let Observation::Frame { result, .. } = &mut missing {
                *result = None;
            }
            replay.observe(0, "Test", &frame(0., 1));
            replay.observe(0, "Test", &missing);
            assert!(replay.live[&0].frames[1].ball.is_none());
            replay.observe(0, "Test", &frame(end, epoch));
            let f = &replay.live[&0].frames[1];
            assert_eq!(f.ball.is_some(), expected);
            assert_eq!(f.ball_estimated, expected);
            if let Some(b) = f.ball {
                assert!((b[1] - 0.9423).abs() < 0.001);
            }
        }
    }

    #[test]
    fn ignore_stale_samples_but_keep_the_last_rally_after_reset() {
        let mut replay = Replay::default();
        for (t, epoch) in [(0., 1), (30., 2), (50., 1), (25., 2)] {
            replay.observe(42, "View", &frame(t, epoch));
        }
        let frames = &replay.live[&42].frames;
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].t, 0.);
        assert_eq!(frames[1].t, 30.);
        assert!(frames[1].cut);
        let [x, y, z, _] = frames[0].ball.unwrap();
        assert_eq!(x, 0.);
        assert!((y - 0.93).abs() < 0.01 && z > 1.);
    }

    #[test]
    fn growing_tracking_log_replays_complete_rows_and_respects_corrections() {
        let clips = read_log(&br#"{"type":"camera","at":1000,"camera":2,"name":"Phone","width":480,"height":270,"epoch":1}
{"type":"ball","time":1000,"camera":2,"value":null}
{"type":"decision","time":1010,"kind":"count","score":1}
{"type":"decision","time":1020,"kind":"correction","score":2}
{"type":"decision","time":1030,"kind":"floor","score":2}
{"type":"decision","time":1040,"kind":"undo","score":2}
{"type":"ball","time":1100,"camera":2,"value":null}
{"type":"ball","time":11"# [..]).unwrap();
        let c = &clips[0];
        assert_eq!(c.frames.len(), 2);
        assert_eq!(c.rallies.len(), 1);
        assert_eq!(c.rallies[0].points, [1010., 1020.]);
        assert_eq!(c.rallies[0].stop, 1100.);
    }

    #[test]
    fn desktop_replay_opens_on_the_best_full_length_angle() {
        let clips=read_log(&br#"{"type":"camera","camera":0,"name":"Phone","width":480,"height":270,"epoch":1}
{"type":"camera","camera":1,"name":"Laptop","width":480,"height":270,"epoch":1}
{"type":"camera","camera":2,"name":"Late camera","width":480,"height":270,"epoch":1}
{"type":"ball","time":1000,"camera":0,"value":null}
{"type":"ball","time":1001,"camera":1,"value":{"x":0.55,"y":0.3,"r":0.025,"confidence":0.9,"hit":false}}
{"type":"ball","time":2000,"camera":2,"value":{"x":0.55,"y":0.3,"r":0.025,"confidence":0.9,"hit":false}}
{"type":"ball","time":3000,"camera":0,"value":null}
{"type":"ball","time":3001,"camera":1,"value":null}
{"type":"ball","time":3002,"camera":2,"value":{"x":0.55,"y":0.3,"r":0.025,"confidence":0.9,"hit":false}}
"#[..]).unwrap();
        assert_eq!(clips.len(), 3);
        assert_eq!(clips[0].name, "Recording · Laptop");
        assert_eq!(clips[1].name, "Recording · Phone");
        assert_eq!(clips[2].name, "Recording · Late camera");
    }

    #[test]
    fn native_zip_reads_the_whole_log_past_thirty_seconds() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let settings = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("session.mp4", settings).unwrap();
        zip.write_all(b"ignored video").unwrap();
        zip.start_file("session.tracking.jsonl", settings).unwrap();
        zip.write_all(br#"{"type":"start","at":1000,"version":1}
{"type":"camera","at":1010,"camera":0,"name":"Laptop","width":480,"height":270,"epoch":1}
{"type":"ball","time":1011,"camera":0,"value":{"x":0.55,"y":0.3,"r":0.025,"confidence":0.9,"hit":false}}
{"type":"pose","time":1010,"camera":0,"value":[]}
{"type":"decision","time":1200,"kind":"count"}
{"type":"decision","time":1500,"kind":"floor"}
{"type":"camera","at":1600,"camera":0,"name":"Laptop","width":480,"height":270,"epoch":2}
{"type":"ball","time":60200,"camera":0,"value":null}
"#).unwrap();
        let clips = read_zip(zip.finish().unwrap(), None).unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].frames.len(), 2);
        assert!(clips[0].frames[1].cut);
        assert_eq!(clips[0].rallies.len(), 1);
        assert_eq!(clips[0].rallies[0].points, [1200.]);
        assert_eq!(clips[0].poses[0].0, 1010.);
        assert!(clips[0].frames[0].ball.is_some());
        assert!(clips[0].frames[1].ball.is_none());
    }

    #[test]
    fn load_combined_and_archived_camera_tracks_without_interpreting_scripts() {
        let old: Saved = serde_json::from_str(
            r#"{
            "name":"Laptop","frames":[{"t":11}],
            "combined":{"name":"Combined","frames":[{"t":10,"ball":[1,2,3,1]}]},
            "archive":[{"name":"Earlier","angles":[{"name":"Other","frames":[{"t":99}]}]}]
        }"#,
        )
        .unwrap();
        let mut clips = vec![];
        old.add(&mut clips);
        assert_eq!(
            clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["Combined", "Laptop", "Other"]
        );
        assert!(read_four("const sessions=[]").is_err());
    }

    #[test]
    fn archived_phone_uses_room_pose_and_clothes_from_the_selected_time() {
        let saved: Saved = serde_json::from_str(
            r#"{
          "name":"Phone 2","roomPose":{"x":1.2,"yaw":0.45,"z":2.5,"scale":0.91},
          "frames":[{"t":5,"players":[{"id":2,"k":[]}]},{"t":20,"players":[{"id":2,"k":[]}]}],
          "outfits":{"2":[{"from":0,"pants":[90,110,30]},{"from":12,"longPants":true}]}
        }"#,
        )
        .unwrap();
        let mut clips = vec![];
        saved.add(&mut clips);
        assert_eq!(clips[0].room.unwrap().scale, 0.91);
        let outfit = |i: usize| clips[0].frames[i].players[0].appearance.as_ref().unwrap();
        assert_eq!(outfit(0).pants, Some([90, 110, 30]));
        assert_eq!(outfit(1).long_pants, Some(true));
        assert!(outfit(1).pants.is_none());
    }
}
