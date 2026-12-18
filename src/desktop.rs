//! Native laptop dashboard. Observations go directly from the relay to
//! the referee. Camera, pose, JPEG, audio and recording use separate workers.
use crate::{
    capture::{self, Capture},
    game::{Call, Game},
    identity::{home, save},
    packets::{Command, Observation, Status},
    record::Recording,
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
fn append_log(name: &str, data: &serde_json::Value) -> io::Result<()> {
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
    Cameras,
    Pair,
    Audio,
    History,
    Replay,
    Camera(u32),
    Help,
    Device,
}

struct Feed {
    texture: egui::TextureHandle,
    mark: Marker,
    at: f64,
}

struct Dashboard {
    server: site::State,
    worker: Worker,
    board: Snapshot,
    settings: Settings,
    devices: Vec<String>,
    speakers: crate::sound::SpeakerList,
    sound: Arc<Sound>,
    feeds: BTreeMap<u32, Feed>,
    replay: Replay,
    assets: Assets,
    dialog: Option<Dialog>,
    qr: Option<egui::TextureHandle>,
    message: Option<String>,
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
        let mut replay = Replay::default();
        replay.set_forest(assets.forest.id());
        Self {
            server,
            worker,
            phone_error,
            sound,
            settings,
            board: Snapshot::default(),
            devices: vec![],
            speakers: Default::default(),
            feeds: BTreeMap::new(),
            replay,
            assets,
            dialog: None,
            qr: None,
            message: None,
            fullscreen: true,
            first_frame: true,
        }
    }

    fn receive(&mut self, ctx: &egui::Context, now: f64) {
        let mut stopped = None;
        let (board, images, packets) = {
            let mut s = self.worker.live.lock().unwrap();
            s.finish_save();
            if let Some(message) = s.message.take() {
                self.message = Some(message);
            }
            if let Some(err) = s.capture.as_ref().and_then(Capture::error) {
                stopped = s.camera(None);
                self.message = Some(err);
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
        for (id, name, obs) in packets {
            self.replay.observe(id, &name, &obs);
        }
    }
    fn toggle_laptop(&mut self) {
        let epoch = {
            let mut s = self.worker.live.lock().unwrap();
            if s.capture.is_some() {
                let previous = s.camera(None);
                drop(s);
                drop(previous);
                self.feeds.remove(&0);
                return;
            }
            s.epoch.clone()
        };
        epoch.fetch_add(1, Ordering::Release);
        let name = if self.settings.video_device.is_empty() {
            match capture::devices() {
                Ok(names) => names.into_iter().next().unwrap_or_default(),
                Err(e) => {
                    self.message = Some(e);
                    return;
                }
            }
        } else {
            self.settings.video_device.clone()
        };
        if name.is_empty() {
            self.message = Some(
                "No Windows video device found. Check FFmpeg and the camera connection.".into(),
            );
            return;
        }
        match Capture::start(&name, epoch) {
            Ok(cap) => {
                self.worker.live.lock().unwrap().camera(Some(cap));
            }
            Err(e) => self.message = Some(e),
        }
    }
    fn toggle_record(&mut self, now: f64) {
        if self.board.recording.is_some() {
            self.worker.live.lock().unwrap().stop_recording();
        } else if !self.board.saving && !self.board.cameras.is_empty() {
            match Recording::start(now, self.settings.team, self.board.score) {
                Ok(rec) => self.worker.live.lock().unwrap().start_recording(rec, now),
                Err(err) => self.message = Some(err),
            }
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
                app.replay.initialize_gl(gl);
            }
            Ok(Box::new(app))
        }),
    )?;
    Ok(())
}
