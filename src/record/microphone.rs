//! Optional local microphone for explicit video takes. No audio devices are
//! opened by the automatic tracker or the phone senders.
use super::{Shared, ffmpeg};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, SizedSample, StreamConfig};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Mic {
    #[default]
    Off,
    Starting,
    Live,
    Failed,
}

// Windows may route its "default" input to a headset when it is plugged in.
// Enumerate capture endpoints without opening any of them.
fn inputs() -> Result<impl Iterator<Item = (String, cpal::Device)>, String> {
    Ok(cpal::default_host()
        .devices()
        .map_err(|e| e.to_string())?
        .filter_map(|device| {
            device.default_input_config().ok()?;
            let name = device.name().ok()?;
            (!name.is_empty()).then_some((name, device))
        }))
}

pub fn names() -> Result<Vec<String>, String> {
    let mut list: Vec<_> = inputs()?.map(|(name, _)| name).collect();
    list.sort();
    list.dedup();
    Ok(list)
}

pub fn onboard(names: &[String]) -> Option<&str> {
    let mut candidates = names.iter().filter(|name| {
        let n = name.to_lowercase().replace([' ', '-'], "");
        !["headset", "bluetooth", "usb", "handsfree", "kopfhörer"]
            .iter()
            .any(|s| n.contains(s))
            && [
                "microphonearray",
                "mikrofonarray",
                "builtinmic",
                "internalmic",
                "internesmikrofon",
                "integriertesmikrofon",
            ]
            .iter()
            .any(|s| n.contains(s))
    });
    let candidate = candidates.next()?;
    candidates.next().is_none().then_some(candidate)
}

pub(super) struct Track {
    pub path: PathBuf,
    rate: u32,
}

struct Block {
    at: Duration,
    mono: Vec<i16>,
}
type Message = Result<Block, String>;

fn input<T: SizedSample + Sample>(
    device: &cpal::Device,
    config: &StreamConfig,
    start: Instant,
    tx: mpsc::SyncSender<Message>,
) -> Result<cpal::Stream, String>
where
    f32: cpal::FromSample<T>,
{
    let channels = config.channels as usize;
    let errors = tx.clone();
    device
        .build_input_stream(
            config,
            move |data: &[T], info| {
                let ts = info.timestamp();
                let age = ts.callback.duration_since(&ts.capture).unwrap_or_default();
                let at = start.elapsed().saturating_sub(age);
                let mono = data
                    .chunks_exact(channels)
                    .map(|samples| {
                        let value = samples.iter().map(|s| s.to_sample::<f32>()).sum::<f32>()
                            / channels as f32;
                        (value.clamp(-1., 1.) * i16::MAX as f32).round() as i16
                    })
                    .collect();
                // Never block a sound driver on the disk. The next timestamp
                // recovers the gap if this bounded queue fills.
                let _ = tx.try_send(Ok(Block { at, mono }));
            },
            move |e| {
                let _ = errors.try_send(Err(e.to_string()));
            },
            None,
        )
        .map_err(|e| e.to_string())
}

struct Samples<W> {
    out: W,
    rate: u32,
    written: u64,
}

impl<W: Write> Samples<W> {
    fn append(&mut self, block: Block) -> std::io::Result<()> {
        let target = (block.at.as_secs_f64() * self.rate as f64).round() as u64;
        // Anchor the first sample to the same clock as the video, then
        // follow sample counts through normal scheduling jitter. Correct
        // drift and discontinuities over 30 ms, including lost buffers.
        let mut skip = 0;
        if self.written == 0 || target.abs_diff(self.written) > self.rate as u64 * 30 / 1000 {
            skip = self.written.saturating_sub(target) as usize;
            while self.written < target {
                let n = (target - self.written).min(2048);
                self.out.write_all(&[0; 4096][..2 * n as usize])?;
                self.written += n;
            }
        }
        for sample in block.mono.into_iter().skip(skip) {
            self.out.write_all(&sample.to_le_bytes())?;
            self.written += 1;
        }
        Ok(())
    }
}

pub(super) fn capture(
    base: &Path,
    scene: &Shared,
    start: Instant,
    name: &str,
) -> Result<Track, String> {
    let (_, device) = inputs()?
        .find(|(n, _)| n == name)
        .ok_or("Selected input is no longer available")?;
    let format = device.default_input_config().map_err(|e| e.to_string())?;
    let config = format.config();
    let rate = config.sample_rate.0;
    let (tx, rx) = mpsc::sync_channel(128);
    if scene.lock().unwrap().stop.is_some() {
        return Err("Stopped before the microphone opened".into());
    }
    let stream = match format.sample_format() {
        SampleFormat::F32 => input::<f32>(&device, &config, start, tx),
        SampleFormat::I16 => input::<i16>(&device, &config, start, tx),
        SampleFormat::U16 => input::<u16>(&device, &config, start, tx),
        SampleFormat::I32 => input::<i32>(&device, &config, start, tx),
        _ => Err("Unsupported microphone format".into()),
    }?;
    let path = base.with_extension(format!("mic-{rate}Hz.s16le"));
    stream.play().map_err(|e| e.to_string())?;
    let mut samples = None;
    let mut last = Instant::now();
    loop {
        if scene.lock().unwrap().stop.is_some() {
            break;
        }
        let block = match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(Ok(block)) => block,
            Err(mpsc::RecvTimeoutError::Timeout) if last.elapsed() < Duration::from_secs(3) => {
                continue;
            }
            failure => {
                let message = match failure {
                    Ok(Err(error)) => error,
                    _ => "No samples from microphone".into(),
                };
                if samples.is_none() {
                    return Err(message);
                }
                let mut state = scene.lock().unwrap();
                state.mic = Mic::Failed;
                state.warning = Some(format!("Microphone stopped. Earlier audio kept. {message}"));
                break;
            }
        };
        if scene.lock().unwrap().stop.is_some() {
            break;
        }
        if block.mono.is_empty() {
            continue;
        }
        last = Instant::now();
        if samples.is_none() {
            let out = BufWriter::new(File::create_new(&path).map_err(|e| e.to_string())?);
            samples = Some(Samples {
                out,
                rate,
                written: 0,
            });
            scene.lock().unwrap().mic = Mic::Live;
        }
        samples
            .as_mut()
            .unwrap()
            .append(block)
            .map_err(|e| e.to_string())?;
    }
    drop(stream);
    let mut samples = samples.ok_or("Recording stopped before audio arrived")?;
    samples.out.flush().map_err(|e| e.to_string())?;
    Ok(Track { path, rate })
}

// Stream-copy the existing H.264 frames. If audio conversion fails the
// untouched silent video and tracking data can still be archived.
pub(super) fn mux(base: &Path, track: &Track) -> Result<PathBuf, String> {
    let output = base.with_extension("voiced.mp4");
    let status = ffmpeg()
        .args(["-nostdin", "-loglevel", "error", "-n", "-i"])
        .arg(base.with_extension("mp4"))
        .args([
            "-f",
            "s16le",
            "-ar",
            &track.rate.to_string(),
            "-ac",
            "1",
            "-i",
        ])
        .arg(&track.path)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c:v",
            "copy",
            "-c:a",
            "aac",
            "-ar",
            "24000",
            "-b:a",
            "64k",
            "-af",
            "apad",
            "-shortest",
            "-movflags",
            "+faststart",
        ])
        .arg(&output)
        .output()
        .map_err(|e| e.to_string())?;
    if !status.status.success() {
        return Err(format!("Audio encoding failed ({})", status.status));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_start_offset_and_missing_audio_without_stretching_jitter() {
        let mut writer = Samples {
            out: Vec::new(),
            rate: 1000,
            written: 0,
        };
        for (ms, signal) in [(150, 100i16), (175, 200), (280, 300), (200, 400)] {
            writer
                .append(Block {
                    at: Duration::from_millis(ms),
                    mono: vec![signal; 10],
                })
                .unwrap();
        }
        let samples: Vec<_> = writer
            .out
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| i16::from_le_bytes(*p))
            .collect();
        assert_eq!(&samples[..150], &[0; 150]);
        assert_eq!(&samples[150..160], &[100; 10]);
        assert_eq!(&samples[160..170], &[200; 10]);
        assert_eq!(&samples[170..280], &[0; 110]);
        assert_eq!(&samples[280..], &[300; 10]);
    }

    #[test]
    fn only_a_single_recognizable_onboard_input_is_automatic() {
        let mut names = vec!["USB Microphone Array".into(), "Bluetooth Headset".into()];
        assert!(onboard(&names).is_none());
        names.push("Mikrofonarray (Realtek Audio)".into());
        assert_eq!(onboard(&names), Some("Mikrofonarray (Realtek Audio)"));
        names.push("Built-in Microphone".into());
        assert!(onboard(&names).is_none());
    }

    #[test]
    fn speech_track_is_inside_the_archived_video_and_follows_the_video_clock() {
        if ffmpeg().arg("-version").output().is_err() {
            return;
        }
        let dir = super::super::tests::scratch("voice");
        let base = dir.join("session");
        let movie = base.with_extension("mp4");
        assert!(
            ffmpeg()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=size=160x90:rate=20:duration=1",
                    "-c:v",
                    "libx264",
                    "-movflags",
                    "+frag_keyframe+empty_moov+default_base_moof"
                ])
                .arg(&movie)
                .status()
                .unwrap()
                .success()
        );
        let track = Track {
            path: base.with_extension("raw"),
            rate: 48000,
        };
        let mut samples = Samples {
            out: File::create_new(&track.path).unwrap(),
            rate: track.rate,
            written: 0,
        };
        samples
            .append(Block {
                at: Duration::from_millis(250),
                mono: (0..12000)
                    .map(|t| ((t as f32 * 0.1).sin() * 12000.) as i16)
                    .collect(),
            })
            .unwrap();
        drop(samples);
        let voiced = mux(&base, &track).unwrap();
        std::fs::write(
            base.with_extension("tracking.jsonl"),
            b"{\"type\":\"start\"}\n",
        )
        .unwrap();
        let path = super::super::pack(&base, Some(&voiced), &[None; 20]).unwrap();
        let mut zip = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
        let playback = dir.join("playback.mp4");
        assert_eq!(zip.len(), 3);
        std::io::copy(
            &mut zip.by_name("session.mp4").unwrap(),
            &mut File::create_new(&playback).unwrap(),
        )
        .unwrap();
        drop(zip);
        let result = ffmpeg()
            .args(["-v", "error", "-i"])
            .arg(&playback)
            .args([
                "-map", "0:a:0", "-ar", "24000", "-ac", "1", "-f", "s16le", "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(result.status.success());
        let signal: Vec<_> = result
            .stdout
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| i16::from_le_bytes(*s).unsigned_abs())
            .collect();
        assert!(
            (23000..=26500).contains(&signal.len()),
            "{} samples",
            signal.len()
        );
        let onset = signal.iter().position(|v| *v > 1000).unwrap();
        assert!(onset.abs_diff(6000) < 480, "onset = {onset}");
        for p in [playback, track.path, movie, path] {
            std::fs::remove_file(p).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
}
