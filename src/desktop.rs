//! Native laptop dashboard. Observations go directly from the relay to
//! the referee. Camera, pose, JPEG, audio and recording use separate workers.
use crate::{
    capture::{self, Capture},
    game::{Call, Game},
    identity::{home, save},
    packets::{Command, Observation, Status},
    record::{
        Arrival, PreviewTiming, Recording, Start,
        microphone::{self, Mic},
    },
    relay::{self, NativeEvent},
    replay::Replay,
    site,
    sound::Sound,
};
use eframe::egui::{
    self, Align2, Color32 as Color, FontId, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::mpsc::Receiver;
mod dialogs;
mod live;
mod recording;
mod room;
mod sampling;
mod teaching;
#[cfg(test)]
mod tests;
pub(crate) mod theme;
mod view;
use live::{Action, Marker, Snapshot, Worker};
use theme::*;

const HAND: [(&str, &str); 3] = [
    ("hand-frechheit", "Frechheit"),
    ("hand", "Hand"),
    ("hand-short", "Hand · short"),
];
const GROIN: [(&str, &str); 5] = [
    ("random", "Random"),
    ("groin-omg", "Oh my God"),
    ("groin-aah", "Aah"),
    ("groin-oof", "Oof"),
    ("groin-ui", "Ui"),
];

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * 1000.
}

// egui subtracts the predicted frame interval from a repaint request.
// Without vsync, asking for 16 ms can therefore become a busy render loop.
pub(crate) fn animate(ctx: &egui::Context) {
    let predicted = ctx.input(|i| i.predicted_dt);
    ctx.request_repaint_after(Duration::from_secs_f32(predicted + 1. / 60.));
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    team: bool,
    auto_tracking: bool,
    record_voice: bool,
    microphone: String,
    muted: bool,
    speaker: String,
    hand: String,
    groin: String,
    video_device: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            team: true,
            auto_tracking: true,
            record_voice: true,
            microphone: String::new(),
            muted: false,
            speaker: String::new(),
            hand: HAND[0].0.into(),
            groin: "random".into(),
            video_device: String::new(),
        }
    }
}

fn read<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    fs::read(home().join(name))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

// Local, rotated and bounded. No raw image, pose, network address or credentials.
fn journal(call: &Call, team: bool, cameras: usize, now: f64) -> io::Result<()> {
    append_log(
        "decisions",
        &serde_json::json!({"at":now.round() as i64,"team":team,"cameras":cameras,"call":call}),
    )
}
pub(crate) fn append_log(name: &str, data: &serde_json::Value) -> io::Result<()> {
    let dir = home();
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{name}.jsonl"));
    if path.metadata().is_ok_and(|m| m.len() >= 2 * 1024 * 1024) {
        fs::rename(&path, dir.join(format!("{name}.previous.jsonl")))?;
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(f, "{data}")
}

#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    Room,
    Recording,
    Cameras,
    Pair,
    Audio,
    History,
    Replay,
    Teaching,
    Camera(u32),
    Help,
}

#[derive(Default)]
struct CameraInputs {
    names: Vec<String>,
    scan: Option<mpsc::Receiver<Result<Vec<String>, String>>>,
    start_when_ready: bool,
    error: Option<String>,
}

impl CameraInputs {
    // Enumerating DirectShow devices can take much longer than opening the
    // selected input. Discover them off the event loop, even on first start.
    fn refresh(&mut self, ctx: &egui::Context) {
        if self.scan.is_some() {
            return;
        }
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.scan = Some(rx);
        self.error = None;
        thread::spawn(move || {
            let _ = tx.send(capture::devices());
            ctx.request_repaint();
        });
    }

    fn poll_start(&mut self) -> Option<String> {
        let result = match self.scan.as_ref()?.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Camera search failed. Try Refresh.".into())
            }
            Ok(result) => result,
        };
        self.scan = None;
        let start = std::mem::take(&mut self.start_when_ready);
        self.names = match result {
            Ok(names) => names,
            Err(error) => {
                self.error = Some(error);
                vec![]
            }
        };
        if self.names.is_empty() && self.error.is_none() {
            self.error =
                Some("No webcam found. Connect a camera and select Refresh in Cameras.".into());
        }
        // A cancelled start may still populate the list, but must never
        // open a camera when the late scan completes.
        if start {
            self.names.first().cloned()
        } else {
            None
        }
    }
}

struct Feed {
    texture: egui::TextureHandle,
    mark: Marker,
    at: f64,
}

struct Dashboard {
    frame_times: VecDeque<f64>,
    last_sample: f64,
    adapter: String,
    setup: room::Setup,
    server: site::State,
    worker: Worker,
    board: Snapshot,
    settings: Settings,
    inputs: CameraInputs,
    speakers: crate::sound::SpeakerList,
    microphones: recording::Inputs,
    sound: Arc<Sound>,
    feeds: BTreeMap<u32, Feed>,
    replay: Replay,
    assets: Assets,
    dialog: Option<Dialog>,
    qr: Option<egui::TextureHandle>,
    message: Option<String>,
    quick: teaching::Quick,
    teaching_message: Option<Result<String, String>>,
    phone_error: Option<String>,
    fullscreen: bool,
    first_frame: bool,
}

impl Dashboard {
    fn new(
        ctx: &egui::Context,
        server: site::State,
        rx: Receiver<NativeEvent>,
        phone_error: Option<String>,
    ) -> Self {
        let settings: Settings = read("settings.json");
        let sound = Arc::new(Sound::new());
        if !settings.speaker.is_empty() {
            sound.select(&settings.speaker);
        }
        let worker = Worker::start(
            ctx.clone(),
            server.relay.clone(),
            rx,
            settings.clone(),
            sound.clone(),
        );
        let assets = Assets::new(ctx);
        server.enable_phone_requests();
        let mut replay = Replay::default();
        replay.set_forest(assets.forest.id());
        Self {
            frame_times: VecDeque::new(),
            last_sample: 0.,
            adapter: String::new(),
            setup: room::Setup::default(),
            server,
            worker,
            phone_error,
            sound,
            settings,
            board: Snapshot::default(),
            inputs: CameraInputs::default(),
            speakers: Default::default(),
            microphones: Default::default(),
            feeds: BTreeMap::new(),
            replay,
            assets,
            dialog: None,
            qr: None,
            message: None,
            quick: teaching::Quick::new(home().join("learning")),
            teaching_message: None,
            fullscreen: true,
            first_frame: true,
        }
    }

    fn receive(&mut self, ctx: &egui::Context, now: f64) {
        // Measure UI cadence independently of inference and GPU timings.
        // No camera identifiers, frames or joints enter the health log.
        self.frame_times.push_back(now);
        while self.frame_times.len() > 600
            || self.frame_times.front().is_some_and(|t| now - t > 5000.)
        {
            self.frame_times.pop_front();
        }
        let report = if now - self.last_sample >= 2500. && self.frame_times.len() > 2 {
            self.last_sample = now;
            let mut deltas: Vec<_> = self
                .frame_times
                .iter()
                .skip(1)
                .zip(&self.frame_times)
                .map(|(b, a)| b - a)
                .collect();
            let p95 = (deltas.len() * 95).div_ceil(100) - 1;
            let interval = *deltas.select_nth_unstable_by(p95, f64::total_cmp).1;
            let fps = deltas.len() as f64 * 1000. / (now - self.frame_times[0]).max(1.);
            Some(
                serde_json::json!({"at":now as u64,"adapter":self.adapter,"updateFps":fps.round(),
                "uiP95Ms":(interval*10.).round()/10., "reviewing":self.dialog==Some(Dialog::Replay),"room":self.replay.health(now)}),
            )
        } else {
            None
        };
        if let Some(name) = self.inputs.poll_start() {
            self.start_laptop(&name);
        }
        let mut stopped = None;
        let (board, images, packets) = {
            let mut s = self.worker.live.lock().unwrap();
            if report.is_some() {
                s.display = report;
            }
            s.finish_save();
            if let Some(message) = s.message.take() {
                self.message = Some(message);
            }
            if let Some(err) = s.capture.as_ref().and_then(Capture::error) {
                stopped = s.camera(None);
                self.inputs.error = Some(err);
            }
            s.snapshot(now)
        };
        drop(stopped);
        self.board = board;
        for err in self.worker.errors.try_iter() {
            self.message = Some(err);
        }
        self.feeds
            .retain(|id, _| self.board.cameras.contains_key(id));
        // JPEG previews and the DirectShow RGBA stream are opaque. Skip
        // conversion and GPU uploads entirely while the replay covers them.
        if self.dialog != Some(Dialog::Replay) {
            for (id, p) in images {
                let image = egui::ColorImage::from_rgba_premultiplied(p.size, &p.rgba);
                if let Some(feed) = self.feeds.get_mut(&id) {
                    feed.texture.set(image, egui::TextureOptions::LINEAR);
                    feed.mark = p.mark;
                    feed.at = now;
                } else {
                    let texture = ctx.load_texture(
                        format!("preview-{id}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.feeds.insert(
                        id,
                        Feed {
                            texture,
                            mark: p.mark,
                            at: now,
                        },
                    );
                }
            }
        }
        for (id, name, obs, lens, at) in packets {
            self.replay.input(id, &name, &obs, lens, at);
        }
        self.poll_setup();
    }
    fn toggle_laptop(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.inputs.start_when_ready) {
            return;
        }
        let mut live = self.worker.live.lock().unwrap();
        if live.capture.is_some() {
            let previous = live.camera(None);
            drop(live);
            drop(previous);
            self.feeds.remove(&0);
            return;
        }
        drop(live);
        self.inputs.error = None;
        if self.settings.video_device.is_empty() {
            self.inputs.start_when_ready = true;
            self.inputs.refresh(ctx);
        } else {
            self.start_laptop(&self.settings.video_device.clone());
        }
    }
    fn start_laptop(&mut self, name: &str) {
        let epoch = self.worker.live.lock().unwrap().epoch.clone();
        epoch.fetch_add(1, Ordering::Release);
        match Capture::start(name, epoch) {
            Ok(cap) => {
                self.worker.live.lock().unwrap().camera(Some(cap));
            }
            Err(e) => self.inputs.error = Some(e),
        }
    }
    fn toggle_record(&mut self, ctx: &egui::Context) {
        if self.board.recording.is_some() {
            self.worker.live.lock().unwrap().stop_recording();
        } else if !self.board.saving && !self.board.cameras.is_empty() {
            self.microphones.refresh(ctx);
            self.dialog = Some(Dialog::Recording);
        }
    }

    fn act(&self, a: Action, now: f64) {
        self.worker.live.lock().unwrap().action(a, now);
    }
    fn set_fullscreen(&mut self, ctx: &egui::Context, enabled: bool) {
        self.fullscreen = enabled;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(enabled));
        if !enabled {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        ctx.request_repaint();
    }
    fn shortcuts(&mut self, ctx: &egui::Context, now: f64) {
        use egui::Key;
        let toggle = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: Key::F11,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            })
        });
        if toggle
            || (self.dialog.is_none()
                && self.fullscreen
                && ctx.input(|i| i.key_pressed(Key::Escape)))
        {
            self.set_fullscreen(ctx, !self.fullscreen);
        }
        if self.dialog.is_some() || ctx.wants_keyboard_input() {
            return;
        }
        let key = |key| ctx.input(|i| i.modifiers.is_none() && i.key_pressed(key));
        if key(Key::M) {
            self.settings.muted = !self.settings.muted;
        }
        if key(Key::Plus)
            || key(Key::Equals)
            || ctx.input(|i| i.modifiers.shift && i.key_pressed(Key::Plus))
        {
            self.act(Action::Adjust(1), now);
        }
        if key(Key::Minus) && self.board.score > 0 {
            self.act(Action::Adjust(-1), now);
        }
        for (k, reason) in [(Key::R, "reset"), (Key::H, "hand"), (Key::F, "floor")] {
            if key(k) {
                self.act(Action::Reset(reason), now);
            }
        }
        if key(Key::Space) {
            self.act(Action::Pause, now);
        }
    }
    fn render(&mut self, ctx: &egui::Context) {
        let now = now_ms();
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        }
        // Request fullscreen again only if the host overrode the initial
        // window state. A redundant resize stalls the first visible frame.
        if let Some(full) = ctx.input(|i| i.viewport().fullscreen) {
            self.fullscreen = full;
            if self.first_frame && !full {
                self.set_fullscreen(ctx, true);
            }
            self.first_frame = false;
        }
        let old = self.settings.clone();
        if let Some(path) = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.as_ref())
                .find(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|s| s.ends_with(".zip") || s.ends_with(".tracking.jsonl"))
                })
                .cloned()
        }) {
            self.replay.open_recording(path);
            self.dialog = Some(Dialog::Replay);
        }
        self.receive(ctx, now);
        self.shortcuts(ctx, now);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                if self.dialog != Some(Dialog::Replay) {
                    self.page(ui, now);
                }
            });
        self.dialogs(ctx, now);
        if self.dialog != Some(Dialog::Room) && self.setup.hd {
            self.setup_mode(false);
        }
        if old != self.settings {
            if self.settings.muted && !old.muted {
                self.sound.stop();
            }
            if self.settings.speaker != old.speaker {
                self.sound.select(&self.settings.speaker);
            }
            self.worker
                .live
                .lock()
                .unwrap()
                .configure(&self.settings, now);
            if let Err(e) = save(&home().join("settings.json"), &self.settings) {
                self.message = Some(format!("Unable to save settings. {e}"));
            }
        }
        if self.board.cameras.is_empty() || self.dialog == Some(Dialog::Replay) {
            ctx.request_repaint_after(Duration::from_millis(140));
        } else {
            animate(ctx);
        }
    }
}

impl eframe::App for Dashboard {
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            self.replay.release_gl(gl);
        }
    }
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render(ctx);
    }
}

fn initial_viewport() -> egui::ViewportBuilder {
    // egui-winit applies inner_size again after creating the window. An
    // explicit windowed size here would shrink a fullscreen window on Windows.
    egui::ViewportBuilder::default()
        .with_fullscreen(true)
        .with_min_inner_size([880., 590.])
}

pub fn run(
    server: site::State,
    rx: Receiver<NativeEvent>,
    error: Option<String>,
) -> crate::Result<()> {
    let mut viewport = initial_viewport();
    if let Some(icon) = theme::window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        // Avoid blocking the input thread in Windows fullscreen SwapBuffers.
        // The dashboard and playback timers set their own repaint cadence.
        vsync: !cfg!(windows),
        ..Default::default()
    };
    eframe::run_native(
        "Jonglage",
        options,
        Box::new(move |cc| {
            let mut app = Dashboard::new(&cc.egui_ctx, server, rx, error);
            if let Some(gl) = cc.gl.as_deref() {
                app.adapter = gpu_name(gl);
                app.replay.initialize_gl(gl);
            }
            Ok(Box::new(app))
        }),
    )?;
    Ok(())
}

fn gpu_name(gl: &eframe::glow::Context) -> String {
    use eframe::glow::{self, HasContext};
    // SAFETY: called only from the app creator on the current GL thread.
    unsafe { gl.get_parameter_string(glow::RENDERER) }
}

/// Exercise the actual installed executable's driver selection without
/// acquiring devices, opening sockets or writing a settings file.
pub fn gpu_info() -> crate::Result<()> {
    struct Probe;
    impl eframe::App for Probe {
        fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_visible(false)
            .with_inner_size([64., 64.]),
        ..Default::default()
    };
    eframe::run_native(
        "Jonglage",
        options,
        Box::new(|cc| {
            let gl = cc.gl.as_deref().ok_or("Missing OpenGL context")?;
            println!("{}", gpu_name(gl));
            Ok(Box::new(Probe))
        }),
    )?;
    Ok(())
}
