//! Optional camera fits for one archived take. A fit never enters the
//! installed calibration, camera-local tracks or the measured audit.
use super::{Clip, Frame, Lens, Observation, world};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::Path,
    sync::Arc,
};

type Cameras = BTreeMap<String, Lens>;
type Offsets = BTreeMap<String, f64>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sidecar {
    version: u32,
    start_ms: f64,
    byte_length: u64,
    #[serde(default)]
    cameras: Cameras,
    #[serde(default)]
    offsets_ms: Offsets,
    #[serde(default)]
    intervals: Vec<Interval>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Interval {
    from_ms: f64,
    until_ms: f64,
    cameras: Cameras,
    #[serde(default)]
    offsets_ms: Offsets,
}

// Give each time range its own tracker. A delayed pose can still land in
// the previous range after newer frames arrive, without resurrecting its
// old lens, extrapolating its ball or holding its people in a later range.
struct Segment {
    from: f64,
    until: f64,
    cameras: BTreeMap<String, (Arc<Lens>, f64)>,
    world: world::World,
    output: Clip,
}

pub(super) struct Plan {
    start_ms: f64,
    started: bool,
    sources: BTreeMap<u32, String>,
    unmatched: BTreeSet<String>,
    segments: Vec<Segment>,
}

fn valid(cameras: &Cameras) -> bool {
    (2..=4).contains(&cameras.len())
        && cameras
            .iter()
            .all(|(name, lens)| !name.trim().is_empty() && lens.valid())
}

impl Plan {
    // The library reads only the file header and optional fit. The full
    // camera and calibration checks still run when the user opens a take.
    pub(super) fn available(path: &Path, start: Option<i64>) -> bool {
        start.is_some_and(|at| {
            std::fs::metadata(path)
                .ok()
                .and_then(|m| Self::load(path, m.len()))
                .is_some_and(|plan| (plan.start_ms - at as f64).abs() <= 1.)
        })
    }

    pub(super) fn load(path: &Path, size: u64) -> Option<Self> {
        let mut filename = path.as_os_str().to_owned();
        filename.push(".estimate.json");
        // Bound sidecar parsing even for a recording dropped from elsewhere.
        let mut bytes = Vec::new();
        File::open(filename)
            .ok()?
            .take(256 * 1024 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > 256 * 1024 {
            return None;
        }
        let fit: Sidecar = serde_json::from_slice(&bytes).ok()?;
        if fit.version != 1
            || !fit.start_ms.is_finite()
            || fit.byte_length != size
            || (!fit.cameras.is_empty() && !valid(&fit.cameras))
        {
            return None;
        }
        let mut plan = Self {
            start_ms: fit.start_ms,
            started: false,
            sources: BTreeMap::new(),
            unmatched: BTreeSet::new(),
            segments: Vec::new(),
        };
        let mut add = |from: f64, until: f64, cameras: &Cameras, local: &Offsets| {
            if cameras.is_empty() || until <= from {
                return;
            }
            let cameras = cameras
                .iter()
                .map(|(name, lens)| {
                    let offset = local
                        .get(name)
                        .or_else(|| fit.offsets_ms.get(name))
                        .copied()
                        .unwrap_or_default();
                    plan.unmatched.insert(name.clone());
                    (name.clone(), (Arc::new(lens.clone()), offset))
                })
                .collect();
            plan.segments.push(Segment {
                from,
                until,
                cameras,
                world: world::World::default(),
                output: Clip {
                    estimated: true,
                    ..world::clip("Recording")
                },
            });
        };
        let mut cursor = f64::NEG_INFINITY;
        for i in &fit.intervals {
            if !i.from_ms.is_finite()
                || !i.until_ms.is_finite()
                || i.from_ms < cursor
                || i.from_ms >= i.until_ms
                || !valid(&i.cameras)
                || i.offsets_ms.iter().any(|(name, x)| {
                    !i.cameras.contains_key(name) || !x.is_finite() || x.abs() > 100.
                })
            {
                return None;
            }
            add(cursor, i.from_ms, &fit.cameras, &fit.offsets_ms);
            add(i.from_ms, i.until_ms, &i.cameras, &i.offsets_ms);
            cursor = i.until_ms;
        }
        add(cursor, f64::INFINITY, &fit.cameras, &fit.offsets_ms);
        if plan.segments.is_empty()
            || fit
                .offsets_ms
                .iter()
                .any(|(name, x)| !plan.unmatched.contains(name) || !x.is_finite() || x.abs() > 100.)
        {
            return None;
        }
        Some(plan)
    }

    pub(super) fn start(&mut self, time: Option<f64>) -> bool {
        self.started = !self.started && time.is_some_and(|t| (t - self.start_ms).abs() <= 1.);
        self.started
    }

    pub(super) fn register(&mut self, id: u32, name: &str) -> bool {
        self.started
            && self
                .sources
                .entry(id)
                .or_insert_with(|| name.to_owned())
                .as_str()
                == name
    }

    pub(super) fn push(&mut self, id: u32, mut obs: Observation, at: f64) {
        let Some(name) = self.sources.get(&id) else {
            return;
        };
        let (Observation::Frame { stamp, .. } | Observation::Pose { stamp, .. }) = &mut obs else {
            return;
        };
        let t = stamp.captured_at;
        let i = self.segments.partition_point(|s| s.until <= t);
        let Some(s) = self.segments.get_mut(i).filter(|s| t >= s.from) else {
            return;
        };
        let Some((lens, offset)) = s.cameras.get(name) else {
            return;
        };
        // push also removes a source when its aspect no longer matches.
        // Leave arrival and the original camera timeline untouched.
        stamp.captured_at += offset;
        if s.world.push(id, &obs, Some(lens.clone()), at) {
            self.unmatched.remove(name);
            s.world.draw(&mut s.output, at, false);
        }
    }

    pub(super) fn finish(self, first: f64, last: f64) -> Option<Clip> {
        if !self.started || !self.unmatched.is_empty() {
            return None;
        }
        let mut clip = world::clip("Recording");
        clip.estimated = true;
        let mut previous_end = f64::NEG_INFINITY;
        for mut s in self.segments {
            s.world
                .draw(&mut s.output, last + world::ARCHIVE_DELAY + 100., false);
            // Offsets can move samples across the edge by at most 100 ms.
            // Never cross into a neighbouring fit or extend the session clock.
            s.output
                .frames
                .retain(|f| (first..=last).contains(&f.t) && f.t >= s.from && f.t < s.until);
            let Some(first) = s.output.frames.front_mut() else {
                continue;
            };
            first.cut = true;
            if first.t > previous_end && previous_end.is_finite() {
                clip.frames.push_back(Frame {
                    t: previous_end,
                    cut: true,
                    ..Default::default()
                });
            }
            clip.drift |= s.output.drift;
            clip.frames.append(&mut s.output.frames);
            previous_end = s.until;
        }
        if previous_end.is_finite() && previous_end < last {
            clip.frames.push_back(Frame {
                t: previous_end,
                cut: true,
                ..Default::default()
            });
        }
        (!clip.frames.is_empty()).then_some(clip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::{read_desktop, read_measured};
    use serde_json::{Value, json};
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Take {
        path: PathBuf,
        fit: Value,
    }

    fn lens(x: f64) -> Lens {
        Lens {
            width: 1280,
            height: 720,
            fx: 820.,
            fy: 820.,
            cx: 640.,
            cy: 360.,
            distortion: [0.; 5],
            rotation: [[1., 0., 0.], [0., -1., 0.], [0., 0., -1.]],
            translation: [-x, 1.3, 4.],
        }
    }

    fn rows() -> Vec<Value> {
        let mut rows = vec![
            json!({"type":"start","source":"Jonglage desktop","at":1000.25,"score":2}),
            json!({"type":"camera","camera":0,"sourceOrder":10,"name":"Laptop","width":480,"height":270,"epoch":1}),
            json!({"type":"camera","camera":1,"sourceOrder":22,"name":"Phone 1","width":864,"height":486,"epoch":1}),
        ];
        for t in (1000..=2400).step_by(50) {
            for id in 0..2 {
                rows.push(json!({"type":"ball","at":t,"time":t,"camera":id,"value":null}));
            }
        }
        rows
    }

    impl Take {
        fn new(rows: &[Value]) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "jonglage-estimate-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            let path = dir.join("auto-1000.tracking.jsonl");
            let log = rows
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n");
            fs::write(&path, &log).unwrap();
            Self {
                path,
                fit: json!({"version":1,"startMs":1000,"byteLength":log.len(),"cameras":{"Laptop":lens(-1.),"Phone 1":lens(1.)}}),
            }
        }
        fn sidecar(&self) -> PathBuf {
            PathBuf::from(format!("{}.estimate.json", self.path.display()))
        }
        fn replay(&self, fit: &Value) -> Vec<Clip> {
            fs::write(self.sidecar(), fit.to_string()).unwrap();
            read_desktop(&self.path).unwrap()
        }
    }
    impl Drop for Take {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.sidecar());
            let _ = fs::remove_file(&self.path);
            let _ = fs::remove_dir(self.path.parent().unwrap());
        }
    }

    #[test]
    fn estimated_room_leaves_raw_angles_and_audit_untouched() {
        let take = Take::new(&rows());
        let mut fit = take.fit.clone();
        fit["offsetsMs"] = json!({"Laptop":30.,"Phone 1":-20.});
        let clips = take.replay(&fit);
        assert!(Plan::available(&take.path, Some(1000)));
        assert!(!Plan::available(&take.path, Some(2000)));
        let room = clips.iter().find(|c| c.fused).unwrap();
        assert!(room.estimated);
        assert_eq!(room.frames[0].t, 1030.);
        assert_eq!(room.frames[0].views.active().collect::<Vec<_>>(), [10, 22]);
        assert_eq!(room.rallies[0].carried, 2);
        assert!(room.frames.back().unwrap().t <= 2400.);
        fit["offsetsMs"] = json!({"Laptop":-75.,"Phone 1":-20.});
        let earlier = take.replay(&fit);
        assert!(earlier.iter().find(|c| c.fused).unwrap().frames[0].t >= 1000.);
        let measured = read_measured(&take.path).unwrap();
        assert_eq!(measured.len(), 2);
        for (c, m) in clips.iter().filter(|c| !c.fused).zip(&measured) {
            assert!(!c.estimated && !m.estimated && !m.fused);
            assert_eq!(c.name, m.name);
            assert_eq!(c.frames[0].t, 1000.);
            assert!(
                c.frames
                    .iter()
                    .map(|f| f.t)
                    .eq(m.frames.iter().map(|f| f.t))
            );
        }
    }

    #[test]
    fn zip_estimate_matches_the_size_of_the_archive_and_excludes_audits() {
        use std::io::Write;
        let mut take = Take::new(&rows());
        let path = take.path.with_extension("zip");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("archive.tracking.jsonl", opts).unwrap();
        zip.write_all(&fs::read(&take.path).unwrap()).unwrap();
        let size = zip.finish().unwrap().metadata().unwrap().len();
        fs::remove_file(&take.path).unwrap();
        take.path = path;
        assert_eq!(take.replay(&take.fit).len(), 2);
        take.fit["byteLength"] = json!(size);
        assert!(
            take.replay(&take.fit)
                .iter()
                .any(|c| c.fused && c.estimated)
        );
        assert_eq!(read_measured(&take.path).unwrap().len(), 2);
        fs::OpenOptions::new()
            .append(true)
            .open(&take.path)
            .unwrap()
            .write_all(b"changed")
            .unwrap();
        assert_eq!(take.replay(&take.fit).len(), 2);
    }

    #[test]
    fn reject_wrong_take_and_invalid_fits() {
        let take = Take::new(&rows());
        for (key, value) in [
            ("version", json!(2)),
            ("startMs", json!(1005)),
            ("byteLength", json!(0)),
            ("cameras", json!({"Laptop":lens(0.)})),
            ("cameras", json!({"Laptop":lens(0.),"Unknown":lens(1.)})),
            ("offsetsMs", json!({"Laptop":100.1})),
            ("offsetsMs", json!({"Unknown":2.})),
        ] {
            let mut fit = take.fit.clone();
            fit[key] = value;
            assert_eq!(take.replay(&fit).len(), 2, "{key}");
        }
        for key in ["fx", "height"] {
            let mut fit = take.fit.clone();
            fit["cameras"]["Laptop"][key] = json!(100);
            assert_eq!(take.replay(&fit).len(), 2, "{key}");
        }
        let mut foreign = rows();
        foreign[0]["source"] = json!("Other");
        let foreign = Take::new(&foreign);
        assert_eq!(foreign.replay(&foreign.fit).len(), 2);
    }

    #[test]
    fn embedded_measurement_supersedes_even_an_earlier_estimated_segment() {
        let mut data = rows();
        let mut measured = data[1].clone();
        measured["calibrationV1"] = json!(lens(0.));
        data.insert(23, measured);
        let take = Take::new(&data);
        let clips = take.replay(&take.fit);
        let room = clips.iter().find(|c| c.fused).unwrap();
        assert!(!room.estimated);
        assert_eq!(room.frames[0].t, 1500.);
        assert!(
            room.frames
                .iter()
                .all(|f| f.views.active().all(|id| id == 10))
        );
    }

    #[test]
    fn bounded_intervals_override_offsets_and_leave_gaps_empty() {
        let take = Take::new(&rows());
        let mut fit = take.fit.clone();
        let cameras = fit["cameras"].take();
        fit["cameras"] = json!({});
        fit["offsetsMs"] = json!({"Laptop":10.});
        fit["intervals"] = json!([
            {"fromMs":1000,"untilMs":1500,"cameras":cameras},
            {"fromMs":1800,"untilMs":2200,"cameras":cameras,"offsetsMs":{"Laptop":40.}}
        ]);
        let clips = take.replay(&fit);
        let c = clips.iter().find(|c| c.fused).unwrap();
        assert_eq!(c.frames[0].t, 1010.);
        assert!(c.frames.iter().any(|f| f.t == 1840. && f.cut));
        for t in [1500., 2200.] {
            let blank = c.frames.iter().find(|f| f.t == t).unwrap();
            assert!(
                blank.cut
                    && blank.views.active().next().is_none()
                    && blank.ball.is_none()
                    && blank.players.is_empty()
            );
        }
        assert!(!c.frames.iter().any(|f| f.t > 1500. && f.t < 1800.));
        fit["intervals"][1]["fromMs"] = json!(1450);
        assert_eq!(take.replay(&fit).len(), 2);
    }

    #[test]
    fn temporary_orientation_change_excludes_only_the_mismatched_feed() {
        let mut data = rows();
        let mut portrait = data[2].clone();
        portrait["width"] = json!(486);
        portrait["height"] = json!(864);
        data.insert(35, data[2].clone());
        data.insert(15, portrait);
        let take = Take::new(&data);
        let clips = take.replay(&take.fit);
        let c = clips.iter().find(|c| c.estimated).unwrap();
        let active = |t: f64| {
            c.frames
                .iter()
                .find(|f| f.t >= t)
                .unwrap()
                .views
                .active()
                .collect::<Vec<_>>()
        };
        assert_eq!(active(1400.), [10]);
        assert_eq!(active(2000.), [10, 22]);
    }
}
