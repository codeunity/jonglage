//! A version 1 tracking log, H.264 composite and optional room audio share a clock.
//! Input events go to a dedicated writer. The encoder reads the newest
//! preview for each camera, so a slow video pipe cannot delay the referee.
use crate::{
    calibration::Lens,
    game::Call,
    identity,
    packets::{Observation, Stamp},
};
use ab_glyph::{Font, FontArc, ScaleFont, point};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use zip::{ZipWriter, write::SimpleFileOptions};
pub mod microphone;
use microphone::Mic;

const WIDTH: usize = 1280;
const HEIGHT: usize = 720;
const FPS: usize = 20;
const HEADER: usize = 64;
const GAP: usize = 8;
const LABEL: usize = 25;
const TICK: Duration = Duration::from_millis(1000 / FPS as u64);

#[derive(Clone)]
struct Image {
    width: usize,
    height: usize,
    data: Arc<Vec<u8>>,
    received: Instant,
}

#[derive(Clone, Default)]
struct Tile {
    name: String,
    image: Option<Image>,
    delay: Option<f64>,
}

#[derive(Default, Clone)]
struct Scene {
    tiles: BTreeMap<u32, Tile>,
    score: u32,
    call: Option<(Instant, Call)>,
    stop: Option<Instant>,
    error: Option<String>,
    mic: Mic,
    warning: Option<String>,
}

type Shared = Arc<Mutex<Scene>>;
type Outcome = Result<PathBuf, String>;
enum Event {
    Input(f64, u32, String, Observation, Option<Arc<Lens>>, f64),
    Call(f64, Call),
    Mode(f64, bool),
    Remove(u32),
}

pub struct Recording {
    scene: Shared,
    video: bool,
    tx: mpsc::SyncSender<Event>,
    worker: Option<JoinHandle<Outcome>>,
}

impl Recording {
    pub fn tracking(now: f64, team: bool, score: u32) -> Self {
        Self::tracking_in(identity::home().join("recordings"), now, team, score)
    }

    fn tracking_in(dir: PathBuf, now: f64, team: bool, score: u32) -> Self {
        let start = Instant::now();
        Self::spawn(score, false, move |shared, rx| {
            // This path starts from an observation, so even creating the
            // directory and reserving the file belong on the writer thread.
            let result = new_tracking_file(&dir, now).and_then(|(path, log)| {
                write_log(log, rx, start, now, team, score)?;
                Ok(path)
            });
            let mut state = shared.lock().unwrap();
            match result {
                // Report a saturated queue even if the remaining rows flushed.
                Ok(path) => state.error.clone().map_or(Ok(path), Err),
                Err(e) => {
                    let message = format!("Cannot save tracking in {}. {e}", dir.display());
                    state.error = Some(message.clone());
                    Err(message)
                }
            }
        })
    }

    pub fn start(now: f64, team: bool, score: u32, mic: Option<String>) -> Result<Self, String> {
        Self::start_in(identity::home().join("recordings"), now, team, score, mic)
    }

    fn start_in(
        dir: PathBuf,
        now: f64,
        team: bool,
        score: u32,
        mic: Option<String>,
    ) -> Result<Self, String> {
        let start = Instant::now();
        let base = dir.join(format!("jonglage-{:.0}", now));
        fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}. {e}", dir.display()))?;
        let log = File::create_new(base.with_extension("tracking.jsonl"))
            .map_err(|e| format!("Cannot create the tracking log in {}. {e}", dir.display()))?;
        Ok(Self::spawn(score, true, move |shared, rx| {
            let audio = mic.map(|name| {
                let state = shared.clone();
                let stem = base.clone();
                state.lock().unwrap().mic = Mic::Starting;
                thread::spawn(
                    move || match microphone::capture(&stem, &state, start, &name) {
                        Ok(track) => Some(track),
                        Err(error) => {
                            let mut scene = state.lock().unwrap();
                            scene.mic = Mic::Failed;
                            scene.warning = Some(format!("Recording without audio. {error}"));
                            None
                        }
                    },
                )
            });
            let video_state = shared.clone();
            let video = base.with_extension("mp4");
            let encoder = thread::spawn(move || {
                let result = encode(&video, &video_state, start);
                if let Err(e) = &result {
                    video_state.lock().unwrap().error =
                        Some(format!("Video failed. Tracking log still active. {e}"));
                }
                result
            });
            let log_result = write_log(log, rx, start, now, team, score);
            if let Err(e) = &log_result {
                shared.lock().unwrap().error = Some(format!("Tracking log failed. {e}"));
            }
            let video_result = encoder
                .join()
                .unwrap_or_else(|_| Err("Video worker stopped".into()));
            let track = audio.and_then(|worker| {
                worker.join().unwrap_or_else(|_| {
                    shared.lock().unwrap().warning =
                        Some("Microphone stopped unexpectedly.".into());
                    None
                })
            });
            let issue = shared
                .lock()
                .unwrap()
                .error
                .clone()
                .or_else(|| video_result.err());
            let save = || {
                if let Some(message) = issue {
                    return Err(message);
                }
                log_result.map_err(|e| e.to_string())?;
                let voiced = track
                    .as_ref()
                    .and_then(|track| match microphone::mux(&base, track) {
                        Ok(path) => Some(path),
                        Err(error) => {
                            shared.lock().unwrap().warning =
                                Some(format!("{error}. Raw audio retained beside the ZIP."));
                            None
                        }
                    });
                let path = pack(&base, voiced.as_deref()).map_err(|e| e.to_string())?;
                if voiced.is_some()
                    && let Some(track) = track
                {
                    let _ = fs::remove_file(track.path);
                    let _ = fs::remove_file(base.with_extension("mp4"));
                }
                Ok(path)
            };
            let path =
                save().map_err(|e| format!("{e} Available files kept in {}.", dir.display()))?;
            if let Some(warning) = shared.lock().unwrap().warning.take() {
                return Err(format!("{warning} Saved {}", path.display()));
            }
            Ok(path)
        }))
    }

    fn spawn(
        score: u32,
        video: bool,
        write: impl FnOnce(Shared, mpsc::Receiver<Event>) -> Outcome + Send + 'static,
    ) -> Self {
        let scene = Arc::new(Mutex::new(Scene {
            score,
            ..Scene::default()
        }));
        // At four cameras and 30 frames + 10 pose scans per second this
        // covers over ten seconds of disk stalls. No pixel payloads here.
        let (tx, rx) = mpsc::sync_channel(2048);
        let shared = scene.clone();
        Self {
            scene,
            video,
            tx,
            worker: Some(thread::spawn(move || write(shared, rx))),
        }
    }

    fn send(&self, event: Event) {
        if let Err(mpsc::TrySendError::Full(_)) = self.tx.try_send(event) {
            self.scene.lock().unwrap().error =
                Some("Disk too slow. The tracking log has gaps.".into());
        }
    }

    #[cfg(test)]
    pub fn observe(&self, now: f64, id: u32, name: &str, obs: &Observation) {
        self.observation(now, id, name, obs, None, now);
    }

    pub fn observation(
        &self,
        now: f64,
        id: u32,
        name: &str,
        obs: &Observation,
        lens: Option<Arc<Lens>>,
        received: f64,
    ) {
        if !matches!(obs, Observation::Frame { .. } | Observation::Pose { .. }) {
            return;
        }
        if self.video {
            let mut scene = self.scene.lock().unwrap();
            let tile = scene.tiles.entry(id).or_default();
            if tile.name != name {
                tile.name = name.to_owned();
            }
            if let Observation::Frame { stamp, .. } = obs {
                tile.delay = Some((now - stamp.captured_at).max(0.));
            }
        }
        self.send(Event::Input(
            now,
            id,
            name.to_owned(),
            obs.clone(),
            lens,
            received,
        ));
    }

    pub fn preview(&self, id: u32, width: usize, height: usize, data: Arc<Vec<u8>>) {
        if !self.video
            || width == 0
            || height == 0
            || width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(data.len())
        {
            return;
        }
        self.scene
            .lock()
            .unwrap()
            .tiles
            .entry(id)
            .or_default()
            .image = Some(Image {
            width,
            height,
            data,
            received: Instant::now(),
        });
    }

    pub fn remove(&self, id: u32) {
        if self.video {
            self.scene.lock().unwrap().tiles.remove(&id);
        }
        self.send(Event::Remove(id));
    }

    pub fn call(&self, now: f64, call: &Call) {
        if self.video {
            let mut scene = self.scene.lock().unwrap();
            scene.score = if is_end(call) { 0 } else { call.score };
            if call.kind != "ignored" {
                scene.call = Some((Instant::now(), *call));
            }
        }
        self.send(Event::Call(now, *call));
    }

    pub fn mode(&self, now: f64, team: bool) {
        self.send(Event::Mode(now, team));
    }

    pub fn error(&self) -> Option<String> {
        let scene = self.scene.lock().unwrap();
        scene.error.clone().or_else(|| scene.warning.clone())
    }

    pub fn microphone(&self) -> Mic {
        self.scene.lock().unwrap().mic
    }

    pub fn stop(mut self) -> JoinHandle<Outcome> {
        self.worker.take().unwrap()
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // Dropping the event sender drains the log. Only video has an encoder.
        if self.video {
            self.scene.lock().unwrap().stop = Some(Instant::now());
        }
    }
}

fn new_tracking_file(dir: &Path, now: f64) -> io::Result<(PathBuf, File)> {
    fs::create_dir_all(dir)?;
    let stem = format!("auto-{now:.0}");
    let mut path = dir.join(format!("{stem}.tracking.jsonl"));
    let mut next = 2;
    loop {
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                path = dir.join(format!("{stem}-{next}.tracking.jsonl"));
                next += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

fn is_end(call: &Call) -> bool {
    matches!(call.kind, "floor" | "hand" | "lost" | "reset" | "retrieved")
}

fn line(out: &mut impl Write, row: impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *out, &row)?;
    out.write_all(b"\n")
}

#[derive(Serialize)]
struct Input<'a, T> {
    at: f64,
    #[serde(rename = "receivedAt")]
    received_at: f64,
    #[serde(rename = "type")]
    kind: &'static str,
    camera: usize,
    time: f64,
    value: &'a T,
}

struct Camera {
    lens: Option<Arc<Lens>>,
    number: usize,
    geometry: (u16, u16, u64),
    reported: f64,
    pose: Option<f64>,
}
fn write_log(
    file: File,
    rx: mpsc::Receiver<Event>,
    start: Instant,
    now: f64,
    team: bool,
    score: u32,
) -> io::Result<()> {
    let mut out = BufWriter::with_capacity(256 * 1024, file);
    let mut cameras = BTreeMap::new();
    let mut next = 0;
    let mut last_flush = now;
    let mut last = now;
    let phase = if score == 0 { "waiting" } else { "live" };
    line(
        &mut out,
        json!({"type":"start","at":now,"version":1,"score":score,"team":team,"phase":phase,"source":"Jonglage desktop"}),
    )?;
    out.flush()?;
    for event in rx {
        let at = match &event {
            Event::Input(at, ..) | Event::Call(at, ..) | Event::Mode(at, ..) => *at,
            Event::Remove(_) => last,
        };
        last = last.max(at);
        match event {
            Event::Input(_, id, name, obs, lens, received_at) => {
                let stamp = match &obs {
                    Observation::Frame { stamp, .. } | Observation::Pose { stamp, .. } => stamp,
                    _ => continue,
                };
                let Stamp {
                    width,
                    height,
                    epoch,
                    captured_at: time,
                } = *stamp;
                let c = cameras.entry(id).or_insert_with(|| {
                    let number = next;
                    next += 1;
                    Camera {
                        lens: None,
                        number,
                        geometry: (0, 0, 0),
                        reported: f64::NEG_INFINITY,
                        pose: None,
                    }
                });
                let camera = c.number;
                if c.geometry != (width, height, epoch) || c.lens != lens {
                    c.lens = lens;
                    c.geometry = (width, height, epoch);
                    c.pose = None;
                    c.reported = f64::NEG_INFINITY;
                    line(
                        &mut out,
                        json!({"type":"camera","at":at,"camera":camera,"sourceOrder":id,"name":name,"width":width,"height":height,"epoch":epoch,"calibrationV1":c.lens.as_deref()}),
                    )?;
                }
                match obs {
                    Observation::Frame { result, stats, .. } => {
                        line(
                            &mut out,
                            Input {
                                at,
                                received_at,
                                kind: "ball",
                                camera,
                                time,
                                value: &result,
                            },
                        )?;
                        if let Some(stats) = stats
                            && at - c.reported >= 1000.
                        {
                            c.reported = at;
                            line(
                                &mut out,
                                json!({"type":"cameraStatus","at":at,"camera":camera,"time":at,"state":"live",
                                "frameAgeMs":(at-time).max(0.),"poseAgeMs":c.pose.map(|p|(at-p).max(0.)),
                                "fps":stats.fps,"poseFps":stats.pose_fps,"poseMs":stats.pose_ms,
                                "frameMs":stats.frame_ms, "sendAgeMs":stats.send_age_ms, "captureTimeAvailable":stats.capture_time_available}),
                            )?;
                        }
                    }
                    Observation::Pose { players, .. } => {
                        c.pose = Some(time);
                        line(
                            &mut out,
                            Input {
                                at,
                                received_at,
                                kind: "pose",
                                camera,
                                time,
                                value: &players,
                            },
                        )?;
                    }
                    _ => {}
                }
            }
            Event::Call(_, call) => {
                let mut row = json!(call);
                row["at"] = json!(at);
                row["type"] = json!("decision");
                line(&mut out, row)?;
                if is_end(&call) {
                    let manual = call.kind == "reset"
                        || (call.views == 0 && matches!(call.kind, "hand" | "floor"));
                    line(
                        &mut out,
                        json!({"type":"roundEnd","at":at,"time":call.time,"kind":call.kind,"score":call.score,"manual":manual}),
                    )?;
                    if call.kind == "reset" {
                        line(
                            &mut out,
                            json!({"type":"roundReset","at":at,"score":call.score,"source":"button"}),
                        )?;
                    }
                }
                let score = if is_end(&call) { 0 } else { call.score };
                line(
                    &mut out,
                    json!({"type":"score","at":at,"score":score,"phase":if score>0 {"live"} else {"waiting"}}),
                )?;
            }
            Event::Mode(_, team) => line(&mut out, json!({"type":"mode","at":at,"team":team}))?,
            Event::Remove(id) => {
                cameras.remove(&id);
            }
        }
        if at - last_flush >= 1000. {
            out.flush()?;
            last_flush = at;
        }
    }
    line(
        &mut out,
        json!({"type":"stop","at":last.max(now+start.elapsed().as_secs_f64()*1000.)}),
    )?;
    out.flush()?;
    out.get_ref().sync_all()
}

// Stage the archive beside the originals. Publish it only after the central
// directory has reached disk. On failure keep both independent files.
fn pack(base: &Path, voiced: Option<&Path>) -> io::Result<PathBuf> {
    let partial = base.with_extension("zip.part");
    let archive = base.with_extension("zip");
    let mut zip = ZipWriter::new(File::create_new(&partial)?);
    let movie = base.with_extension("mp4");
    let log = base.with_extension("tracking.jsonl");
    let sources = [
        (voiced.unwrap_or(&movie), movie.as_path()),
        (log.as_path(), log.as_path()),
    ];
    for (path, name) in sources {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        if size == 0 {
            return Err(io::Error::other("Empty recording file"));
        }
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(size >= u32::MAX as u64);
        zip.start_file(name.file_name().unwrap().to_string_lossy(), options)?;
        if io::copy(&mut file, &mut zip)? != size {
            return Err(io::Error::other("Incomplete recording archive"));
        }
    }
    zip.finish()?.sync_all()?;
    if archive.try_exists()? {
        return Err(io::Error::other(
            "A recording with that name already exists",
        ));
    }
    fs::rename(partial, &archive)?;
    for (path, _) in sources {
        let _ = fs::remove_file(path);
    }
    Ok(archive)
}

fn ffmpeg() -> Command {
    let mut cmd = Command::new("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn encode(path: &Path, scene: &Shared, start: Instant) -> Result<(), String> {
    let fonts = eframe::egui::FontDefinitions::default();
    let font =
        FontArc::try_from_vec(fonts.font_data["Hack"].font.to_vec()).map_err(|e| e.to_string())?;
    let mut child = ffmpeg()
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-n",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{WIDTH}x{HEIGHT}"),
            "-framerate",
            &FPS.to_string(),
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "20",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-g",
            &FPS.to_string(),
            "-movflags",
            "+frag_keyframe+empty_moov+default_base_moof",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot run FFmpeg. {e}"))?;
    let mut pipe = child.stdin.take().unwrap();
    let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
    let mut next = start;
    let written = loop {
        let frame = scene.lock().unwrap().clone();
        if next != start && frame.stop.is_some_and(|stop| next >= stop) {
            break Ok(());
        }
        if let Some(delay) = next.checked_duration_since(Instant::now()) {
            thread::sleep(delay);
            continue;
        }
        draw(&mut pixels, &font, &frame, next.duration_since(start));
        if let Err(e) = pipe.write_all(&pixels) {
            break Err(format!("FFmpeg stopped accepting frames. {e}"));
        }
        next += TICK;
    };
    drop(pipe);
    let status = child.wait().map_err(|e| e.to_string())?;
    written?;
    if !status.success() {
        return Err(format!(
            "FFmpeg failed ({status}). Check free disk space and the libx264 encoder."
        ));
    }
    Ok(())
}
fn text(
    pixels: &mut [u8],
    font: &FontArc,
    position: (usize, usize),
    size: f32,
    limit: usize,
    color: [u8; 3],
    s: &str,
) {
    let scaled = font.as_scaled(size);
    let mut x = position.0 as f32;
    let baseline = position.1 as f32 + scaled.ascent();
    for ch in s.chars() {
        let id = scaled.glyph_id(ch);
        let advance = scaled.h_advance(id);
        if x + advance > limit as f32 {
            break;
        }
        let glyph = id.with_scale_and_position(size, point(x, baseline));
        if let Some(outline) = scaled.outline_glyph(glyph) {
            let rect = outline.px_bounds();
            outline.draw(|u, v, alpha| {
                let x = (rect.min.x + u as f32) as usize;
                let y = (rect.min.y + v as f32) as usize;
                if x >= WIDTH || y >= HEIGHT {
                    return;
                }
                let i = 4 * (y * WIDTH + x);
                for (p, value) in pixels[i..i + 3].iter_mut().zip(color) {
                    *p = (*p as f32 * (1. - alpha) + value as f32 * alpha) as u8;
                }
            });
        }
        x += advance;
    }
}

fn draw(pixels: &mut [u8], font: &FontArc, scene: &Scene, elapsed: Duration) {
    const WHITE: [u8; 3] = [238, 242, 248];
    const ORANGE: [u8; 3] = [255, 133, 56];
    pixels.as_chunks_mut::<4>().0.fill([12, 17, 22, 255]);
    let seconds = elapsed.as_secs();
    let score = scene.score.to_string();
    text(pixels, font, (18, 8), 48., 310, ORANGE, &score);
    text(
        pixels,
        font,
        (32 + score.len() * 26, 17),
        30.,
        490,
        WHITE,
        "TOUCHES",
    );
    text(
        pixels,
        font,
        (600, 17),
        30.,
        800,
        WHITE,
        &format!("{:02}:{:02}", seconds / 60, seconds % 60),
    );
    if let Some((time, call)) = scene.call
        && time.elapsed() < Duration::from_secs(2)
    {
        let message = if is_end(&call) {
            format!("{}   SCORE {}", call.kind, call.score)
        } else {
            format!("{}   {}", call.kind, call.evidence)
        };
        text(
            pixels,
            font,
            (810, 18),
            26.,
            WIDTH - 12,
            ORANGE,
            &message.to_uppercase(),
        );
    }
    let views: Vec<_> = scene
        .tiles
        .values()
        .filter_map(|tile| {
            let image = tile.image.as_ref()?;
            (image.received.elapsed() < Duration::from_millis(1500)).then_some((tile, image))
        })
        .collect();
    if views.is_empty() {
        text(
            pixels,
            font,
            (460, 350),
            30.,
            WIDTH,
            WHITE,
            "Waiting for a camera",
        );
        return;
    }
    // Fit each row by the sum of its aspect ratios. Portrait and landscape
    // cameras can share the same row without cropping.
    let aspect = |views: &[(&Tile, &Image)]| {
        views
            .iter()
            .map(|(_, image)| image.width as f64 / image.height as f64)
            .sum::<f64>()
    };
    let rows = (((HEIGHT - HEADER) as f64 * aspect(&views) / WIDTH as f64)
        .sqrt()
        .round() as usize)
        .clamp(1, views.len());
    let row_height = (HEIGHT - HEADER) / rows;
    let mut first = 0;
    for row in 0..rows {
        let count = (views.len() - first).div_ceil(rows - row);
        let line = &views[first..first + count];
        first += count;
        let h = (row_height.saturating_sub(LABEL + GAP) as f64)
            .min(WIDTH.saturating_sub((count + 1) * GAP) as f64 / aspect(line));
        let y =
            HEADER + row * row_height + LABEL + (row_height.saturating_sub(LABEL + h as usize)) / 2;
        let mut x = WIDTH.saturating_sub((h * aspect(line)) as usize + (count - 1) * GAP) / 2;
        for &(tile, image) in line {
            let w = (h * image.width as f64 / image.height as f64) as usize;
            let name = if tile.name.is_empty() {
                "Camera"
            } else {
                tile.name.as_str()
            };
            let label = tile
                .delay
                .map_or_else(|| name.to_owned(), |ms| format!("{name}    {ms:.0} ms"));
            text(pixels, font, (x, y - LABEL), 20., x + w, WHITE, &label);
            for j in 0..h as usize {
                let source = j * image.height / h as usize * image.width;
                let dest = ((y + j) * WIDTH + x) * 4;
                let row = pixels[dest..dest + w * 4].as_chunks_mut::<4>().0;
                for (i, pixel) in row.iter_mut().enumerate() {
                    let k = (source + i * image.width / w) * 4;
                    pixel.copy_from_slice(&image.data[k..k + 4]);
                }
            }
            x += w + GAP;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::Ball;
    use std::{
        io::Read,
        time::{SystemTime, UNIX_EPOCH},
    };
    use zip::ZipArchive;

    pub(super) fn scratch(name: &str) -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("jonglage-{name}-{n}"));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn tracking_drains_replayable_rows_without_video_or_overwriting_a_take() {
        let root = scratch("tracking");
        let dir = root.join("recordings");
        let rec = Recording::tracking_in(dir.clone(), 1000., true, 4);
        let stamp = Stamp {
            width: 480,
            height: 270,
            captured_at: 1011.,
            epoch: 2,
        };
        rec.observe(
            1020.,
            8,
            "Stand",
            &Observation::Frame {
                stamp: stamp.clone(),
                result: Some(Ball {
                    x: 0.4,
                    y: 0.4,
                    r: 0.02,
                    confidence: 0.85,
                    hit: true,
                    hit_time: Some(1005.),
                }),
                stats: None,
            },
        );
        rec.observe(
            1030.,
            8,
            "Stand",
            &Observation::Pose {
                stamp,
                players: vec![],
            },
        );
        // Even a mistakenly forwarded preview must never be retained.
        let pixels = Arc::new(vec![100; 4]);
        rec.preview(8, 1, 1, pixels.clone());
        assert_eq!(Arc::strong_count(&pixels), 1);
        assert!(rec.scene.lock().unwrap().tiles.is_empty());
        rec.call(
            1040.,
            &Call {
                time: 1035.,
                kind: "floor",
                evidence: "Resting ball",
                views: 1,
                score: 4,
                effect: None,
            },
        );
        rec.mode(1045., false);
        let path = rec.stop().join().unwrap().unwrap();
        assert_eq!(path, dir.join("auto-1000.tracking.jsonl"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let data = fs::read_to_string(&path).unwrap();
        let rows: Vec<serde_json::Value> = data
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(
            rows.iter()
                .map(|r| r["type"].as_str().unwrap())
                .collect::<Vec<_>>(),
            [
                "start", "camera", "ball", "pose", "decision", "roundEnd", "score", "mode", "stop"
            ]
        );
        assert_eq!(rows[0]["version"], 1);
        assert_eq!(rows[0]["score"], 4);
        assert_eq!(rows[0]["team"], true);
        assert_eq!(rows[1]["name"], "Stand");
        assert_eq!(rows[1]["sourceOrder"], 8);
        assert_eq!(rows[2]["receivedAt"], 1020.);
        assert_eq!(rows[2]["time"], 1011.);
        assert_eq!(rows[2]["value"]["hitTime"], 1005.);
        assert_eq!(rows[5]["kind"], "floor");
        assert_eq!(rows[6]["score"], 0);
        assert!(rows[8]["at"].as_f64().unwrap() >= 1045.);
        crate::game::analyze(&path).unwrap();

        let other = Recording::tracking_in(dir.clone(), 1000., false, 0)
            .stop()
            .join()
            .unwrap()
            .unwrap();
        assert_ne!(other, path);
        assert_eq!(fs::read_to_string(&path).unwrap(), data);
        fs::remove_file(other).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn tracking_reports_a_worker_creation_error_both_live_and_on_stop() {
        let dir = scratch("tracking-error");
        let blocked = dir.join("recordings");
        fs::write(&blocked, b"preserve").unwrap();
        let rec = Recording::tracking_in(blocked.clone(), 1000., false, 0);
        let deadline = Instant::now() + Duration::from_secs(3);
        while rec.error().is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        let message = rec
            .error()
            .expect("worker should report the failed directory creation");
        assert_eq!(rec.stop().join().unwrap().unwrap_err(), message);
        assert_eq!(fs::read(&blocked).unwrap(), b"preserve");
        fs::remove_file(blocked).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn archive_failure_preserves_original_files() {
        let dir = scratch("recovery");
        let base = dir.join("session");
        let log = base.with_extension("tracking.jsonl");
        let movie = base.with_extension("mp4");
        let partial = base.with_extension("zip.part");
        fs::write(&log, b"saved log").unwrap();
        fs::write(&movie, b"saved movie").unwrap();
        fs::write(&partial, b"prior take").unwrap();
        assert!(pack(&base, None).is_err());
        assert_eq!(fs::read(&log).unwrap(), b"saved log");
        assert_eq!(fs::read(&movie).unwrap(), b"saved movie");
        assert_eq!(fs::read(&partial).unwrap(), b"prior take");
        for file in [log, movie, partial] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn video_and_replay_log_share_a_take() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let dir = scratch("movie");
        let rec = Recording::start_in(dir.clone(), 1000., false, 1, None).unwrap();
        let pixels = Arc::new(vec![100; 48 * 27 * 4]);
        for id in 8..12 {
            let name = format!("Camera {id}");
            let stamp = Stamp {
                width: 480,
                height: 270,
                captured_at: 1011.,
                epoch: 2,
            };
            let result = Some(Ball {
                x: 0.4,
                y: 0.4,
                r: 0.02,
                confidence: 0.85,
                hit: true,
                hit_time: Some(1005.),
            });
            rec.observe(
                1020.,
                id,
                &name,
                &Observation::Frame {
                    stamp: stamp.clone(),
                    result,
                    stats: None,
                },
            );
            rec.observe(
                1030.,
                id,
                &name,
                &Observation::Pose {
                    stamp,
                    players: vec![],
                },
            );
            rec.preview(id, 48, 27, pixels.clone());
        }
        let call = Call {
            time: 1035.,
            kind: "reset",
            evidence: "Manual reset",
            views: 0,
            score: 1,
            effect: None,
        };
        rec.call(1040., &call);
        rec.mode(1045., true);
        thread::sleep(Duration::from_millis(115));
        let path = rec.stop().join().unwrap().unwrap();
        let mut zip = ZipArchive::new(File::open(&path).unwrap()).unwrap();
        assert_eq!(zip.len(), 2);
        let mut text = String::new();
        zip.by_name("jonglage-1000.tracking.jsonl")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        let rows: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(rows[0]["version"], 1);
        assert_eq!(rows[1]["camera"], 0);
        assert_eq!(rows[2]["time"], 1011.);
        assert_eq!(rows[2]["at"], 1020.);
        assert_eq!(rows[2]["value"]["hitTime"], 1005.);
        assert_eq!(rows[3]["type"], "pose");
        assert_eq!(rows.iter().filter(|r| r["type"] == "camera").count(), 4);
        assert!(
            rows.iter()
                .any(|r| r["type"] == "roundEnd" && r["score"] == 1)
        );
        assert!(rows.iter().any(|r| r["type"] == "roundReset"));
        assert_eq!(rows.last().unwrap()["type"], "stop");
        let mut video = vec![];
        zip.by_name("jonglage-1000.mp4")
            .unwrap()
            .read_to_end(&mut video)
            .unwrap();
        assert_eq!(&video[4..8], b"ftyp");
        assert!(video.windows(4).any(|p| p == b"mdat"));
        drop(zip);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
