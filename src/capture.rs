//! DirectShow capture for the laptop. FFmpeg only acquires and converts
//! pixels. Ball detection and pose inference run in separate Rust threads.
use crate::packets::{Ball, Observation, Player, Point, Stamp, Stats, Status};
use jonglage_pose::Pose;
use std::{
    collections::VecDeque,
    io::Read,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tracker::NativeDetector;
mod outfit;

pub const WIDTH: usize = 480;
pub const HEIGHT: usize = 270;
const FRAME_BYTES: usize = WIDTH * HEIGHT * 4;
const MAX_PENDING: usize = 12;

fn ffmpeg() -> Command {
    let mut cmd = Command::new("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Don't open a console window over the scoreboard.
        cmd.creation_flags(0x0800_0000);
    }
    cmd.args(["-hide_banner", "-nostdin"]).stdin(Stdio::null());
    cmd
}

fn device_names(listing: &str) -> Vec<String> {
    listing
        .lines()
        .filter_map(|line| {
            let start = line.find('"')?;
            let name = line[start + 1..].strip_suffix("\" (video)")?;
            (!name.is_empty()).then(|| name.to_owned())
        })
        .collect()
}

pub fn devices() -> Result<Vec<String>, String> {
    // Listing the DirectShow graph doesn't open a capture stream. The dummy
    // input deliberately exits with an error after printing the list.
    let output = ffmpeg()
        .args(["-list_devices", "true", "-f", "dshow", "-i", "dummy"])
        .output()
        .map_err(|e| format!("Cannot list cameras. Install FFmpeg on PATH. {e}"))?;
    let listing = String::from_utf8_lossy(&output.stderr);
    if listing.contains("Unknown input format") {
        return Err("Laptop capture requires a Windows FFmpeg build with DirectShow.".to_string());
    }
    Ok(device_names(&listing))
}

type Pixels = Arc<Vec<u8>>;

/// An optional reference to the exact input of an observation. A preview
/// fetched later can already show a different frame.
pub struct DetectorImage {
    pub sequence: u64,
    pub pixels: Pixels,
}

type Event = (Observation, f64, Option<DetectorImage>);

struct Frame {
    stamp: Stamp,
    captured: Instant,
    pixels: Pixels,
}

#[derive(Default)]
struct State {
    wake: Option<Arc<tokio::sync::Notify>>,
    events: VecDeque<Event>,
    sampling_since: Option<Instant>,
    sequence: u64,
    preview: Option<Frame>,
    error: Option<String>,
    pose_ms: f64,
    pose_fps: f64,
}

impl State {
    fn push(&mut self, data: Observation) {
        if self.events.len() >= MAX_PENDING {
            self.events.pop_front();
        }
        let image = match (&data, self.sampling_since, &self.preview) {
            (Observation::Frame { stamp, .. }, Some(since), Some(frame))
                if frame.captured >= since && frame.stamp.captured_at == stamp.captured_at =>
            {
                self.sequence += 1;
                Some(DetectorImage {
                    sequence: self.sequence,
                    pixels: frame.pixels.clone(),
                })
            }
            _ => None,
        };
        self.events.push_back((data, now_ms(), image));
        if let Some(wake) = &self.wake {
            wake.notify_one();
        }
    }

    fn sampling(&mut self, enabled: bool) {
        self.sampling_since = enabled.then(Instant::now);
        for (_, _, image) in &mut self.events {
            *image = None;
        }
    }

    fn next(&mut self, epoch: u64, now: f64) -> Option<Event> {
        while let Some(event) = self.events.pop_front() {
            let (stamp, deadline) = match &event.0 {
                Observation::Frame { stamp, .. } => (stamp, 500.),
                Observation::Pose { stamp, .. } => (stamp, 800.),
                _ => return Some(event),
            };
            if stamp.epoch == epoch && (-180.0..=deadline).contains(&(now - stamp.captured_at)) {
                return Some(event);
            }
        }
        None
    }
}

type Shared = Arc<Mutex<State>>;

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * 1000.
}

pub struct Capture {
    pub device: String,
    pub setup: bool,
    child: Child,
    state: Shared,
    epoch: Arc<AtomicU64>,
}

impl Capture {
    pub fn start(name: &str, epoch: Arc<AtomicU64>) -> Result<Self, String> {
        Self::start_mode(name, epoch, false)
    }

    pub fn start_mode(name: &str, epoch: Arc<AtomicU64>, setup: bool) -> Result<Self, String> {
        if name.trim().is_empty() {
            return Err("Choose a laptop camera first.".to_owned());
        }
        let mut cmd = ffmpeg();
        cmd.args([
            "-loglevel",
            "error",
            "-f",
            "dshow",
            "-rtbufsize",
            "8M",
            "-framerate",
            "30",
            "-i",
        ])
        .arg(format!("video={name}"));
        let mut cap = Self::spawn_mode(cmd, epoch, setup)?;
        cap.device = name.to_owned();
        Ok(cap)
    }

    #[cfg(test)]
    fn spawn(cmd: Command, epoch: Arc<AtomicU64>) -> Result<Self, String> {
        Self::spawn_mode(cmd, epoch, false)
    }
    fn spawn_mode(mut cmd: Command, epoch: Arc<AtomicU64>, setup: bool) -> Result<Self, String> {
        // Keep the sensor aspect ratio. Avoid software frame duplication,
        // which corrupts the timing of reversals on a slow camera.
        let (w, h) = if setup { (1280, 720) } else { (WIDTH, HEIGHT) };
        let filter = format!(
            "scale={w}:{h}:force_original_aspect_ratio=decrease:flags=fast_bilinear,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"
        );
        let mut child = cmd
            .args([
                "-an",
                "-vf",
                &filter,
                "-fps_mode",
                "passthrough",
                "-threads",
                "1",
                "-pix_fmt",
                "rgba",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Cannot start camera capture. Install FFmpeg on PATH. {e}"))?;
        let stdout = child.stdout.take().unwrap();
        let state = Shared::default();
        state.lock().unwrap().push(Observation::PoseStatus {
            state: Status::Loading,
            detail: String::new(),
        });
        // Zero capacity is intentional. Inference takes the next fresh
        // frame when ready and can never hold up the ball detector.
        let (tx, rx) = mpsc::sync_channel(0);
        let pose_state = state.clone();
        let pose_epoch = epoch.clone();
        thread::spawn(move || {
            if let Err(detail) = pose_loop(rx, &pose_state, &pose_epoch) {
                pose_state.lock().unwrap().push(Observation::PoseStatus {
                    state: Status::Error,
                    detail,
                });
            }
        });
        let reader = state.clone();
        let current = epoch.clone();
        thread::spawn(move || {
            if setup {
                // Same DirectShow input and framing, larger output only while
                // setting up. Keep full-size pixels off the gameplay path.
                read_setup(stdout, &reader, &current);
            } else {
                read_frames(stdout, tx, &reader, &current);
            }
            reader.lock().unwrap().error = Some(
                "Laptop camera stopped. Check Windows camera access and close other apps using it."
                    .to_owned(),
            );
        });
        Ok(Self {
            device: String::new(),
            setup,
            child,
            state,
            epoch,
        })
    }

    pub fn wake_on_input(&self, wake: Arc<tokio::sync::Notify>) {
        self.state.lock().unwrap().wake = Some(wake.clone());
        wake.notify_one();
    }

    pub fn sampling(&self, enabled: bool) {
        self.state.lock().unwrap().sampling(enabled && !self.setup);
    }

    pub fn try_recv(&self) -> Option<Event> {
        self.state
            .lock()
            .unwrap()
            .next(self.epoch.load(Ordering::Acquire), now_ms())
    }

    pub fn preview(&self) -> Option<(Stamp, Arc<Vec<u8>>)> {
        let frame = self.state.lock().unwrap().preview.take()?;
        (frame.stamp.epoch == self.epoch.load(Ordering::Acquire))
            .then_some((frame.stamp, frame.pixels))
    }

    pub fn error(&self) -> Option<String> {
        self.state.lock().unwrap().error.clone()
    }
}

fn read_setup(mut input: impl Read, state: &Shared, epoch: &AtomicU64) {
    loop {
        let mut pixels = vec![0; 1280 * 720 * 4];
        if input.read_exact(&mut pixels).is_err() {
            break;
        }
        let frame = Frame {
            stamp: Stamp {
                width: 1280,
                height: 720,
                captured_at: now_ms(),
                epoch: epoch.load(Ordering::Acquire),
            },
            captured: Instant::now(),
            pixels: Arc::new(pixels),
        };
        let mut s = state.lock().unwrap();
        s.preview = Some(frame);
        if let Some(wake) = &s.wake {
            wake.notify_one();
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // Closing the child releases a blocked read. Its sender then closes
        // and wakes the inference worker without blocking the UI on inference.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[derive(Default)]
struct Rate {
    captures: VecDeque<Instant>,
}

impl Rate {
    fn sample(&mut self, now: Instant) -> f64 {
        // Raw pipe deliveries often arrive in pairs. Averaging inverse
        // frame intervals overstates the camera rate during those bursts.
        self.captures.push_back(now);
        while now.duration_since(self.captures[0]) > Duration::from_secs(1) {
            self.captures.pop_front();
        }
        let span = now.duration_since(self.captures[0]).as_secs_f64();
        if span < 0.2 {
            0.
        } else {
            (self.captures.len() - 1) as f64 / span
        }
    }
}

fn read_frames(
    mut input: impl Read,
    tx: mpsc::SyncSender<Frame>,
    state: &Shared,
    epoch: &AtomicU64,
) {
    // Laptop exposure reads the office ball at 191°, same as cameras.js.
    let mut detector = NativeDetector::new(WIDTH, HEIGHT, 191.);
    let mut previous = epoch.load(Ordering::Acquire);
    let mut rate = Rate::default();
    let mut last_pose = None;
    // Keep room for the previous preview and an in-flight pose. The
    // recorder can hold on to either indefinitely, so never overwrite a
    // shared frame or wait on it before taking a new observation.
    let mut buffers: [Pixels; 3] = std::array::from_fn(|_| Arc::default());
    loop {
        let mut extra = None;
        let slot = buffers
            .iter_mut()
            .find(|buffer| Arc::strong_count(buffer) == 1)
            .unwrap_or_else(|| extra.insert(Arc::default()));
        let pixels = Arc::make_mut(slot);
        pixels.resize(FRAME_BYTES, 0);
        if input.read_exact(pixels).is_err() {
            return;
        }
        let start = Instant::now();
        let stamp = Stamp {
            width: WIDTH as u16,
            height: HEIGHT as u16,
            captured_at: now_ms(),
            epoch: epoch.load(Ordering::Acquire),
        };
        if stamp.epoch != previous {
            detector.reset_motion();
            previous = stamp.epoch;
            last_pose = None;
        }
        let result = detector.update(pixels, stamp.captured_at).map(|p| Ball {
            x: p.x,
            y: p.y,
            r: p.r,
            confidence: p.confidence,
            hit: p.hit_time.is_some(),
            hit_time: p.hit_time,
        });
        let pixels = slot.clone();
        if last_pose.is_none_or(|last| start.duration_since(last) >= Duration::from_millis(80))
            && tx
                .try_send(Frame {
                    stamp: stamp.clone(),
                    captured: start,
                    pixels: pixels.clone(),
                })
                .is_ok()
        {
            last_pose = Some(start);
        }
        let mut state = state.lock().unwrap();
        let stats = Some(Stats {
            wasm: false,
            frame_ms: start.elapsed().as_secs_f64() * 1000.,
            readback_ms: None,
            pose_ms: state.pose_ms,
            fps: rate.sample(start),
            pose_fps: state.pose_fps,
            send_age_ms: None,
            capture_time_available: None,
        });
        state.preview = Some(Frame {
            stamp: stamp.clone(),
            captured: start,
            pixels,
        });
        state.push(Observation::Frame {
            stamp,
            result,
            stats,
        });
    }
}

fn pose_loop(rx: mpsc::Receiver<Frame>, state: &Shared, epoch: &AtomicU64) -> Result<(), String> {
    let mut pose = Pose::new()?;
    let mut outfits = outfit::Outfits::default();
    state.lock().unwrap().push(Observation::PoseStatus {
        state: Status::Ready,
        detail: String::new(),
    });
    let mut rate = Rate::default();
    while let Ok(Frame {
        stamp,
        captured,
        pixels,
    }) = rx.recv()
    {
        if stamp.epoch != epoch.load(Ordering::Acquire) {
            continue;
        }
        // A round reset invalidates scoring observations in flight, but
        // the same people stay visible. A new camera gets its own Pose.
        let started = Instant::now();
        let people = pose.detect_at(&pixels, WIDTH, HEIGHT, captured)?;
        if stamp.epoch != epoch.load(Ordering::Acquire) {
            continue;
        }
        let players = people
            .into_iter()
            .map(|p| Player {
                id: p.id,
                shirt: p.shirt,
                appearance: outfits.observe(&p, &pixels, captured),
                landmarks: p
                    .landmarks
                    .into_iter()
                    .map(|[x, y, visibility, z]| Point {
                        x,
                        y,
                        visibility,
                        z: Some(z),
                    })
                    .collect(),
            })
            .collect();
        let mut state = state.lock().unwrap();
        state.pose_ms = started.elapsed().as_secs_f64() * 1000.;
        state.pose_fps = rate.sample(captured);
        state.push(Observation::Pose { stamp, players });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn fps_counts_deliveries_without_overweighting_short_intervals() {
        let mut rate = Rate::default();
        let start = Instant::now();
        for i in 0..30 {
            // Alternating 8 ms and 59 ms gaps average to 30 FPS.
            let us = i * 1_000_000 / 30 + if i % 2 == 0 { 0 } else { 25_000 };
            rate.sample(start + Duration::from_micros(us));
        }
        assert_eq!(rate.sample(start + Duration::from_secs(1)), 30.);
        assert_eq!(rate.sample(start + Duration::from_secs(3)), 0.);
    }

    #[test]
    fn a_slow_recorder_can_hold_more_images_than_the_camera_pool() {
        struct Video {
            state: Shared,
            held: Vec<Pixels>,
            next: u8,
        }
        impl Read for Video {
            fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
                if self.next > 8 {
                    return Ok(0);
                }
                if self.next > 1 {
                    let frame = self.state.lock().unwrap().preview.take().unwrap();
                    if self.next <= 5 {
                        self.held.push(frame.pixels);
                    }
                }
                output.fill(self.next);
                self.next += 1;
                Ok(output.len())
            }
        }
        let state = Shared::default();
        let mut video = Video {
            state: state.clone(),
            held: Vec::new(),
            next: 1,
        };
        let (tx, _rx) = mpsc::sync_channel(0);
        read_frames(&mut video, tx, &state, &AtomicU64::new(1));
        assert_eq!(video.held.len(), 4);
        for (i, pixels) in video.held.iter().enumerate() {
            assert!(pixels.iter().all(|&p| p == (i + 1) as u8));
        }
        assert_eq!(state.lock().unwrap().preview.take().unwrap().pixels[0], 8);
    }

    #[test]
    fn laptop_uses_the_same_age_windows_as_remote_cameras() {
        let mut state = State::default();
        for captured_at in [1200., 199., 450.] {
            state.push(Observation::Pose {
                stamp: Stamp {
                    width: WIDTH as u16,
                    height: HEIGHT as u16,
                    captured_at,
                    epoch: 1,
                },
                players: vec![],
            });
        }
        let Some((Observation::Pose { stamp, .. }, _, None)) = state.next(1, 1000.) else {
            panic!("camera dropped the delayed pose")
        };
        assert_eq!(stamp.captured_at, 450.);
    }

    #[test]
    fn only_directshow_video_devices_are_listed() {
        let listing = r#"[dshow @ ???] "Webcam" (video)
[dshow @ ???]   Alternative name "@device_pnp_123"
[dshow @ ???] "Microphone" (audio)
[dshow @ ???] "Kamera 2" (video)
Error opening input file dummy."#;
        assert_eq!(device_names(listing), ["Webcam", "Kamera 2"]);
    }

    #[test]
    fn sampling_is_off_by_default_and_pairs_pixels_with_the_exact_detector_event() {
        let state = Shared::default();
        let epoch = AtomicU64::new(1);
        let feed = |color| {
            let (tx, _rx) = mpsc::sync_channel(0);
            read_frames(Cursor::new(vec![color; FRAME_BYTES]), tx, &state, &epoch);
        };
        feed(3);
        state.lock().unwrap().sampling(true);
        feed(5);
        feed(7);
        {
            let mut s = state.lock().unwrap();
            assert_eq!(s.preview.take().unwrap().pixels[0], 7);
            assert!(s.events.pop_front().unwrap().2.is_none());
            let image = s.events.pop_front().unwrap().2.unwrap();
            assert_eq!(image.sequence, 1);
            assert!(image.pixels.iter().all(|&x| x == 5));
            // Stopping clears references even for queued observations.
            s.sampling(false);
            assert!(s.events.pop_front().unwrap().2.is_none());
        }
        feed(9);
        assert!(
            state
                .lock()
                .unwrap()
                .events
                .pop_front()
                .unwrap()
                .2
                .is_none()
        );
    }

    #[test]
    fn stalled_pose_and_preview_cannot_accumulate_frames() {
        let state = Shared::default();
        let epoch = AtomicU64::new(7);
        let (tx, rx) = mpsc::sync_channel(0);
        let mut frames = vec![0; FRAME_BYTES * (MAX_PENDING + 4) + 32];
        frames[FRAME_BYTES * (MAX_PENDING + 3)] = 77;
        read_frames(Cursor::new(frames), tx, &state, &epoch);
        assert!(rx.try_recv().is_err());
        let mut state = state.lock().unwrap();
        assert_eq!(state.events.len(), MAX_PENDING);
        let frame = state.preview.take().unwrap();
        assert_eq!(frame.pixels[0], 77);
        let now = frame.stamp.captured_at;
        assert!(matches!(
            state.next(7, now),
            Some((Observation::Frame { result: None, .. }, _, None))
        ));
        assert!(state.next(8, now).is_none());
        state.push(Observation::Frame {
            stamp: frame.stamp,
            result: None,
            stats: None,
        });
        assert!(state.next(7, now + 501.).is_none());
    }

    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    #[test]
    fn synthetic_video_feeds_capture_preview_and_native_pose() {
        // Run the real conversion and inference pipeline with a generated
        // black video. No physical input or output device is opened.
        if ffmpeg().arg("-version").output().is_err() {
            return; // phone-only installations can omit FFmpeg
        }
        let mut cmd = ffmpeg();
        cmd.args(["-re", "-f", "lavfi", "-i", "color=c=black:s=640x480:r=30"]);
        let epoch = Arc::new(AtomicU64::new(3));
        let cap = Capture::spawn(cmd, epoch.clone()).unwrap();
        let mut frame = false;
        let mut pose = false;
        let mut preview = false;
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(8) {
            assert_eq!(cap.error(), None);
            while let Some((event, _, _)) = cap.try_recv() {
                match event {
                    Observation::Frame { stamp, result, .. } => {
                        assert_eq!((stamp.width, stamp.height), (480, 270));
                        assert!(result.is_none());
                        frame = true;
                    }
                    Observation::Pose { stamp, players } => {
                        assert_eq!(stamp.epoch, 3);
                        assert!(players.is_empty());
                        pose = true;
                    }
                    Observation::PoseStatus {
                        state: Status::Error,
                        detail,
                    } => panic!("{detail}"),
                    _ => {}
                }
            }
            if let Some((_, pixels)) = cap.preview() {
                assert_eq!(pixels.len(), FRAME_BYTES);
                assert_eq!(&pixels[..4], &[0, 0, 0, 255]);
                preview = true;
            }
            if frame && pose && preview {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("Incomplete camera feed (frame={frame}, pose={pose}, preview={preview})");
    }
}
