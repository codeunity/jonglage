//! Short, opt-in laptop samples. Detection and scoring only pass Arc handles
//! through a bounded queue. Encoding, storage limits and all I/O run elsewhere.
use super::*;
use crate::{capture::DetectorImage, packets::Ball};
use std::{path::Path, time::Instant};

const FRAMES: usize = 15;
const LIMIT_PER_STRATUM: usize = 16;
const LIMIT_ON_DISK: usize = 128;
const DURATION: Duration = Duration::from_secs(15 * 60);

pub(super) fn directory() -> PathBuf {
    home().join("learning").join("bursts")
}

#[derive(Clone, Default)]
pub(super) struct Report {
    pub remaining: Option<Duration>,
    pub saving: bool,
    pub random: usize,
    pub hard: usize,
    pub dropped: usize,
    pub error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Frame {
    at: f64,
    received_at: f64,
    processed_at: f64,
    result: Option<Ball>,
    #[serde(skip)]
    image: DetectorImage,
}

struct Burst {
    start: f64,
    epoch: u64,
    reason: &'static str,
    frames: VecDeque<Frame>,
}

impl Burst {
    fn write(&self, root: &Path) -> io::Result<()> {
        let trigger = &self.frames[FRAMES / 2];
        let dir = root.join(format!(
            "{:.0}-{}-{}",
            trigger.at,
            std::process::id(),
            trigger.image.sequence
        ));
        // Never replace a previous sample, even after a clock adjustment.
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&dir)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&dir)?;
        let mut frames = Vec::new();
        for (i, frame) in self.frames.iter().enumerate() {
            let file = format!("{i:03}.png");
            image::save_buffer(
                dir.join(&file),
                &frame.image.pixels,
                capture::WIDTH as u32,
                capture::HEIGHT as u32,
                image::ColorType::Rgba8,
            )
            .map_err(io::Error::other)?;
            let mut item = serde_json::to_value(frame)?;
            item["file"] = serde_json::Value::String(file);
            frames.push(item);
        }
        // A directory is reviewable only once all its PNGs have completed.
        save(
            &dir.join("burst.json"),
            &serde_json::json!({
                "version":1, "source":"laptop", "consent":true, "sessionStartAt":crate::record::session_start(self.start),
                "stratum":if self.reason == "clock" {"random"} else {"hard"}, "reason":self.reason,
                "startAt":self.frames[0].at, "triggerAt":trigger.at, "epoch":self.epoch,
                "width":capture::WIDTH, "height":capture::HEIGHT, "frames":frames
            }),
        )
    }
}

struct Session {
    start: f64,
    until: Instant,
    epoch: u64,
    ring: VecDeque<Frame>,
    next_random: f64,
    next_hard: f64,
    random: usize,
    hard: usize,
    tx: mpsc::SyncSender<Burst>,
}

impl Session {
    fn select(&mut self, epoch: u64, frame: Frame) -> Option<Burst> {
        if frame.at < self.start || frame.at >= self.start + DURATION.as_millis() as f64 {
            return None;
        }
        // Don't join frames across a reset, dropped observation or long stall.
        if epoch != self.epoch
            || self.ring.back().is_some_and(|last| {
                frame.image.sequence != last.image.sequence + 1
                    // The review scrubber addresses frames by millisecond.
                    || frame.at - last.at < 1.
                    || frame.at - last.at > 200.
            })
        {
            self.ring.clear();
            self.epoch = epoch;
        }
        self.ring.push_back(frame);
        if self.ring.len() < FRAMES {
            return None;
        }
        if self.ring.len() > FRAMES {
            self.ring.pop_front();
        }
        let mid = FRAMES / 2;
        let trigger = &self.ring[mid];
        let at = trigger.at;
        // Give the independent clock first choice, including entirely empty
        // scenes. Hard examples stay clear of both sides of that schedule.
        let reason = if self.random < LIMIT_PER_STRATUM && at >= self.next_random {
            self.random += 1;
            self.next_random = at + 45_000. + jitter();
            self.next_hard = self.next_hard.max(at + 4_000.);
            "clock"
        } else if self.hard < LIMIT_PER_STRATUM
            && at >= self.next_hard
            && (self.random == LIMIT_PER_STRATUM || at + 4_000. < self.next_random)
        {
            let reason = match &trigger.result {
                Some(b) if b.hit => "hit",
                Some(b) if b.confidence < 0.6 => "low-confidence",
                None if self.ring[mid - 1].result.is_some() => "loss",
                _ => return None,
            };
            self.hard += 1;
            self.next_hard = at + 30_000.;
            reason
        } else {
            return None;
        };
        Some(Burst {
            start: self.start,
            epoch,
            reason,
            frames: std::mem::take(&mut self.ring),
        })
    }
}

fn jitter() -> f64 {
    // Sample timing only. A failed OS random source can use the clock.
    (getrandom::u32().unwrap_or_else(|_| now_ms().to_bits() as u32) % 10_000) as f64
}

#[derive(Default)]
pub(super) struct Sampling {
    session: Option<Session>,
    writer: Option<thread::JoinHandle<io::Result<()>>>,
    completed: Option<mpsc::Receiver<bool>>,
    report: Report,
}

impl Sampling {
    pub fn report(&self) -> Report {
        Report {
            remaining: self
                .session
                .as_ref()
                .map(|s| s.until.saturating_duration_since(Instant::now())),
            saving: self.writer.is_some() && self.session.is_none(),
            ..self.report.clone()
        }
    }

    pub fn start(&mut self, root: PathBuf, now: f64) -> bool {
        if self.writer.is_some() {
            return false;
        }
        self.report = Report::default();
        let (tx, rx) = mpsc::sync_channel::<Burst>(1);
        let (done, completed) = mpsc::channel();
        self.completed = Some(completed);
        self.writer = Some(thread::spawn(move || {
            fs::create_dir_all(&root)?;
            let mut count = 0;
            for entry in fs::read_dir(&root)? {
                if entry?.file_type()?.is_dir() {
                    count += 1;
                }
            }
            if count >= LIMIT_ON_DISK {
                return Err(io::Error::other(
                    "Sample storage full. Delete unwanted bursts to make room.",
                ));
            }
            for burst in rx {
                burst.write(&root)?;
                let _ = done.send(burst.reason == "clock");
                count += 1;
                if count >= LIMIT_ON_DISK {
                    return Err(io::Error::other(
                        "Sample limit reached. Delete unwanted bursts to make room.",
                    ));
                }
            }
            Ok(())
        }));
        self.session = Some(Session {
            start: now,
            until: Instant::now() + DURATION,
            epoch: 0,
            ring: VecDeque::new(),
            next_random: now + 2000. + jitter(),
            next_hard: now + 2000.,
            random: 0,
            hard: 0,
            tx,
        });
        true
    }

    pub fn stop(&mut self) {
        // Drop the rolling buffer and close the queue. Complete bursts already
        // sent while consent was active can finish saving off the UI thread.
        self.session = None;
    }

    pub fn observe(
        &mut self,
        obs: &Observation,
        image: DetectorImage,
        received_at: f64,
        processed_at: f64,
    ) {
        let Some(s) = &mut self.session else { return };
        let Observation::Frame { stamp, result, .. } = obs else {
            return;
        };
        if Instant::now() >= s.until {
            return;
        }
        let frame = Frame {
            at: stamp.captured_at,
            result: result.clone(),
            image,
            received_at,
            processed_at,
        };
        if let Some(burst) = s.select(stamp.epoch, frame)
            && s.tx.try_send(burst).is_err()
        {
            self.report.dropped += 1;
        }
    }

    /// Returns true if the camera should release its optional image references.
    pub fn poll(&mut self) -> bool {
        let active = self.session.is_some();
        if self.session.as_ref().is_some_and(|s| {
            Instant::now() >= s.until
                || (s.random == LIMIT_PER_STRATUM && s.hard == LIMIT_PER_STRATUM)
        }) {
            self.stop();
        }
        if self.writer.as_ref().is_some_and(|w| w.is_finished()) {
            self.stop();
            if let Err(e) = self
                .writer
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err(io::Error::other("Sample writer stopped")))
            {
                self.report.error = Some(e.to_string());
            }
        }
        if let Some(done) = &self.completed {
            for random in done.try_iter() {
                if random {
                    self.report.random += 1;
                } else {
                    self.report.hard += 1;
                }
            }
        }
        active && self.session.is_none()
    }
}

impl Drop for Sampling {
    fn drop(&mut self) {
        self.stop();
        if let Some(worker) = self.writer.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::Stamp;

    fn scratch() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("jonglage-samples-{n}"))
    }

    fn flush(samples: &mut Sampling) {
        let end = Instant::now() + Duration::from_secs(10);
        while samples.writer.is_some() {
            assert!(Instant::now() < end);
            samples.poll();
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn frame(sequence: u64, at: f64, result: Option<Ball>) -> Frame {
        Frame {
            at,
            received_at: at + 2.,
            processed_at: at + 4.,
            result,
            image: DetectorImage {
                sequence,
                pixels: Arc::default(),
            },
        }
    }

    #[test]
    fn clock_includes_empty_frames_and_stopping_discards_the_partial_buffer() {
        let root = scratch();
        let mut samples = Sampling::default();
        assert!(samples.report().remaining.is_none());
        assert!(!root.exists());
        assert!(samples.start(root.clone(), 1000.));
        samples.session.as_mut().unwrap().next_random = 3000.;
        let image_size = capture::WIDTH * capture::HEIGHT * 4;
        for i in 0..FRAMES + 3 {
            let at = 3000. + (i as f64 - 7.) * 33.;
            let obs = Observation::Frame {
                stamp: Stamp {
                    captured_at: at,
                    width: 480,
                    height: 270,
                    epoch: 4,
                },
                result: None,
                stats: None,
            };
            samples.observe(
                &obs,
                DetectorImage {
                    sequence: i as u64,
                    pixels: Arc::new(vec![i as u8; image_size]),
                },
                at + 2.,
                at + 4.,
            );
        }
        samples.stop();
        assert!(samples.session.is_none());
        flush(&mut samples);
        let report = samples.report();
        assert_eq!((report.random, report.hard, report.dropped), (1, 0, 0));
        assert!(report.error.is_none());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        let folder = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
        let path = folder.join("burst.json");
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(manifest["version"], 1);
        assert_eq!(manifest["source"], "laptop");
        assert_eq!(manifest["consent"], true);
        assert_eq!(manifest["stratum"], "random");
        assert_eq!(manifest["triggerAt"], 3000.);
        assert_eq!(manifest["epoch"], 4);
        let frames = manifest["frames"].as_array().unwrap();
        assert_eq!(frames.len(), FRAMES);
        for (i, f) in frames.iter().enumerate() {
            let at = 3000. + (i as f64 - 7.) * 33.;
            assert_eq!(f["at"], at);
            assert_eq!(f["receivedAt"], at + 2.);
            assert_eq!(f["processedAt"], at + 4.);
            assert!(f["result"].is_null());
            let name = format!("{i:03}.png");
            assert_eq!(f["file"], name);
            let file = folder.join(name);
            let rgba = image::open(&file).unwrap().into_rgba8();
            assert_eq!(rgba.dimensions(), (480, 270));
            assert_eq!(rgba.into_raw(), vec![i as u8; image_size]);
            fs::remove_file(file).unwrap();
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(folder).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn hard_samples_include_context_and_never_bridge_a_reset_or_a_missing_frame() {
        let root = scratch();
        let mut samples = Sampling::default();
        assert!(samples.start(root.clone(), 1000.));
        let s = samples.session.as_mut().unwrap();
        s.next_random = 25_000.;
        let ball = Ball {
            x: 0.2,
            y: 0.5,
            r: 0.03,
            confidence: 0.8,
            hit: false,
            hit_time: None,
        };
        for i in 1..=11 {
            assert!(
                s.select(1, frame(i, 3000. + i as f64 * 32., Some(ball.clone())))
                    .is_none()
            );
        }
        assert!(s.select(2, frame(12, 3384., None)).is_none());
        assert_eq!(s.ring.len(), 1);
        assert!(s.select(2, frame(14, 3448., None)).is_none());
        assert_eq!(s.ring.len(), 1);
        let burst = (15..=28)
            .find_map(|i| {
                let result = (i == 20).then(|| ball.clone());
                s.select(2, frame(i, 3000. + i as f64 * 32., result))
            })
            .unwrap();
        assert_eq!(burst.reason, "loss");
        assert_eq!(burst.frames[7].image.sequence, 21);
        assert_eq!(s.random, 0);
        assert_eq!(s.hard, 1);
        s.until = Instant::now();
        assert!(samples.poll());
        flush(&mut samples);
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn storage_limit_stops_collection_and_keeps_all_existing_samples() {
        let root = scratch();
        fs::create_dir(&root).unwrap();
        for n in 0..LIMIT_ON_DISK {
            fs::create_dir(root.join(n.to_string())).unwrap();
        }
        let mut samples = Sampling::default();
        assert!(samples.start(root.clone(), 1000.));
        flush(&mut samples);
        let report = samples.report();
        assert!(report.remaining.is_none());
        assert!(report.error.unwrap().contains("full"));
        for n in 0..LIMIT_ON_DISK {
            fs::remove_dir(root.join(n.to_string())).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
}
