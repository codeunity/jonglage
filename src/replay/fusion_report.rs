//! Report exactly what the desktop replay reconstructed. Count support
//! separately for the ball, each displayed body and each fresh joint fit.
use super::*;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Feed {
    active: usize,
    ball_detections: usize,
    ball_used: usize,
    players_used: usize,
    ball_quarantined: usize,
}

fn summary(clips: &[Clip], has_sidecar: bool) -> Value {
    let mut feeds = BTreeMap::<u32, Feed>::new();
    let mut first = f64::INFINITY;
    let mut last = f64::NEG_INFINITY;
    let mut angles = 0;
    for c in clips.iter().filter(|c| !c.fused) {
        angles += 1;
        for &id in &c.camera_ids {
            feeds.entry(id).or_default();
        }
        if let (Some(a), Some(b)) = (c.frames.front(), c.frames.back()) {
            first = first.min(a.t);
            last = last.max(b.t);
        }
    }
    let opening = if clips.first().is_some_and(|c| c.fused) {
        "Combined"
    } else if angles > 1 {
        "Compare"
    } else {
        "Single camera"
    };
    let mut report =
        json!({"opening": opening, "angles": angles, "durationMs": (last-first).round()});
    let Some(c) = clips.iter().find(|c| c.fused) else {
        report["room"] = json!("none");
        report["reason"] = json!(if angles < 2 {
            "Only one camera angle"
        } else if has_sidecar {
            "No usable embedded room or matching estimate. Check file size, start time, camera names and capture geometry."
        } else {
            "No usable embedded room or adjacent estimate file"
        });
        return report;
    };
    let mut active = [0usize; 5];
    let mut ball = [0usize; 5];
    let mut paired = 0usize;
    let mut single = 0usize;
    let mut bodies = 0usize;
    let mut joints = [0usize; 3];
    let mut drift = 0usize;
    for f in &c.frames {
        let v = f.views;
        active[v.active().count()] += 1;
        if f.ball.is_some() {
            ball[v.ball().count()] += 1;
        }
        paired += usize::from(v.paired);
        single += usize::from(v.single);
        bodies += f.players.len();
        for (total, count) in joints.iter_mut().zip(v.joints) {
            *total += usize::from(count);
        }
        drift += usize::from(v.drift);
        for id in v.active() {
            feeds.entry(id).or_default().active += 1;
        }
        for id in v.detections() {
            feeds.entry(id).or_default().ball_detections += 1;
        }
        for id in v.ball() {
            feeds.entry(id).or_default().ball_used += 1;
        }
        for id in v.people() {
            feeds.entry(id).or_default().players_used += 1;
        }
        for id in v.quarantined() {
            feeds.entry(id).or_default().ball_quarantined += 1;
        }
    }
    let visible = ball.iter().sum::<usize>();
    report["room"] = json!(if c.estimated {
        "estimated"
    } else {
        "calibrated"
    });
    report["combined"] = json!({
        "startMs": (c.frames[0].t - first).round(),
        "endMs": (c.frames.back().unwrap().t - first).round(),
        "frames": c.frames.len(), "framesByActiveViews": active, "driftFrames": drift,
        "ball": {"visible": visible, "bySupportingViews": ball, "missing": c.frames.len()-visible},
        "playerSamples": {"multipleViews": paired, "singleView": single, "held": bodies.saturating_sub(paired+single)},
        "jointUpdates": {"triangulated": joints[2], "singleView": joints[1], "heldOrMissing": joints[0]},
        "framesBySource": feeds
    });
    report
}

pub(crate) fn report(path: &Path) -> crate::Result<()> {
    let clips = read_desktop(path)?;
    let mut sidecar = path.as_os_str().to_owned();
    sidecar.push(".estimate.json");
    println!(
        "{}",
        serde_json::to_string_pretty(&summary(&clips, Path::new(&sidecar).is_file()))?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguish_partial_coverage_predictions_and_missing_frames() {
        let camera = Clip {
            frames: VecDeque::from([
                Frame::default(),
                Frame {
                    t: 1000.,
                    ..Default::default()
                },
            ]),
            ..Default::default()
        };
        let mut clips = vec![camera.clone(), camera];
        let separate = summary(&clips, false);
        assert_eq!(separate["opening"], "Compare");
        assert_eq!(separate["room"], "none");
        let mut combined = world::clip("Test");
        combined.estimated = true;
        combined.frames.push_back(Frame {
            t: 400.,
            ball: Some([0.; 4]),
            ball_estimated: true,
            ..Default::default()
        });
        combined.frames.push_back(Frame {
            t: 433.,
            ..Default::default()
        });
        clips.push(combined);
        let report = summary(&clips, true);
        assert_eq!(report["room"], "estimated");
        assert_eq!(report["opening"], "Compare");
        assert_eq!(report["combined"]["startMs"], 400.);
        assert_eq!(
            report["combined"]["ball"]["bySupportingViews"],
            json!([1, 0, 0, 0, 0])
        );
        assert_eq!(report["combined"]["ball"]["missing"], 1);
    }
}
