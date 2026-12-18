use cpal::traits::{DeviceTrait, HostTrait};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source, buffer::SamplesBuffer};
use std::{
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
    StopCount,
    Stop,
}

impl Sound {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let error = Arc::new(Mutex::new(None));
        let status = error.clone();
        thread::spawn(move || {
            if let Err(message) = run(rx, &status) {
                *status.lock().unwrap() = Some(message);
            }
        });
        Self { tx, error }
    }

    pub fn speakers() -> Vec<String> {
        let Ok(devices) = cpal::default_host().output_devices() else {
            return vec![];
        };
        let mut names: Vec<_> = devices.filter_map(|device| device.name().ok()).collect();
        names.retain(|name| !name.is_empty());
        names.sort();
        names.dedup();
        names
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

struct Output {
    _stream: OutputStream,
    handle: OutputStreamHandle,
    number: Option<Playing>,
    reaction: Option<Playing>,
}

struct Playing {
    sink: Sink,
    deadline: Instant,
}

impl Playing {
    fn audible(&self) -> bool {
        !self.sink.empty()
    }

    fn stalled(&self) -> bool {
        self.audible() && Instant::now() > self.deadline
    }
}

impl Output {
    fn open(name: &str) -> Result<Self, String> {
        let host = cpal::default_host();
        let speaker = if name.is_empty() {
            host.default_output_device().ok_or("No default speaker")?
        } else {
            host.output_devices()
                .map_err(|e| e.to_string())?
                .find(|d| d.name().ok().as_deref() == Some(name))
                .ok_or_else(|| {
                    format!("{name} unavailable. Reconnect or choose another speaker.")
                })?
        };
        let (stream, handle) =
            OutputStream::try_from_device(&speaker).map_err(|e| e.to_string())?;
        Ok(Self {
            _stream: stream,
            handle,
            number: None,
            reaction: None,
        })
    }

    fn play(&self, sample: SamplesBuffer<i16>, volume: f32) -> Result<Playing, String> {
        let sink = Sink::try_new(&self.handle).map_err(|e| e.to_string())?;
        let duration = sample.total_duration().unwrap_or(Duration::from_secs(10));
        sink.set_volume(volume);
        sink.append(sample);
        Ok(Playing {
            sink,
            deadline: Instant::now() + duration + Duration::from_secs(1),
        })
    }

    fn advance(
        &mut self,
        effect: Option<&str>,
        words: &Words,
        pending: &mut Option<u32>,
    ) -> Result<(), String> {
        if let Some(key) = effect {
            let sample = reaction(key)?;
            if let Some(number) = &self.number {
                number.sink.set_volume(0.52);
            }
            self.reaction = Some(self.play(sample, 1.0)?);
        }
        if !self.number.as_ref().is_some_and(Playing::audible)
            && let Some(n) = pending.take()
        {
            let volume = if self.reaction.as_ref().is_some_and(Playing::audible) {
                0.52
            } else {
                0.94
            };
            self.number = Some(self.play(words.score(n), volume)?);
        }
        Ok(())
    }
}

// A fast rally can outpace speech. Finish the current word and retain
// only the newest waiting score. A round end discards that score too.
fn run(rx: mpsc::Receiver<Command>, status: &Mutex<Option<String>>) -> Result<(), String> {
    let words = Words::load()?;
    let mut name = String::new();
    let mut output: Option<Output> = None;
    let mut pending = None;
    loop {
        let command = if pending.is_some() {
            match rx.recv_timeout(Duration::from_millis(12)) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
            }
        } else {
            let Ok(c) = rx.recv() else { return Ok(()) };
            Some(c)
        };
        let mut effect = None;
        match command {
            Some(Command::Select(next)) => {
                name = next;
                pending = None;
                output = None;
                *status.lock().unwrap() = None;
                continue;
            }
            Some(Command::Count(n)) => pending = Some(n),
            Some(Command::Effect(key)) => effect = Some(key),
            Some(Command::Stop | Command::StopCount) => {
                pending = None;
                if let Some(out) = &mut output {
                    out.number = None;
                    if matches!(command, Some(Command::Stop)) {
                        out.reaction = None;
                    }
                }
                continue;
            }
            None => (),
        }
        // CPAL can stop consuming a sink after a USB/Bluetooth disconnect.
        // Reopen the chosen device instead of waiting forever on that sink.
        if output.as_ref().is_some_and(|o| {
            o.number.as_ref().is_some_and(Playing::stalled)
                || o.reaction.as_ref().is_some_and(Playing::stalled)
        }) {
            output = None;
        }
        if output.is_none() {
            match Output::open(&name) {
                Ok(out) => {
                    output = Some(out);
                    *status.lock().unwrap() = None;
                }
                Err(e) => {
                    *status.lock().unwrap() = Some(e);
                    pending = None;
                    continue;
                }
            }
        }
        let out = output.as_mut().unwrap();
        if let Err(message) = out.advance(effect.as_deref(), &words, &mut pending) {
            *status.lock().unwrap() = Some(message);
            output = None;
            pending = None;
        }
    }
}

fn reaction(key: &str) -> Result<SamplesBuffer<i16>, String> {
    // Only the bundled effects can be selected. Never use a device or
    // preference string as a filesystem path.
    macro_rules! effects {
        ($($id:literal),*) => {
            match key {
                $($id => include_bytes!(concat!("../public/audio/", $id, ".mp3")).as_slice(),)*
                _ => return Err(format!("Unknown sound {key}")),
            }
        }
    }
    let bytes = effects!(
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
        let words = Words::load().unwrap();
        for (i, pair) in words.cues.windows(2).enumerate() {
            assert!(
                words.samples[pair[0]..pair[1]]
                    .iter()
                    .any(|v| v.unsigned_abs() > 100),
                "word {i}"
            );
        }
        assert!(words.score(11).count() > 0);
        for name in [
            "floor",
            "ceiling",
            "face",
            "hand",
            "hand-short",
            "hand-frechheit",
            "groin-omg",
            "groin-aah",
            "groin-oof",
            "groin-ui",
        ] {
            assert!(reaction(name).unwrap().any(|v| v.unsigned_abs() > 100));
        }
    }
}
