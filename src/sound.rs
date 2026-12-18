use cpal::traits::{DeviceTrait, HostTrait};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source, buffer::SamplesBuffer};
use std::{
    collections::HashMap,
    io::Cursor,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

// Keep opening a Windows audio device, decoding the German word bank and
// waiting for previous counts off both the camera and UI threads.
pub struct Sound {
    tx: mpsc::Sender<Command>,
    error: Arc<Mutex<Option<String>>>,
}

enum Command {
    Select(String),
    Count(u32),
    Effect(String),
    Preview(String),
    StopCount,
    Stop,
}

impl Sound {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let error = Arc::new(Mutex::new(None));
        let status = error.clone();
        thread::spawn(move || run(rx, &status));
        Self { tx, error }
    }

    pub fn select(&self, name: &str) {
        let _ = self.tx.send(Command::Select(name.to_owned()));
    }

    pub fn count(&self, score: u32) {
        let _ = self.tx.send(Command::Count(score));
    }

    pub fn effect(&self, key: &str) {
        let _ = self.tx.send(Command::Effect(key.to_owned()));
    }

    pub fn preview(&self, key: &str) {
        let _ = self.tx.send(Command::Preview(key.to_owned()));
    }

    pub fn stop_count(&self) {
        let _ = self.tx.send(Command::StopCount);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }
}

// CPAL's output_devices() probes every sample format on every endpoint.
// On Windows that can take seconds. Rodio needs the default output format,
// so check just that for discovery and when resolving a saved device.
fn outputs() -> Result<impl Iterator<Item = (String, cpal::Device)>, cpal::DevicesError> {
    Ok(cpal::default_host().devices()?.filter_map(|device| {
        device.default_output_config().ok()?;
        let name = device.name().ok()?;
        (!name.is_empty()).then_some((name, device))
    }))
}

// Keep discovery independent of both playback and the UI. Only refresh
// while the dialog is visible, with at most one Windows query in flight.
#[derive(Default)]
pub struct SpeakerList {
    names: Vec<String>,
    scan: Option<mpsc::Receiver<Option<Vec<String>>>>,
    checked: Option<Instant>,
    failed: bool,
}

impl SpeakerList {
    pub fn refresh(&mut self) {
        self.update(Instant::now(), || {
            Some(outputs().ok()?.map(|(name, _)| name).collect())
        });
    }

    fn update(
        &mut self,
        now: Instant,
        query: impl FnOnce() -> Option<Vec<String>> + Send + 'static,
    ) {
        if let Some(scan) = &self.scan {
            match scan.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(Some(mut names)) => {
                    names.sort();
                    names.dedup();
                    self.names = names;
                    self.failed = false;
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.failed = true,
            }
            self.scan = None;
            self.checked = Some(now);
        }
        if self
            .checked
            .is_some_and(|last| now.duration_since(last) < Duration::from_secs(2))
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.scan = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(query());
        });
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn status(&self, selection: &str) -> Option<&'static str> {
        if self.checked.is_none() {
            Some("Checking outputs…")
        } else if self.failed {
            Some("Could not check outputs. Retrying…")
        } else if !selection.is_empty() && !self.names.iter().any(|name| name == selection) {
            Some("Saved speaker disconnected")
        } else {
            None
        }
    }
}

struct Output {
    _stream: OutputStream,
    handle: OutputStreamHandle,
}

struct Playing {
    sink: Sink,
    deadline: Instant,
}

impl Playing {
    fn start(sink: Sink, sample: SamplesBuffer<i16>, volume: f32) -> Self {
        let duration = sample.total_duration().unwrap_or(Duration::from_secs(10));
        sink.set_volume(volume);
        sink.append(sample);
        Self {
            sink,
            deadline: Instant::now() + duration + Duration::from_secs(1),
        }
    }
}

impl Output {
    fn open(name: &str) -> Result<Self, String> {
        let speaker = if name.is_empty() {
            cpal::default_host()
                .default_output_device()
                .ok_or("No default speaker")?
        } else {
            outputs()
                .map_err(|e| e.to_string())?
                .find_map(|(label, device)| (label == name).then_some(device))
                .ok_or_else(|| {
                    format!("{name} unavailable. Reconnect or choose another speaker.")
                })?
        };
        let (stream, handle) =
            OutputStream::try_from_device(&speaker).map_err(|e| e.to_string())?;
        Ok(Self {
            _stream: stream,
            handle,
        })
    }

    fn sink(&self) -> Result<Sink, String> {
        Sink::try_new(&self.handle).map_err(|e| e.to_string())
    }
}

// Keep only the newest score behind the word being spoken. Reactions have
// their own channel so a scored contact can be heard alongside its number.
#[derive(Default)]
struct Playback {
    pending: Option<u32>,
    effect: Option<String>,
    number: Option<Playing>,
    reaction: Option<(String, Playing)>,
}

impl Playback {
    fn apply(&mut self, command: Command) -> Option<String> {
        match command {
            Command::Select(name) => {
                *self = Self::default();
                return Some(name);
            }
            Command::Count(score) => self.pending = Some(score),
            // A drop immediately after a hit shouldn't cut off the rarer call.
            // An explicit sound check or manual floor call always takes priority.
            Command::Effect(key) if key == "floor" && self.rare_reaction() => {}
            Command::Effect(key) | Command::Preview(key) => self.effect = Some(key),
            Command::StopCount => {
                self.pending = None;
                self.number = None;
            }
            Command::Stop => *self = Self::default(),
        }
        None
    }

    fn rare_reaction(&self) -> bool {
        self.effect
            .as_ref()
            .or_else(|| self.reaction.as_ref().map(|(key, _)| key))
            .is_some_and(|key| key.starts_with("groin-") || key.starts_with("hand"))
    }

    fn ready(&self) -> bool {
        self.effect.is_some() || (self.pending.is_some() && self.number.is_none())
    }

    fn next_check(&self) -> Option<Duration> {
        if self.ready() {
            return Some(Duration::ZERO);
        }
        let reaction = self.reaction.as_ref().map(|(_, sound)| sound);
        // Only poll for a transition if a word is waiting or its volume
        // needs restoring. A lone clip can sleep until the device timeout.
        if self.pending.is_some() || (self.number.is_some() && reaction.is_some()) {
            return Some(Duration::from_millis(12));
        }
        self.number
            .as_ref()
            .or(reaction)
            .map(|playing| playing.deadline.saturating_duration_since(Instant::now()))
    }

    fn refresh(&mut self) -> bool {
        if self.number.as_ref().is_some_and(|n| n.sink.empty()) {
            self.number = None;
        }
        if self.reaction.as_ref().is_some_and(|(_, r)| r.sink.empty()) {
            self.reaction = None;
            if let Some(number) = &self.number {
                number.sink.set_volume(0.94);
            }
        }
        // A disconnected USB/Bluetooth device can leave a sink stuck forever.
        let now = Instant::now();
        if self.number.as_ref().is_some_and(|n| n.deadline <= now)
            || self
                .reaction
                .as_ref()
                .is_some_and(|(_, r)| r.deadline <= now)
        {
            self.reaction = None;
            self.number = None;
            return false;
        }
        true
    }

    fn advance(
        &mut self,
        bank: &Bank,
        mut sink: impl FnMut() -> Result<Sink, String>,
    ) -> Result<(), String> {
        if let Some(key) = self.effect.take() {
            let sample = bank.reaction(&key)?;
            self.reaction = Some((key, Playing::start(sink()?, sample, 1.0)));
            if let Some(number) = &self.number {
                number.sink.set_volume(0.52);
            }
        }
        if self.number.is_none()
            && let Some(n) = self.pending.take()
        {
            let volume = if self.reaction.is_some() { 0.52 } else { 0.94 };
            let sample = bank.words.as_ref().map_err(Clone::clone)?.score(n);
            self.number = Some(Playing::start(sink()?, sample, volume));
        }
        Ok(())
    }
}

fn run(rx: mpsc::Receiver<Command>, status: &Mutex<Option<String>>) {
    let bank = Bank::load();
    let mut name = String::new();
    let mut output: Option<Output> = None;
    let mut playback = Playback::default();
    loop {
        let command = if let Some(wait) = playback.next_check() {
            match rx.recv_timeout(wait) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => None,
            }
        } else {
            let Ok(c) = rx.recv() else { return };
            Some(c)
        };
        if !playback.refresh() {
            output = None;
            *status.lock().unwrap() =
                Some("Speaker stopped responding. Reconnect or select another output.".into());
        }
        // Decoding and opening a Windows endpoint can take longer than a hit.
        // Apply any queued mute, reset or newer score before the first sample.
        for command in command.into_iter().chain(rx.try_iter()) {
            if let Some(next) = playback.apply(command) {
                name = next;
                output = None;
                *status.lock().unwrap() = None;
            }
        }
        if !playback.ready() {
            continue;
        }
        if let Some(out) = &output {
            if let Err(message) = playback.advance(&bank, || out.sink()) {
                *status.lock().unwrap() = Some(message);
                output = None;
                playback = Playback::default();
            }
        } else {
            match Output::open(&name) {
                Ok(out) => {
                    output = Some(out);
                    *status.lock().unwrap() = None;
                }
                Err(e) => {
                    *status.lock().unwrap() = Some(e);
                    playback = Playback::default();
                }
            }
        }
    }
}

struct Bank {
    words: Result<Words, String>,
    effects: HashMap<&'static str, Result<SamplesBuffer<i16>, String>>,
}

impl Bank {
    fn load() -> Self {
        // Decode once off the UI thread, never at the instant of contact.
        // Only bundled keys are valid. Preferences are never used as paths.
        macro_rules! effects {
            ($($id:literal),*) => {
                HashMap::from([
                    $(($id, decode(include_bytes!(concat!("../public/audio/", $id, ".mp3")))),)*
                ])
            }
        }
        let effects = effects!(
            "floor",
            "ceiling",
            "face",
            "hand",
            "hand-short",
            "hand-frechheit",
            "groin-omg",
            "groin-aah",
            "groin-oof",
            "groin-ui"
        );
        Self {
            words: Words::load(),
            effects,
        }
    }

    fn reaction(&self, key: &str) -> Result<SamplesBuffer<i16>, String> {
        self.effects
            .get(key)
            .cloned()
            .ok_or_else(|| format!("Unknown sound {key}"))?
    }
}

fn decode(bytes: &'static [u8]) -> Result<SamplesBuffer<i16>, String> {
    let decoder = Decoder::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    Ok(SamplesBuffer::new(
        decoder.channels(),
        decoder.sample_rate(),
        decoder.collect::<Vec<_>>(),
    ))
}

struct Words {
    samples: Vec<i16>,
    cues: Vec<usize>,
    rate: u32,
}

impl Words {
    fn load() -> Result<Self, String> {
        let bytes = include_bytes!("../public/audio/count-recorded.mp3");
        let decoder = Decoder::new(Cursor::new(bytes.as_slice())).map_err(|e| e.to_string())?;
        let rate = decoder.sample_rate();
        if decoder.channels() != 1 {
            return Err("Expected a mono number recording".to_owned());
        }
        let samples: Vec<_> = decoder.collect();
        // Use the same millisecond boundaries as the browser.
        let cues: Vec<_> = include_str!("../public/audio/counts.js")
            .split_once('[')
            .and_then(|(_, data)| data.split_once(']'))
            .ok_or("Missing number cues")?
            .0
            .split(',')
            .filter_map(|s| s.trim().parse::<usize>().ok())
            .map(|ms| (ms * rate as usize / 1000).min(samples.len()))
            .collect();
        if cues.len() != 112 || cues[0] != 0 || !cues.windows(2).all(|p| p[0] < p[1]) {
            return Err("Invalid German number recording".to_owned());
        }
        Ok(Self {
            samples,
            cues,
            rate,
        })
    }

    fn score(&self, n: u32) -> SamplesBuffer<i16> {
        let mut data = Vec::new();
        for i in clips(n) {
            data.extend_from_slice(&self.samples[self.cues[i]..self.cues[i + 1]]);
        }
        SamplesBuffer::new(1, self.rate, data)
    }
}

fn clips(n: u32) -> Vec<usize> {
    fn group(n: usize, thousands: bool, out: &mut Vec<usize>) {
        if n >= 100 {
            out.push(99 + n / 100);
        }
        let units = n % 100;
        if units > 0 {
            out.push(if thousands && units == 1 { 110 } else { units });
        }
    }
    if n >= 1_000_000 {
        return n
            .to_string()
            .bytes()
            .map(|digit| (digit - b'0') as usize)
            .collect();
    }
    let n = n as usize;
    if n < 100 {
        return vec![n];
    }
    let mut out = vec![];
    if n >= 1000 {
        group(n / 1000, true, &mut out);
        out.push(109);
    }
    group(n % 1000, false, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    #[test]
    fn slow_speaker_lookup_cannot_block_the_dialog_or_queue_more_scans() {
        let mut speakers = SpeakerList::default();
        let (entered, started) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let now = Instant::now();
        speakers.update(now, move || {
            entered.send(thread::current().id()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).ok()?;
            Some(vec!["USB".into(), "Headset".into(), "USB".into()])
        });
        assert_ne!(
            started.recv_timeout(Duration::from_secs(2)).unwrap(),
            thread::current().id()
        );
        assert!(speakers.names().is_empty() && speakers.status("").is_some());
        let later = now + Duration::from_secs(10);
        speakers.update(later, || panic!("duplicate scan"));
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while speakers.scan.is_some() {
            assert!(Instant::now() < deadline);
            speakers.update(later, || panic!("duplicate scan"));
            thread::yield_now();
        }
        assert_eq!(speakers.names(), ["Headset", "USB"]);
        assert_eq!(speakers.status("USB"), None);
        speakers.update(later + Duration::from_millis(500), || {
            panic!("cache is still fresh")
        });
        assert!(speakers.scan.is_none());
    }

    #[test]
    fn refresh_preserves_cached_outputs_on_error_and_tracks_hotplug() {
        let mut speakers = SpeakerList {
            names: vec!["USB".into()],
            ..Default::default()
        };
        let mut now = Instant::now();
        for devices in [None, Some(vec![]), Some(vec!["USB".into()])] {
            let (tx, rx) = mpsc::channel();
            speakers.scan = Some(rx);
            tx.send(devices.clone()).unwrap();
            speakers.update(now, || panic!("unexpected scan"));
            assert_eq!(
                speakers.status("USB").is_some(),
                devices.as_ref().is_none_or(Vec::is_empty)
            );
            if devices.is_none() {
                assert_eq!(speakers.names(), ["USB"]);
            } else {
                assert_eq!(speakers.status(""), None);
            }
            now += Duration::from_secs(3);
        }
        speakers.update(now, || Some(Vec::new()));
        assert!(speakers.scan.is_some());
        assert_eq!(speakers.names(), ["USB"]);
    }

    fn bank() -> &'static Bank {
        static BANK: OnceLock<Bank> = OnceLock::new();
        BANK.get_or_init(Bank::load)
    }

    // Sink::new_idle exposes the same audio queue as Sink::try_new without a
    // device. Advance exactly one new channel and return its PCM output.
    fn play(state: &mut Playback) -> rodio::queue::SourcesQueueOutput<f32> {
        let mut audio = None;
        state
            .advance(bank(), || {
                let (sink, samples) = Sink::new_idle();
                assert!(audio.replace(samples).is_none());
                Ok(sink)
            })
            .unwrap();
        audio.unwrap()
    }

    #[test]
    fn native_count_composition() {
        assert_eq!(clips(0), [0]);
        assert_eq!(clips(40), [40]);
        assert_eq!(clips(101), [100, 1]);
        assert_eq!(clips(101_001), [100, 110, 109, 1]);
        assert_eq!(clips(999_999), [108, 99, 109, 108, 99]);
        assert_eq!(clips(1_000_001), [1, 0, 0, 0, 0, 0, 1]);
    }

    #[test]
    fn decode_every_clip_without_opening_a_speaker() {
        let words = bank().words.as_ref().unwrap();
        for (i, pair) in words.cues.windows(2).enumerate() {
            assert!(
                words.samples[pair[0]..pair[1]]
                    .iter()
                    .any(|v| v.unsigned_abs() > 100),
                "word {i}"
            );
        }
        let mut state = Playback::default();
        let mut seen = 0;
        for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/public/audio")).unwrap()
        {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "mp3") {
                continue;
            }
            let key = path.file_stem().unwrap().to_str().unwrap();
            if key == "count-recorded" {
                continue;
            }
            seen += 1;
            let len = bank().reaction(key).unwrap().count();
            state.apply(Command::Effect(key.into()));
            let peak = play(&mut state)
                .take(len + 1)
                .map(f32::abs)
                .fold(0., f32::max);
            assert!(peak > 0.01, "silent clip {key}");
            assert!(
                state.refresh() && state.reaction.is_none(),
                "unfinished {key}"
            );
        }
        assert_eq!(seen, 10);
        assert_eq!(seen, bank().effects.len());
        assert!(bank().reaction("../floor").is_err());
    }

    #[test]
    fn rapid_scores_only_speak_the_latest_and_reset_cancels_both() {
        let mut state = Playback::default();
        assert_eq!(state.next_check(), None);
        state.apply(Command::Count(7));
        assert_eq!(state.next_check(), Some(Duration::ZERO));
        let audio = play(&mut state);
        assert!(state.next_check().unwrap() > Duration::from_millis(12));
        state.apply(Command::Count(8));
        state.apply(Command::Count(9));
        assert!(!state.ready());
        assert_eq!(state.next_check(), Some(Duration::from_millis(12)));
        assert_eq!(state.pending, Some(9));
        let len = bank().words.as_ref().unwrap().score(7).count();
        let peak = audio.take(len + 1).map(f32::abs).fold(0., f32::max);
        assert!(peak > 0.01 && state.refresh() && state.ready());
        let _nine = play(&mut state);
        state.apply(Command::Count(10));
        state.apply(Command::StopCount);
        assert!(state.number.is_none() && !state.ready());
    }

    #[test]
    fn a_drop_preserves_both_queued_and_playing_hand_or_groin_except_manual_floor() {
        for key in [
            "hand",
            "hand-short",
            "hand-frechheit",
            "groin-omg",
            "groin-aah",
            "groin-oof",
            "groin-ui",
        ] {
            let mut state = Playback::default();
            state.apply(Command::Effect(key.into()));
            state.apply(Command::Effect("floor".into()));
            let _audio = play(&mut state);
            assert_eq!(state.reaction.as_ref().unwrap().0, key);
            state.apply(Command::StopCount);
            state.apply(Command::Effect("floor".into()));
            assert!(!state.ready());
            state.apply(Command::Preview("floor".into()));
            let _floor = play(&mut state);
            assert_eq!(state.reaction.as_ref().unwrap().0, "floor");
        }
    }

    #[test]
    fn score_volume_recovers_when_reaction_finishes() {
        let mut state = Playback::default();
        state.apply(Command::Count(10));
        let _score = play(&mut state);
        state.apply(Command::Effect("face".into()));
        let reaction = play(&mut state);
        assert_eq!(state.number.as_ref().unwrap().sink.volume(), 0.52);
        let len = bank().reaction("face").unwrap().count();
        assert_eq!(reaction.take(len + 1).count(), len + 1);
        assert!(state.refresh());
        assert_eq!(state.number.as_ref().unwrap().sink.volume(), 0.94);
    }

    #[test]
    fn mute_and_speaker_selection_clear_old_requests_before_a_new_preview() {
        let mut state = Playback::default();
        state.apply(Command::Count(2));
        let _score = play(&mut state);
        state.apply(Command::Effect("ceiling".into()));
        let _reaction = play(&mut state);
        state.apply(Command::Count(3));
        state.apply(Command::Stop);
        assert!(state.number.is_none() && state.reaction.is_none() && !state.ready());
        state.apply(Command::Count(4));
        state.apply(Command::Effect("groin-ui".into()));
        assert_eq!(
            state
                .apply(Command::Select("USB speaker".into()))
                .as_deref(),
            Some("USB speaker")
        );
        state.apply(Command::Preview("ceiling".into()));
        let _preview = play(&mut state);
        assert!(state.number.is_none() && state.pending.is_none());
        assert_eq!(state.reaction.as_ref().unwrap().0, "ceiling");
    }

    #[test]
    fn a_stalled_output_is_released_without_replaying_the_stuck_word() {
        let mut state = Playback::default();
        state.apply(Command::Count(3));
        let _score = play(&mut state);
        state.apply(Command::Count(4));
        state.number.as_mut().unwrap().deadline = Instant::now();
        assert!(!state.refresh());
        assert!(state.number.is_none() && state.ready());
        assert_eq!(state.pending, Some(4));
    }
}
