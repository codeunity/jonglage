//! Camera-local depth estimates for review only. The scorer sees the original
//! observations. Combined views are used only when saved with a calibration.
use crate::packets::{Appearance, Ball, Observation, Player, Stamp};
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
}

#[derive(Clone, Default)]
struct Clip {
    name: String,
    frames: VecDeque<Frame>,
    // Keep asynchronous pose arrivals on their capture timeline. A pose
    // finishing late should never move an earlier ball sample forward.
    poses: VecDeque<(f64, Vec<Skeleton>)>,
    rallies: Vec<Rally>,
    geometry: (u16, u16, u64),
    horizon: Option<f32>,
    room: Option<RoomPose>,
    pose_lag: Option<f64>,
    depth: Option<(f64, f32)>,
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
            *self = Self {
                geometry,
                room: self.room,
                name: std::mem::take(&mut self.name),
                ..Self::default()
            };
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
                let poses = players
                    .iter()
                    .filter_map(|p| self.project(p, aspect, focal))
                    .collect();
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
                self.frames.push_back(Frame {
                    t,
                    ball,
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

    fn project(&mut self, p: &Player, aspect: f32, focal: f32) -> Option<Skeleton> {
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
        // Approximate metric scale from the torso and support height from
        // the lowest visible foot. Preserve measured depth relative to hips.
        let depth = (0.51 * focal / size).clamp(1.05, 9.);
        let sole = (27..33)
            .filter_map(visible)
            .map(|p| p.y as f32)
            .reduce(f32::max);
        let mut height = 0.94;
        if let Some(y) = sole {
            let support = (y - hy) * depth / focal + 0.045;
            if (0.60..1.18).contains(&support) {
                height = support;
                if hy - sy > size * 0.86 {
                    let horizon = (y - 0.93 * size / 0.51).clamp(-0.65, 1.1);
                    self.horizon =
                        Some(self.horizon.map_or(horizon, |v| v * 0.93 + horizon * 0.07));
                }
            }
        }
        let mut k = vec![None; 33];
        for i in JOINTS {
            if let Some(q) = visible(i) {
                let z = depth + (q.z.unwrap_or_default() as f32).clamp(-1.2, 1.2);
                k[i] = Some([
                    (q.x as f32 - 0.5) * aspect * z / focal,
                    (height + (hy - q.y as f32) * depth / focal).max(0.03),
                    z,
                ]);
            }
        }
        let color = p
            .appearance
            .as_ref()
            .and_then(|a| a.shirt)
            .or_else(|| p.shirt.map(|rgb| rgb.map(|c| c as u8)))
            .map(shirt);
        Some(Skeleton {
            id: p.id,
            k,
            faded: false,
            color,
            appearance: p.appearance.clone(),
        })
    }

    fn ball(&mut self, b: &Ball, t: f64, aspect: f32, focal: f32) -> [f32; 4] {
        let mut z = (0.082 * focal / (b.r as f32 * aspect)).clamp(1., 9.);
        if let Some((last, depth)) = self.depth
            && t - last < 260.
        {
            let step = 0.18 + 0.007 * (t - last) as f32;
            z = depth + 0.48 * (z - depth).clamp(-step, step);
        }
        self.depth = Some((t, z));
        [
            (b.x as f32 - 0.5) * aspect * z / focal,
            (0.93 + (self.horizon.unwrap_or(0.5) - b.y as f32) * z / focal).max(0.082),
            z,
            b.confidence as f32,
        ]
    }

    fn players(&self, index: usize) -> &[Skeleton] {
        let frame = &self.frames[index];
        if self.poses.is_empty() {
            return &frame.players;
        }
        let i = self.poses.partition_point(|(t, _)| *t <= frame.t + 40.);
        i.checked_sub(1)
            .map(|i| &self.poses[i])
            .filter(|(t, _)| frame.t - t <= 360.)
            .map_or(&[], |(_, p)| p.as_slice())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Live(u32),
    Saved(usize),
}

struct Archive {
    clips: Vec<Clip>,
    errors: Vec<String>,
}

pub struct Replay {
    live: BTreeMap<u32, Clip>,
    frozen: Option<BTreeMap<u32, Clip>>,
    archive: Archive,
    loading: Option<mpsc::Receiver<Archive>>,
    source: Option<Source>,
    follow: bool,
    playing: bool,
    rate: f64,
    time: f64,
    last: f64,
    orbit: Orbit,
    view: LiveView,
    graphics: Graphics,
}

impl Default for Replay {
    fn default() -> Self {
        Self {
            live: BTreeMap::new(),
            frozen: None,
            archive: Archive {
                clips: vec![],
                errors: vec![],
            },
            loading: None,
            source: None,
            follow: true,
            playing: false,
            rate: 1.,
            time: 0.,
            last: 0.,
            orbit: Orbit::default(),
            view: LiveView::default(),
            graphics: Graphics::default(),
        }
    }
}

impl Replay {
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

    fn select(&mut self, source: Option<Source>) {
        self.source = source;
        if self.frozen.is_some() && matches!(source, Some(Source::Live(_))) {
            // Compare another angle at the same instant, even if the live
            // ring buffer has already rolled past the paused rally.
            return;
        }
        self.frozen = None;
        self.follow = matches!(source, Some(Source::Live(_)));
        self.playing = false;
        self.time = if let Some(Source::Saved(i)) = source {
            let clip = &self.archive.clips[i];
            // Open on a real rally, with each complete take still available.
            clip.rallies
                .iter()
                .max_by_key(|r| r.points.len())
                .map(|r| r.start)
                .or_else(|| {
                    clip.frames
                        .iter()
                        .find(|f| f.ball.is_some() && !f.players.is_empty())
                        .map(|f| f.t)
                })
                .unwrap_or_default()
        } else {
            0.
        };
    }

    pub fn show(&mut self, ui: &mut Ui, now: f64) {
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(archive) => {
                    self.loading = None;
                    self.archive = archive;
                    self.select((!self.archive.clips.is_empty()).then_some(Source::Saved(0)));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.archive.errors.push("Replay reader stopped".into());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(50))
                }
            }
        }
        let sources: Vec<_> = self
            .frozen
            .as_ref()
            .unwrap_or(&self.live)
            .iter()
            .map(|(&id, c)| (Source::Live(id), c.name.clone()))
            .chain(
                self.archive
                    .clips
                    .iter()
                    .enumerate()
                    .map(|(i, c)| (Source::Saved(i), c.name.clone())),
            )
            .collect();
        if !sources.iter().any(|(s, _)| Some(*s) == self.source) {
            self.select(sources.first().map(|s| s.0));
        }
        let mut selected = self.source;
        ui.horizontal_wrapped(|ui| {
            let label = sources
                .iter()
                .find(|(s, _)| Some(*s) == selected)
                .map_or("Camera", |s| &s.1);
            egui::ComboBox::from_id_salt("replay-source")
                .width(224.)
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for (s, name) in &sources {
                        ui.selectable_value(&mut selected, Some(*s), name);
                    }
                });
            if self.loading.is_some() {
                ui.spinner();
                ui.label("Reading recordings…");
            } else {
                if ui.button("Load saved sessions").clicked() {
                    self.load(|| load_archive(Path::new("recordings")));
                }
                ui.menu_button("Open recording", |ui| {
                    let mut files: Vec<_> =
                        fs::read_dir(crate::identity::home().join("recordings"))
                            .into_iter()
                            .flatten()
                            .flatten()
                            .map(|f| f.path())
                            .filter(|p| {
                                p.file_name().and_then(|v| v.to_str()).is_some_and(|s| {
                                    s.starts_with("jonglage-")
                                        && (s.ends_with(".zip") || s.ends_with(".tracking.jsonl"))
                                })
                            })
                            .collect();
                    files.sort_unstable();
                    if files.is_empty() {
                        ui.label("No desktop recordings yet");
                    }
                    egui::ScrollArea::vertical()
                        .max_height(280.)
                        .show(ui, |ui| {
                            for path in files.into_iter().rev() {
                                let name = path.file_name().unwrap().to_string_lossy();
                                if ui.button(name.as_ref()).clicked() {
                                    self.load(move || match read_desktop(&path) {
                                        Ok(clips) => Archive {
                                            clips,
                                            errors: vec![],
                                        },
                                        Err(e) => Archive {
                                            clips: vec![],
                                            errors: vec![format!("Could not read recording ({e})")],
                                        },
                                    });
                                    ui.close_menu();
                                    break;
                                }
                            }
                        });
                });
            }
            if ui.button("Front").clicked() {
                self.orbit = Orbit {
                    yaw: 0.,
                    ..Orbit::default()
                };
            }
            if ui.button("Overhead").clicked() {
                self.orbit = Orbit {
                    yaw: 0.,
                    pitch: 1.55,
                    zoom: 0.68,
                };
            }
            ui.checkbox(&mut self.graphics.office, "Office");
            if ui.button("Reset view").clicked() {
                self.orbit = Orbit::default();
            }
        });
        if selected != self.source {
            self.select(selected);
        }
        for msg in &self.archive.errors {
            ui.colored_label(Color32::from_rgb(233, 156, 98), msg);
        }
        let clip = match self.source {
            Some(Source::Live(id)) => self.frozen.as_ref().unwrap_or(&self.live).get(&id),
            Some(Source::Saved(i)) => self.archive.clips.get(i),
            None => None,
        };
        let Some(c) = clip.filter(|c| !c.frames.is_empty()) else {
            ui.label("Waiting for camera frames. Load saved sessions to review previous games.");
            return;
        };
        let live = matches!(self.source, Some(Source::Live(_)));
        let (start, end) = (c.frames.front().unwrap().t, c.frames.back().unwrap().t);
        let dt = (now - self.last).clamp(0., 125.);
        self.last = now;
        if self.follow {
            self.time = c.display_time(now).clamp(start, end);
        } else if self.playing {
            self.time += dt * self.rate;
            if self.time >= end {
                self.playing = false;
                self.follow = false;
            }
        }
        self.time = self.time.clamp(start, end);
        ui.horizontal_wrapped(|ui| {
            if live && ui.selectable_label(self.follow, "Live").clicked() {
                self.follow = true;
                self.playing = false;
            }
            if ui
                .button(if self.playing || self.follow {
                    "Pause"
                } else {
                    "Play"
                })
                .clicked()
            {
                self.playing = !(self.playing || self.follow);
                self.follow = false;
                if self.playing && self.time >= end {
                    self.time = start;
                }
            }
            for (name, forward) in [("‹", false), ("›", true)] {
                if ui
                    .button(name)
                    .on_hover_text(if forward {
                        "Next sample"
                    } else {
                        "Previous sample"
                    })
                    .clicked()
                {
                    let idx = if forward {
                        c.frames
                            .partition_point(|f| f.t <= self.time)
                            .min(c.frames.len() - 1)
                    } else {
                        c.frames
                            .partition_point(|f| f.t < self.time)
                            .saturating_sub(1)
                    };
                    self.time = c.frames[idx].t;
                    self.follow = false;
                    self.playing = false;
                }
            }
            egui::ComboBox::from_id_salt("replay-rate")
                .width(60.)
                .selected_text(format!("{}×", self.rate))
                .show_ui(ui, |ui| {
                    for rate in [0.25, 0.5, 1., 2.] {
                        ui.selectable_value(&mut self.rate, rate, format!("{rate}×"));
                    }
                });
            if !c.rallies.is_empty() {
                let round = c
                    .rallies
                    .iter()
                    .position(|r| (r.start..=r.stop).contains(&self.time));
                let label = round.map_or_else(
                    || "Jump to rally".to_string(),
                    |i| format!("Rally {} · {} touches", i + 1, c.rallies[i].points.len()),
                );
                egui::ComboBox::from_id_salt("replay-rally")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for (i, r) in c.rallies.iter().enumerate() {
                            if ui
                                .selectable_label(
                                    Some(i) == round,
                                    format!(
                                        "{} · Rally {} · {} touches",
                                        clock(r.start),
                                        i + 1,
                                        r.points.len()
                                    ),
                                )
                                .clicked()
                            {
                                self.time = r.start.clamp(start, end);
                            }
                        }
                    });
            }
            ui.monospace(format!(
                "{} / {}",
                clock(self.time - start),
                clock(end - start)
            ));
        });
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = ui.available_width();
            let mut offset = self.time - start;
            if ui
                .add(
                    egui::Slider::new(&mut offset, 0.0..=(end - start).max(1.))
                        .show_value(false)
                        .step_by(1.),
                )
                .changed()
            {
                self.time = (start + offset).min(end);
                self.follow = false;
                self.playing = false;
            }
        });
        let i = c
            .frames
            .partition_point(|f| f.t <= self.time)
            .saturating_sub(1);
        let (rect, _) =
            ui.allocate_exact_size(ui.available_size().max(vec2(180., 150.)), Sense::hover());
        self.orbit
            .draw(ui, rect, Some((c, i, self.time)), &self.graphics);
        if self.follow {
            self.frozen = None;
        } else if live && self.frozen.is_none() {
            self.frozen = Some(self.live.clone());
        }
        if self.playing || self.follow {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn clock(ms: f64) -> String {
    let ms = ms.max(0.) as u64;
    format!("{}:{:02}.{:02}", ms / 60000, ms / 1000 % 60, ms / 10 % 100)
}

fn shirt([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r.max(75), g.max(90), b.max(105))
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
    fn add(mut self, clips: &mut Vec<Clip>) {
        if let Some(combined) = self.combined {
            combined.add(clips);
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
                room: self
                    .room
                    .filter(RoomPose::valid)
                    .or_else(|| (!phone).then(RoomPose::default)),
                name: self.name,
                frames: self.frames,
                ..Clip::default()
            });
        }
        for angle in self.angles.into_iter().chain(self.archive) {
            angle.add(clips);
        }
    }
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
        result
            .errors
            .push("No saved sessions found in recordings/".into());
    }
    result
}

// Only stream the observations from a native recording. Leave the video
// in the ZIP and use the exact same projection as the live view.
fn read_desktop(path: &Path) -> Result<Vec<Clip>, Box<dyn std::error::Error>> {
    let file = fs::File::open(path)?;
    if path.extension().is_some_and(|v| v == "zip") {
        read_zip(file)
    } else {
        read_log(file)
    }
}

fn read_zip(file: impl Read + std::io::Seek) -> Result<Vec<Clip>, Box<dyn std::error::Error>> {
    let mut archive = zip::ZipArchive::new(file)?;
    let name = archive
        .file_names()
        .find(|s| s.ends_with(".tracking.jsonl"))
        .ok_or("Missing tracking log")?
        .to_owned();
    let log = archive.by_name(&name)?;
    read_log(log)
}

fn read_log(reader: impl Read) -> Result<Vec<Clip>, Box<dyn std::error::Error>> {
    #[derive(Deserialize)]
    #[serde(tag = "type", rename_all = "camelCase")]
    enum Row {
        Camera {
            camera: u32,
            name: String,
            width: u16,
            height: u16,
            epoch: u64,
        },
        Ball {
            camera: u32,
            time: f64,
            value: Option<Ball>,
        },
        Pose {
            camera: u32,
            time: f64,
            value: Vec<Player>,
        },
        #[serde(other)]
        Other,
    }
    let mut tracks = BTreeMap::new();
    let mut clips = Vec::<Clip>::new();
    for line in BufReader::new(reader).lines() {
        let row: Row = serde_json::from_str(&line?)?;
        let (camera, time) = match &row {
            Row::Camera {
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
                let key = clips.len();
                tracks.insert(*camera, (stamp, key));
                clips.push(Clip {
                    name: format!("Recording · {name} · {}", key + 1),
                    room: (name.eq_ignore_ascii_case("laptop")).then(RoomPose::default),
                    ..Clip::default()
                });
                continue;
            }
            Row::Ball { camera, time, .. } | Row::Pose { camera, time, .. } => (*camera, *time),
            Row::Other => continue,
        };
        let Some((stamp, idx)) = tracks.get_mut(&camera) else {
            continue;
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
    }
    clips.retain(|c| !c.frames.is_empty());
    if clips.is_empty() {
        return Err("No recorded camera frames".into());
    }
    Ok(clips)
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
                    color: colors.get(&id).and_then(|a| a.shirt).map(shirt),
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
        let output = context.run(Default::default(), |ctx| {
            egui::Window::new("3D replay")
                .default_size([900., 580.])
                .show(ctx, |ui| replay.show(ui, now));
        });
        assert!(!output.shapes.is_empty());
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
    fn ignore_stale_samples_and_start_over_on_rotation() {
        let mut replay = Replay::default();
        for (t, epoch) in [(0., 1), (30., 2), (50., 1), (25., 2)] {
            replay.observe(42, "View", &frame(t, epoch));
        }
        let frames = &replay.live[&42].frames;
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].t, 30.);
        let [x, y, z, _] = frames[0].ball.unwrap();
        assert_eq!(x, 0.);
        assert!((y - 0.93).abs() < 0.01 && z > 1.);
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
{"type":"ball","time":60200,"camera":0,"value":null}
"#).unwrap();
        let clips = read_zip(zip.finish().unwrap()).unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].frames.len(), 2);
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
