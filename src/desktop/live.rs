//! The referee is woken by observations, independently of paint, JPEG
//! decoding and window focus. Only a snapshot crosses into the renderer.
use super::*;
use crate::calibration::{self, Lens, Rig};
use std::sync::{Mutex, Weak};
use tokio::sync::Notify;

pub(super) type Marker = Option<[f32; 3]>;
pub(super) struct Pixels {
    pub(super) size: [usize; 2],
    pub(super) rgba: Arc<Vec<u8>>,
    pub(super) mark: Marker,
    pub(super) timing: Option<PreviewTiming>,
}
fn decode(image: axum::body::Bytes) -> Option<Pixels> {
    let stamp = relay::preview_stamp(&image);
    let mark = stamp.and_then(|_| {
        let get = |i: usize| u16::from_be_bytes([image[i], image[i + 1]]) as f32 / 65535.;
        (get(26) > 0.).then(|| [get(22), get(24), get(26)])
    });
    let mut reader =
        image::ImageReader::with_format(io::Cursor::new(image), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(12 * 1024 * 1024);
    reader.limits(limits);
    let buf = reader.decode().ok()?.into_rgba8();
    Some(Pixels {
        size: [buf.width() as usize, buf.height() as usize],
        rgba: Arc::new(buf.into_raw()),
        mark,
        timing: stamp.map(|(epoch, captured_at)| PreviewTiming {
            epoch: epoch.into(),
            captured_at,
            ready_at: now_ms(),
        }),
    })
}

#[derive(Default, Clone)]
pub(super) struct Timing {
    pub age: f64,
    pub queued: f64,
    pub detect: Option<f64>,
    readback: Option<f64>,
    engine: Option<&'static str>,
    width: u16,
    height: u16,
    pub before_send: Option<f64>,
    pub transit: Option<f64>,
    pub exposure_stamp: Option<bool>,
    pub preview: Option<PreviewTiming>,
    pub poses: Option<f64>,
    pub pose_fps: f64,
    pub p95: Option<u16>,
    pub rtt: Option<f64>,
    pub quic: bool,
    pub observed: usize,
    pub sampled: f64,
}
impl Timing {
    fn sample(&mut self, capture: f64, arrived: f64, processing: f64) {
        // Negative apparent travel can occur with imperfect Wi-Fi clock
        // synchronisation. Count it as zero, never as a huge unsigned delay.
        let age = (processing - capture).max(0.);
        let queue = (processing - arrived).max(0.);
        let weight = if self.observed == 0 { 1. } else { 0.1 };
        self.age += (age - self.age) * weight;
        self.queued += (queue - self.queued) * weight;
        self.observed += 1;
    }
}

#[derive(Default, Clone)]
pub(super) struct Camera {
    pub name: String,
    pub remote: String,
    pub fps: f64,
    pub frame: f64,
    pub pose: f64,
    pub pose_state: String,
    pub players: usize,
    pub ball: Marker,
    pub timing: Timing,
    anchor: Marker,
    stationary_since: f64,
    last_seen: f64,
    since: f64,
    epoch: u64,
}
impl Camera {
    pub(super) fn observe(&mut self, obs: &Observation, arrived: f64, now: f64) {
        match obs {
            Observation::Frame {
                stamp,
                result,
                stats,
            } => {
                if self.since == 0.
                    || self.epoch != stamp.epoch
                    || stamp.captured_at - self.frame > 1000.
                {
                    self.anchor = None;
                    self.timing = Timing::default();
                    self.since = stamp.captured_at;
                    self.epoch = stamp.epoch;
                }
                self.frame = stamp.captured_at;
                self.timing.sample(self.frame, arrived, now);
                self.timing.width = stamp.width;
                self.timing.height = stamp.height;
                self.ball = result
                    .as_ref()
                    .map(|b| [b.x as f32, b.y as f32, b.r as f32]);
                if let Some([x, y, r]) = self.ball {
                    let aspect = stamp.width as f32 / stamp.height.max(1) as f32;
                    if self.frame - self.last_seen > 300.
                        || self.anchor.is_none_or(|[u, v, size]| {
                            (x - u).hypot((y - v) / aspect) > 1.3 * r.max(size)
                        })
                    {
                        self.anchor = self.ball;
                        self.stationary_since = self.frame;
                    }
                    self.last_seen = self.frame;
                }
                if let Some(stats) = stats {
                    self.fps = stats.fps;
                    self.timing.detect = Some(stats.frame_ms);
                    self.timing.readback = stats.readback_ms;
                    self.timing.engine = Some(if self.remote.is_empty() {
                        "Rust"
                    } else if stats.wasm {
                        "Rust/Wasm"
                    } else {
                        "JavaScript"
                    });
                    self.timing.before_send = stats.send_age_ms;
                    // Compare the same packet on both clocks. Clock error can
                    // exceed the actual path delay, so omit negative estimates.
                    self.timing.transit = stats
                        .send_age_ms
                        .map(|before| arrived - stamp.captured_at - before)
                        .filter(|&ms| ms >= 0.);
                    self.timing.exposure_stamp = stats.capture_time_available;
                    self.timing.poses = Some(stats.pose_ms);
                    self.timing.pose_fps = stats.pose_fps;
                }
            }
            Observation::Pose { stamp, players } => {
                self.pose = stamp.captured_at;
                self.players = players.len();
                self.pose_state.clear();
            }
            Observation::PoseStatus { state, detail } => {
                self.pose_state = match state {
                    Status::Error => format!("Pose error · {detail}"),
                    Status::Loading => "Starting pose".into(),
                    Status::Ready => String::new(),
                    Status::Stopped => "Pose stopped".into(),
                }
            }
            _ => {}
        }
    }
    pub(super) fn fresh(&self, now: f64) -> bool {
        self.frame > 0. && now - self.frame < 900.
    }
    pub(super) fn transport(&self) -> &'static str {
        if self.remote.is_empty() {
            "Laptop"
        } else if self.timing.quic {
            "QUIC"
        } else {
            "WebSocket"
        }
    }
    pub(super) fn warning(&self, now: f64) -> Option<&'static str> {
        if self.frame == 0. || now - self.frame > 900. {
            return None;
        }
        if now - self.last_seen < 300.
            && self.anchor.is_some()
            && self.frame - self.stationary_since > 3500.
        {
            return Some("Fixed spot · check the ball marker");
        }
        if self.frame - self.since > 4000. && now - self.pose > 1800. {
            return Some("Ball only · player tracking delayed");
        }
        None
    }
}

#[derive(Default)]
struct Source {
    profile: Option<relay::Profile>,
    lens: Option<Arc<Lens>>,
    camera: Camera,
    ages: VecDeque<(f64, u16)>,
    preview: Option<Pixels>,
    decoding: bool,
}
impl Source {
    fn observe(&mut self, obs: &Observation, arrival: f64, now: f64, relay: &relay::Relay) {
        let camera = &mut self.camera;
        camera.observe(obs, arrival, now);
        if !matches!(obs, Observation::Frame { .. }) {
            return;
        }
        if camera.timing.observed == 1 {
            self.ages.clear();
        }
        self.ages
            .push_back((now, (now - camera.frame).round() as u16));
        while self.ages.len() > 300 || self.ages.front().is_some_and(|(t, _)| now - t > 5000.) {
            self.ages.pop_front();
        }
        if now - camera.timing.sampled >= 500. {
            camera.timing.sampled = now;
            if !camera.remote.is_empty() {
                camera.timing.quic = relay.using_datagrams(&camera.remote);
                camera.timing.rtt = relay.round_trip_ms(&camera.remote);
            }
            if self.ages.len() >= 10 {
                let mut ms: Vec<_> = self.ages.iter().map(|(_, age)| *age).collect();
                let rank = (ms.len() * 95).div_ceil(100) - 1;
                camera.timing.p95 = Some(*ms.select_nth_unstable(rank).1);
            }
        }
    }
}

#[derive(Default, Clone, Copy)]
struct RoundClock {
    started: Option<f64>,
    prior: f64,
    undo: f64,
}
impl RoundClock {
    fn elapsed(self, now: f64) -> f64 {
        self.prior + self.started.map_or(0., |s| (now - s).max(0.))
    }
    fn apply(&mut self, call: Call, paused: bool) {
        let elapsed = self.elapsed(call.time);
        match call.kind {
            "floor" | "lost" | "reset" | "hand" => {
                if call.score > 0 {
                    self.undo = elapsed;
                }
                self.started = None;
                self.prior = 0.;
            }
            "undo" => {
                self.prior = self.undo;
                self.started = (!paused).then_some(call.time);
            }
            "pause" => {
                self.prior = elapsed;
                self.started = None;
            }
            "correction" if call.score == 0 => {
                self.prior = 0.;
                self.started = None;
            }
            "count" | "resume" | "correction"
                if call.score > 0 && self.started.is_none() && !paused =>
            {
                self.started = Some(call.time)
            }
            _ => {}
        }
    }
}

#[derive(Default)]
pub(super) struct Snapshot {
    pub cameras: BTreeMap<u32, Camera>,
    pub elapsed: f64,
    pub paused: bool,
    pub score: u32,
    pub can_undo: bool,
    pub rounds: usize,
    pub teachable: Option<crate::quick::Round>,
    pub best: Option<u32>,
    pub last: Option<u32>,
    pub last_call: Option<Call>,
    pub recording: Option<f64>,
    pub microphone: Mic,
    pub tracking: bool,
    pub samples: sampling::Report,
    pub saving: bool,
    pub recording_error: Option<String>,
    pub loss_remaining: Option<f64>,
}
pub(super) enum Action {
    Pause,
    Adjust(i32),
    Reset(&'static str),
    Undo,
}

type Saving = thread::JoinHandle<Result<PathBuf, String>>;
type Packet = (u32, String, Observation, Option<Arc<Lens>>, f64);

/// The video recorder already includes all observations,
/// so never run both writers for the same frames. Finish segments off the
/// capture path and join any remaining ones on shutdown.
#[derive(Default)]
struct Tracking {
    current: Option<Recording>,
    since: f64,
    pending: Vec<Saving>,
    failed: bool,
}

impl Tracking {
    fn start_if_needed(&mut self, now: f64, game: &Game) {
        if self.failed {
            return;
        }
        if now - self.since >= 900_000. {
            self.stop();
        }
        if self.current.is_none() {
            self.since = now;
            self.current = Some(Recording::tracking(Start::from_game(now, game)));
        }
    }

    fn stop(&mut self) {
        if let Some(recording) = self.current.take() {
            self.pending.push(recording.stop());
        }
    }

    fn finish(&mut self) -> Option<String> {
        let mut error = self.current.as_ref().and_then(Recording::error);
        while let Some(i) = self.pending.iter().position(Saving::is_finished) {
            if let Err(e) = self
                .pending
                .swap_remove(i)
                .join()
                .unwrap_or_else(|_| Err("Tracking writer stopped".into()))
            {
                error = Some(e);
            }
        }
        if error.is_some() {
            self.failed = true;
            self.stop();
        }
        error
    }
}

pub(super) struct Live {
    pub display: Option<serde_json::Value>,
    pub rig: Rig,
    pub setup_still: Option<(f64, Arc<Vec<u8>>)>,
    pub wake: Arc<Notify>,
    pub ctx: egui::Context,
    pub relay: relay::Relay,
    pub capture: Option<Capture>,
    pub epoch: Arc<AtomicU64>,
    pub game: Game,
    sampling: sampling::Sampling,
    pub settings: Settings,
    pub sound: Arc<Sound>,
    pub log: VecDeque<Call>,
    pub message: Option<String>,
    sources: BTreeMap<u32, Source>,
    next_id: u32,
    replay: VecDeque<Packet>,
    clock: RoundClock,
    recording: Option<Recording>,
    teaching_take: bool,
    tracking: Tracking,
    started: f64,
    saving: Option<Saving>,
    log_tx: mpsc::SyncSender<LogItem>,
    last_report: f64,
}
type Shared = Arc<Mutex<Live>>;
enum LogItem {
    Decision {
        call: Call,
        team: bool,
        cameras: usize,
        now: f64,
        history: Option<Vec<u32>>,
    },
    Health(serde_json::Value),
}

fn archive(rx: mpsc::Receiver<LogItem>, errors: mpsc::Sender<String>) {
    for item in rx {
        let result = match item {
            LogItem::Decision {
                call,
                team,
                cameras,
                now,
                history,
            } => {
                let write = journal(&call, team, cameras, now);
                let rounds = history.map_or(Ok(()), |v| save(&home().join("rounds.json"), &v));
                write.and(rounds)
            }
            LogItem::Health(data) => append_log("timing", &data),
        };
        if let Err(e) = result {
            let _ = errors.send(format!("Could not save local history. {e}"));
        }
    }
}

/// Keep the writer independent from both inference and the GUI. Joining on
/// exit flushes pending round changes before the process disappears.
pub(super) struct Worker {
    pub live: Shared,
    pub model: String,
    pub personal: bool,
    task: tokio::task::JoinHandle<()>,
    writer: Option<thread::JoinHandle<()>>,
    pub errors: mpsc::Receiver<String>,
}
impl Worker {
    pub fn start(
        ctx: egui::Context,
        relay: relay::Relay,
        rx: Receiver<NativeEvent>,
        settings: Settings,
        sound: Arc<Sound>,
    ) -> Self {
        crate::record::session_start(now_ms());
        let mut game = Game::default();
        game.team = settings.team;
        game.history = read("rounds.json");
        let model = game.load_personal();
        let personal = game.learning.active_id().is_some();
        let (log_tx, log_rx) = mpsc::sync_channel(256);
        let (errors_tx, errors) = mpsc::channel();
        let writer = Some(thread::spawn(move || archive(log_rx, errors_tx)));
        let wake = Arc::new(Notify::new());
        let live = Arc::new(Mutex::new(Live {
            display: None,
            rig: Rig::load(),
            setup_still: None,
            wake: wake.clone(),
            ctx,
            relay,
            game,
            sampling: sampling::Sampling::default(),
            settings,
            sound,
            epoch: Arc::new(AtomicU64::new(1)),
            capture: None,
            sources: BTreeMap::new(),
            next_id: 1,
            replay: VecDeque::new(),
            log: VecDeque::new(),
            clock: RoundClock::default(),
            recording: None,
            teaching_take: false,
            tracking: Tracking::default(),
            started: 0.,
            saving: None,
            message: None,
            log_tx,
            last_report: now_ms(),
        }));
        let task = tokio::spawn(pump(Arc::downgrade(&live), wake, rx));
        Self {
            live,
            model,
            personal,
            task,
            writer,
            errors,
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.task.abort();
        let (camera, saving, tracking, samples) = {
            let mut s = self.live.lock().unwrap();
            s.stop_recording();
            // Disconnect even if a decode hasn't returned yet.
            s.log_tx = mpsc::sync_channel(1).0;
            s.tracking.stop();
            (
                s.capture.take(),
                s.saving.take(),
                std::mem::take(&mut s.tracking.pending),
                std::mem::take(&mut s.sampling),
            )
        };
        drop(camera);
        drop(samples);
        if let Some(handle) = saving {
            let _ = handle.join();
        }
        for handle in tracking {
            let _ = handle.join();
        }
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

async fn pump(state: Weak<Mutex<Live>>, wake: Arc<Notify>, mut rx: Receiver<NativeEvent>) {
    let mut online = true;
    let mut wait = Duration::from_secs(1);
    loop {
        let first = tokio::select! {
            packet=rx.recv(),if online=>{online=packet.is_some();packet}
            _=wake.notified()=>None,
            _=tokio::time::sleep(wait)=>None,
        };
        let Some(shared) = state.upgrade() else {
            break;
        };
        let redraw = {
            let mut s = shared.lock().unwrap();
            let before = s.sources.len();
            // Always drain the ready batch before settling a candidate.
            // A delayed pose in this batch may still resolve the contact.
            for event in first
                .into_iter()
                .chain(std::iter::from_fn(|| rx.try_recv().ok()))
                .take(64)
            {
                s.event(event, &state);
            }
            s.laptop();
            let now = now_ms();
            s.game.advance(now);
            // Preserve batch boundaries and idle timer advances. The caller
            // must drain shadow results even while logging is disabled.
            let shadow = s.game.learning.take_shadow();
            if let Some(rec) = s.recording.as_ref().or(s.tracking.current.as_ref()) {
                rec.tick(now, shadow);
            }
            let repaint = before != s.sources.len() || !s.game.calls.is_empty();
            s.calls(now);
            if now - s.last_report > 5000. {
                s.last_report = now;
                s.health(now);
            }
            // End a lesson by time, independently of the referee's calls.
            if s.recording.is_some()
                && now - s.started >= if s.teaching_take { 20_000. } else { 900_000. }
            {
                s.stop_recording();
            }
            wait = Duration::from_millis(if s.sources.is_empty() { 250 } else { 25 });
            if let Some(deadline) = s.game.decision_due() {
                wait = wait.min(Duration::from_millis(
                    (deadline - now_ms()).ceil().max(1.) as u64
                ));
            }
            repaint.then(|| s.ctx.clone())
        };
        // egui must never be called under the shared lock. Texture updates
        // and a blocked graphics driver cannot hold up the next observation.
        if let Some(ctx) = redraw {
            ctx.request_repaint();
        }
    }
}

impl Live {
    pub fn install_rig(&mut self, rig: Rig) {
        self.rig = rig;
        for s in self.sources.values_mut() {
            s.profile = None;
            s.lens = None;
        }
        self.replay.clear();
    }
    fn number(&self, remote: &str) -> Option<u32> {
        self.sources
            .iter()
            .find(|(_, s)| s.camera.remote == remote)
            .map(|(&id, _)| id)
    }
    fn event(&mut self, event: NativeEvent, state: &Weak<Mutex<Self>>) {
        match event {
            NativeEvent::Peer {
                id,
                name,
                connected,
            } => {
                if let Some(n) = self.number(&id) {
                    self.remove(n);
                }
                if connected {
                    self.sources.insert(
                        self.next_id,
                        Source {
                            camera: Camera {
                                name,
                                remote: id,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                    self.next_id += 1;
                }
            }
            NativeEvent::Observation {
                id,
                observation,
                received_at,
            } => {
                if let Some(n) = self.number(&id) {
                    self.input(n, observation, received_at);
                }
            }
            NativeEvent::Preview { id, image } => {
                if let Some(n) = self.number(&id)
                    && let Some(cam) = self.sources.get_mut(&n)
                    && !cam.decoding
                {
                    cam.decoding = true;
                    let session = state.clone();
                    tokio::task::spawn_blocking(move || {
                        let frame = decode(image);
                        if let Some(shared) = session.upgrade() {
                            shared.lock().unwrap().pixels(n, frame);
                        }
                    });
                }
            }
        }
    }
    fn input(&mut self, id: u32, data: Observation, arrival: f64) {
        let Some(source) = self.sources.get_mut(&id) else {
            return;
        };
        let now = now_ms();
        if self.settings.auto_tracking
            && self.recording.is_none()
            && matches!(data, Observation::Frame { .. } | Observation::Pose { .. })
        {
            self.tracking.start_if_needed(now, &self.game);
        }
        self.game.input(id, &data);
        source.observe(&data, arrival, now, &self.relay);
        let camera = &source.camera;
        let profile = if id == 0 {
            Some(calibration::laptop_profile())
        } else {
            self.relay.profile(&camera.remote)
        };
        if source.profile != profile {
            source.lens = profile.as_ref().and_then(|p| {
                let device = if id == 0 {
                    &self.capture.as_ref()?.device
                } else {
                    &camera.remote
                };
                self.rig
                    .cameras
                    .get(&calibration::key(device, p))
                    .cloned()
                    .map(Arc::new)
            });
            if id != 0
                && source.lens.is_some()
                && let Some(p) = &profile
            {
                self.relay.hold_profile(&camera.remote, p);
            }
            source.profile = profile;
        }
        let lens = source
            .lens
            .as_ref()
            .filter(|l| match &data {
                Observation::Frame { stamp, .. } | Observation::Pose { stamp, .. } => {
                    l.matches(stamp.width.into(), stamp.height.into())
                }
                _ => false,
            })
            .cloned();
        let name = &source.camera.name;
        if let Some(rec) = self.recording.as_ref().or(self.tracking.current.as_ref()) {
            rec.observation(
                now,
                id,
                name,
                &data,
                lens.clone(),
                Arrival {
                    received_at: arrival,
                    preview: camera.timing.preview,
                },
            );
        }
        if self.replay.len() >= 512 {
            self.replay.pop_front();
        }
        self.replay.push_back((id, name.clone(), data, lens, now));
    }
    fn pixels(&mut self, id: u32, frame: Option<Pixels>) {
        let Some(source) = self.sources.get_mut(&id) else {
            return;
        };
        source.decoding = false;
        if let Some(p) = frame {
            source.camera.timing.preview = p.timing.filter(|t| t.epoch == source.camera.epoch);
            if let Some(rec) = &self.recording {
                rec.preview(
                    id,
                    p.size[0],
                    p.size[1],
                    p.rgba.clone(),
                    p.timing.map(|t| t.captured_at),
                );
            }
            source.preview = Some(p);
        }
    }
    fn remove(&mut self, id: u32) {
        self.sources.remove(&id);
        self.game.remove(id);
        if let Some(rec) = self.recording.as_ref().or(self.tracking.current.as_ref()) {
            rec.remove(now_ms(), id);
        }
        if self.sources.is_empty() {
            self.tracking.stop();
        }
    }
    pub fn set_sampling(&mut self, enabled: bool) {
        let Some(camera) = &self.capture else { return };
        if enabled {
            if !camera.setup && self.sampling.start(sampling::directory(), now_ms()) {
                camera.sampling(true);
            }
        } else {
            camera.sampling(false);
            self.sampling.stop();
        }
    }

    pub fn camera(&mut self, next: Option<Capture>) -> Option<Capture> {
        if self.teaching_take {
            self.stop_recording();
        }
        // Consent is bound to this one live laptop camera. Calibration
        // replaces it with an HD stream and must also end the session.
        self.set_sampling(false);
        self.setup_still = None;
        self.remove(0);
        if let Some(c) = &next {
            self.sources.insert(
                0,
                Source {
                    camera: Camera {
                        name: "Laptop".into(),
                        ..Camera::default()
                    },
                    ..Source::default()
                },
            );
            c.wake_on_input(self.wake.clone());
        }
        std::mem::replace(&mut self.capture, next)
    }
    fn laptop(&mut self) {
        if self.sampling.poll()
            && let Some(camera) = &self.capture
        {
            camera.sampling(false);
        }
        while let Some((obs, arrived, image)) = self.capture.as_ref().and_then(Capture::try_recv) {
            if let Some(image) = image {
                self.sampling.observe(&obs, image, arrived, now_ms());
            }
            self.input(0, obs, arrived);
        }
        if let Some((stamp, rgba)) = self.capture.as_ref().and_then(Capture::preview) {
            if self.capture.as_ref().is_some_and(|c| c.setup) {
                let now = now_ms();
                self.setup_still = Some((now, rgba.clone()));
                if let Some(s) = self.sources.get_mut(&0) {
                    s.camera.frame = now;
                    s.preview = Some(Pixels {
                        size: [1280, 720],
                        rgba,
                        mark: None,
                        timing: None,
                    });
                }
                return;
            }
            let mark = self.sources.get(&0).and_then(|s| s.camera.ball);
            self.pixels(
                0,
                Some(Pixels {
                    size: [capture::WIDTH, capture::HEIGHT],
                    rgba,
                    mark,
                    timing: Some(PreviewTiming {
                        epoch: stamp.epoch,
                        captured_at: stamp.captured_at,
                        ready_at: now_ms(),
                    }),
                }),
            );
        }
    }
    fn health(&self, now: f64) {
        if self.sources.is_empty() {
            return;
        }
        let cameras: Vec<_> = self.sources.values().map(|source| {
            let c = &source.camera;
            if !c.fresh(now) {
                return serde_json::json!({"camera": c.name, "state": "waiting"});
            }
            let t = &c.timing;
            let compute = t.detect.zip(t.readback).map(|(total, copy)| ((total - copy) * 10.).round() / 10.);
            serde_json::json!({
                "camera": c.name, "state": "live", "transport": c.transport(), "fps": c.fps.round(),
                "width": t.width, "height": t.height, "detectorEngine": t.engine,
                "readbackMs": t.readback, "computeMs": compute,
                "frameAgeMs": t.age.round(), "p95AgeMs": t.p95, "processorDelayMs": t.queued,
                "previewAgeMs": t.preview.map(|p| (now - p.captured_at).max(0.).round()),
                "controlRttMs": t.rtt, "sendAgeMs": t.before_send, "estimatedTransitMs": t.transit,
                "captureTimeAvailable": t.exposure_stamp, "detectorMs": t.detect,
                "poseMs": t.poses, "poseFps": t.pose_fps, "warning": c.warning(now),
                "poseAgeMs": (c.pose > 0.).then(|| (now - c.pose).max(0.).round()),
                "players": c.players,
                "poseState": c.pose_state.split(" · ").next().unwrap_or_default()
            })
        }).collect();
        let _ = self.log_tx.try_send(LogItem::Health(
            serde_json::json!({"at": now as u64, "cameras": cameras,"display":self.display, "recording":self.recording.is_some()}),
        ));
    }
    pub fn action(&mut self, a: Action, now: f64) {
        match a {
            Action::Pause => self.game.pause(now),
            Action::Adjust(n) => self.game.adjust(now, n),
            Action::Undo => self.game.undo(now),
            Action::Reset(kind) => self.game.reset(now, kind, 0),
        }
        self.calls(now);
    }
    pub fn configure(&mut self, settings: &Settings, now: f64) {
        if !settings.auto_tracking {
            self.tracking.stop();
            self.tracking.failed = false;
        }
        if self.settings.team != settings.team {
            self.game.switch_team(settings.team);
            if let Some(rec) = self.recording.as_ref().or(self.tracking.current.as_ref()) {
                rec.mode(now, settings.team);
            }
        }
        self.settings = settings.clone();
    }
    pub fn snapshot(&mut self, now: f64) -> (Snapshot, Vec<(u32, Pixels)>, VecDeque<Packet>) {
        let mut images = Vec::new();
        let cameras = self
            .sources
            .iter_mut()
            .map(|(&id, source)| {
                if let Some(frame) = source.preview.take() {
                    images.push((id, frame));
                }
                (id, source.camera.clone())
            })
            .collect();
        let history = &self.game.history;
        let board = Snapshot {
            cameras,
            elapsed: self.clock.elapsed(now),
            paused: self.game.paused,
            score: self.game.score,
            can_undo: self.game.can_undo,
            rounds: history.len(),
            teachable: self.game.teachable,
            best: history.iter().copied().max(),
            last: history.last().copied(),
            last_call: self.log.iter().find(|c| c.kind != "ignored").copied(),
            recording: self.recording.as_ref().map(|_| self.started),
            microphone: self
                .recording
                .as_ref()
                .map(Recording::microphone)
                .unwrap_or_default(),
            tracking: self.tracking.current.is_some(),
            samples: self.sampling.report(),
            saving: self.saving.is_some(),
            recording_error: self.recording.as_ref().and_then(Recording::error),
            loss_remaining: self.game.loss_remaining(now),
        };
        (board, images, std::mem::take(&mut self.replay))
    }
    pub fn finish_save(&mut self) -> Option<PathBuf> {
        if let Some(error) = self.tracking.finish() {
            self.message = Some(format!("Auto-save stopped. {error}"));
        }
        if self.saving.as_ref().is_some_and(|s| s.is_finished()) {
            let teaching = std::mem::take(&mut self.teaching_take);
            self.message = Some(match self.saving.take().unwrap().join() {
                Ok(Ok(path)) if teaching => return Some(path),
                Ok(Ok(path)) => format!("Saved {}", path.display()),
                Ok(Err(e)) => e,
                Err(_) => "Saving the recording failed".into(),
            });
        }
        None
    }
    pub fn stop_recording(&mut self) {
        if let Some(rec) = self.recording.take() {
            let _ = self.relay.command(Command::Recording { active: false });
            self.saving = Some(rec.stop());
        }
    }
    pub fn start_recording(&mut self, rec: Recording, now: f64) {
        self.tracking.stop();
        let _ = self.relay.command(Command::Recording { active: true });
        self.recording = Some(rec);
        self.started = now;
    }
    pub fn record_lesson(&mut self) -> Result<(), String> {
        if self.saving.is_some() || self.recording.is_some() {
            return Err("Finish the current recording first.".into());
        }
        if !self.game.team
            || self.game.paused
            || self.game.score != 0
            || self.game.learning.active_id().is_some()
            || !self.capture.as_ref().is_some_and(|camera| !camera.setup)
        {
            return Err("Start the laptop camera and wait for a fresh Team round.".into());
        }
        let now = now_ms();
        let rec = Recording::start(Start::from_game(now, &self.game), None)?;
        self.start_recording(rec, now);
        self.teaching_take = true;
        Ok(())
    }
    fn groin_effect(&self) -> &str {
        if self.settings.groin == "random" {
            GROIN[1 + (now_ms() as usize % 4)].0
        } else {
            &self.settings.groin
        }
    }
    fn calls(&mut self, now: f64) {
        for c in std::mem::take(&mut self.game.calls) {
            self.clock.apply(c, self.game.paused);
            let history = matches!(c.kind, "reset" | "hand" | "floor" | "lost" | "undo")
                .then(|| self.game.history.clone());
            if self
                .log_tx
                .try_send(LogItem::Decision {
                    call: c,
                    team: self.game.team,
                    cameras: self.sources.len(),
                    now,
                    history,
                })
                .is_err()
            {
                self.message = Some("The local decision log is falling behind.".into());
            }
            if let Some(rec) = self.recording.as_ref().or(self.tracking.current.as_ref()) {
                rec.call(now, &c);
            }
            if matches!(
                c.kind,
                "reset" | "hand" | "floor" | "lost" | "undo" | "pause" | "resume"
            ) {
                self.sound.stop_count();
                let _ = self.relay.command(Command::Reset { id: None });
                self.epoch.fetch_add(1, Ordering::Release);
            } else if c.kind == "correction" {
                self.sound.stop_count();
            }
            if !self.settings.muted {
                match c.kind {
                    "count" | "correction" | "undo" if c.score > 0 => self.sound.count(c.score),
                    "floor" if c.views == 0 => self.sound.preview("floor"),
                    "floor" if c.score > 0 => self.sound.effect("floor"),
                    "hand" => self.sound.effect(&self.settings.hand),
                    "ceiling" => self.sound.effect("ceiling"),
                    _ => {}
                }
                if let Some(effect) = c.effect {
                    self.sound.effect(if effect == "groin" {
                        self.groin_effect()
                    } else {
                        effect
                    });
                }
            }
            self.log.push_front(c);
            self.log.truncate(150);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_clock_excludes_pauses_and_restores_playing_time_on_undo() {
        let mut clock = RoundClock::default();
        let event = |time, kind, score| Call {
            time,
            kind,
            score,
            views: 1,
            evidence: "",
            effect: None,
        };
        clock.apply(event(1000., "count", 1), false);
        clock.apply(event(2500., "pause", 1), true);
        assert_eq!(clock.elapsed(5000.), 1500.);
        clock.apply(event(5000., "resume", 1), false);
        clock.apply(event(7000., "floor", 1), false);
        assert_eq!(clock.elapsed(8000.), 0.);
        clock.apply(event(8000., "undo", 1), false);
        assert_eq!(clock.elapsed(9000.), 4500.);
        clock.apply(event(9000., "correction", 0), false);
        assert_eq!(clock.elapsed(9500.), 0.);
    }
}
