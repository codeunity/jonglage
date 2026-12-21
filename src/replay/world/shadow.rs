//! Independent, non-authoritative referee. Only measured multi-view
//! positions may vote. No display skeleton, smoothing, count or sound input.
use super::*;
use serde_json::json;

#[derive(Clone, Debug)]
pub(in crate::replay) struct Check {
    pub time: f64,
    pub kind: &'static str,
    pub height: f64,
    pub views: usize,
}
#[derive(Default)]
pub(super) struct Referee {
    history: VecDeque<(f64, V)>,
    last: Option<f64>,
}

// A projected overlap in one view is ambiguous. Require corroboration
// for the same body region in two different calibrated views.
fn contact(cameras: &BTreeMap<u32, Camera>, time: f64, p: V) -> (&'static str, usize) {
    let mut best = ("unconfirmed", 0);
    for (name, indices, radius) in [
        ("foot", &[27usize, 28, 29, 30, 31, 32][..], 0.27),
        ("knee", &[25, 26][..], 0.28),
        ("hand", &[15, 16, 19, 20][..], 0.21),
        ("head", &[0, 7, 8][..], 0.25),
        ("hip", &[23, 24][..], 0.24),
    ] {
        let mut support = vec![];
        for c in cameras.values().filter(|c| !c.suspect) {
            let Some((_, people)) = c
                .poses
                .iter()
                .filter(|(u, _)| (*u + c.offset - time).abs() <= 95.)
                .min_by(|a, b| {
                    (a.0 + c.offset - time)
                        .abs()
                        .total_cmp(&(b.0 + c.offset - time).abs())
                })
            else {
                continue;
            };
            let closest = people
                .iter()
                .flat_map(|person| indices.iter().filter_map(|&i| person.landmarks.get(i)))
                .filter(|j| j.visibility >= 0.55)
                .filter_map(|j| c.lens.ray(j.x, j.y))
                .filter(|r| r.range(p) > 0.25 && r.error(p) < radius)
                .min_by(|a, b| a.error(p).total_cmp(&b.error(p)));
            if let Some(ray) = closest {
                support.push(ray);
            }
        }
        let consistent = support.iter().any(|a| {
            support.iter().any(|b| {
                a.closest(*b)
                    .is_some_and(|(point, gap)| gap < 0.24 && distance(point, p) < radius + 0.12)
            })
        });
        if consistent && support.len() > best.1 {
            best = (name, support.len());
        }
    }
    best
}
impl Referee {
    pub(super) fn observe(
        &mut self,
        t: f64,
        p: V,
        cameras: &BTreeMap<u32, Camera>,
    ) -> Option<Check> {
        if self.history.back().is_some_and(|(u, q)| {
            t - u > 70. || t <= *u || distance(p, *q) > 0.08 + 0.013 * (t - u)
        }) {
            self.history.clear();
        }
        self.history.push_back((t, p));
        while self.history.len() > 7 {
            self.history.pop_front();
        }
        if self.history.len() < 7 {
            return None;
        }
        let (time, point) = self.history[3];
        if self.last.is_some_and(|last| time - last < 205.) {
            return None;
        }
        let h = point[1];
        let before = self.history[0].1[1] - h;
        let after = self.history[6].1[1] - h;
        let lowest = self.history.iter().all(|(_, q)| q[1] >= h);
        let highest = self.history.iter().all(|(_, q)| q[1] <= h);
        let (kind, views) = if highest && h >= 2.78 && before < -0.12 && after < -0.12 {
            ("ceiling", 0)
        } else if lowest && before > 0.105 && after > 0.08 {
            if h <= 0.115 {
                ("floor", 0)
            } else {
                contact(cameras, time, point)
            }
        } else {
            return None;
        };
        self.last = Some(time);
        Some(Check {
            time,
            kind,
            height: h,
            views,
        })
    }
}
pub(crate) fn report(path: &Path) -> crate::Result<()> {
    let clips = read_measured(path)?;
    let Some(c) = clips.iter().find(|c| c.fused) else {
        return Err("No room calibration in this recording. Use --audit for legacy takes.".into());
    };
    let start = c.frames[0].t;
    let measured = c
        .frames
        .iter()
        .filter(|f| f.ball.is_some() && !f.ball_estimated)
        .count();
    let estimated = c.frames.iter().filter(|f| f.ball_estimated).count();
    let mut rows = vec![];
    let mut matched = vec![false; c.checks.len()];
    let mut used = 0;
    for (n, r) in c.rallies.iter().enumerate() {
        let mut paired = 0;
        for &t in &r.points {
            if let Some((i, _)) = c
                .checks
                .iter()
                .enumerate()
                .filter(|(i, q)| {
                    !matched[*i]
                        && (q.time - t).abs() <= 160.
                        && matches!(q.kind, "foot" | "knee" | "head" | "hip")
                })
                .min_by(|(_, a), (_, b)| (a.time - t).abs().total_cmp(&(b.time - t).abs()))
            {
                matched[i] = true;
                paired += 1;
            }
        }
        let candidates = c
            .checks
            .iter()
            .filter(|q| {
                q.time >= r.start
                    && q.time <= r.stop
                    && matches!(q.kind, "foot" | "knee" | "head" | "hip")
            })
            .count();
        used += paired;
        rows.push(json!({"round":n+1,"recorded":r.points.len(),"supported":paired,"candidateTouches":candidates}));
    }
    let checks: Vec<_> = c
        .checks
        .iter()
        .enumerate()
        .map(|(i, v)| {
            json!({
                "ms":(v.time-start).round(),"kind":v.kind,"bodyViews":v.views,
                "heightMm":(v.height*1000.).round(),"paired":matched[i]
            })
        })
        .collect();
    println!(
        "{}",
        json!({"frames":c.frames.len(),"measured":measured,"estimated":estimated,
        "missing":c.frames.len()-measured-estimated,"paired":used,"rounds":rows,"checks":checks})
    );
    Ok(())
}
